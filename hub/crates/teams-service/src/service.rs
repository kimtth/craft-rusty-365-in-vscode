//! The requests the window can make.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use chatsvc::{Attendee, NewEvent, Repeat, Reply, ShowAs};
use chrono::{DateTime, Local, Utc};
use serde_json::{Value, json};
use store::Store;
use teams_core::{Draft, FileReference, ImageRef, MentionInput, MessageExtras};
use tokio::sync::mpsc::UnboundedSender;

use crate::demo::Demo;
use crate::live::Live;
use crate::orgs::Orgs;
use crate::view;

const DEFAULT_MESSAGES: usize = 50;
const MAX_MESSAGES: usize = 1000;
const SEARCH_LIMIT: usize = 40;

#[derive(Clone)]
pub struct Outbox(UnboundedSender<Value>);

impl Outbox {
    pub fn new(sender: UnboundedSender<Value>) -> Self {
        Self(sender)
    }

    pub fn send(&self, message: Value) {
        let _ = self.0.send(message);
    }

    pub fn event(&self, name: &str, data: Value) {
        self.send(json!({ "event": name, "data": data }));
    }
}

/// What the window shows while Teams connects.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Connection {
    Connecting,
    SignIn,
    Connected,
    Offline,
}

impl Connection {
    fn name(self) -> &'static str {
        match self {
            Connection::Connecting => "connecting",
            Connection::SignIn => "signIn",
            Connection::Connected => "connected",
            Connection::Offline => "offline",
        }
    }
}

pub struct Shared {
    pub store: Arc<Store>,
    pub outbox: Outbox,
    pub live: RwLock<Option<Arc<Live>>>,
    connection: Mutex<Connection>,
    demo: Option<Mutex<Demo>>,
    orgs: Mutex<Orgs>,
    folder: PathBuf,
    #[cfg(windows)]
    login: Mutex<Option<Arc<webview::WebViewTransport>>>,
}

impl Shared {
    pub fn set_connection(&self, connection: Connection) {
        *lock(&self.connection) = connection;
        self.outbox.event("connection", json!(connection.name()));
    }

    pub fn connection(&self) -> Connection {
        *lock(&self.connection)
    }

    /// Keeps the organizations Teams listed, so switching back works without a new list.
    #[cfg(windows)]
    pub fn set_orgs(&self, list: Vec<crate::orgs::Org>) {
        let mut orgs = lock(&self.orgs);
        if orgs.list != list {
            orgs.list = list;
            let _ = orgs.save(&self.folder);
            self.outbox.event("orgs", Value::Null);
        }
    }

    #[cfg(windows)]
    pub fn guest(&self) -> Option<String> {
        lock(&self.orgs).guest().map(str::to_owned)
    }

    #[cfg(windows)]
    pub fn set_login(&self, transport: Arc<webview::WebViewTransport>) {
        *lock(&self.login) = Some(transport);
    }
}

#[derive(Clone)]
pub struct Service(Arc<Shared>);

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn text<'a>(params: &'a Value, key: &str) -> Result<&'a str> {
    params[key].as_str().filter(|value| !value.is_empty()).with_context(|| format!("missing {key}"))
}

fn optional<'a>(params: &'a Value, key: &str) -> Option<&'a str> {
    params[key].as_str().filter(|value| !value.is_empty())
}

fn flag(params: &Value, key: &str) -> bool {
    params[key].as_bool().unwrap_or(false)
}

fn texts(params: &Value, key: &str) -> Vec<String> {
    params[key].as_array().into_iter().flatten().filter_map(|value| value.as_str().map(str::to_owned)).collect()
}

fn time(params: &Value, key: &str) -> Result<DateTime<Utc>> {
    Ok(DateTime::parse_from_rfc3339(text(params, key)?).with_context(|| format!("invalid {key}"))?.to_utc())
}

/// The composer sends Markdown text and the people it mentions as `@name`.
struct Outgoing {
    html: String,
    mentions: Vec<MentionInput>,
}

fn outgoing(params: &Value) -> Result<Outgoing> {
    let mentions = params["mentions"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|person| {
            serde_json::from_value(json!({
                "target": { "User": { "user_id": text(person, "id")? } },
                "text": text(person, "name")?,
            }))
            .map_err(anyhow::Error::from)
        })
        .collect::<Result<_>>()?;
    Ok(Outgoing { html: Draft::from_markdown(params["text"].as_str().unwrap_or_default()).to_html(), mentions })
}

struct Upload {
    name: String,
    bytes: Vec<u8>,
}

fn uploads(params: &Value) -> Result<Vec<Upload>> {
    params["files"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|file| {
            Ok(Upload { name: text(file, "name")?.to_owned(), bytes: BASE64.decode(text(file, "data")?).context("invalid file data")? })
        })
        .collect()
}

fn image_ref(params: &Value) -> Result<ImageRef> {
    Ok(ImageRef { id: text(params, "id")?.to_owned(), url: text(params, "url")?.to_owned(), width: None, height: None, alt: None })
}

fn encoded(bytes: &[u8], content_type: &str) -> Value {
    json!({ "data": BASE64.encode(bytes), "type": content_type })
}

fn new_event(params: &Value) -> Result<NewEvent> {
    let (start, end) = (time(params, "start")?, time(params, "end")?);
    if end <= start {
        bail!("the end must be after the start");
    }
    Ok(NewEvent {
        subject: text(params, "subject")?.to_owned(),
        start,
        end,
        local_start: start.with_timezone(&Local).naive_local(),
        local_end: end.with_timezone(&Local).naive_local(),
        time_zone_name: None,
        day_shift: 0,
        attendees: texts(params, "attendees").into_iter().map(|address| Attendee { name: address.clone(), address }).collect(),
        repeat: match params["repeat"].as_str() {
            Some("daily") => Repeat::Daily,
            Some("weekdays") => Repeat::Weekdays,
            Some("weekly") => Repeat::Weekly,
            _ => Repeat::Never,
        },
        details: params["details"].as_str().unwrap_or_default().to_owned(),
        show_as: ShowAs::Busy,
        rooms: Vec::new(),
        location: None,
    })
}

fn reply(params: &Value) -> Result<Reply> {
    Ok(match text(params, "reply")? {
        "accept" => Reply::Accept,
        "tentative" => Reply::Tentative,
        "decline" => Reply::Decline,
        other => bail!("unknown reply {other}"),
    })
}

impl Service {
    pub fn demo(outbox: Outbox) -> Result<Self> {
        let store = Arc::new(Store::open_in_memory()?);
        let demo = Demo::seed(&store)?;
        Ok(Self::new(store, outbox, Some(demo), Connection::Connected, Orgs::default(), PathBuf::new()))
    }

    #[cfg(windows)]
    pub fn live(outbox: Outbox) -> Result<Self> {
        let folder = directories::ProjectDirs::from("", "", "Rusty Office").context("no app data folder")?.data_local_dir().join("teams");
        std::fs::create_dir_all(&folder)?;
        let orgs = Orgs::load(&folder);
        let store = Arc::new(Store::open(&folder.join(orgs.database()))?);
        let service = Self::new(store, outbox, None, Connection::Connecting, orgs, folder.clone());
        tokio::spawn(Live::run(service.0.clone(), folder));
        Ok(service)
    }

    #[cfg(not(windows))]
    pub fn live(_: Outbox) -> Result<Self> {
        bail!("Rusty Office signs in to Teams on Windows only")
    }

    fn new(store: Arc<Store>, outbox: Outbox, demo: Option<Demo>, connection: Connection, orgs: Orgs, folder: PathBuf) -> Self {
        Self(Arc::new(Shared {
            store,
            outbox,
            live: RwLock::new(None),
            connection: Mutex::new(connection),
            demo: demo.map(Mutex::new),
            orgs: Mutex::new(orgs),
            folder,
            #[cfg(windows)]
            login: Mutex::new(None),
        }))
    }

    fn connected(&self) -> Result<Arc<Live>> {
        self.0
            .live
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
            .ok_or_else(|| anyhow!("Teams is not connected yet"))
    }

    fn me(&self) -> Option<teams_core::Me> {
        match &self.0.demo {
            Some(_) => Some(Demo::me()),
            None => self.connected().ok()?.engine.me(),
        }
    }

    fn changed(&self, conversation: &str) {
        self.0.outbox.event("messages", json!(conversation));
        self.0.outbox.event("sidebar", Value::Null);
    }

    pub async fn call(&self, method: &str, params: &Value) -> Result<Value> {
        match method {
            "state" => {
                let me = self.me();
                Ok(json!({
                    "demo": self.0.demo.is_some(),
                    "connection": lock(&self.0.connection).name(),
                    "me": me.map(|me| json!({ "id": me.user_id, "name": me.display_name })),
                }))
            }
            "sidebar" => {
                let folders = match &self.0.demo {
                    Some(demo) => lock(demo).folders(),
                    None => match self.connected() {
                        Ok(live) => live.engine.chat_folders()?,
                        Err(_) => Vec::new(),
                    },
                };
                let me = self.me();
                Ok(view::sidebar(&self.0.store.sidebar()?, &folders, me.as_ref().map(|me| me.user_id.as_str())))
            }
            "orgs" => Ok(lock(&self.0.orgs).listing()),
            "switchOrg" => {
                let mut orgs = lock(&self.0.orgs);
                orgs.switch(text(params, "id")?)?;
                orgs.save(&self.0.folder)?;
                self.0.outbox.event("orgSwitched", Value::Null);
                // The app starts the service again with the next request, now for the chosen organization.
                tokio::spawn(async {
                    tokio::time::sleep(Duration::from_millis(300)).await;
                    std::process::exit(0);
                });
                Ok(Value::Null)
            }
            "activity" => {
                let feed = match &self.0.demo {
                    Some(demo) => Some(lock(demo).activity.clone()),
                    None => teams_core::stored_activity_feed(&self.0.store),
                };
                Ok(feed.map_or_else(|| json!([]), |feed| view::activity(&feed)))
            }
            "messages" => self.messages(params).await,
            "search" => {
                let query = text(params, "query")?;
                let conversation = optional(params, "conversation");
                let hits = self.0.store.search_messages(query, conversation, SEARCH_LIMIT)?;
                Ok(hits
                    .into_iter()
                    .map(|hit| {
                        json!({
                            "conversation": hit.conversation_id, "id": hit.message_id, "sender": hit.sender_name, "at": hit.created_at,
                            "snippet": hit.snippet.replace([teams_core::HIGHLIGHT_START, teams_core::HIGHLIGHT_END], ""),
                        })
                    })
                    .collect())
            }
            _ => match &self.0.demo {
                Some(demo) => self.demo_call(demo, method, params),
                None => self.live_call(method, params).await,
            },
        }
    }

    async fn messages(&self, params: &Value) -> Result<Value> {
        let conversation = text(params, "conversation")?;
        let limit = params["limit"].as_u64().map_or(DEFAULT_MESSAGES, |limit| (limit as usize).min(MAX_MESSAGES));
        let me = self.me();
        let me = me.as_ref().map(|me| me.user_id.as_str());
        let (saved, pinned) = match &self.0.demo {
            Some(demo) => lock(demo).marks(conversation),
            None => match self.connected() {
                Ok(live) => live.marks(conversation).await,
                Err(_) => Default::default(),
            },
        };
        let messages = self.0.store.messages(conversation, None, limit)?;
        let people: Vec<String> = messages.iter().flat_map(view::unnamed_people).collect();
        let mut names = self.0.store.display_names(&people)?;
        let unknown: Vec<String> = people.into_iter().filter(|id| !names.contains_key(id)).collect();
        if !unknown.is_empty()
            && let Ok(live) = self.connected()
        {
            names.extend(live.names(&unknown).await);
        }
        Ok(json!({
            "full": messages.len() == limit,
            "messages": messages.iter()
                .map(|record| view::message(record, me, &names, saved.contains(&record.message_id), pinned.contains(&record.message_id)))
                .collect::<Vec<_>>(),
        }))
    }

    fn demo_call(&self, demo: &Mutex<Demo>, method: &str, params: &Value) -> Result<Value> {
        let store = &self.0.store;
        let mut demo = lock(demo);
        match method {
            "login" | "typing" => return Ok(Value::Null),
            "open" => {
                demo.read(store, text(params, "conversation")?)?;
                self.0.outbox.event("sidebar", Value::Null);
                return Ok(Value::Null);
            }
            "readActivity" => {
                match optional(params, "id") {
                    Some(id) => drop(demo.activity.mark_read(id)),
                    None => demo.activity.mark_all_read(Utc::now().timestamp_millis()),
                }
                self.0.outbox.event("activity", Value::Null);
                return Ok(Value::Null);
            }
            "markAllRead" => {
                if flag(params, "channels") {
                    store.mark_all_channels_read()?;
                } else {
                    for chat in store.sidebar()?.chats.iter().filter(|chat| chat.unread) {
                        demo.read(store, &chat.id)?;
                    }
                }
                self.0.outbox.event("sidebar", Value::Null);
                return Ok(Value::Null);
            }
            "older" => return Ok(json!(0)),
            "people" => return Ok(demo.people(text(params, "query")?)),
            "presence" => return Ok(demo.presence(&texts(params, "ids"))),
            "avatar" | "image" => return Ok(Value::Null),
            "download" => return demo.download(text(params, "url")?),
            "createChat" => {
                let id = demo.create_chat(store, &texts(params, "ids"), optional(params, "topic"))?;
                self.0.outbox.event("sidebar", Value::Null);
                return Ok(json!(id));
            }
            "calendar" => return Ok(demo.events(time(params, "start")?, time(params, "end")?).iter().map(view::calendar_event).collect()),
            "createEvent" => {
                demo.create_event(new_event(params)?);
                self.0.outbox.event("calendar", Value::Null);
                return Ok(Value::Null);
            }
            "respond" => {
                demo.respond(text(params, "id")?, reply(params)?)?;
                self.0.outbox.event("calendar", Value::Null);
                return Ok(Value::Null);
            }
            "deleteEvent" => {
                demo.delete_event(text(params, "id")?);
                self.0.outbox.event("calendar", Value::Null);
                return Ok(Value::Null);
            }
            "scheduled" => return Ok(demo.scheduled()),
            "cancelScheduled" => {
                demo.cancel_scheduled(text(params, "id")?);
                return Ok(Value::Null);
            }
            _ => {}
        }
        let conversation = text(params, "conversation")?;
        match method {
            "send" => {
                let message = outgoing(params)?;
                let files = uploads(params)?.into_iter().map(|file| (file.name, file.bytes)).collect();
                demo.send(
                    store,
                    conversation,
                    &message.html,
                    &message.mentions,
                    optional(params, "replyTo"),
                    optional(params, "root"),
                    optional(params, "subject"),
                    flag(params, "important"),
                    files,
                )?;
            }
            "schedule" => demo.schedule(conversation, &outgoing(params)?.html, time(params, "sendAt")?),
            "edit" => {
                let message = outgoing(params)?;
                demo.edit(store, conversation, text(params, "id")?, &message.html, &message.mentions)?;
            }
            "delete" => demo.set_deleted(store, conversation, text(params, "id")?, true)?,
            "undoDelete" => demo.set_deleted(store, conversation, text(params, "id")?, false)?,
            "react" => demo.react(store, conversation, text(params, "id")?, text(params, "emoji")?, flag(params, "on"))?,
            "pin" => demo.pin(conversation, text(params, "id")?, flag(params, "on")),
            "save" => demo.save(conversation, text(params, "id")?, flag(params, "on")),
            "forward" => {
                demo.forward(store, conversation, text(params, "id")?, text(params, "target")?, params["text"].as_str().unwrap_or_default())?;
                self.changed(text(params, "target")?);
            }
            "mute" => store.set_chat_muted(conversation, flag(params, "on"))?,
            "markRead" => demo.read(store, conversation)?,
            "markUnread" => store.mark_chat_unread(conversation, DateTime::<Utc>::UNIX_EPOCH)?,
            "pinChat" => demo.pin_chat(conversation, flag(params, "on")),
            other => bail!("unknown request {other}"),
        }
        self.changed(conversation);
        Ok(Value::Null)
    }

    async fn live_call(&self, method: &str, params: &Value) -> Result<Value> {
        if method == "login" {
            #[cfg(windows)]
            if let Some(transport) = lock(&self.0.login).as_ref() {
                transport.show_login(true);
            }
            return Ok(Value::Null);
        }
        let live = self.connected()?;
        let engine = &live.engine;
        match method {
            "open" => {
                let conversation = text(params, "conversation")?.to_owned();
                engine.fetch_newer(&conversation).await?;
                engine.mark_read(&conversation).await?;
                self.changed(&conversation);
                return Ok(Value::Null);
            }
            "readActivity" => {
                match optional(params, "id") {
                    Some(id) => engine.mark_activity_read(id).await?,
                    None => engine.mark_all_activity_read().await?,
                }
                return Ok(Value::Null);
            }
            "markAllRead" => {
                if flag(params, "channels") {
                    engine.mark_all_channels_read().await?;
                } else {
                    for chat in self.0.store.sidebar()?.chats.iter().filter(|chat| chat.unread) {
                        engine.mark_read(&chat.id).await?;
                    }
                }
                self.0.outbox.event("sidebar", Value::Null);
                return Ok(Value::Null);
            }
            "people" => {
                let people = engine.search_people(text(params, "query")?).await?;
                return Ok(people
                    .into_iter()
                    .map(|person| json!({ "id": person.id, "name": person.display_name, "mail": person.mail, "title": person.job_title }))
                    .collect());
            }
            "presence" => {
                let ids = texts(params, "ids");
                engine.watch_presence(&ids).await?;
                engine.refresh_presence(&ids).await?;
                return Ok(ids
                    .iter()
                    .filter_map(|id| Some((id.clone(), json!(format!("{:?}", engine.presence(id)?.availability)))))
                    .collect::<serde_json::Map<_, _>>()
                    .into());
            }
            "avatar" => {
                let id = text(params, "id")?.to_owned();
                if engine.avatar(&id).is_none() {
                    engine.fetch_avatars(std::slice::from_ref(&id)).await?;
                }
                return Ok(engine.avatar(&id).map_or(Value::Null, |avatar| encoded(&avatar.bytes, &avatar.content_type)));
            }
            "image" => {
                let image = image_ref(params)?;
                if engine.image(image.key()).is_none() {
                    engine.fetch_image(&image).await?;
                }
                return Ok(engine.image(image.key()).map_or(Value::Null, |stored| encoded(&stored.bytes, &stored.content_type)));
            }
            "download" => {
                let mut bytes = Vec::new();
                let write = |chunk: &[u8]| {
                    bytes.extend_from_slice(chunk);
                    Ok(())
                };
                let file = engine.download_file(text(params, "url")?, write, |_| {}).await?;
                return Ok(json!({ "name": file.name, "data": BASE64.encode(bytes) }));
            }
            "createChat" => {
                let ids = texts(params, "ids");
                let id = match ids.as_slice() {
                    [] => bail!("choose at least one person"),
                    [only] => engine.create_one_on_one(only).await?,
                    many => engine.create_group(many, optional(params, "topic")).await?,
                };
                engine.refresh_sidebar().await?;
                return Ok(json!(id));
            }
            "calendar" => {
                let events = live.calendar.calendar_view(time(params, "start")?, time(params, "end")?).await?;
                return Ok(events.iter().map(view::calendar_event).collect());
            }
            "createEvent" => {
                live.calendar.create_event(&new_event(params)?).await?;
                self.0.outbox.event("calendar", Value::Null);
                return Ok(Value::Null);
            }
            "respond" => {
                live.calendar.respond(text(params, "id")?, optional(params, "uid"), reply(params)?, true, "").await?;
                self.0.outbox.event("calendar", Value::Null);
                return Ok(Value::Null);
            }
            "deleteEvent" => {
                live.calendar.delete_event(text(params, "id")?, optional(params, "uid")).await?;
                self.0.outbox.event("calendar", Value::Null);
                return Ok(Value::Null);
            }
            "scheduled" => {
                let drafts = engine.scheduled_messages().await?;
                return Ok(drafts
                    .into_iter()
                    .map(|draft| json!({ "id": draft.id, "conversation": draft.inner_thread_id, "sendAt": draft.send_at, "html": view::clean_html(&draft.html) }))
                    .collect());
            }
            "cancelScheduled" => {
                engine.cancel_scheduled(text(params, "id")?).await?;
                return Ok(Value::Null);
            }
            _ => {}
        }

        let conversation = text(params, "conversation")?;
        match method {
            "older" => return Ok(json!(engine.load_older(conversation).await?.len())),
            "typing" => {
                engine.send_typing(conversation, optional(params, "root"), true).await?;
                return Ok(Value::Null);
            }
            "send" => {
                let message = outgoing(params)?;
                let mut files: Vec<FileReference> = Vec::new();
                for file in uploads(params)? {
                    files.push(engine.upload_attachment(conversation, &file.name, &file.bytes, |_| {}).await?);
                }
                let extras = MessageExtras { files, importance: flag(params, "important").then_some("high"), ..MessageExtras::default() };
                let is_channel = self.0.store.chat(conversation)?.is_none();
                let (html, mentions) = (message.html.as_str(), message.mentions.as_slice());
                match (optional(params, "root"), optional(params, "replyTo")) {
                    (Some(root), _) => engine.send_message_with_extras(conversation, html, Some(root), mentions, &extras).await?,
                    (None, _) if is_channel => {
                        engine.post_to_channel_with_extras(conversation, html, optional(params, "subject"), mentions, &extras).await?
                    }
                    (None, Some(quoted)) => engine.reply_to_with_extras(conversation, quoted, html, mentions, &extras).await?,
                    (None, None) => engine.send_message_with_extras(conversation, html, None, mentions, &extras).await?,
                };
            }
            "schedule" => {
                let message = outgoing(params)?;
                engine.schedule_message(conversation, optional(params, "root"), &message.html, time(params, "sendAt")?).await?;
            }
            "edit" => {
                let message = outgoing(params)?;
                engine.edit_message_html(conversation, text(params, "id")?, &message.html, &message.mentions).await?;
            }
            "delete" => engine.soft_delete_message(conversation, text(params, "id")?).await?,
            "undoDelete" => engine.undo_soft_delete_message(conversation, text(params, "id")?).await?,
            "react" => {
                let (id, emoji) = (text(params, "id")?, text(params, "emoji")?);
                if flag(params, "on") {
                    engine.set_reaction(conversation, id, emoji).await?;
                } else {
                    engine.unset_reaction(conversation, id, emoji).await?;
                }
            }
            "pin" => live.pin(conversation, text(params, "id")?, flag(params, "on")).await?,
            "save" => {
                live.save(conversation, text(params, "id")?, optional(params, "root"), flag(params, "on")).await?;
            }
            "forward" => {
                let target = text(params, "target")?;
                let ids = [text(params, "id")?.to_owned()];
                engine.forward_messages(conversation, target, &ids, params["text"].as_str().unwrap_or_default()).await?;
                self.changed(target);
            }
            "mute" => engine.set_chat_muted(conversation, flag(params, "on")).await?,
            "markRead" => engine.mark_read(conversation).await?,
            "markUnread" => engine.mark_unread(conversation).await?,
            "pinChat" => live.pin_chat(conversation, flag(params, "on")).await?,
            other => bail!("unknown request {other}"),
        }
        self.changed(conversation);
        Ok(Value::Null)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHAT: &str = "19:demo-design";

    fn service() -> Service {
        Service::demo(Outbox::new(tokio::sync::mpsc::unbounded_channel().0)).unwrap()
    }

    async fn messages(service: &Service, conversation: &str) -> Vec<Value> {
        let answer = service.call("messages", &json!({ "conversation": conversation })).await.unwrap();
        answer["messages"].as_array().unwrap().clone()
    }

    #[tokio::test]
    async fn a_message_can_be_sent_edited_reacted_to_and_deleted() {
        let service = service();
        let ask = |method: &'static str, params: Value| {
            let service = service.clone();
            async move { service.call(method, &params).await.unwrap() }
        };
        let quoted = messages(&service, CHAT).await[0]["id"].clone();
        ask("send", json!({
            "conversation": CHAT, "text": "**done** @Alex Kim", "mentions": [{ "id": "alex", "name": "Alex Kim" }],
            "replyTo": quoted, "files": [{ "name": "plan.md", "data": BASE64.encode("# Plan") }],
        }))
        .await;
        let sent = messages(&service, CHAT).await.pop().unwrap();
        let html = sent["html"].as_str().unwrap();
        assert!(html.contains("<strong>done</strong>") || html.contains("<b>done</b>"), "{html}");
        assert!(html.contains("<at>Alex Kim</at>"), "{html}");
        assert_eq!(sent["quotes"][0]["id"], quoted);
        let file = ask("download", json!({ "url": sent["files"][0]["url"] })).await;
        assert_eq!(BASE64.decode(file["data"].as_str().unwrap()).unwrap(), b"# Plan");

        let id = sent["id"].clone();
        ask("react", json!({ "conversation": CHAT, "id": id, "emoji": "👍", "on": true })).await;
        ask("edit", json!({ "conversation": CHAT, "id": id, "text": "changed" })).await;
        let edited = messages(&service, CHAT).await.pop().unwrap();
        assert_eq!(edited["reactions"][0]["mine"], true);
        assert!(edited["edited"] == true && edited["html"].as_str().unwrap().contains("changed"));

        ask("delete", json!({ "conversation": CHAT, "id": id })).await;
        assert_eq!(messages(&service, CHAT).await.pop().unwrap()["deleted"], true);
    }

    #[tokio::test]
    async fn activity_can_be_read_one_by_one_or_all_at_once() {
        let service = service();
        let unread = async || {
            let list = service.call("activity", &Value::Null).await.unwrap();
            list.as_array().unwrap().iter().filter(|item| item["read"] == false).map(|item| item["id"].clone()).collect::<Vec<_>>()
        };
        let before = unread().await;
        assert!(before.len() > 1);
        service.call("readActivity", &json!({ "id": before[0] })).await.unwrap();
        assert_eq!(unread().await, before[1..]);
        service.call("readActivity", &json!({})).await.unwrap();
        assert!(unread().await.is_empty());
    }

    #[tokio::test]
    async fn everything_can_be_marked_as_read_at_once() {
        let service = service();
        for (channels, list) in [(true, "/teams/0/channels"), (false, "/chats")] {
            let unread = |sidebar: Value| sidebar.pointer(list).unwrap().as_array().unwrap().iter().filter(|item| item["unread"] == true).count();
            assert!(unread(service.call("sidebar", &Value::Null).await.unwrap()) > 0);
            service.call("markAllRead", &json!({ "channels": channels })).await.unwrap();
            assert_eq!(unread(service.call("sidebar", &Value::Null).await.unwrap()), 0);
        }
    }

    #[tokio::test]
    async fn other_peoples_messages_cannot_be_edited() {
        let service = service();
        let other = messages(&service, CHAT).await.into_iter().find(|message| message["mine"] == false).unwrap();
        let answer = service.call("edit", &json!({ "conversation": CHAT, "id": other["id"], "text": "x" })).await;
        assert!(answer.is_err());
    }

    #[tokio::test]
    async fn calendar_events_can_be_created_answered_and_deleted() {
        let service = service();
        let (start, end) = (Utc::now(), Utc::now() + chrono::Duration::hours(1));
        let range = json!({ "start": start - chrono::Duration::hours(1), "end": end + chrono::Duration::hours(1) });
        let event = json!({ "subject": "Release check", "start": start, "end": end });
        service.call("createEvent", &event).await.unwrap();
        let find = |events: Value| events.as_array().unwrap().iter().find(|event| event["subject"] == "Release check").cloned();
        let created = find(service.call("calendar", &range).await.unwrap()).unwrap();
        service.call("respond", &json!({ "id": created["id"], "reply": "decline" })).await.unwrap();
        assert_eq!(find(service.call("calendar", &range).await.unwrap()).unwrap()["response"], "Declined");
        service.call("deleteEvent", &json!({ "id": created["id"] })).await.unwrap();
        assert!(find(service.call("calendar", &range).await.unwrap()).is_none());

        let backwards = json!({ "subject": "x", "start": end, "end": start });
        assert!(service.call("createEvent", &backwards).await.is_err());
    }
}

//! Sample data for trying the app without an account. Nothing here reaches Teams.

use std::collections::{HashMap, HashSet};

use anyhow::{Context, Result, bail};
use base64::Engine as _;
use chatsvc::{ActivityItem, ActivitySnapshot, CalendarEvent, EventAttendee, NewEvent, Reply, ResponseType};
use chrono::{DateTime, Duration, Local, Utc};
use serde_json::{Value, json};
use store::{ChannelRecord, ChatRecord, MemberRecord, MessageImportance, MessageRecord, Store, TeamRecord};
use teams_core::{AttachmentInfo, ChatFolder, FolderKind, Me, MentionInput, QuoteInfo, ReactionInfo};

use crate::live::Marks;

const ME: (&str, &str) = ("me", "Taylor Park");
const PEOPLE: [(&str, &str, &str, &str); 4] = [
    ("alex", "Alex Kim", "Designer", "Available"),
    ("jordan", "Jordan Lee", "Engineer", "Busy"),
    ("morgan", "Morgan Choi", "Product manager", "Away"),
    ("riley", "Riley Han", "Data analyst", "Offline"),
];
/// Sample messages that also show as activity: conversation, sender, kind.
const ACTIVITY: [(&str, &str, &str); 3] =
    [("19:demo-design", "alex", "mentionInChat"), ("19:demo-design", "jordan", "reactionInChat"), ("19:demo-release", "jordan", "mention")];
const FILE_URL: &str = "demo-file:";

pub struct Demo {
    pub activity: ActivitySnapshot,
    events: Vec<CalendarEvent>,
    files: HashMap<String, (String, Vec<u8>)>,
    pinned_chats: Vec<String>,
    pinned: HashSet<(String, String)>,
    saved: HashSet<(String, String)>,
    scheduled: Vec<(String, String, String, DateTime<Utc>)>,
    next_id: i64,
}

fn name_of(id: &str) -> &'static str {
    PEOPLE.iter().find(|person| person.0 == id).map_or(ME.1, |person| person.1)
}

fn member(id: &str) -> MemberRecord {
    MemberRecord { user_id: Some(id.to_owned()), display_name: name_of(id).to_owned(), ..MemberRecord::default() }
}

fn toggle(set: &mut HashSet<(String, String)>, conversation: &str, message: &str, on: bool) {
    let key = (conversation.to_owned(), message.to_owned());
    if on {
        set.insert(key);
    } else {
        set.remove(&key);
    }
}

impl Demo {
    pub fn me() -> Me {
        Me { user_id: ME.0.to_owned(), display_name: ME.1.to_owned() }
    }

    pub fn seed(store: &Store) -> Result<Self> {
        let now = Utc::now();
        let mut demo = Self {
            activity: ActivitySnapshot::default(),
            events: Vec::new(),
            files: HashMap::new(),
            pinned_chats: vec!["19:demo-design".into()],
            pinned: HashSet::new(),
            saved: HashSet::new(),
            scheduled: Vec::new(),
            next_id: now.timestamp_millis(),
        };
        let chats: [(&str, &str, &str, &[&str]); 3] = [
            ("19:demo-design", "group", "Design review", &["alex", "jordan"]),
            ("19:demo-alex", "oneOnOne", "", &["alex"]),
            ("19:demo-morgan", "oneOnOne", "", &["morgan"]),
        ];
        for (id, kind, title, members) in chats {
            demo.add_chat(store, id, kind, title, members)?;
        }
        store.upsert_teams(&[TeamRecord { id: "team-craft".into(), name: "Craft project".into() }])?;
        let channel = |id: &str, name: &str, unread| ChannelRecord {
            id: id.into(),
            team_id: "team-craft".into(),
            name: name.into(),
            membership_type: None,
            last_message_at: Some(now),
            unread,
        };
        store.upsert_channels(&[channel("19:demo-general", "General", false), channel("19:demo-release", "Release", true)])?;

        let lines = [
            ("19:demo-design", "alex", 90, "<p>The new toolbar mock-up is ready. <b>Please review it today.</b></p>"),
            ("19:demo-design", "jordan", 75, "<p>Looks good. I will wire it to the editor.</p>"),
            ("19:demo-design", ME.0, 60, "<p>Great, let us ship it on Friday.</p>"),
            ("19:demo-alex", "alex", 45, "<p>Can you check the slide deck?</p>"),
            ("19:demo-morgan", "morgan", 30, "<p>Budget numbers are in the workbook.</p>"),
            ("19:demo-general", "morgan", 240, "<p>Welcome to the project channel.</p>"),
            ("19:demo-release", "jordan", 120, "<p>Release candidate 1 is out.</p><ul><li>Faster start</li><li>Smaller files</li></ul>"),
        ];
        for (conversation, sender, minutes, html) in lines {
            let mut record = demo.record(conversation, sender, html);
            record.created_at = now - Duration::minutes(minutes);
            if conversation == "19:demo-release" {
                record.subject = Some("Release candidate 1".into());
                let mut answer = demo.record(conversation, "alex", "<p>Testing it now.</p>");
                answer.created_at = now - Duration::minutes(100);
                answer.reply_to_id = Some(record.message_id.clone());
                store.upsert_messages(&[answer])?;
            }
            if let Some((_, _, kind)) = ACTIVITY.iter().find(|entry| entry.0 == conversation && entry.1 == sender) {
                let at = record.created_at.timestamp_millis();
                demo.activity.items.push(ActivityItem {
                    message_id: format!("activity-{}", record.message_id),
                    activity_type: (*kind).into(),
                    source_thread_id: conversation.into(),
                    source_message_id: Some(record.message_id.clone()),
                    source_user_id: Some(sender.into()),
                    source_user_name: name_of(sender).into(),
                    preview: teams_core::copy_text(&record),
                    timestamp_ms: at,
                    version_ms: at,
                    ..ActivityItem::default()
                });
            }
            demo.store_message(store, record, sender != ME.0)?;
        }
        demo.activity.items.sort_by_key(|item| std::cmp::Reverse(item.timestamp_ms));

        let today = Local::now().date_naive().and_hms_opt(0, 0, 0).context("no midnight")?;
        let at = |day: i64, hour: i64| {
            (today + Duration::days(day) + Duration::hours(hour)).and_local_timezone(Local).earliest().map_or(now, |time| time.to_utc())
        };
        for (day, hour, hours, subject, online) in
            [(0, 10, 1, "Daily stand-up", true), (0, 14, 2, "Design review", true), (1, 11, 1, "Customer visit", false), (3, 16, 1, "Release check", true)]
        {
            demo.next_id += 1;
            demo.events.push(CalendarEvent {
                object_id: demo.next_id.to_string(),
                subject: subject.into(),
                start: at(day, hour),
                end: at(day, hour + hours),
                online,
                organizer_name: Some(name_of("morgan").into()),
                location: (!online).then(|| "Meeting room 3".into()),
                body_html: Some("<p>Agenda: progress, risks, next steps.</p>".into()),
                attendees: vec![EventAttendee {
                    name: name_of("alex").into(),
                    address: Some("alex@example.com".into()),
                    response: ResponseType::Accepted,
                    required: true,
                }],
                ..CalendarEvent::default()
            });
        }
        Ok(demo)
    }

    fn add_chat(&self, store: &Store, id: &str, kind: &str, title: &str, members: &[&str]) -> Result<()> {
        let names: Vec<_> = members.iter().map(|id| name_of(id)).collect();
        store.upsert_chats(&[ChatRecord {
            id: id.into(),
            kind: kind.into(),
            title: if title.is_empty() { names.join(", ") } else { title.into() },
            member_summary: names.join(", "),
            last_message_at: Some(Utc::now()),
            members: members.iter().map(|id| member(id)).chain([member(ME.0)]).collect(),
            ..ChatRecord::default()
        }])?;
        Ok(())
    }

    fn record(&mut self, conversation: &str, sender: &str, html: &str) -> MessageRecord {
        self.next_id += 1;
        MessageRecord {
            conversation_id: conversation.into(),
            message_id: self.next_id.to_string(),
            sender_id: Some(sender.into()),
            sender_name: Some(name_of(sender).into()),
            created_at: Utc::now(),
            body_html: html.into(),
            attachments_json: "[]".into(),
            reactions_json: "[]".into(),
            mentions_json: "[]".into(),
            links_json: "[]".into(),
            ..MessageRecord::default()
        }
    }

    fn store_message(&self, store: &Store, record: MessageRecord, unread: bool) -> Result<()> {
        if let Some(mut chat) = store.chat(&record.conversation_id)? {
            chat.last_message_at = Some(record.created_at);
            chat.preview_at = Some(record.created_at);
            chat.last_message_preview = Some(teams_core::copy_text(&record));
            chat.last_message_sender_id = record.sender_id.clone();
            chat.last_message_sender_name = record.sender_name.clone();
            chat.unread = unread;
            store.upsert_chats(&[chat])?;
        }
        Ok(store.upsert_messages(&[record])?)
    }

    fn find(store: &Store, conversation: &str, message: &str) -> Result<MessageRecord> {
        store.messages_by_id(conversation, &[message.to_owned()])?.remove(message).context("the message was not found")
    }

    fn own(store: &Store, conversation: &str, message: &str) -> Result<MessageRecord> {
        let record = Self::find(store, conversation, message)?;
        if record.sender_id.as_deref() != Some(ME.0) {
            bail!("only your own messages can be changed");
        }
        Ok(record)
    }

    pub fn folders(&self) -> Vec<ChatFolder> {
        vec![ChatFolder {
            id: "favorites".into(),
            name: "Favorites".into(),
            kind: FolderKind::Favorites,
            expanded: true,
            conversation_ids: self.pinned_chats.clone(),
        }]
    }

    pub fn marks(&self, conversation: &str) -> Marks {
        let of = |set: &HashSet<(String, String)>| set.iter().filter(|(id, _)| id == conversation).map(|(_, message)| message.clone()).collect();
        (of(&self.saved), of(&self.pinned))
    }

    pub fn read(&self, store: &Store, conversation: &str) -> Result<()> {
        store.mark_chat_read(conversation, Utc::now())?;
        Ok(store.mark_channel_read(conversation)?)
    }

    pub fn people(&self, query: &str) -> Value {
        let query = query.to_lowercase();
        PEOPLE
            .iter()
            .filter(|person| person.1.to_lowercase().contains(&query))
            .map(|(id, name, title, _)| json!({ "id": id, "name": name, "mail": format!("{id}@example.com"), "title": title }))
            .collect()
    }

    pub fn presence(&self, ids: &[String]) -> Value {
        PEOPLE
            .iter()
            .filter(|person| ids.iter().any(|id| id == person.0))
            .map(|person| (person.0.to_owned(), json!(person.3)))
            .collect::<serde_json::Map<_, _>>()
            .into()
    }

    pub fn create_chat(&mut self, store: &Store, ids: &[String], topic: Option<&str>) -> Result<String> {
        if ids.is_empty() {
            bail!("choose at least one person");
        }
        if let ([only], None) = (ids, topic)
            && let Some(known) = store.sidebar()?.chats.into_iter().find(|chat| {
                chat.kind == "oneOnOne" && chat.members.iter().any(|member| member.user_id.as_deref() == Some(only))
            })
        {
            return Ok(known.id);
        }
        self.next_id += 1;
        let id = format!("19:demo-{}", self.next_id);
        let members: Vec<_> = ids.iter().map(String::as_str).collect();
        self.add_chat(store, &id, if ids.len() == 1 { "oneOnOne" } else { "group" }, topic.unwrap_or_default(), &members)?;
        Ok(id)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn send(
        &mut self,
        store: &Store,
        conversation: &str,
        html: &str,
        mentions: &[MentionInput],
        reply_to: Option<&str>,
        root: Option<&str>,
        subject: Option<&str>,
        important: bool,
        files: Vec<(String, Vec<u8>)>,
    ) -> Result<()> {
        let mut attachments: Vec<AttachmentInfo> = Vec::new();
        if let Some(quoted) = reply_to {
            let quoted = Self::find(store, conversation, quoted)?;
            attachments.push(AttachmentInfo {
                content_type: Some("messageReference".into()),
                quote: Some(QuoteInfo {
                    message_id: quoted.message_id.clone(),
                    preview: teams_core::copy_text(&quoted),
                    sender_name: quoted.sender_name.clone(),
                }),
                ..empty_attachment()
            });
        }
        for (name, bytes) in files {
            self.next_id += 1;
            let url = format!("{FILE_URL}{}", self.next_id);
            attachments.push(AttachmentInfo {
                content_type: Some("reference".into()),
                name: Some(name.clone()),
                size: Some(bytes.len() as u64),
                url: Some(url.clone()),
                ..empty_attachment()
            });
            self.files.insert(url, (name, bytes));
        }
        let (html, _) = teams_core::apply_mentions(html, mentions);
        let mut record = self.record(conversation, ME.0, &html);
        record.reply_to_id = root.map(str::to_owned);
        record.subject = subject.map(str::to_owned);
        record.attachments_json = serde_json::to_string(&attachments)?;
        if important {
            record.importance = MessageImportance::from_graph("high");
        }
        self.store_message(store, record, false)
    }

    pub fn edit(&self, store: &Store, conversation: &str, message: &str, html: &str, mentions: &[MentionInput]) -> Result<()> {
        let mut record = Self::own(store, conversation, message)?;
        record.body_html = teams_core::apply_mentions(html, mentions).0;
        record.edited_at = Some(Utc::now());
        Ok(store.upsert_messages(&[record])?)
    }

    pub fn set_deleted(&self, store: &Store, conversation: &str, message: &str, deleted: bool) -> Result<()> {
        let mut record = Self::own(store, conversation, message)?;
        record.deleted = deleted;
        Ok(store.upsert_messages(&[record])?)
    }

    pub fn react(&self, store: &Store, conversation: &str, message: &str, emoji: &str, on: bool) -> Result<()> {
        let mut record = Self::find(store, conversation, message)?;
        let mut reactions: Vec<ReactionInfo> = serde_json::from_str(&record.reactions_json).unwrap_or_default();
        reactions.retain(|reaction| !(reaction.reaction_type == emoji && reaction.user_id.as_deref() == Some(ME.0)));
        if on {
            reactions.push(ReactionInfo {
                reaction_type: emoji.into(),
                user_id: Some(ME.0.into()),
                user_name: Some(ME.1.into()),
                created_at: Some(Utc::now()),
            });
        }
        record.reactions_json = serde_json::to_string(&reactions)?;
        Ok(store.upsert_messages(&[record])?)
    }

    pub fn pin(&mut self, conversation: &str, message: &str, on: bool) {
        toggle(&mut self.pinned, conversation, message, on);
    }

    pub fn save(&mut self, conversation: &str, message: &str, on: bool) {
        toggle(&mut self.saved, conversation, message, on);
    }

    pub fn pin_chat(&mut self, conversation: &str, on: bool) {
        self.pinned_chats.retain(|id| id != conversation);
        if on {
            self.pinned_chats.push(conversation.into());
        }
    }

    pub fn forward(&mut self, store: &Store, conversation: &str, message: &str, target: &str, comment: &str) -> Result<()> {
        let source = Self::find(store, conversation, message)?;
        let comment = teams_core::Draft::from_markdown(comment).to_html();
        let html = format!("{comment}<blockquote>{}</blockquote>", source.body_html);
        self.send(store, target, &html, &[], None, None, None, false, Vec::new())
    }

    pub fn schedule(&mut self, conversation: &str, html: &str, send_at: DateTime<Utc>) {
        self.next_id += 1;
        self.scheduled.push((self.next_id.to_string(), conversation.into(), html.into(), send_at));
    }

    pub fn scheduled(&self) -> Value {
        self.scheduled
            .iter()
            .map(|(id, conversation, html, at)| json!({ "id": id, "conversation": conversation, "html": crate::view::clean_html(html), "sendAt": at }))
            .collect()
    }

    pub fn cancel_scheduled(&mut self, id: &str) {
        self.scheduled.retain(|entry| entry.0 != id);
    }

    pub fn download(&self, url: &str) -> Result<Value> {
        let (name, bytes) = self.files.get(url).context("the file was not found")?;
        Ok(json!({ "name": name, "data": base64::engine::general_purpose::STANDARD.encode(bytes) }))
    }

    pub fn events(&self, start: DateTime<Utc>, end: DateTime<Utc>) -> Vec<CalendarEvent> {
        self.events.iter().filter(|event| event.start < end && event.end > start).cloned().collect()
    }

    pub fn create_event(&mut self, event: NewEvent) {
        self.next_id += 1;
        self.events.push(CalendarEvent {
            object_id: self.next_id.to_string(),
            subject: event.subject,
            start: event.start,
            end: event.end,
            online: true,
            organizer_name: Some(ME.1.into()),
            response: ResponseType::Organizer,
            body_html: Some(teams_core::plain_text_to_html(&event.details)),
            attendees: event
                .attendees
                .into_iter()
                .map(|person| EventAttendee {
                    name: person.name,
                    address: Some(person.address),
                    response: ResponseType::NotResponded,
                    required: true,
                })
                .collect(),
            ..CalendarEvent::default()
        });
    }

    pub fn respond(&mut self, id: &str, reply: Reply) -> Result<()> {
        let event = self.events.iter_mut().find(|event| event.object_id == id).context("the event was not found")?;
        event.response = match reply {
            Reply::Accept => ResponseType::Accepted,
            Reply::Tentative => ResponseType::Tentative,
            Reply::Decline => ResponseType::Declined,
        };
        Ok(())
    }

    pub fn delete_event(&mut self, id: &str) {
        self.events.retain(|event| event.object_id != id);
    }
}

fn empty_attachment() -> AttachmentInfo {
    AttachmentInfo {
        content_type: None,
        name: None,
        url: None,
        text: None,
        size: None,
        quote: None,
        id: None,
        content: None,
        unavailable: false,
        teams_app_id: None,
    }
}

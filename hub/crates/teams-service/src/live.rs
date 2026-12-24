//! The signed-in Teams session: a hidden Teams web page provides the tokens, the rusty-teams
//! engine keeps the store current, and changes are announced to the window.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use anyhow::{Context, Result};
use chatsvc::{Calendar, UserProfiles};
use session::Session;
use store::Store;
use teams_core::{FolderKind, SyncEngine};
use tokio::sync::Mutex;

/// Message ids the user saved and pinned in one conversation.
pub type Marks = (HashSet<String>, HashSet<String>);

pub struct Live {
    pub engine: Arc<SyncEngine>,
    pub calendar: Calendar<chatsvc::cards::SessionCardTransport>,
    saved: Mutex<Option<HashSet<(String, String)>>>,
    profiles: UserProfiles,
    /// People already looked up; `None` when Teams does not know them.
    names: Mutex<HashMap<String, Option<String>>>,
}

impl Live {
    /// `session` is for the shown organization, `home` for the account's own one.
    #[cfg_attr(not(windows), allow(dead_code))]
    fn new(home: &Session, session: &Session, store: Arc<Store>) -> Self {
        let mut graph = graph::Graph::new(session.clone());
        if session.tenant().is_some() {
            // Guests have no OneDrive there, so chat files go to the home one.
            graph = graph.with_home_drive(home.clone());
        }
        let engine = SyncEngine::new(graph, store).with_folder_source(Arc::new(teams_core::ChatsvcFolderSource::new(session)));
        // A guest has no calendar in the visited organization.
        Self {
            engine: Arc::new(engine),
            calendar: Calendar::new(home),
            saved: Mutex::new(None),
            profiles: UserProfiles::new(session),
            names: Mutex::default(),
        }
    }

    /// Names of people the store does not know: first from this organization, then from others.
    pub async fn names(&self, ids: &[String]) -> HashMap<String, String> {
        let mut names = self.names.lock().await;
        let asked: Vec<String> = ids.iter().filter(|id| !names.contains_key(*id)).cloned().collect();
        if !asked.is_empty()
            && let Ok(mut found) = self.profiles.fetch(&asked).await
        {
            let others: Vec<String> = asked.iter().filter(|id| !found.iter().any(|person| person.user_id == **id)).cloned().collect();
            let outside = if others.is_empty() { Ok(Vec::new()) } else { self.profiles.fetch_federated(&others).await };
            if let Ok(outside) = outside {
                found.extend(outside);
                names.extend(others.into_iter().map(|id| (id, None)));
            }
            names.extend(found.into_iter().map(|person| (person.user_id, person.display_name)));
        }
        ids.iter().filter_map(|id| Some((id.clone(), names.get(id)?.clone()?))).collect()
    }

    /// Saved and pinned marks are extras: when Teams does not answer, messages show without them.
    pub async fn marks(&self, conversation: &str) -> Marks {
        let mut saved = self.saved.lock().await;
        if saved.is_none() {
            *saved = self
                .engine
                .list_saved()
                .await
                .ok()
                .map(|list| list.into_iter().map(|entry| (entry.conversation_id, entry.message_id)).collect());
        }
        let saved = saved.iter().flatten().filter(|(id, _)| id == conversation).map(|(_, message)| message.clone()).collect();
        let pinned = self.engine.chat_pins(conversation).await.unwrap_or_default().into_iter().map(|pin| pin.message_id).collect();
        (saved, pinned)
    }

    pub async fn save(&self, conversation: &str, message: &str, root: Option<&str>, on: bool) -> Result<()> {
        self.engine.set_saved(conversation, message, root, on).await?;
        *self.saved.lock().await = None;
        Ok(())
    }

    pub async fn pin(&self, conversation: &str, message: &str, on: bool) -> Result<()> {
        if on {
            return Ok(self.engine.pin_message(conversation, message).await?);
        }
        let pins = self.engine.chat_pins(conversation).await?;
        let parent = pins.into_iter().find(|pin| pin.message_id == message).and_then(|pin| pin.parent_id);
        Ok(self.engine.unpin_message(conversation, message, parent.as_deref()).await?)
    }

    pub async fn pin_chat(&self, conversation: &str, on: bool) -> Result<()> {
        let folders = self.engine.chat_folders()?;
        let favorites = folders.iter().find(|folder| folder.kind == FolderKind::Favorites).context("Teams has not sent the pinned list yet")?;
        if on {
            self.engine.move_to_folder(conversation, &favorites.id, None).await?;
        } else {
            self.engine.remove_from_folder(conversation, &favorites.id).await?;
        }
        Ok(())
    }
}

#[cfg(windows)]
mod sync {
    use std::path::PathBuf;
    use std::time::Duration;

    use chatsvc::{EventKind, Realtime, RealtimeEvent, StatusKind};
    use serde_json::{Value, json};
    use session::SessionConfig;
    use teams_core::CoreEvent;
    use tokio::sync::{broadcast, mpsc};

    use super::*;
    use crate::orgs::Org;
    use crate::service::{Connection, Shared};

    const CONNECT_RETRY: Duration = Duration::from_secs(8);
    const FULL_REFRESH: Duration = Duration::from_secs(120);
    const REALTIME_RETRY: Duration = Duration::from_secs(15);
    /// How often the window redraws the list while the first sync runs.
    const PROGRESS: Duration = Duration::from_secs(3);
    /// A new message is often not readable yet when its notification arrives.
    const ARRIVAL_RETRIES: [Duration; 3] = [Duration::from_secs(1), Duration::from_secs(3), Duration::from_secs(8)];

    fn needs_sign_in(error: &session::Error) -> bool {
        matches!(error, session::Error::LoginRequired(_) | session::Error::NoFreshToken { .. })
    }

    impl Live {
        pub async fn run(shared: Arc<Shared>, folder: PathBuf) {
            let transport = webview::start(webview::HostConfig {
                user_data_folder: folder.join("browser"),
                os_sso: true,
                login_hint: Arc::new(|| None),
                window_title: "Rusty Office - Microsoft Teams".into(),
                log: |_| {},
                apps: &session::App::ALL,
                runtime: tokio::runtime::Handle::current(),
            });
            shared.set_login(transport.clone());
            let home = loop {
                match Session::with_transport(transport.clone(), SessionConfig::for_app()).await {
                    Ok(session) => break session,
                    Err(error) => {
                        shared.set_connection(if needs_sign_in(&error) { Connection::SignIn } else { Connection::Connecting });
                        tokio::time::sleep(CONNECT_RETRY).await;
                    }
                }
            };
            transport.login_settled();
            let session = shared.guest().map_or_else(|| home.clone(), |id| home.in_tenant(&id));
            let live = Arc::new(Live::new(&home, &session, shared.store.clone()));
            tokio::spawn(list_orgs(home, shared.clone()));
            *shared.live.write().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(live.clone());
            let (nudge, nudges) = mpsc::unbounded_channel();
            tokio::spawn(announce(live.engine.subscribe(), shared.clone()));
            tokio::spawn(realtime(session, live.clone(), shared.clone(), nudge));
            refresh(live, shared, nudges).await;
        }
    }

    async fn list_orgs(home: Session, shared: Arc<Shared>) {
        loop {
            if let Ok(tenants) = chatsvc::list_tenants(&home).await {
                let home_user_id = if chatsvc::home_is_ambiguous(&tenants) {
                    graph::Graph::new(home.clone()).me().await.ok().map(|user| user.id)
                } else {
                    None
                };
                let tenants = chatsvc::settle_home(tenants, home_user_id.as_deref());
                if tenants.iter().any(|tenant| tenant.home) {
                    shared.set_orgs(tenants.into_iter().map(|tenant| Org { id: tenant.id, name: tenant.name, home: tenant.home }).collect());
                    return;
                }
            }
            tokio::time::sleep(CONNECT_RETRY).await;
        }
    }

    /// The chat list: every two minutes, and soon after a live event asks for it.
    async fn refresh(live: Arc<Live>, shared: Arc<Shared>, mut nudges: mpsc::UnboundedReceiver<()>) {
        loop {
            let sync = live.engine.refresh_sidebar();
            tokio::pin!(sync);
            let synced = loop {
                tokio::select! {
                    synced = &mut sync => break synced,
                    // The first sync takes minutes: show the chats that are already stored.
                    _ = tokio::time::sleep(PROGRESS), if shared.connection() == Connection::Connecting => {
                        shared.outbox.event("sidebar", Value::Null);
                    }
                }
            };
            match synced {
                Ok(_) => {
                    let _ = live.engine.refresh_folders().await;
                    let _ = live.engine.fill_folder_chats().await;
                    shared.set_connection(Connection::Connected);
                    shared.outbox.event("sidebar", Value::Null);
                }
                Err(teams_core::Error::Graph(graph::Error::Session(error))) if needs_sign_in(&error) => {
                    shared.set_connection(Connection::SignIn);
                }
                Err(_) => shared.set_connection(Connection::Offline),
            }
            let _ = tokio::time::timeout(FULL_REFRESH, nudges.recv()).await;
            tokio::time::sleep(Duration::from_secs(2)).await;
            while nudges.try_recv().is_ok() {}
        }
    }

    async fn announce(mut events: broadcast::Receiver<CoreEvent>, shared: Arc<Shared>) {
        loop {
            match events.recv().await {
                Ok(CoreEvent::SidebarChanged | CoreEvent::FoldersChanged) => shared.outbox.event("sidebar", Value::Null),
                Ok(
                    CoreEvent::MessagesChanged { conversation_id }
                    | CoreEvent::MessagesStoredLate { conversation_id, .. }
                    | CoreEvent::PinsChanged { conversation_id },
                ) => shared.outbox.event("messages", json!(conversation_id)),
                Ok(CoreEvent::ActivityChanged) => shared.outbox.event("activity", Value::Null),
                Ok(CoreEvent::PresenceChanged) => shared.outbox.event("presence", Value::Null),
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => return,
            }
        }
    }

    async fn realtime(session: Session, live: Arc<Live>, shared: Arc<Shared>, nudge: mpsc::UnboundedSender<()>) {
        loop {
            if let Ok(mut events) = Realtime::start(&session).await {
                while let Some(event) = events.recv().await {
                    match event {
                        RealtimeEvent::Message(event) => {
                            tokio::spawn(arrived(live.clone(), nudge.clone(), event));
                        }
                        RealtimeEvent::Typing(typing) if typing.active => {
                            shared.outbox.event("typing", json!({ "conversation": typing.conversation_id, "name": typing.display_name }));
                        }
                        RealtimeEvent::Presence(updates) => live.engine.apply_presence(&updates),
                        RealtimeEvent::Endpoint(endpoint) => {
                            let live = live.clone();
                            tokio::spawn(async move { live.engine.presence_endpoint(endpoint).await });
                        }
                        RealtimeEvent::Status(status) if status.kind == StatusKind::Connected => {
                            let _ = nudge.send(());
                        }
                        _ => {}
                    }
                }
            }
            tokio::time::sleep(REALTIME_RETRY).await;
        }
    }

    async fn arrived(live: Arc<Live>, nudge: mpsc::UnboundedSender<()>, event: chatsvc::MessageEvent) {
        if event.conversation_id.as_deref() == Some(chatsvc::ACTIVITY_FEED_ID) {
            return live.engine.refresh_activity().await;
        }
        // Streams named 48: carry notifications and call logs, not chats.
        let conversation = event.conversation_id.as_deref().filter(|id| !id.starts_with("48:"));
        let engine = &live.engine;
        match (event.kind, conversation, event.message_id.as_deref()) {
            (EventKind::NewMessage, Some(conversation), message) => {
                let _ = engine.fetch_newer(conversation).await;
                if let Some(message) = message {
                    let _ = engine.fetch_until_cached(conversation, message, &ARRIVAL_RETRIES).await;
                }
                let _ = nudge.send(());
            }
            (EventKind::MessageUpdate, Some(conversation), Some(message)) => {
                let _ = engine.refresh_message(conversation, message).await;
            }
            (EventKind::ThreadUpdate, ..) => {
                let _ = nudge.send(());
            }
            (EventKind::PinsChanged, ..) => engine.handle_pin_event(&event),
            _ => {}
        }
    }
}

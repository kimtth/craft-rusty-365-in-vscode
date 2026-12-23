//! JSON shapes the window reads. Message HTML comes from other people, so it is cleaned here.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use chatsvc::{ActivityItem, ActivitySnapshot, CalendarEvent};
use chrono::DateTime;
use regex::Regex;
use serde_json::{Value, json};
use store::{ChatRecord, MessageRecord, Sidebar, UNKNOWN_USER_NAME};
use teams_core::roster_event::roster_event;
use teams_core::{ChatFolder, FolderKind};

static CLEANER: LazyLock<ammonia::Builder<'static>> = LazyLock::new(|| {
    let mut builder = ammonia::Builder::default();
    builder
        .add_tags(["at"])
        .rm_tags(["img", "area", "map"])
        .url_schemes(HashSet::from(["http", "https", "mailto"]))
        .link_rel(Some("noopener noreferrer"));
    builder
});
static EMOJI: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?is)<emoji\b[^>]*?\balt="([^"]*)"[^>]*>(?:\s*</emoji>)?"#).expect("valid pattern")
});
static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new("<[^>]*>|&nbsp;").expect("valid pattern"));

pub fn clean_html(html: &str) -> String {
    CLEANER.clean(&EMOJI.replace_all(html, "$1")).to_string()
}

/// People a message shows but does not name. Teams often leaves out guests and people of other organizations.
pub fn unnamed_people(record: &MessageRecord) -> Vec<String> {
    let mut people: Vec<String> = record.sender_id.iter().filter(|_| record.sender_name.is_none()).cloned().collect();
    if let Some(roster) = roster_event(record) {
        people.extend(roster.initiator_id.filter(|_| roster.initiator_name.is_none()));
        people.extend(roster.member_ids.into_iter().zip(roster.member_names).filter(|(_, name)| name.is_none()).map(|(id, _)| id));
    }
    people
}

/// `names` has the people that `unnamed_people` asked for, as far as they are known.
pub fn message(record: &MessageRecord, me: Option<&str>, names: &HashMap<String, String>, saved: bool, pinned: bool) -> Value {
    let mut html = if record.deleted { String::new() } else { clean_html(&record.body_html) };
    let mut event = None;
    if let Some(roster) = roster_event(record) {
        event = Some(roster.text(|id, name| {
            name.or_else(|| names.get(id?).map(String::as_str)).unwrap_or(UNKNOWN_USER_NAME).to_owned()
        }));
    } else if record.call_event_json.is_some() {
        event = Some(teams_core::readable_text(record));
    } else if html.trim().is_empty() && !record.deleted {
        html = ammonia::clean_text(&teams_core::copy_text(record));
    }
    let (images, files, quotes) = (teams_core::images(record), teams_core::files(record), teams_core::quotes(record));
    let empty = event.is_none()
        && !record.deleted
        && record.subject.is_none()
        && images.is_empty()
        && files.is_empty()
        && quotes.is_empty()
        && TAG.replace_all(&html, "").trim().is_empty();
    let mine = me.is_some_and(|me| teams_core::can_edit(record, me));
    json!({
        "id": record.message_id,
        "root": record.reply_to_id,
        "senderId": record.sender_id,
        "sender": record.sender_name.as_ref().or_else(|| names.get(record.sender_id.as_ref()?)),
        "at": record.created_at,
        "edited": record.edited_at.is_some(),
        "deleted": record.deleted,
        "subject": record.subject,
        "importance": record.importance.graph_value(),
        "html": html,
        "text": teams_core::copy_text(record),
        "event": event,
        "empty": empty,
        "mine": mine,
        "saved": saved,
        "pinned": pinned,
        "reactions": teams_core::reaction_summaries(record, me).into_iter()
            .map(|reaction| json!({ "emoji": reaction.emoji, "count": reaction.count, "mine": reaction.mine }))
            .collect::<Vec<_>>(),
        "images": images.into_iter()
            .map(|image| json!({ "id": image.id, "url": image.url, "width": image.width, "height": image.height, "alt": image.alt }))
            .collect::<Vec<_>>(),
        "files": files.into_iter()
            .map(|file| json!({ "name": file.name, "size": file.size, "url": file.open_url }))
            .collect::<Vec<_>>(),
        "quotes": quotes.into_iter()
            .map(|quote| json!({ "id": quote.message_id, "sender": quote.sender_name, "text": quote.preview }))
            .collect::<Vec<_>>(),
    })
}

fn chat(record: &ChatRecord, me: Option<&str>, pinned: bool) -> Value {
    let others: Vec<_> = record
        .members
        .iter()
        .filter(|member| member.user_id.as_deref() != me)
        .map(|member| json!({ "id": member.user_id, "name": member.display_name }))
        .collect();
    json!({
        "id": record.id,
        "kind": record.kind,
        "title": record.display_title(),
        "at": record.last_message_at,
        "preview": record.last_message_preview,
        "previewSender": record.last_message_sender_name,
        "unread": record.unread,
        "muted": record.muted,
        "pinned": pinned,
        "members": others,
    })
}

pub fn sidebar(sidebar: &Sidebar, folders: &[ChatFolder], me: Option<&str>) -> Value {
    let pinned: HashSet<&str> = folders
        .iter()
        .filter(|folder| folder.kind == FolderKind::Favorites)
        .flat_map(|folder| folder.conversation_ids.iter().map(String::as_str))
        .collect();
    let mut chats: Vec<_> = sidebar.chats.iter().collect();
    chats.sort_by_key(|record| std::cmp::Reverse((pinned.contains(record.id.as_str()), record.last_message_at)));
    json!({
        "chats": chats.into_iter().map(|record| chat(record, me, pinned.contains(record.id.as_str()))).collect::<Vec<_>>(),
        "teams": sidebar.teams.iter().filter(|entry| !entry.hidden).map(|entry| json!({
            "id": entry.team.id,
            "name": entry.team.name,
            "channels": entry.channels.iter()
                .filter(|channel| !entry.hidden_channel_ids.contains(&channel.id))
                .map(|channel| json!({ "id": channel.id, "name": channel.name, "unread": channel.unread }))
                .collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    })
}

fn activity_kind(item: &ActivityItem) -> &'static str {
    let subtype = item.activity_subtype.to_lowercase();
    match item.activity_type.as_str() {
        kind if kind.starts_with("mention") => "mention",
        kind if kind.starts_with("reaction") => "reaction",
        kind if kind.starts_with("reply") => "reply",
        "call" => "call",
        _ if subtype.contains("meeting") && !subtype.contains("recap") => "meeting",
        _ => "other",
    }
}

/// What Teams tells the user about, newest first.
pub fn activity(feed: &ActivitySnapshot) -> Value {
    feed.items
        .iter()
        .map(|item| {
            json!({
                "id": item.message_id,
                "kind": activity_kind(item),
                "user": item.source_user_id.as_deref().map(chatsvc::graph_events::user_id),
                "name": Some(item.source_user_name.as_str()).filter(|name| !name.is_empty()).or(item.source_app_name.as_deref()),
                "topic": item.thread_topic,
                "preview": item.preview,
                "at": DateTime::from_timestamp_millis(item.timestamp_ms),
                "read": feed.is_read(item),
                "conversation": item.source_thread_id,
                "message": item.source_message_id,
                "url": item.tap_url,
            })
        })
        .collect()
}

pub fn calendar_event(event: &CalendarEvent) -> Value {
    json!({
        "id": event.object_id,
        "uid": event.ical_uid,
        "subject": event.subject,
        "start": event.start,
        "end": event.end,
        "allDay": event.all_day,
        "cancelled": event.cancelled,
        "online": event.online,
        "joinUrl": event.join_url,
        "organizer": event.organizer_name,
        "location": event.location,
        "response": format!("{:?}", event.response),
        "showAs": format!("{:?}", event.show_as),
        "series": event.series,
        "html": event.body_html.as_deref().or(event.body_preview.as_deref()).map(clean_html),
        "attendees": event.attendees.iter()
            .map(|person| json!({ "name": person.name, "address": person.address, "response": format!("{:?}", person.response) }))
            .collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn message_html_loses_scripts_but_keeps_mentions_and_emoji() {
        let html = clean_html(
            r#"<p onclick="x()">Hi <at id="0">Alex</at> <emoji id="smile" alt="🙂"></emoji><script>bad()</script><a href="javascript:bad()">link</a></p>"#,
        );
        assert!(html.contains("<at>Alex</at>") && html.contains('🙂'), "{html}");
        assert!(!html.contains("bad()") && !html.contains("onclick"), "{html}");
    }

    #[test]
    fn a_guest_who_joins_shows_as_an_event_with_a_name() {
        let record = MessageRecord {
            call_event_json: Some(
                json!({ "roster": {
                    "change": "Added", "initiator_id": "ann", "initiator_name": "Ann", "member_ids": ["guest"], "member_names": [null],
                } })
                .to_string(),
            ),
            ..MessageRecord::default()
        };
        assert_eq!(unnamed_people(&record), ["guest"]);
        let names = HashMap::from([("guest".to_owned(), "Gil".to_owned())]);
        assert_eq!(message(&record, None, &names, false, false)["event"], "Ann added Gil to the chat.");
        assert_eq!(message(&record, None, &HashMap::new(), false, false)["event"], "Ann added Unknown User to the chat.");
    }

    #[test]
    fn a_message_with_nothing_to_show_says_so_and_keeps_its_sender() {
        let record = MessageRecord { sender_id: Some("guest".into()), body_html: "<p>&nbsp;</p>".into(), ..MessageRecord::default() };
        let names = HashMap::from([("guest".to_owned(), "Gil".to_owned())]);
        let shown = message(&record, None, &names, false, false);
        assert_eq!((&shown["empty"], &shown["sender"]), (&json!(true), &json!("Gil")));
        let written = MessageRecord { body_html: "<p>Hi</p>".into(), ..record };
        assert_eq!(message(&written, None, &names, false, false)["empty"], false);
    }
}

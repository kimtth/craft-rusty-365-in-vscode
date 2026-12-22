//! JSON shapes the window reads. Message HTML comes from other people, so it is cleaned here.

use std::collections::HashSet;
use std::sync::LazyLock;

use chatsvc::CalendarEvent;
use regex::Regex;
use serde_json::{Value, json};
use store::{ChatRecord, MessageRecord, Sidebar};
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

pub fn clean_html(html: &str) -> String {
    CLEANER.clean(&EMOJI.replace_all(html, "$1")).to_string()
}

pub fn message(record: &MessageRecord, me: Option<&str>, saved: bool, pinned: bool) -> Value {
    let mut html = if record.deleted { String::new() } else { clean_html(&record.body_html) };
    let mut event = None;
    if html.trim().is_empty() && !record.deleted {
        let text = teams_core::readable_text(record);
        if record.sender_id.is_none() || record.call_event_json.is_some() {
            event = Some(text);
        } else {
            html = ammonia::clean_text(&text);
        }
    }
    let mine = me.is_some_and(|me| teams_core::can_edit(record, me));
    json!({
        "id": record.message_id,
        "root": record.reply_to_id,
        "senderId": record.sender_id,
        "sender": record.sender_name,
        "at": record.created_at,
        "edited": record.edited_at.is_some(),
        "deleted": record.deleted,
        "subject": record.subject,
        "importance": record.importance.graph_value(),
        "html": html,
        "text": teams_core::copy_text(record),
        "event": event,
        "mine": mine,
        "saved": saved,
        "pinned": pinned,
        "reactions": teams_core::reaction_summaries(record, me).into_iter()
            .map(|reaction| json!({ "emoji": reaction.emoji, "count": reaction.count, "mine": reaction.mine }))
            .collect::<Vec<_>>(),
        "images": teams_core::images(record).into_iter()
            .map(|image| json!({ "id": image.id, "url": image.url, "width": image.width, "height": image.height, "alt": image.alt }))
            .collect::<Vec<_>>(),
        "files": teams_core::files(record).into_iter()
            .map(|file| json!({ "name": file.name, "size": file.size, "url": file.open_url }))
            .collect::<Vec<_>>(),
        "quotes": teams_core::quotes(record).into_iter()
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
}

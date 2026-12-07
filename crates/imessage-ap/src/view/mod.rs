//! The render model: how every archived message turns into what the UI
//! draws (decision 0010).
//!
//! The browser never interprets archive rows. This module classifies each
//! message into one [`Body`] kind, attaches its reactions, attachments and
//! flags, and names every case it recognises with a feature label (see
//! [`FEATURES`]). `imessage-ap check-render` runs every message in the archive
//! through the same code and reports counts per label, and problems with
//! their GUIDs, never text.
//!
//! Adding a kind or state means: a label in [`FEATURES`], an example in the
//! demo fixture's "All message kinds" chats, and the UI to draw it. Labels the
//! view does not produce yet wait in [`PENDING`].

pub mod balloons;
pub mod check;
pub mod conversations;
pub mod media;

use std::collections::{BTreeMap, HashMap, HashSet};

use anyhow::Result;
use rusqlite::{Connection, params_from_iter};
use serde::Serialize;

use crate::media::MediaKind;

/// Every label the view can give an item, with what it means. The order is
/// the order of the demo's "All message kinds" chats.
pub const FEATURES: &[(&str, &str)] = &[
    // Body kinds: exactly one per item.
    (
        "message",
        "An ordinary message: text, attachments or an app balloon",
    ),
    (
        "unsent",
        "A message its sender unsent: a labelled placeholder",
    ),
    ("event", "A system event: a centred grey line"),
    (
        "unknown",
        "An item type this version cannot draw: an Unsupported bubble",
    ),
    // Content of a message.
    ("text", "Text"),
    ("subject", "A subject line above the text"),
    ("emoji_only", "Text of 1-3 emoji only, drawn large"),
    ("attachment", "At least one attachment"),
    ("attachments_multiple", "Several attachments in one message"),
    ("audio_message", "A voice message recorded in Messages"),
    (
        "parts",
        "Text and attachments of one message as separate bubbles, in their original order",
    ),
    ("balloon:url", "A link preview, drawn from stored data only"),
    (
        "link_preview:content",
        "A link preview with a title, summary or site read from its stored payload",
    ),
    (
        "link_preview:url_only",
        "A link preview with nothing read from its payload: its URL alone",
    ),
    (
        "balloon:app",
        "An iMessage app balloon (game, payment, ...)",
    ),
    (
        "app:content",
        "An app balloon with a caption, title, Check In or poll read from its payload",
    ),
    (
        "app:no_content",
        "An app balloon with nothing to show but its app's name (handwriting and Digital Touch too)",
    ),
    ("app:poll", "A poll, with its options and the votes cast"),
    ("poll_vote", "A vote in a poll"),
    // Message flags.
    ("edited", "Edited after sending"),
    (
        "edit_history",
        "Earlier versions of an edited message, shown under \"Edited\"",
    ),
    (
        "unsent_part",
        "Part of a message unsent, the rest kept: a note under it",
    ),
    (
        "recovered",
        "Deleted on the phone, recovered from Recently Deleted",
    ),
    ("reply", "A reply to an earlier message"),
    ("reply:quote", "The quoted original above a reply"),
    (
        "thread",
        "A message others replied to: \"N replies\" opens the thread",
    ),
    (
        "effect:bubble",
        "Sent with a bubble effect (slam, loud, gentle, invisible ink)",
    ),
    (
        "effect:screen",
        "Sent with a screen effect (confetti, balloons, ...)",
    ),
    ("service:sms", "Sent or received as SMS (green when sent)"),
    ("service:rcs", "Sent or received as RCS"),
    // Attachments, by what the browser does with them.
    (
        "media:web_image",
        "An image browsers show as it is (JPEG, PNG, GIF, WebP)",
    ),
    (
        "media:image",
        "An image shown through its preview (HEIC, TIFF, ...)",
    ),
    ("media:video", "A video"),
    (
        "media:voice",
        "A voice recording (CAF, AMR), played through its conversion",
    ),
    ("media:audio", "An audio file browsers play as it is"),
    ("media:sticker", "A sticker"),
    ("media:other", "Any other file, offered for download"),
    (
        "attachment:url",
        "A file the app can load: thumbnail, preview, playback and original URLs (originals only when opened)",
    ),
    (
        "attachment:animated",
        "An animated GIF, drawn moving from its animated copy on the derived store",
    ),
    // Attachment file states.
    ("file:ok", "The file and everything made from it are ready"),
    (
        "file:missing",
        "The backup did not hold the file: placeholder with name and type",
    ),
    (
        "file:no_path",
        "The record has no file path: placeholder with name and type",
    ),
    (
        "file:derivative_failed",
        "The file is here but a thumbnail, preview or conversion failed",
    ),
    (
        "file:not_copied",
        "Not copied from the backup yet (run `attachments`)",
    ),
    (
        "file:derivative_pending",
        "A preview or conversion is still queued (run `derive`)",
    ),
    ("file:hidden", "An attachment iOS marks hidden"),
    (
        "file:no_record",
        "The text holds an attachment placeholder but the backup has no record of the file: placeholder",
    ),
    // Reactions on an item.
    ("reaction:loved", "Tapback: heart"),
    ("reaction:liked", "Tapback: thumbs up"),
    ("reaction:disliked", "Tapback: thumbs down"),
    ("reaction:laughed", "Tapback: ha ha"),
    ("reaction:emphasized", "Tapback: !!"),
    ("reaction:questioned", "Tapback: ?"),
    ("reaction:emoji", "An emoji reaction"),
    ("reaction:sticker", "A sticker placed on the message"),
    (
        "reaction:removed",
        "A reaction later taken back (not shown)",
    ),
    ("reaction:several", "Reactions from more than one person"),
    // System events.
    ("event:renamed", "Group renamed"),
    ("event:added", "Someone added to the group"),
    ("event:removed", "Someone removed from the group"),
    ("event:left", "Someone left the group"),
    ("event:icon_changed", "Group photo changed"),
    ("event:icon_removed", "Group photo removed"),
    ("event:background_changed", "Chat background changed"),
    ("event:background_removed", "Chat background removed"),
    ("event:number_changed", "A participant changed their number"),
    (
        "event:location_sharing",
        "Location sharing started or stopped",
    ),
    ("event:audio_kept", "A voice message was kept"),
    ("event:shareplay", "A SharePlay or FaceTime event"),
    (
        "event:other",
        "A group event of a type this version does not name",
    ),
    // Problems: counted with GUIDs by check-render.
    (
        "problem:unknown_item_type",
        "Item type this version does not know",
    ),
    (
        "problem:unknown_associated_type",
        "Associated-message type this version does not know",
    ),
    (
        "problem:empty",
        "A message with nothing to show (one of the four reasons below)",
    ),
    (
        "problem:empty:no_body",
        "Empty: no text and no attributedBody in any version",
    ),
    (
        "problem:empty:body_undecoded",
        "Empty: an attributedBody that did not decode to text",
    ),
    (
        "problem:empty:blank_text",
        "Empty: text of spaces or line breaks only",
    ),
    (
        "problem:empty:only_hidden_attachments",
        "Empty: its only attachments are ones iOS hides",
    ),
    (
        "problem:reply_target_missing",
        "A reply whose original is not in the archive",
    ),
    (
        "problem:orphan",
        "A message in no conversation (listed under Unfiled)",
    ),
    (
        "problem:reaction_target_missing",
        "A reaction whose message is not in the archive (hidden)",
    ),
    (
        "problem:balloon_unreadable",
        "A link preview or app balloon whose stored payload no parser could read",
    ),
    (
        "problem:reaction_sender_mismatch",
        "A reaction whose \"from me\" flag disagrees with its sender (from me with a sender, or from someone with none)",
    ),
];

/// Labels not produced yet: the milestone that adds each. That PR adds its
/// [`FEATURES`] entry and demo example and removes it from here.
pub const PENDING: &[(&str, &str)] = &[];

/// Labels that exist in the demo data but cannot sit in a conversation: the
/// coverage test looks for them anywhere.
pub const OUTSIDE_CHATS: &[&str] = &["problem:orphan", "problem:reaction_target_missing"];

/// States that only exist while `attachments` or `derive` has work left. The
/// demo runs both to the end, so it has no example of them.
pub const TRANSIENT: &[&str] = &["file:not_copied", "file:derivative_pending"];

/// What an item is. Exactly one per timeline item.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Body {
    Message {
        /// Text with attachment placeholders (U+FFFC) removed; `None` when
        /// nothing is left.
        text: Option<String>,
        subject: Option<String>,
        attachments: Vec<AttachmentView>,
        /// Attachment placeholders in the text with no attachment record:
        /// drawn as "attachment not in the backup".
        unrecorded_attachments: usize,
        /// `url` or `app`.
        balloon: Option<&'static str>,
        /// The app's bundle ID, for app balloons.
        app: Option<String>,
        /// What a link preview or app balloon shows, from its stored payload.
        card: Option<Box<balloons::Card>>,
        audio_message: bool,
        /// The message in its original order: each part is its own bubble,
        /// and reactions and reply quotes name a part by its position here.
        parts: Vec<Part>,
        /// Why the message has nothing to show (`problem:empty:` reason
        /// without its prefix), so the UI can say so.
        empty: Option<&'static str>,
    },
    Unsent {
        /// It was a voice message.
        audio_message: bool,
    },
    Event {
        /// The label without its `event:` prefix, such as `renamed`.
        event: &'static str,
        /// The other person in the event (added, removed, number changed).
        other: Option<HandleView>,
        /// The new name, for `renamed`.
        title: Option<String>,
    },
    Unknown {
        item_type: i64,
    },
}

/// One part of a message. Parts are numbered as iOS numbers a message's
/// body: each text run and each attachment placeholder (U+FFFC) in order.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Part {
    Text {
        text: String,
    },
    /// A shown attachment: its position in `attachments`.
    Attachment {
        index: usize,
    },
    /// An attachment iOS hides: keeps its number, not drawn.
    Hidden,
    /// A placeholder with no attachment record (`file:no_record`).
    NoRecord,
    /// A link preview or app balloon.
    Balloon,
}

/// The original a reply quotes.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Quote {
    pub guid: String,
    /// `false` when the original is in no imported backup: the UI says
    /// "Message not available".
    pub available: bool,
    pub from_me: bool,
    pub sender: Option<HandleView>,
    /// The quoted part's text, at most [`QUOTE_CHARS`] characters.
    pub text: Option<String>,
    /// The quoted part's media kind when it is an attachment, `voice` for a
    /// voice message, `link` or `app` for a balloon.
    pub media: Option<&'static str>,
    /// The original's body kind: `message`, `unsent`, `event` or `unknown`.
    pub body: &'static str,
}

/// Longest quoted text, in characters.
pub const QUOTE_CHARS: usize = 200;

/// Every version of one edited part, oldest first; the last is current.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PartHistory {
    pub part: usize,
    pub versions: Vec<Version>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Version {
    /// Milliseconds since 1970, UTC.
    pub at: i64,
    pub text: String,
}

/// A raw address. Names come in Milestone 4d.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct HandleView {
    pub id: i64,
    pub address: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct AttachmentView {
    pub guid: String,
    /// The file's original name.
    pub name: Option<String>,
    pub mime_type: Option<String>,
    /// `media:` label without its prefix.
    pub media: &'static str,
    /// `file:` label without its prefix.
    pub state: &'static str,
    pub sha256: Option<String>,
    pub bytes: Option<i64>,
    /// Where the app loads the file from; `None` when there is no file.
    pub urls: Option<FileUrls>,
    /// The thumbnail's width and height in pixels, so the app can size the
    /// image before it loads. Filled by the server, never by check-render.
    pub thumb_size: Option<[u32; 2]>,
}

/// URLs of an attachment's file and what was made from it (decision 0014).
/// The UI draws from `thumb`, shows `view` full screen and plays `play`;
/// none of these reads the original unless no copy was made. `original`
/// is only loaded when the reader opens or downloads it.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct FileUrls {
    /// A small WebP image, for images and videos.
    pub thumb: Option<String>,
    /// The full-size image to show: the preview, or the original for an
    /// image browsers show as it is.
    pub view: Option<String>,
    /// What a video or audio player plays.
    pub play: Option<String>,
    /// An animated copy of an animated GIF, drawn inline in place of the
    /// thumbnail (decision 0016). From the derived store, like the thumbnail.
    pub anim: Option<String>,
    /// The file as it came from the backup.
    pub original: String,
    /// The original may be shown in the page; otherwise it only downloads.
    pub inline: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ReactionView {
    /// `reaction:` label without its prefix.
    pub kind: &'static str,
    pub emoji: Option<String>,
    pub from_me: bool,
    pub sender: Option<HandleView>,
    /// Which part of the message it is on.
    pub part: i64,
    /// The sticker's image, for a sticker reaction.
    pub sticker: Option<AttachmentView>,
}

/// One timeline item.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Item {
    pub id: i64,
    pub guid: String,
    /// Milliseconds since 1970, UTC.
    pub sent_at: Option<i64>,
    pub from_me: bool,
    pub sender: Option<HandleView>,
    /// `iMessage`, `SMS`, `RCS`, ...
    pub service: Option<String>,
    pub body: Body,
    pub edited: bool,
    pub recovered: bool,
    /// GUID of the message replied to (the thread's original).
    pub reply_to: Option<String>,
    /// The original, for replies.
    pub quote: Option<Quote>,
    /// Replies to this message: "N replies" opens the thread.
    pub thread_replies: usize,
    /// Earlier versions of edited parts.
    pub history: Vec<PartHistory>,
    /// Parts unsent after sending, by number.
    pub unsent_parts: Vec<usize>,
    /// The expressive send style's bundle ID.
    pub effect: Option<String>,
    /// That effect's name (`slam`, `invisible_ink`, `confetti`, ...), or
    /// `other` for one this version does not name.
    pub effect_name: Option<&'static str>,
    pub reactions: Vec<ReactionView>,
    /// Every label from [`FEATURES`] this item shows.
    pub features: Vec<&'static str>,
}

/// Every conversation's items in order, as message ids, built in one pass.
/// Reactions are not items: they sit on their targets.
#[derive(Debug, Default)]
pub struct Timeline {
    /// Chat id → message ids, oldest first.
    pub chats: BTreeMap<i64, Vec<i64>>,
    /// Messages in no conversation, oldest first.
    pub unfiled: Vec<i64>,
}

impl Timeline {
    pub fn build(db: &Connection) -> Result<Self> {
        let mut t = Self::default();
        let mut stmt = db.prepare(
            "SELECT mc.chat_id, m.id FROM message m
             JOIN message_chat mc ON mc.message_id = m.id
             WHERE NOT EXISTS (SELECT 1 FROM reaction r WHERE r.message_id = m.id)
             ORDER BY mc.chat_id, m.sent_at, m.id",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            t.chats.entry(r.get(0)?).or_default().push(r.get(1)?);
        }
        let mut stmt = db.prepare(
            "SELECT m.id FROM message m
             WHERE NOT EXISTS (SELECT 1 FROM message_chat mc WHERE mc.message_id = m.id)
               AND NOT EXISTS (SELECT 1 FROM reaction r WHERE r.message_id = m.id)
             ORDER BY m.sent_at, m.id",
        )?;
        t.unfiled = stmt
            .query_map([], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        Ok(t)
    }
}

/// Raw columns of one message.
struct Row {
    id: i64,
    guid: String,
    sent_at: Option<i64>,
    from_me: bool,
    sender: Option<HandleView>,
    service: Option<String>,
    text: Option<String>,
    subject: Option<String>,
    item_type: i64,
    group_action_type: i64,
    other: Option<HandleView>,
    group_title: Option<String>,
    associated_type: Option<i64>,
    associated_guid: Option<String>,
    reply_to: Option<String>,
    reply_to_part: Option<String>,
    balloon: Option<String>,
    effect: Option<String>,
    audio: bool,
    unsent: bool,
    recovered: bool,
    edited: bool,
    /// Some version of the message has an attributedBody.
    has_body: bool,
}

pub(crate) const CHUNK: usize = 500;

pub(crate) fn placeholders(n: usize) -> String {
    vec!["?"; n].join(",")
}

/// Loads the items for `ids`, in the order given.
pub fn load(db: &Connection, ids: &[i64]) -> Result<Vec<Item>> {
    load_with(db, ids, true)
}

/// Loads items; `context` adds what is read from other messages and tables
/// (quotes, thread counts, edit history, unsent parts). Quoted originals
/// are loaded without it, so quotes never nest.
pub(crate) fn load_with(db: &Connection, ids: &[i64], context: bool) -> Result<Vec<Item>> {
    let mut out = Vec::with_capacity(ids.len());
    for chunk in ids.chunks(CHUNK) {
        out.extend(load_chunk(db, chunk, context)?);
    }
    Ok(out)
}

fn handle_view(id: Option<i64>, address: Option<String>) -> Option<HandleView> {
    match (id, address) {
        (Some(id), Some(address)) => Some(HandleView { id, address }),
        _ => None,
    }
}

fn load_chunk(db: &Connection, ids: &[i64], context: bool) -> Result<Vec<Item>> {
    let ph = placeholders(ids.len());
    let mut rows: HashMap<i64, Row> = HashMap::with_capacity(ids.len());
    {
        let mut stmt = db.prepare_cached(&format!(
            "SELECT m.id, m.guid, m.sent_at, m.is_from_me, m.sender_handle_id, hs.address, m.service,
                    m.text, m.subject, m.item_type, m.group_action_type, m.other_handle_id, ho.address,
                    m.group_title, m.associated_message_type, m.reply_to_guid, m.balloon_bundle_id,
                    m.expressive_send_style_id, m.is_audio_message, m.is_unsent, m.is_recovered_deleted,
                    m.edited_at, m.reply_to_part,
                    EXISTS (SELECT 1 FROM message_version v
                            WHERE v.message_id = m.id AND v.attributed_body IS NOT NULL),
                    m.associated_message_guid
             FROM message m
             LEFT JOIN handle hs ON hs.id = m.sender_handle_id
             LEFT JOIN handle ho ON ho.id = m.other_handle_id
             WHERE m.id IN ({ph})"
        ))?;
        let mut q = stmt.query(params_from_iter(ids))?;
        while let Some(r) = q.next()? {
            let row = Row {
                id: r.get(0)?,
                guid: r.get(1)?,
                sent_at: r.get::<_, Option<i64>>(2)?.map(|ns| ns / 1_000_000),
                from_me: r.get(3)?,
                sender: handle_view(r.get(4)?, r.get(5)?),
                service: r.get(6)?,
                text: r.get(7)?,
                subject: r.get(8)?,
                item_type: r.get(9)?,
                group_action_type: r.get(10)?,
                other: handle_view(r.get(11)?, r.get(12)?),
                group_title: r.get(13)?,
                associated_type: r.get(14)?,
                reply_to: r.get(15)?,
                balloon: r.get(16)?,
                effect: r.get(17)?,
                audio: r.get(18)?,
                unsent: r.get(19)?,
                recovered: r.get(20)?,
                edited: r.get::<_, Option<i64>>(21)?.is_some(),
                reply_to_part: r.get(22)?,
                has_body: r.get(23)?,
                associated_guid: r.get(24)?,
            };
            rows.insert(row.id, row);
        }
    }

    let attachments = load_attachments(db, ids)?;
    let guids: Vec<&str> = rows.values().map(|r| r.guid.as_str()).collect();
    let reactions = load_reactions(db, &guids)?;
    let reply_targets: Vec<&str> = rows
        .values()
        .filter_map(|r| r.reply_to.as_deref())
        .collect();
    let existing = existing_guids(db, &reply_targets)?;

    let mut originals: HashMap<String, Item> = HashMap::new();
    let mut threads: HashMap<String, usize> = HashMap::new();
    let mut histories: HashMap<i64, Vec<PartHistory>> = HashMap::new();
    let mut unsent: HashMap<i64, Vec<usize>> = HashMap::new();
    let balloon_ids: Vec<i64> = rows
        .values()
        .filter(|r| r.balloon.is_some() && r.associated_type != Some(4000))
        .map(|r| r.id)
        .collect();
    let mut payloads: HashMap<i64, Vec<u8>> = if balloon_ids.is_empty() {
        HashMap::new()
    } else {
        current_versions(db, &balloon_ids, "payload_data")?
            .into_iter()
            .collect()
    };
    let mut polls: HashMap<i64, PollMessages> = HashMap::new();
    if context {
        let targets: Vec<&str> = reply_targets
            .iter()
            .copied()
            .filter(|g| existing.contains(*g))
            .collect();
        let target_ids = ids_for_guids(db, &targets)?;
        originals = load_with(db, &target_ids, false)?
            .into_iter()
            .map(|i| (i.guid.clone(), i))
            .collect();
        threads = thread_counts(db, &guids)?;
        let edited: Vec<i64> = rows.values().filter(|r| r.edited).map(|r| r.id).collect();
        histories = edit_histories(db, &edited)?;
        // Read for every message: iOS need not mark a partly unsent one
        // as edited.
        unsent = unsent_parts(db, ids)?;
        for r in rows.values() {
            let original_poll = r.associated_type != Some(4000)
                && r.balloon.as_deref().is_some_and(balloons::is_poll)
                && r.associated_guid.as_deref().is_none_or(|g| g == r.guid);
            if original_poll {
                polls.insert(r.id, poll_messages(db, r.id, &r.guid)?);
            }
        }
    }

    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        let Some(row) = rows.remove(id) else { continue };
        let atts = attachments.get(id).cloned().unwrap_or_default();
        let reacts = reactions.get(&row.guid).cloned().unwrap_or_default();
        let quote = row
            .reply_to
            .as_deref()
            .filter(|g| *g != row.guid)
            .map(|g| quote(g, originals.get(g), row.reply_to_part.as_deref()));
        let ctx = Context {
            quote,
            thread_replies: threads.remove(&row.guid).unwrap_or(0),
            history: histories.remove(id).unwrap_or_default(),
            unsent_parts: unsent.remove(id).unwrap_or_default(),
            payload: payloads.remove(id),
            poll_updates: polls.get(id).map(|p| p.0.clone()).unwrap_or_default(),
            poll_votes: polls.remove(id).map(|p| p.1).unwrap_or_default(),
        };
        out.push(build(row, atts, reacts, &existing, ctx));
    }
    Ok(out)
}

/// A poll's update payloads and vote payloads, each oldest first.
type PollMessages = (Vec<Vec<u8>>, Vec<balloons::VoteMessage>);

/// A poll's later updates and its votes, as payloads in the order they were
/// sent. They sit in the poll's own chat and name it in
/// `associated_message_guid` (bare, or with a `p:N/` prefix as reactions do).
fn poll_messages(db: &Connection, id: i64, guid: &str) -> Result<PollMessages> {
    let mut stmt = db.prepare_cached(
        "SELECT m.id, m.associated_message_type, m.is_from_me, h.address FROM message m
         LEFT JOIN handle h ON h.id = m.sender_handle_id
         WHERE m.chat_id = (SELECT chat_id FROM message WHERE id = ?1)
           AND m.id <> ?1
           AND (m.associated_message_guid = ?2
                OR (m.associated_message_guid LIKE 'p:%' AND substr(m.associated_message_guid,
                    instr(m.associated_message_guid, '/') + 1) = ?2))
         ORDER BY m.sent_at, m.id",
    )?;
    type Found = (i64, bool, bool, Option<String>);
    let found: Vec<Found> = stmt
        .query_map(rusqlite::params![id, guid], |r| {
            Ok((
                r.get(0)?,
                r.get::<_, Option<i64>>(1)? == Some(4000),
                r.get(2)?,
                r.get(3)?,
            ))
        })?
        .collect::<Result<_, _>>()?;
    if found.is_empty() {
        return Ok(Default::default());
    }
    let ids: Vec<i64> = found.iter().map(|f| f.0).collect();
    let mut blobs: HashMap<i64, Vec<u8>> = current_versions(db, &ids, "payload_data")?
        .into_iter()
        .collect();
    let (mut updates, mut votes) = (Vec::new(), Vec::new());
    for (i, vote, from_me, sender) in found {
        if let Some(payload) = blobs.remove(&i) {
            if vote {
                votes.push(balloons::VoteMessage {
                    payload,
                    from_me,
                    sender,
                })
            } else {
                updates.push(payload)
            }
        }
    }
    Ok((updates, votes))
}

/// What an item takes from other messages and tables.
#[derive(Default)]
struct Context {
    quote: Option<Quote>,
    thread_replies: usize,
    history: Vec<PartHistory>,
    unsent_parts: Vec<usize>,
    /// The current version's `payload_data`, for balloons.
    payload: Option<Vec<u8>>,
    /// For a poll: later poll payloads and vote payloads, oldest first.
    poll_updates: Vec<Vec<u8>>,
    poll_votes: Vec<balloons::VoteMessage>,
}

/// The part a reply names: `reply_to_part` is `part:start:length` (or just
/// `part`); anything unreadable means part 0.
pub(crate) fn reply_part(raw: Option<&str>) -> usize {
    raw.and_then(|p| p.split(':').next())
        .and_then(|p| p.trim().parse().ok())
        .unwrap_or(0)
}

fn truncate(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((i, _)) => format!("{}…", text[..i].trim_end()),
        None => text.to_owned(),
    }
}

/// The quote above a reply: the named part of the original, or the first
/// part when the number is past its last one.
fn quote(guid: &str, original: Option<&Item>, part: Option<&str>) -> Quote {
    let Some(o) = original else {
        return Quote {
            guid: guid.to_owned(),
            available: false,
            from_me: false,
            sender: None,
            text: None,
            media: None,
            body: "message",
        };
    };
    let mut q = Quote {
        guid: guid.to_owned(),
        available: true,
        from_me: o.from_me,
        sender: o.sender.clone(),
        text: None,
        media: None,
        body: match o.body {
            Body::Message { .. } => "message",
            Body::Unsent { .. } => "unsent",
            Body::Event { .. } => "event",
            Body::Unknown { .. } => "unknown",
        },
    };
    if let Body::Message {
        text,
        subject,
        attachments,
        balloon,
        card,
        audio_message,
        parts,
        ..
    } = &o.body
    {
        let n = reply_part(part);
        let chosen = parts.get(n).or_else(|| parts.first());
        match chosen {
            Some(Part::Text { text }) => q.text = Some(truncate(text, QUOTE_CHARS)),
            Some(Part::Attachment { index }) => {
                q.media = Some(if *audio_message {
                    "voice"
                } else {
                    attachments.get(*index).map_or("other", |a| a.media)
                });
            }
            Some(Part::NoRecord) => q.media = Some(if *audio_message { "voice" } else { "other" }),
            Some(Part::Balloon) => {
                q.media = Some(if *balloon == Some("url") {
                    "link"
                } else {
                    "app"
                });
                q.text = card
                    .as_ref()
                    .and_then(|c| c.title.as_deref())
                    .or(text.as_deref())
                    .map(|t| truncate(t, QUOTE_CHARS));
            }
            Some(Part::Hidden) | None => {
                q.text = text
                    .as_deref()
                    .or(subject.as_deref())
                    .map(|t| truncate(t, QUOTE_CHARS));
            }
        }
    }
    q
}

fn ids_for_guids(db: &Connection, guids: &[&str]) -> Result<Vec<i64>> {
    let mut out = Vec::new();
    for chunk in guids.chunks(CHUNK) {
        let mut stmt = db.prepare_cached(&format!(
            "SELECT id FROM message WHERE guid IN ({})",
            placeholders(chunk.len())
        ))?;
        let mut q = stmt.query(params_from_iter(chunk))?;
        while let Some(r) = q.next()? {
            out.push(r.get(0)?);
        }
    }
    Ok(out)
}

/// SQL for the replies to one original: messages naming it as their
/// thread's original, not the original itself and not reactions.
pub(crate) const REPLIES_WHERE: &str = "m.reply_to_guid = ?1 AND m.guid <> ?1
    AND NOT EXISTS (SELECT 1 FROM reaction r WHERE r.message_id = m.id)";

/// Replies per original GUID, for originals among `guids`.
fn thread_counts(db: &Connection, guids: &[&str]) -> Result<HashMap<String, usize>> {
    let mut out = HashMap::new();
    for chunk in guids.chunks(CHUNK) {
        let mut stmt = db.prepare_cached(&format!(
            "SELECT m.reply_to_guid, COUNT(*) FROM message m
             WHERE m.reply_to_guid IN ({}) AND m.guid <> m.reply_to_guid
               AND NOT EXISTS (SELECT 1 FROM reaction r WHERE r.message_id = m.id)
             GROUP BY m.reply_to_guid",
            placeholders(chunk.len())
        ))?;
        let mut q = stmt.query(params_from_iter(chunk))?;
        while let Some(r) = q.next()? {
            out.insert(r.get(0)?, r.get::<_, i64>(1)? as usize);
        }
    }
    Ok(out)
}

/// Every version of each edited part from `message_edit`, oldest first.
fn edit_histories(db: &Connection, ids: &[i64]) -> Result<HashMap<i64, Vec<PartHistory>>> {
    let mut out: HashMap<i64, Vec<PartHistory>> = HashMap::new();
    if ids.is_empty() {
        return Ok(out);
    }
    let mut stmt = db.prepare_cached(&format!(
        "SELECT message_id, part, edited_at, text FROM message_edit
         WHERE message_id IN ({}) ORDER BY message_id, part, edited_at",
        placeholders(ids.len())
    ))?;
    let mut q = stmt.query(params_from_iter(ids))?;
    while let Some(r) = q.next()? {
        let parts = out.entry(r.get(0)?).or_default();
        let part = r.get::<_, i64>(1)? as usize;
        let version = Version {
            at: r.get::<_, i64>(2)? / 1_000_000,
            text: r.get(3)?,
        };
        match parts.last_mut() {
            Some(h) if h.part == part => h.versions.push(version),
            _ => parts.push(PartHistory {
                part,
                versions: vec![version],
            }),
        }
    }
    Ok(out)
}

/// Parts unsent while the rest of the message stayed, from the current
/// version's `message_summary_info` (`rp`). A message whose every part was
/// unsent is drawn as unsent instead.
fn unsent_parts(db: &Connection, ids: &[i64]) -> Result<HashMap<i64, Vec<usize>>> {
    let mut out = HashMap::new();
    if ids.is_empty() {
        return Ok(out);
    }
    for (id, info) in current_versions(db, ids, "message_summary_info")? {
        let Ok(plist::Value::Dictionary(root)) =
            plist::Value::from_reader(std::io::Cursor::new(info))
        else {
            continue;
        };
        let parts: Vec<usize> = root
            .get("rp")
            .and_then(plist::Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_unsigned_integer().map(|n| n as usize))
                    .collect()
            })
            .unwrap_or_default();
        if !parts.is_empty() {
            out.insert(id, parts);
        }
    }
    Ok(out)
}

/// One blob column of each message's current version: the version held by
/// the newest backup (decision 0004). Messages whose current version has no
/// value are left out.
pub(crate) fn current_versions(
    db: &Connection,
    ids: &[i64],
    column: &'static str,
) -> Result<Vec<(i64, Vec<u8>)>> {
    debug_assert!(matches!(column, "message_summary_info" | "payload_data"));
    let mut out = Vec::new();
    let mut stmt = db.prepare_cached(&format!(
        "SELECT v.message_id, v.{column} FROM message_version v
         JOIN message_version_source vs ON vs.version_id = v.id
         JOIN source s ON s.id = vs.source_id
         WHERE v.message_id IN ({})
         ORDER BY v.message_id, s.backup_date DESC, v.id DESC",
        placeholders(ids.len())
    ))?;
    let mut q = stmt.query(params_from_iter(ids))?;
    let mut last = None;
    while let Some(r) = q.next()? {
        let id: i64 = r.get(0)?;
        if last == Some(id) {
            continue;
        }
        last = Some(id);
        if let Some(blob) = r.get::<_, Option<Vec<u8>>>(1)? {
            out.push((id, blob));
        }
    }
    Ok(out)
}

/// The label of an attachment's file state, from its record, its blob and
/// the derivatives made from it.
pub(crate) fn file_state(
    missing: Option<&str>,
    sha256: Option<&str>,
    derivative_states: &[String],
) -> &'static str {
    match missing {
        Some("not_in_backup") => return "missing",
        Some(_) => return "no_path",
        None => {}
    }
    if sha256.is_none() {
        return "not_copied";
    }
    if derivative_states.iter().any(|s| s == "failed") {
        "derivative_failed"
    } else if derivative_states.iter().any(|s| s == "pending") {
        "derivative_pending"
    } else {
        "ok"
    }
}

/// The URL of `variant` (`thumb`, `preview`, `video`, `audio`, `anim` or
/// `original`) of the file with `sha256`. The server's `/api/files` route.
pub fn file_url(sha256: &str, variant: &str) -> String {
    format!("/api/files/{sha256}/{variant}")
}

/// MIME types an original may be shown as in the page. Anything else (a
/// document, an HTML or SVG file, an unknown type) is only downloaded.
pub fn inline_mime(mime: Option<&str>) -> bool {
    mime.is_some_and(|m| {
        matches!(
            m.to_ascii_lowercase().as_str(),
            "image/jpeg"
                | "image/jpg"
                | "image/png"
                | "image/gif"
                | "image/webp"
                | "image/heic"
                | "image/heif"
                | "video/mp4"
                | "video/quicktime"
                | "video/x-m4v"
                | "audio/mp4"
                | "audio/x-m4a"
                | "audio/m4a"
                | "audio/aac"
                | "audio/mpeg"
                | "audio/mp3"
                | "audio/wav"
                | "audio/x-wav"
        )
    })
}

/// A derivative row, as `load_attachments` reads it: kind and status, the
/// status `still` for a GIF with one frame (done, but no animated copy).
pub(crate) type Derivative = (String, String);

/// The URLs for a file of media kind `media` (`web_image`, `image`,
/// `video`, `voice`, `audio`, `other`), from the derivatives made from it.
/// Only finished derivatives are used; while one is pending or failed the
/// reader still gets the original for that use, if it can be shown.
pub(crate) fn file_urls(
    sha256: &str,
    media: &str,
    mime: Option<&str>,
    derivatives: &[Derivative],
) -> FileUrls {
    let done = |kind: &str| derivatives.iter().any(|(k, s)| k == kind && s == "done");
    let original = file_url(sha256, "original");
    let inline = inline_mime(mime) || matches!(media, "web_image" | "audio");
    let url = |v: &str| Some(file_url(sha256, v));
    let thumb = if done("thumb") { url("thumb") } else { None };
    let anim = if done("anim") { url("anim") } else { None };
    let (view, play) = match media {
        "web_image" => (url("original"), None),
        "image" | "sticker" if done("preview") => (url("preview"), None),
        "image" | "sticker" if inline => (url("original"), None),
        "video" if done("video") => (None, url("video")),
        "video" if inline => (None, url("original")),
        "voice" if done("audio") => (None, url("audio")),
        "audio" => (None, url("original")),
        _ => (None, None),
    };
    FileUrls {
        thumb,
        view,
        play,
        anim,
        original,
        inline,
    }
}

/// Attachments by message id, in attachment id order, each with whether
/// iOS hides it.
fn load_attachments(
    db: &Connection,
    ids: &[i64],
) -> Result<HashMap<i64, Vec<(AttachmentView, bool)>>> {
    let mut stmt = db.prepare_cached(&format!(
        "SELECT ma.message_id, a.guid, a.transfer_name, a.mime_type, a.uti, a.is_sticker,
                a.hide_attachment, a.sha256, a.missing, a.total_bytes, b.media_kind,
                (SELECT group_concat(d.kind || ':' ||
                        CASE WHEN d.action = 'still' THEN 'still' ELSE d.status END)
                 FROM derivative d WHERE d.sha256 = a.sha256)
         FROM message_attachment ma
         JOIN attachment a ON a.id = ma.attachment_id
         LEFT JOIN blob b ON b.sha256 = a.sha256
         WHERE ma.message_id IN ({})
         ORDER BY ma.message_id, a.id",
        placeholders(ids.len())
    ))?;
    let mut out: HashMap<i64, Vec<(AttachmentView, bool)>> = HashMap::new();
    let mut q = stmt.query(params_from_iter(ids))?;
    while let Some(r) = q.next()? {
        let name: Option<String> = r.get(2)?;
        let mime: Option<String> = r.get(3)?;
        let uti: Option<String> = r.get(4)?;
        let sticker: bool = r.get(5)?;
        let hidden: bool = r.get(6)?;
        let sha256: Option<String> = r.get(7)?;
        let missing: Option<String> = r.get(8)?;
        let blob_kind: Option<String> = r.get(10)?;
        let derivs: Vec<Derivative> = r
            .get::<_, Option<String>>(11)?
            .map(|s| {
                s.split(',')
                    .filter_map(|d| d.split_once(':'))
                    .map(|(k, s)| (k.to_owned(), s.to_owned()))
                    .collect()
            })
            .unwrap_or_default();
        let statuses: Vec<String> = derivs.iter().map(|(_, s)| s.clone()).collect();
        let media = if sticker {
            "sticker"
        } else {
            blob_kind
                .as_deref()
                .map(MediaKind::parse)
                .unwrap_or_else(|| {
                    MediaKind::classify(mime.as_deref(), uti.as_deref(), name.as_deref())
                })
                .as_str()
        };
        let state = file_state(missing.as_deref(), sha256.as_deref(), &statuses);
        // A file is there to load unless the record has none.
        let urls = match (state, sha256.as_deref()) {
            ("missing" | "no_path" | "not_copied", _) | (_, None) => None,
            (_, Some(h)) => {
                // A sticker is drawn as the image it is.
                let kind = blob_kind.as_deref().unwrap_or(media);
                Some(file_urls(h, kind, mime.as_deref(), &derivs))
            }
        };
        let view = AttachmentView {
            guid: r.get(1)?,
            name,
            mime_type: mime,
            media,
            state,
            sha256,
            bytes: r.get(9)?,
            urls,
            thumb_size: None,
        };
        out.entry(r.get(0)?).or_default().push((view, hidden));
    }
    Ok(out)
}

/// A reaction message, as stored.
#[derive(Debug, Clone)]
pub(crate) struct RawReaction {
    part: i64,
    kind: i64,
    emoji: Option<String>,
    removal: bool,
    from_me: bool,
    sender: Option<HandleView>,
    /// The reaction message, so a sticker can find its image.
    message_id: i64,
    /// A sticker reaction's image (filled for windows, not for tallies).
    sticker: Option<AttachmentView>,
}

/// A reaction whose "from me" flag disagrees with its sender: from me with a
/// sender handle, or from someone else with none. The importer never stores
/// a sender for a message from me, so only the second can happen today; the
/// UI draws it as "Someone" in gray.
pub(crate) fn sender_mismatch(r: &ReactionView) -> bool {
    r.from_me == r.sender.is_some()
}

/// The classic tapback, emoji or sticker an associated-message type names,
/// added or removed.
pub fn reaction_kind(kind: i64) -> Option<&'static str> {
    Some(match kind {
        1000 | 2007 | 3007 => "sticker",
        2000 | 3000 => "loved",
        2001 | 3001 => "liked",
        2002 | 3002 => "disliked",
        2003 | 3003 => "laughed",
        2004 | 3004 => "emphasized",
        2005 | 3005 => "questioned",
        2006 | 3006 => "emoji",
        _ => return None,
    })
}

/// Reactions by target GUID, in the order they were sent.
fn load_reactions(db: &Connection, guids: &[&str]) -> Result<HashMap<String, Vec<RawReaction>>> {
    let mut out: HashMap<String, Vec<RawReaction>> = HashMap::new();
    if guids.is_empty() {
        return Ok(out);
    }
    let mut stmt = db.prepare_cached(&format!(
        "SELECT r.target_guid, r.target_part, r.kind, r.emoji, r.is_removal, m.is_from_me,
                m.sender_handle_id, h.address, m.id
         FROM reaction r
         JOIN message m ON m.id = r.message_id
         LEFT JOIN handle h ON h.id = m.sender_handle_id
         WHERE r.target_guid IN ({})
         ORDER BY m.sent_at, m.id",
        placeholders(guids.len())
    ))?;
    let mut q = stmt.query(params_from_iter(guids))?;
    while let Some(r) = q.next()? {
        out.entry(r.get(0)?).or_default().push(RawReaction {
            part: r.get(1)?,
            kind: r.get(2)?,
            emoji: r.get(3)?,
            removal: r.get(4)?,
            from_me: r.get(5)?,
            sender: handle_view(r.get(6)?, r.get(7)?),
            message_id: r.get(8)?,
            sticker: None,
        });
    }
    // Sticker reactions carry their image as an attachment of the reaction
    // message: the first one with a file.
    let stickers: Vec<i64> = out
        .values()
        .flatten()
        .filter(|r| reaction_kind(r.kind) == Some("sticker") && !r.removal)
        .map(|r| r.message_id)
        .collect();
    if !stickers.is_empty() {
        let mut files = HashMap::new();
        for chunk in stickers.chunks(CHUNK) {
            files.extend(load_attachments(db, chunk)?);
        }
        for r in out.values_mut().flatten() {
            if let Some(list) = files.get(&r.message_id) {
                r.sticker = list
                    .iter()
                    .map(|(a, _)| a)
                    .find(|a| a.urls.is_some())
                    .or_else(|| list.first().map(|(a, _)| a))
                    .cloned();
            }
        }
    }
    Ok(out)
}

fn existing_guids(db: &Connection, guids: &[&str]) -> Result<HashSet<String>> {
    let mut out = HashSet::new();
    for chunk in guids.chunks(CHUNK) {
        let mut stmt = db.prepare_cached(&format!(
            "SELECT guid FROM message WHERE guid IN ({})",
            placeholders(chunk.len())
        ))?;
        let mut q = stmt.query(params_from_iter(chunk))?;
        while let Some(r) = q.next()? {
            out.insert(r.get(0)?);
        }
    }
    Ok(out)
}

/// What folding one message's reactions did, for check-render.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct ReactionTally {
    /// Reaction rows that add a tapback, emoji or sticker.
    pub adds: usize,
    /// Reaction rows that take one back (3000-3007).
    pub removals: usize,
    /// Removals that took back a standing reaction.
    pub removals_matched: usize,
    /// Removals from someone with no earlier reaction on that part.
    pub removals_without_add: usize,
    /// Removals of a different kind than the person's standing reaction.
    pub removals_other_kind: usize,
    /// Tapbacks replaced by a newer one from the same person.
    pub replaced: usize,
    /// Rows with a type that names no reaction kind.
    pub unknown_kind: usize,
    /// Reactions left standing.
    pub standing: usize,
}

impl std::ops::AddAssign for ReactionTally {
    fn add_assign(&mut self, o: Self) {
        self.adds += o.adds;
        self.removals += o.removals;
        self.removals_matched += o.removals_matched;
        self.removals_without_add += o.removals_without_add;
        self.removals_other_kind += o.removals_other_kind;
        self.replaced += o.replaced;
        self.unknown_kind += o.unknown_kind;
        self.standing += o.standing;
    }
}

/// The reactions still standing after removals, one per person and part:
/// a newer tapback from the same person replaces the older one, and a
/// removal takes back a matching one.
pub(crate) fn standing_reactions(raw: Vec<RawReaction>) -> (Vec<ReactionView>, ReactionTally) {
    // Keyed by who reacted (from me, sender handle) and on which part.
    type Who = (bool, Option<i64>, i64);
    let mut current: Vec<(Who, ReactionView)> = Vec::new();
    let mut t = ReactionTally::default();
    let mut seen: HashSet<Who> = HashSet::new();
    for r in raw {
        let Some(kind) = reaction_kind(r.kind) else {
            t.unknown_kind += 1;
            continue;
        };
        let who = (r.from_me, r.sender.as_ref().map(|h| h.id), r.part);
        let pos = current.iter().position(|(k, _)| *k == who);
        if r.removal {
            t.removals += 1;
            match pos {
                Some(p) if current[p].1.kind == kind => {
                    current.remove(p);
                    t.removals_matched += 1;
                }
                // A sticker stacks beside a tapback: look for a match among them.
                Some(_) => match current
                    .iter()
                    .position(|(k, v)| *k == who && v.kind == kind)
                {
                    Some(p) => {
                        current.remove(p);
                        t.removals_matched += 1;
                    }
                    None => t.removals_other_kind += 1,
                },
                None if seen.contains(&who) => t.removals_other_kind += 1,
                None => t.removals_without_add += 1,
            }
            continue;
        }
        t.adds += 1;
        seen.insert(who);
        let view = ReactionView {
            kind,
            emoji: r.emoji,
            from_me: r.from_me,
            sender: r.sender,
            part: r.part,
            sticker: r.sticker,
        };
        match pos {
            // Stickers stack; tapbacks replace.
            Some(p) if kind != "sticker" && current[p].1.kind != "sticker" => {
                current[p].1 = view;
                t.replaced += 1;
            }
            _ => current.push((who, view)),
        }
    }
    t.standing = current.len();
    (current.into_iter().map(|(_, v)| v).collect(), t)
}

/// Every reaction in the archive grouped by target: the target GUID,
/// whether it is in the archive, and its reactions oldest first.
pub(crate) type ReactionGroup = (String, bool, Vec<RawReaction>);

pub(crate) fn all_reactions(db: &Connection) -> Result<Vec<ReactionGroup>> {
    let mut stmt = db.prepare(
        "SELECT r.target_guid, r.target_part, r.kind, r.emoji, r.is_removal, m.is_from_me,
                m.sender_handle_id, h.address,
                EXISTS (SELECT 1 FROM message t WHERE t.guid = r.target_guid), m.id
         FROM reaction r
         JOIN message m ON m.id = r.message_id
         LEFT JOIN handle h ON h.id = m.sender_handle_id
         ORDER BY r.target_guid, m.sent_at, m.id",
    )?;
    let mut out: Vec<ReactionGroup> = Vec::new();
    let mut last: Option<String> = None;
    let mut q = stmt.query([])?;
    while let Some(r) = q.next()? {
        let target: String = r.get(0)?;
        let raw = RawReaction {
            part: r.get(1)?,
            kind: r.get(2)?,
            emoji: r.get(3)?,
            removal: r.get(4)?,
            from_me: r.get(5)?,
            sender: handle_view(r.get(6)?, r.get(7)?),
            message_id: r.get(9)?,
            sticker: None,
        };
        if last.as_deref() != Some(target.as_str()) {
            out.push((target.clone(), r.get(8)?, Vec::new()));
            last = Some(target);
        }
        out.last_mut().expect("pushed above").2.push(raw);
    }
    Ok(out)
}

/// The group event an item type and action name, as in imessage-database's
/// `GroupAction` and `Announcement`.
fn event_kind(row: &Row) -> Option<&'static str> {
    Some(match (row.item_type, row.group_action_type) {
        (1, 0)
            if row.other.is_some()
                && row.other.as_ref().map(|h| h.id) == row.sender.as_ref().map(|h| h.id) =>
        {
            "number_changed"
        }
        (1, 0) => "added",
        (1, 1) => "removed",
        (2, _) => "renamed",
        (3, 0) => "left",
        (3, 1) => "icon_changed",
        (3, 2) => "icon_removed",
        (3, 4) => "background_changed",
        (3, 6) => "background_removed",
        (4, _) => "location_sharing",
        (5, _) => "audio_kept",
        (6, _) => "shareplay",
        (1 | 3, _) => "other",
        _ => return None,
    })
}

const URL_BALLOON: &str = "com.apple.messages.URLBalloonProvider";
const APP_EXTENSION: &str = "com.apple.messages.MSMessageExtensionBalloonPlugin";

/// `true` when `text` is one to three emoji and nothing else.
fn emoji_only(text: &str) -> bool {
    let mut count = 0;
    for c in text.chars() {
        if c.is_whitespace() || matches!(c, '\u{200D}' | '\u{FE0F}' | '\u{20E3}') {
            continue;
        }
        let emoji = matches!(c as u32,
            0x1F000..=0x1FAFF | 0x2600..=0x27BF | 0x2B00..=0x2BFF);
        if !emoji {
            return false;
        }
        // Skin tones modify the emoji before them.
        if !matches!(c as u32, 0x1F3FB..=0x1F3FF) {
            count += 1;
        }
    }
    (1..=3).contains(&count)
}

fn build(
    row: Row,
    attachments: Vec<(AttachmentView, bool)>,
    reactions: Vec<RawReaction>,
    existing: &HashSet<String>,
    ctx: Context,
) -> Item {
    let mut f: Vec<&'static str> = Vec::new();
    let body = if row.item_type == 0 {
        if row.unsent {
            f.push("unsent");
            Body::Unsent {
                audio_message: row.audio,
            }
        } else {
            f.push("message");
            let text = row
                .text
                .as_deref()
                .map(|t| t.replace('\u{FFFC}', ""))
                .filter(|t| !t.trim().is_empty());
            let subject = row.subject.clone().filter(|s| !s.trim().is_empty());
            if let Some(t) = &text {
                f.push("text");
                if emoji_only(t) {
                    f.push("emoji_only");
                }
            }
            if subject.is_some() {
                f.push("subject");
            }
            // A poll vote is drawn as its text, not as a balloon, as
            // imessage-database classifies it.
            let bundle = row
                .balloon
                .as_deref()
                .filter(|_| row.associated_type != Some(4000));
            let balloon = match bundle {
                Some(URL_BALLOON) => Some("url"),
                Some(_) => Some("app"),
                None => None,
            };
            if let Some(b) = balloon {
                f.push(if b == "url" {
                    "balloon:url"
                } else {
                    "balloon:app"
                });
            }
            let app = (balloon == Some("app")).then(|| {
                let b = bundle.unwrap_or_default();
                b.strip_prefix(APP_EXTENSION)
                    .and_then(|rest| rest.rsplit(':').next())
                    .unwrap_or(b)
                    .to_owned()
            });
            let card = bundle.map(|b| {
                let (mut card, outcome) = balloons::card(
                    b,
                    ctx.payload.as_deref(),
                    row.text.as_deref(),
                    &ctx.poll_updates,
                    &ctx.poll_votes,
                );
                let content = outcome == balloons::Outcome::Content;
                f.push(match (balloon == Some("url"), content) {
                    (true, true) => "link_preview:content",
                    (true, false) => "link_preview:url_only",
                    (false, true) => "app:content",
                    (false, false) => "app:no_content",
                });
                if let Some(p) = &mut card.poll {
                    f.push("app:poll");
                    p.update = row
                        .associated_guid
                        .as_deref()
                        .is_some_and(|g| g != row.guid);
                }
                if outcome == balloons::Outcome::Unreadable {
                    f.push("problem:balloon_unreadable");
                }
                card.files = attachments.len();
                if balloon == Some("url") {
                    // The first image, preferring one whose file is here.
                    let images = || {
                        attachments
                            .iter()
                            .map(|(a, _)| a)
                            .filter(|a| matches!(a.media, "web_image" | "image"))
                    };
                    card.image = images()
                        .find(|a| a.urls.is_some())
                        .or_else(|| images().next())
                        .cloned();
                }
                Box::new(card)
            });
            // Attachment placeholders (U+FFFC) beyond the attachment records:
            // files the backup has no record of. App balloons use one too.
            let placeholders = row
                .text
                .as_deref()
                .map_or(0, |t| t.matches('\u{FFFC}').count());
            let unrecorded = if balloon.is_none() {
                placeholders.saturating_sub(attachments.len())
            } else {
                0
            };
            if unrecorded > 0 {
                f.push("file:no_record");
            }
            let visible: Vec<AttachmentView> = attachments
                .iter()
                .filter(|(_, hidden)| !hidden)
                .map(|(a, _)| a.clone())
                .collect();
            if attachments.iter().any(|(_, hidden)| *hidden) {
                f.push("file:hidden");
            }
            if !visible.is_empty() {
                f.push("attachment");
            }
            if visible.len() > 1 {
                f.push("attachments_multiple");
            }
            for a in &visible {
                f.push(media_label(a.media));
                f.push(state_label(a.state));
            }
            if visible.iter().any(|a| a.urls.is_some()) {
                f.push("attachment:url");
            }
            if visible
                .iter()
                .any(|a| a.urls.as_ref().is_some_and(|u| u.anim.is_some()))
            {
                f.push("attachment:animated");
            }
            if row.audio {
                f.push("audio_message");
            }
            let vote = row.associated_type == Some(4000);
            if vote {
                f.push("poll_vote");
            }
            if let Some(t) = row.associated_type
                && !matches!(t, 0 | 2 | 3 | 4000)
            {
                f.push("problem:unknown_associated_type");
            }
            let mut empty = None;
            if text.is_none()
                && subject.is_none()
                && visible.is_empty()
                && balloon.is_none()
                && !vote
                && unrecorded == 0
            {
                f.push("problem:empty");
                let blank = row
                    .text
                    .as_deref()
                    .is_some_and(|t| !t.replace('\u{FFFC}', "").is_empty());
                let reason = if !attachments.is_empty() {
                    "problem:empty:only_hidden_attachments"
                } else if blank {
                    "problem:empty:blank_text"
                } else if row.has_body {
                    "problem:empty:body_undecoded"
                } else {
                    "problem:empty:no_body"
                };
                f.push(reason);
                empty = reason.strip_prefix("problem:empty:");
            }
            let parts = split_parts(row.text.as_deref(), &attachments, balloon.is_some());
            if parts.iter().filter(|p| !matches!(p, Part::Hidden)).count() > 1 {
                f.push("parts");
            }
            Body::Message {
                text,
                subject,
                attachments: visible,
                unrecorded_attachments: unrecorded,
                balloon,
                app,
                card,
                audio_message: row.audio,
                parts,
                empty,
            }
        }
    } else if let Some(event) = event_kind(&row) {
        f.push("event");
        f.push(event_label(event));
        Body::Event {
            event,
            other: row.other.clone(),
            title: (event == "renamed")
                .then(|| row.group_title.clone())
                .flatten(),
        }
    } else {
        f.push("unknown");
        f.push("problem:unknown_item_type");
        Body::Unknown {
            item_type: row.item_type,
        }
    };

    if row.edited && !row.unsent {
        f.push("edited");
        if !ctx.history.is_empty() {
            f.push("edit_history");
        }
    }
    let unsent_parts = if row.unsent {
        Vec::new()
    } else {
        ctx.unsent_parts
    };
    if !unsent_parts.is_empty() {
        f.push("unsent_part");
    }
    if ctx.thread_replies > 0 {
        f.push("thread");
    }
    if row.recovered {
        f.push("recovered");
    }
    let reply_to = row.reply_to.clone().filter(|g| *g != row.guid);
    if let Some(target) = &reply_to {
        f.push("reply");
        if !existing.contains(target) {
            f.push("problem:reply_target_missing");
        } else if ctx.quote.as_ref().is_some_and(|q| q.available) {
            f.push("reply:quote");
        }
    }
    let effect = row.effect.clone().filter(|e| !e.is_empty());
    let effect_name = effect.as_deref().map(|e| {
        let (kind, name) = balloons::effect(e);
        f.push(if kind == "bubble" {
            "effect:bubble"
        } else {
            "effect:screen"
        });
        name
    });
    match row.service.as_deref() {
        Some("SMS") => f.push("service:sms"),
        Some("RCS") => f.push("service:rcs"),
        _ => {}
    }

    let (reactions, tally) = standing_reactions(reactions);
    let removed = tally.removals_matched > 0;
    for r in &reactions {
        f.push(reaction_label(r.kind));
    }
    if removed {
        f.push("reaction:removed");
    }
    let people: HashSet<(bool, Option<i64>)> = reactions
        .iter()
        .map(|r| (r.from_me, r.sender.as_ref().map(|h| h.id)))
        .collect();
    if people.len() > 1 {
        f.push("reaction:several");
    }
    if reactions.iter().any(sender_mismatch) {
        f.push("problem:reaction_sender_mismatch");
    }

    // One label each, in FEATURES order.
    f.sort_by_key(|l| {
        FEATURES
            .iter()
            .position(|(n, _)| n == l)
            .unwrap_or(usize::MAX)
    });
    f.dedup();

    Item {
        id: row.id,
        guid: row.guid,
        sent_at: row.sent_at,
        from_me: row.from_me,
        sender: row.sender,
        service: row.service,
        body,
        edited: row.edited && !row.unsent,
        recovered: row.recovered,
        reply_to,
        quote: ctx.quote,
        thread_replies: ctx.thread_replies,
        history: if row.edited && !row.unsent {
            ctx.history
        } else {
            Vec::new()
        },
        unsent_parts,
        effect,
        effect_name,
        reactions,
        features: f,
    }
}

fn next_record(
    attachments: &[(AttachmentView, bool)],
    records: &mut usize,
    visible: &mut usize,
) -> Part {
    let Some((_, hidden)) = attachments.get(*records) else {
        return Part::NoRecord;
    };
    *records += 1;
    if *hidden {
        Part::Hidden
    } else {
        *visible += 1;
        Part::Attachment {
            index: *visible - 1,
        }
    }
}

/// A message's parts in order. Each attachment placeholder (U+FFFC) in the
/// text takes the next attachment record, or is `NoRecord` when there are
/// none left; text between placeholders is a part when it is not blank.
/// Records beyond the placeholders follow at the end. A balloon is one
/// part: its text is the link, or a placeholder for the app.
fn split_parts(
    text: Option<&str>,
    attachments: &[(AttachmentView, bool)],
    balloon: bool,
) -> Vec<Part> {
    if balloon {
        return vec![Part::Balloon];
    }
    let mut parts = Vec::new();
    let mut records = 0usize;
    let mut visible = 0usize;
    let mut runs = text.unwrap_or("").split('\u{FFFC}').peekable();
    while let Some(run) = runs.next() {
        let run = run.trim();
        if !run.is_empty() {
            parts.push(Part::Text {
                text: run.to_owned(),
            });
        }
        if runs.peek().is_some() {
            parts.push(next_record(attachments, &mut records, &mut visible));
        }
    }
    while records < attachments.len() {
        parts.push(next_record(attachments, &mut records, &mut visible));
    }
    parts
}

/// The `&'static` label for `prefix:name`, from [`FEATURES`].
fn label(prefix: &str, name: &str) -> &'static str {
    FEATURES
        .iter()
        .find(|(l, _)| l.strip_prefix(prefix).and_then(|r| r.strip_prefix(':')) == Some(name))
        .map_or("unknown", |(l, _)| l)
}

fn media_label(media: &str) -> &'static str {
    label("media", media)
}

fn state_label(state: &str) -> &'static str {
    label("file", state)
}

fn event_label(event: &str) -> &'static str {
    label("event", event)
}

fn reaction_label(kind: &str) -> &'static str {
    label("reaction", kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_label_is_listed_once() {
        let mut seen = HashSet::new();
        for (l, d) in FEATURES {
            assert!(seen.insert(*l), "{l} listed twice");
            assert!(!d.is_empty());
        }
        for (p, _) in PENDING {
            assert!(!seen.contains(p), "{p} is both built and pending");
        }
        for l in OUTSIDE_CHATS.iter().chain(TRANSIENT) {
            assert!(seen.contains(l), "{l}");
        }
        for m in [
            "web_image",
            "image",
            "video",
            "voice",
            "audio",
            "other",
            "sticker",
        ] {
            assert_ne!(media_label(m), "unknown", "{m}");
        }
        for s in [
            "ok",
            "missing",
            "no_path",
            "derivative_failed",
            "not_copied",
            "derivative_pending",
        ] {
            assert_ne!(state_label(s), "unknown", "{s}");
        }
        for k in 1000..4000 {
            if let Some(r) = reaction_kind(k) {
                assert_ne!(reaction_label(r), "unknown", "{k}");
            }
        }
    }

    fn att(hidden: bool) -> (AttachmentView, bool) {
        (
            AttachmentView {
                guid: String::new(),
                name: None,
                mime_type: None,
                media: "web_image",
                state: "ok",
                sha256: None,
                bytes: None,
                urls: None,
                thumb_size: None,
            },
            hidden,
        )
    }

    #[test]
    fn urls_prefer_derived_files() {
        let h = "ab".repeat(32);
        let d = |k: &str, s: &str| (k.to_owned(), s.to_owned());
        let u = file_urls(
            &h,
            "image",
            Some("image/heic"),
            &[d("thumb", "done"), d("preview", "done")],
        );
        assert_eq!(u.thumb, Some(file_url(&h, "thumb")));
        assert_eq!(u.view, Some(file_url(&h, "preview")));
        assert_eq!(u.play, None);
        // A preview not done yet: the original, which Safari can show.
        let u = file_urls(
            &h,
            "image",
            Some("image/heic"),
            &[d("thumb", "done"), d("preview", "pending")],
        );
        assert_eq!(u.view, Some(u.original.clone()));
        // A JPEG is shown as it is; a video plays its conversion.
        let u = file_urls(&h, "web_image", Some("image/jpeg"), &[d("thumb", "done")]);
        assert_eq!(u.view, Some(u.original.clone()));
        let u = file_urls(
            &h,
            "video",
            Some("video/quicktime"),
            &[d("thumb", "done"), d("video", "done")],
        );
        assert_eq!(u.play, Some(file_url(&h, "video")));
        assert_eq!(u.view, None);
        let u = file_urls(&h, "voice", Some("audio/x-caf"), &[d("audio", "done")]);
        assert_eq!(u.play, Some(file_url(&h, "audio")));
        assert_eq!((u.thumb, u.inline), (None, false));
        // A document: download only.
        let u = file_urls(&h, "other", Some("application/pdf"), &[]);
        assert_eq!((u.view, u.play, u.inline), (None, None, false));
    }

    #[test]
    fn parts_follow_the_placeholders() {
        let text = |t: &str| Part::Text { text: t.into() };
        // Text, a photo, more text.
        assert_eq!(
            split_parts(Some("Look \u{FFFC} here"), &[att(false)], false),
            [text("Look"), Part::Attachment { index: 0 }, text("here")]
        );
        // A hidden attachment keeps its number; the next shown one is index 0.
        assert_eq!(
            split_parts(Some("\u{FFFC}\u{FFFC}"), &[att(true), att(false)], false),
            [Part::Hidden, Part::Attachment { index: 0 }]
        );
        // More placeholders than records; more records than placeholders.
        assert_eq!(
            split_parts(Some("a\u{FFFC}"), &[], false),
            [text("a"), Part::NoRecord]
        );
        assert_eq!(
            split_parts(None, &[att(false), att(false)], false),
            [Part::Attachment { index: 0 }, Part::Attachment { index: 1 }]
        );
        // Blank text is no part; a balloon is one part.
        assert_eq!(split_parts(Some("  \n "), &[], false), []);
        assert_eq!(
            split_parts(Some("https://example.com"), &[], true),
            [Part::Balloon]
        );
    }

    #[test]
    fn reply_parts_and_quotes() {
        assert_eq!(reply_part(Some("1:0:1")), 1);
        assert_eq!(reply_part(Some("2")), 2);
        assert_eq!(reply_part(Some("x")), 0);
        assert_eq!(reply_part(None), 0);
        let long = "é".repeat(QUOTE_CHARS + 5);
        let t = truncate(&long, QUOTE_CHARS);
        assert_eq!(t.chars().count(), QUOTE_CHARS + 1);
        assert!(t.ends_with('…'));
        assert_eq!(truncate("short", QUOTE_CHARS), "short");
        let q = quote("g", None, Some("0"));
        assert!(!q.available && q.text.is_none());
    }

    #[test]
    fn emoji_only_text() {
        assert!(emoji_only("🎉"));
        assert!(emoji_only("👍🏽 🎉"));
        assert!(emoji_only("👨‍👩‍👧"));
        assert!(emoji_only("🇺🇸"));
        assert!(!emoji_only("🎉🎉🎉🎉"));
        assert!(!emoji_only("ok 🎉"));
        assert!(!emoji_only(""));
    }

    fn r(kind: i64, removal: bool, who: Option<i64>) -> RawReaction {
        RawReaction {
            part: 0,
            kind,
            emoji: None,
            removal,
            from_me: who.is_none(),
            sender: who.map(|id| HandleView {
                id,
                address: String::new(),
            }),
            message_id: 0,
            sticker: None,
        }
    }

    #[test]
    fn reactions_replace_and_remove() {
        // Loved, then removed it, then liked: one like.
        let (v, t) = standing_reactions(vec![
            r(2000, false, Some(1)),
            r(3000, true, Some(1)),
            r(2001, false, Some(1)),
        ]);
        assert_eq!(v.iter().map(|r| r.kind).collect::<Vec<_>>(), ["liked"]);
        assert_eq!(
            (t.adds, t.removals, t.removals_matched, t.standing),
            (2, 1, 1, 1)
        );
        // A newer tapback replaces the older; another person adds their own.
        let (v, t) = standing_reactions(vec![
            r(2000, false, Some(1)),
            r(2003, false, Some(1)),
            r(2004, false, None),
        ]);
        assert_eq!(
            v.iter().map(|r| r.kind).collect::<Vec<_>>(),
            ["laughed", "emphasized"]
        );
        assert_eq!((t.replaced, t.removals), (1, 0));
        // Removing a type that is not there changes nothing.
        let (v, t) = standing_reactions(vec![r(2000, false, Some(1)), r(3001, true, Some(1))]);
        assert_eq!(v.len(), 1);
        assert_eq!((t.removals_matched, t.removals_other_kind), (0, 1));
        // A removal from someone who never reacted.
        let (v, t) = standing_reactions(vec![r(3000, true, Some(2))]);
        assert!(v.is_empty());
        assert_eq!(t.removals_without_add, 1);
    }

    #[test]
    fn file_states() {
        assert_eq!(file_state(Some("not_in_backup"), None, &[]), "missing");
        assert_eq!(file_state(Some("no_path"), None, &[]), "no_path");
        assert_eq!(file_state(None, None, &[]), "not_copied");
        assert_eq!(
            file_state(None, Some("x"), &["done".into(), "pending".into()]),
            "derivative_pending"
        );
        assert_eq!(
            file_state(None, Some("x"), &["failed".into(), "pending".into()]),
            "derivative_failed"
        );
        assert_eq!(file_state(None, Some("x"), &["done".into()]), "ok");
    }
}

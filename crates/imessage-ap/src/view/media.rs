//! A conversation's photos and videos, oldest first, for the full-screen
//! viewer and the media gallery (decision 0015).
//!
//! The list is read from the same items the conversation draws: every
//! attachment part of a message whose file can be shown full screen (an
//! image with a `view` URL) or played (a video with a `play` URL). Stickers,
//! voice messages, audio, documents, link-preview images and files that are
//! not here are left out. Only messages with an attachment are loaded, so a
//! long conversation costs one read of its attachment links plus its media
//! messages.

use anyhow::Result;
use rusqlite::{Connection, params_from_iter};
use serde::Serialize;

use super::{AttachmentView, Body, CHUNK, FileUrls, Item, Part, load_with, placeholders};

/// One photo or video of a conversation.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct MediaEntry {
    /// Position of its item in the conversation (decision 0011).
    pub index: usize,
    /// Its part number in the message, so the viewer can find its bubble.
    pub part: usize,
    /// The attachment's GUID; unique within the list.
    pub guid: String,
    /// Milliseconds since 1970, UTC (the message's time).
    pub sent_at: Option<i64>,
    pub from_me: bool,
    /// `web_image`, `image` or `video`.
    pub media: &'static str,
    pub name: Option<String>,
    pub bytes: Option<i64>,
    pub urls: FileUrls,
}

/// Whether an attachment drawn as a part belongs in the viewer and gallery.
pub fn in_gallery(a: &AttachmentView) -> bool {
    let Some(u) = &a.urls else {
        return false;
    };
    match a.media {
        "web_image" | "image" => u.view.is_some(),
        "video" => u.play.is_some(),
        _ => false,
    }
}

/// The gallery entries of one item at position `index`.
pub fn entries_of(index: usize, item: &Item) -> Vec<MediaEntry> {
    let Body::Message {
        attachments, parts, ..
    } = &item.body
    else {
        return Vec::new();
    };
    parts
        .iter()
        .enumerate()
        .filter_map(|(part, p)| {
            let Part::Attachment { index: i } = p else {
                return None;
            };
            let a = attachments.get(*i)?;
            if !in_gallery(a) {
                return None;
            }
            Some(MediaEntry {
                index,
                part,
                guid: a.guid.clone(),
                sent_at: item.sent_at,
                from_me: item.from_me,
                media: a.media,
                name: a.name.clone(),
                bytes: a.bytes,
                urls: a.urls.clone()?,
            })
        })
        .collect()
}

/// Every photo and video among the items `ids` (a conversation's message
/// ids in order), oldest first.
pub fn list(db: &Connection, ids: &[i64]) -> Result<Vec<MediaEntry>> {
    // Positions of the messages that have any attachment link.
    let mut with_files: Vec<(usize, i64)> = Vec::new();
    for (c, chunk) in ids.chunks(CHUNK).enumerate() {
        let mut stmt = db.prepare_cached(&format!(
            "SELECT DISTINCT message_id FROM message_attachment WHERE message_id IN ({})",
            placeholders(chunk.len())
        ))?;
        let found: std::collections::HashSet<i64> = stmt
            .query_map(params_from_iter(chunk), |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        with_files.extend(
            chunk
                .iter()
                .enumerate()
                .filter(|(_, id)| found.contains(id))
                .map(|(i, id)| (c * CHUNK + i, *id)),
        );
    }
    let load_ids: Vec<i64> = with_files.iter().map(|(_, id)| *id).collect();
    let items = load_with(db, &load_ids, false)?;
    let mut out = Vec::new();
    for ((index, _), item) in with_files.iter().zip(&items) {
        out.extend(entries_of(*index, item));
    }
    Ok(out)
}

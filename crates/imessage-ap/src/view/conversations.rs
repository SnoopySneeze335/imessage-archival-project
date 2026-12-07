//! The conversation list and windows of a conversation's items, as the web
//! app loads them (decision 0011).
//!
//! The list holds the same conversations `check-render` counts as listed:
//! every chat with at least one item, plus "Unfiled" when some message is in
//! no chat. A conversation's items are addressed by position, so the app can
//! load any part of a long conversation without paging through the rest.
//! Each item carries the layout the app draws it with: where a sender's run
//! of bubbles starts and ends, and where a time separator goes.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex};

use anyhow::Result;
use rusqlite::Connection;
use serde::Serialize;

use super::media::{self, MediaEntry};
use super::{Body, Item, REPLIES_WHERE, Timeline, load};

/// The id of the conversation that holds messages in no chat.
pub const UNFILED: &str = "unfiled";

/// A gap of this long or more between two items gets a time separator.
pub const SEPARATOR_GAP_MS: i64 = 60 * 60 * 1000;

/// Most items one window request may ask for.
pub const MAX_WINDOW: usize = 300;

/// iMessage's chat style for group chats.
const STYLE_GROUP: i64 = 43;

/// Everything the list and the windows need, built in one pass over the
/// archive and kept until the archive changes.
#[derive(Debug)]
pub struct Index {
    /// Changes whenever an import adds or changes messages.
    pub key: (i64, i64),
    timeline: Timeline,
    chats: BTreeMap<i64, ChatInfo>,
    /// Message id → its conversation and position there (the first, for an
    /// item in several).
    positions: HashMap<i64, (Option<i64>, usize)>,
    /// Each conversation's photos and videos, read the first time its
    /// viewer or gallery asks (decision 0015).
    media: Mutex<HashMap<String, Arc<Vec<MediaEntry>>>>,
}

/// Most replies one thread request returns.
pub const MAX_THREAD: usize = 500;

/// An item with where it sits, so the app can jump to it.
#[derive(Debug, Clone, Serialize)]
pub struct Located {
    /// A chat id, or "unfiled".
    pub conversation: String,
    pub index: usize,
    #[serde(flatten)]
    pub item: Item,
}

/// A thread: its original (when in the archive) and its replies, oldest
/// first.
#[derive(Debug, Clone, Serialize)]
pub struct Thread {
    pub original: Option<Located>,
    pub replies: Vec<Located>,
    /// Every reply, including any past [`MAX_THREAD`].
    pub total: usize,
}

#[derive(Debug, Clone)]
struct ChatInfo {
    title: Option<String>,
    addresses: Vec<String>,
    group: bool,
    service: Option<String>,
}

/// One entry of the conversation list.
#[derive(Debug, Clone, Serialize)]
pub struct Summary {
    /// The chat id as a string, or [`UNFILED`].
    pub id: String,
    /// The group's name; `None` when it has none (the app names it by its
    /// participants until names arrive in Milestone 4d).
    pub title: Option<String>,
    /// Participants' raw addresses, sorted.
    pub addresses: Vec<String>,
    pub group: bool,
    pub service: Option<String>,
    /// Items in the conversation (reactions are not items).
    pub items: usize,
    /// The newest item, for the preview line and the sort by recent.
    pub last: Item,
}

/// One item of a window, with its layout.
#[derive(Debug, Clone, Serialize)]
pub struct Placed {
    /// Position in the conversation, from 0 (oldest).
    pub index: usize,
    /// A time separator goes above this item.
    pub separator: bool,
    /// First bubble of a run from one sender: group chats show the name.
    pub run_start: bool,
    /// Last bubble of a run: it gets the tail (and the avatar in groups).
    pub run_end: bool,
    #[serde(flatten)]
    pub item: Item,
}

/// A slice of one conversation.
#[derive(Debug, Clone, Serialize)]
pub struct Window {
    pub total: usize,
    pub start: usize,
    pub items: Vec<Placed>,
}

/// Why a window could not be given.
#[derive(Debug, PartialEq, Eq)]
pub enum WindowError {
    NoSuchConversation,
    BadRange,
}

/// What identifies the archive's current content: the newest import run and
/// the newest message. Cheap to read on every request.
pub fn key(db: &Connection) -> Result<(i64, i64)> {
    Ok(db.query_row(
        "SELECT (SELECT COALESCE(MAX(id), 0) FROM import_run),
                (SELECT COALESCE(MAX(id), 0) FROM message)",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?)
}

impl Index {
    pub fn build(db: &Connection) -> Result<Self> {
        let key = key(db)?;
        let timeline = Timeline::build(db)?;
        let mut chats: BTreeMap<i64, ChatInfo> = BTreeMap::new();
        let mut stmt = db.prepare("SELECT id, display_name, style, service FROM chat")?;
        let mut q = stmt.query([])?;
        while let Some(r) = q.next()? {
            let id: i64 = r.get(0)?;
            if !timeline.chats.contains_key(&id) {
                continue;
            }
            let style: Option<i64> = r.get(2)?;
            chats.insert(
                id,
                ChatInfo {
                    title: r
                        .get::<_, Option<String>>(1)?
                        .filter(|t| !t.trim().is_empty()),
                    addresses: Vec::new(),
                    group: style == Some(STYLE_GROUP),
                    service: r.get(3)?,
                },
            );
        }
        drop(q);
        drop(stmt);
        let mut stmt = db.prepare(
            "SELECT DISTINCT cp.chat_id, h.address FROM chat_participant cp
             JOIN handle h ON h.id = cp.handle_id",
        )?;
        let mut q = stmt.query([])?;
        let mut addresses: BTreeMap<i64, BTreeSet<String>> = BTreeMap::new();
        while let Some(r) = q.next()? {
            addresses.entry(r.get(0)?).or_default().insert(r.get(1)?);
        }
        for (id, set) in addresses {
            if let Some(c) = chats.get_mut(&id) {
                c.addresses = set.into_iter().collect();
                c.group |= c.addresses.len() > 1;
            }
        }
        let mut positions = HashMap::new();
        for (chat, ids) in &timeline.chats {
            for (i, id) in ids.iter().enumerate() {
                positions.entry(*id).or_insert((Some(*chat), i));
            }
        }
        for (i, id) in timeline.unfiled.iter().enumerate() {
            positions.entry(*id).or_insert((None, i));
        }
        Ok(Self {
            key,
            timeline,
            chats,
            positions,
            media: Mutex::new(HashMap::new()),
        })
    }

    /// Conversations listed: chats with an item, then Unfiled if any.
    pub fn len(&self) -> usize {
        self.timeline.chats.len() + usize::from(!self.timeline.unfiled.is_empty())
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn ids(&self, id: &str) -> Option<&[i64]> {
        if id == UNFILED {
            return (!self.timeline.unfiled.is_empty()).then_some(&self.timeline.unfiled[..]);
        }
        let id: i64 = id.parse().ok()?;
        self.timeline.chats.get(&id).map(Vec::as_slice)
    }

    /// A conversation's photos and videos, oldest first; `None` for no such
    /// conversation. Kept until the archive changes, like the index.
    pub fn media(&self, db: &Connection, id: &str) -> Result<Option<Arc<Vec<MediaEntry>>>> {
        let Some(ids) = self.ids(id) else {
            return Ok(None);
        };
        if let Some(m) = self.media.lock().expect("media cache").get(id) {
            return Ok(Some(m.clone()));
        }
        let list = Arc::new(media::list(db, ids)?);
        self.media
            .lock()
            .expect("media cache")
            .insert(id.to_owned(), list.clone());
        Ok(Some(list))
    }

    /// Every listed conversation's id, as the list and windows name them.
    pub fn conversation_ids(&self) -> Vec<String> {
        let mut out: Vec<String> = self.timeline.chats.keys().map(i64::to_string).collect();
        if !self.timeline.unfiled.is_empty() {
            out.push(UNFILED.to_owned());
        }
        out
    }

    /// The conversation list, newest first.
    pub fn list(&self, db: &Connection) -> Result<Vec<Summary>> {
        let mut lasts: Vec<i64> = self
            .timeline
            .chats
            .values()
            .filter_map(|ids| ids.last().copied())
            .collect();
        lasts.extend(self.timeline.unfiled.last());
        let mut items: BTreeMap<i64, Item> =
            load(db, &lasts)?.into_iter().map(|i| (i.id, i)).collect();
        let mut out = Vec::with_capacity(self.len());
        for (chat, ids) in &self.timeline.chats {
            let Some(last) = ids.last().and_then(|id| items.remove(id)) else {
                continue;
            };
            let info = self.chats.get(chat).cloned().unwrap_or(ChatInfo {
                title: None,
                addresses: Vec::new(),
                group: false,
                service: None,
            });
            out.push(Summary {
                id: chat.to_string(),
                title: info.title,
                addresses: info.addresses,
                group: info.group,
                service: info.service,
                items: ids.len(),
                last,
            });
        }
        if let Some(last) = self.timeline.unfiled.last().and_then(|id| items.remove(id)) {
            out.push(Summary {
                id: UNFILED.to_owned(),
                title: Some("Unfiled".to_owned()),
                addresses: Vec::new(),
                group: false,
                service: None,
                items: self.timeline.unfiled.len(),
                last,
            });
        }
        out.sort_by(|a, b| {
            b.last
                .sent_at
                .cmp(&a.last.sent_at)
                .then_with(|| a.id.cmp(&b.id))
        });
        Ok(out)
    }

    /// Items `start..end` of a conversation, with their layout.
    fn locate(&self, items: Vec<Item>) -> Vec<Located> {
        items
            .into_iter()
            .filter_map(|item| {
                let (chat, index) = *self.positions.get(&item.id)?;
                Some(Located {
                    conversation: chat.map_or_else(|| UNFILED.to_owned(), |c| c.to_string()),
                    index,
                    item,
                })
            })
            .collect()
    }

    /// The thread whose original is `guid`, or `None` when the archive has
    /// neither that message nor any reply to it.
    pub fn thread(&self, db: &Connection, guid: &str) -> Result<Option<Thread>> {
        let original: Option<i64> = db
            .query_row("SELECT id FROM message WHERE guid = ?1", [guid], |r| {
                r.get(0)
            })
            .map(Some)
            .or_else(|e| match e {
                rusqlite::Error::QueryReturnedNoRows => Ok(None),
                e => Err(e),
            })?;
        let total: i64 = db.query_row(
            &format!("SELECT COUNT(*) FROM message m WHERE {REPLIES_WHERE}"),
            [guid],
            |r| r.get(0),
        )?;
        if original.is_none() && total == 0 {
            return Ok(None);
        }
        let mut stmt = db.prepare(&format!(
            "SELECT m.id FROM message m WHERE {REPLIES_WHERE}
             ORDER BY m.sent_at, m.id LIMIT {MAX_THREAD}"
        ))?;
        let ids: Vec<i64> = stmt
            .query_map([guid], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        let original = match original {
            Some(id) => self.locate(load(db, &[id])?).pop(),
            None => None,
        };
        Ok(Some(Thread {
            original,
            replies: self.locate(load(db, &ids)?),
            total: total as usize,
        }))
    }

    pub fn window(
        &self,
        db: &Connection,
        id: &str,
        start: usize,
        end: usize,
    ) -> Result<std::result::Result<Window, WindowError>> {
        let Some(ids) = self.ids(id) else {
            return Ok(Err(WindowError::NoSuchConversation));
        };
        if start >= end || end > ids.len() || end - start > MAX_WINDOW {
            return Ok(Err(WindowError::BadRange));
        }
        // One neighbour on each side, so runs and separators at the edges
        // come out the same in every window.
        let from = start.saturating_sub(1);
        let to = (end + 1).min(ids.len());
        let loaded = load(db, &ids[from..to])?;
        let mut items = Vec::with_capacity(end - start);
        for (i, item) in loaded.iter().enumerate() {
            let index = from + i;
            if index < start || index >= end {
                continue;
            }
            let prev = i.checked_sub(1).map(|p| &loaded[p]);
            let next = loaded.get(i + 1);
            let separator = prev.is_none_or(|p| gap(p, item));
            let run_start = separator || prev.is_none_or(|p| !same_run(p, item));
            let run_end = next.is_none_or(|n| gap(item, n) || !same_run(item, n));
            items.push(Placed {
                index,
                separator,
                run_start,
                run_end,
                item: item.clone(),
            });
        }
        Ok(Ok(Window {
            total: ids.len(),
            start,
            items,
        }))
    }
}

/// A time separator goes between `a` and the later `b`.
fn gap(a: &Item, b: &Item) -> bool {
    match (a.sent_at, b.sent_at) {
        (Some(x), Some(y)) => y - x >= SEPARATOR_GAP_MS,
        _ => false,
    }
}

/// Bubbles are drawn for everything but events.
fn bubble(i: &Item) -> bool {
    !matches!(i.body, Body::Event { .. })
}

/// `a` and `b` are bubbles from the same sender.
fn same_run(a: &Item, b: &Item) -> bool {
    bubble(a)
        && bubble(b)
        && a.from_me == b.from_me
        && (a.from_me || a.sender.as_ref().map(|h| h.id) == b.sender.as_ref().map(|h| h.id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::HandleView;

    fn item(id: i64, at_min: i64, from: Option<i64>, event: bool) -> Item {
        Item {
            id,
            guid: format!("g{id}"),
            sent_at: Some(at_min * 60_000),
            from_me: from.is_none(),
            sender: from.map(|id| HandleView {
                id,
                address: String::new(),
            }),
            service: None,
            body: if event {
                Body::Event {
                    event: "renamed",
                    other: None,
                    title: None,
                }
            } else {
                Body::Unsent {
                    audio_message: false,
                }
            },
            edited: false,
            recovered: false,
            reply_to: None,
            quote: None,
            thread_replies: 0,
            history: Vec::new(),
            unsent_parts: Vec::new(),
            effect: None,
            effect_name: None,
            reactions: Vec::new(),
            features: Vec::new(),
        }
    }

    #[test]
    fn runs_break_on_sender_events_and_gaps() {
        let a = item(1, 0, Some(7), false);
        let b = item(2, 1, Some(7), false);
        let c = item(3, 2, None, false);
        let d = item(4, 3, None, true);
        let e = item(5, 70, None, false);
        assert!(same_run(&a, &b));
        assert!(!same_run(&b, &c));
        assert!(!same_run(&c, &d));
        assert!(!gap(&d, &item(6, 62, None, false)));
        assert!(gap(&d, &e));
        let other = item(7, 1, Some(8), false);
        assert!(!same_run(&a, &other));
    }
}

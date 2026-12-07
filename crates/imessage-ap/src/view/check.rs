//! `imessage-ap check-render`: runs every message in the archive through the
//! view and reports what it found as counts, with GUIDs for problems. It
//! never prints message text, names or addresses, so its output can be
//! shared (decision 0010).

use std::collections::{BTreeMap, HashSet};

use anyhow::Result;
use rusqlite::Connection;
use serde::Serialize;

use super::{
    AttachmentView, Body, FEATURES, Item, Part, ReactionTally, Timeline, all_reactions, file_state,
    load, media, sender_mismatch, standing_reactions,
};

/// What one run found.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Report {
    pub messages: usize,
    /// Messages drawn as timeline items (each counted once, even when it is
    /// in several conversations).
    pub items: usize,
    /// Reaction messages: drawn on their targets, not as items.
    pub reactions: usize,
    pub conversations: usize,
    /// Items in more than one conversation.
    pub items_in_several_conversations: usize,
    /// Items the view could not build at all. Must be 0.
    pub render_errors: usize,
    /// Items per label, every label of [`FEATURES`] included (0 when absent).
    pub features: BTreeMap<String, usize>,
    /// Problem label → count and the first GUIDs.
    pub problems: BTreeMap<String, Problem>,
    /// Counts that reconcile the totals above with `stats`.
    pub details: Details,
    /// Every total with the sum of its parts (see [`sums`]); each must hold.
    pub sums: Vec<Sum>,
}

/// Breakdowns that tie check-render's counts to the archive's own.
#[derive(Debug, Clone, Serialize, PartialEq, Eq, Default)]
pub struct Details {
    pub conversations: Conversations,
    pub attachments: Attachments,
    pub audio_messages: AudioMessages,
    pub reactions: Reactions,
    pub replies: Replies,
    pub edits: Edits,
    pub parts: Parts,
    pub reaction_badges: ReactionBadges,
    pub balloons: Balloons,
    pub effects: Effects,
    pub files: Files,
    pub media: Media,
}

/// The viewer's and gallery's photos and videos (decision 0015).
#[derive(Debug, Clone, Serialize, PartialEq, Eq, Default)]
pub struct Media {
    /// Attachment parts the gallery shows (`gallery = images + videos`),
    /// each item counted once.
    pub gallery: usize,
    pub images: usize,
    pub videos: usize,
    /// The same, counted in every conversation an item is in.
    pub in_conversations: usize,
    /// Entries the media lists of every conversation hold, read the way the
    /// app reads them; must equal `in_conversations`.
    pub listed: usize,
}

/// What the app loads for each drawn file (decision 0014). Counted per
/// attachment drawn in a bubble, per link preview and per sticker reaction.
#[derive(Debug, Clone, Serialize, PartialEq, Eq, Default)]
pub struct Files {
    /// Attachments drawn as parts (`drawn = with_urls + no_file`).
    pub drawn: usize,
    pub with_urls: usize,
    /// Missing, no path or not copied: drawn as a placeholder.
    pub no_file: usize,
    /// Of `with_urls`: a thumbnail to draw inline.
    pub thumb: usize,
    /// A full-size image to open (`view = view_preview + view_original`).
    pub view: usize,
    pub view_preview: usize,
    /// Opening it reads the original (an image browsers show as it is).
    pub view_original: usize,
    /// Something to play (`play = play_converted + play_original`).
    pub play: usize,
    pub play_converted: usize,
    /// Playing reads the original (a video or audio file used as it is).
    pub play_original: usize,
    /// Neither shown nor played: offered for download.
    pub download_only: usize,
    /// Of `thumb`: drawn moving from an animated copy (animated GIFs,
    /// decision 0016). Still GIFs keep their thumbnail.
    pub animated: usize,
    /// Originals the page may not show (documents, unknown types).
    pub not_inline: usize,
    /// Link previews (`balloon:url = with_image + image_missing + no_image`).
    /// `no_image_other_files` counts those of `no_image` whose message has
    /// attachments of another kind: images stored without a type iOS names.
    pub link_previews: ImageTally,
    /// Sticker reactions drawn (`= with_image + image_missing + no_image`).
    pub stickers: ImageTally,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq, Default)]
pub struct ImageTally {
    pub total: usize,
    /// An image file to draw.
    pub with_image: usize,
    /// An image attachment whose file is not here.
    pub image_missing: usize,
    /// No image attachment.
    pub no_image: usize,
    /// Of `no_image`: the message has attachments of another kind.
    pub no_image_other_files: usize,
}

impl ImageTally {
    fn add(&mut self, image: Option<&AttachmentView>) {
        self.total += 1;
        match image {
            Some(a) if a.urls.is_some() => self.with_image += 1,
            Some(_) => self.image_missing += 1,
            None => self.no_image += 1,
        }
    }
}

/// Link previews (`url`) and app balloons (`app`) by what their stored
/// payload gave the card. For each: `total = content + no_content`,
/// `no_content = no_payload + unreadable + empty + opaque`, and the kinds
/// sum to the total.
#[derive(Debug, Clone, Serialize, PartialEq, Eq, Default)]
pub struct Balloons {
    pub url: BalloonTally,
    pub app: BalloonTally,
    pub polls: Polls,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq, Default)]
pub struct BalloonTally {
    pub total: usize,
    /// A title, summary, site, caption, Check In or poll to show.
    pub content: usize,
    pub no_content: usize,
    /// No `payload_data` in the current version.
    pub no_payload: usize,
    /// A payload no parser could read (`problem:balloon_unreadable`).
    pub unreadable: usize,
    /// Read, with nothing in it to show.
    pub empty: usize,
    /// Handwriting and Digital Touch: not parsed in v1.
    pub opaque: usize,
    /// By card kind (`link`, `music`, `apple_pay`, `poll`, `app`, ...).
    pub by_kind: BTreeMap<String, usize>,
}

/// Polls (`app:poll` = `polls + updates`).
#[derive(Debug, Clone, Serialize, PartialEq, Eq, Default)]
pub struct Polls {
    pub polls: usize,
    /// Later messages that changed a poll's options.
    pub updates: usize,
    pub options: usize,
    /// Vote messages read into the tallies.
    pub vote_messages: usize,
    /// Votes standing after each voter's latest choice.
    pub votes: usize,
    /// Those votes by how their voter is named (`votes = voters_you +
    /// voters_sender + voters_payload`).
    pub voters_you: usize,
    pub voters_sender: usize,
    pub voters_payload: usize,
    /// Of `voters_sender`, those whose payload handle equals the sender's
    /// stored address.
    pub voter_handles_are_addresses: usize,
}

/// Messages sent with an effect, by name (`other` for one this version does
/// not name). `effect:bubble` and `effect:screen` equal their sums.
#[derive(Debug, Clone, Serialize, PartialEq, Eq, Default)]
pub struct Effects {
    pub bubble: BTreeMap<String, usize>,
    pub screen: BTreeMap<String, usize>,
}

/// Standing reactions as the UI draws them: whose they are against whose
/// message they sit on, and the badges they make. A badge is one per part
/// with reactions; it is blue when one of its reactions is mine and gray
/// otherwise, whoever sent the message.
///
/// `parts.reactions_drawn = mine_on_mine + mine_on_theirs + theirs_on_mine
/// + theirs_on_theirs`, and `badges = blue + gray`.
#[derive(Debug, Clone, Serialize, PartialEq, Eq, Default)]
pub struct ReactionBadges {
    pub mine_on_mine: usize,
    pub mine_on_theirs: usize,
    pub theirs_on_mine: usize,
    pub theirs_on_theirs: usize,
    pub badges: usize,
    pub blue: usize,
    pub gray: usize,
    /// Drawn reactions whose "from me" disagrees with their sender (from me
    /// with a sender, or from someone with none): the
    /// `problem:reaction_sender_mismatch` reactions. Expected 0.
    pub sender_mismatch: usize,
    /// The same test over every reaction row in the archive, drawn or not.
    pub sender_mismatch_rows: usize,
}

/// Items flagged edited (the `edited` label): `edited = with_history +
/// without_history`.
#[derive(Debug, Clone, Serialize, PartialEq, Eq, Default)]
pub struct Edits {
    pub edited: usize,
    /// With earlier versions from `message_edit` (the `edit_history` label).
    pub with_history: usize,
    /// Edited, but no version history was stored.
    pub without_history: usize,
    /// Edit-history rows on drawn items.
    pub versions: usize,
    /// Items with some parts unsent and the rest kept (`unsent_part`).
    pub unsent_part_items: usize,
}

/// Messages drawn as parts, and where their reactions land.
#[derive(Debug, Clone, Serialize, PartialEq, Eq, Default)]
pub struct Parts {
    /// Items of more than one shown part (the `parts` label).
    pub multi_part_items: usize,
    /// Reactions standing on items: `reactions_drawn = in_range +
    /// out_of_range`.
    pub reactions_drawn: usize,
    /// On the part they name.
    pub reactions_in_range: usize,
    /// Naming a part past the item's last: drawn on its last part.
    pub reactions_out_of_range: usize,
}

/// Chat rows and how many are listed.
#[derive(Debug, Clone, Serialize, PartialEq, Eq, Default)]
pub struct Conversations {
    /// Rows in `chat`.
    pub chats: usize,
    /// Chats with at least one item: the conversation list.
    pub listed: usize,
    /// Chats no message belongs to (not listed).
    pub no_messages: usize,
    /// Chats whose only messages are reactions (not listed).
    pub reactions_only: usize,
}

/// Every attachment record, one count per file (not per message).
#[derive(Debug, Clone, Serialize, PartialEq, Eq, Default)]
pub struct Attachments {
    /// Rows in `attachment`.
    pub records: usize,
    /// Records no message refers to (iOS leftovers, decision 0003).
    pub ownerless: usize,
    /// Records more than one message refers to.
    pub on_several_messages: usize,
    /// On items and shown, by file state.
    pub on_items_visible: BTreeMap<String, usize>,
    /// On items but hidden by iOS, by file state.
    pub on_items_hidden: BTreeMap<String, usize>,
    /// On reaction messages (stickers placed on a message), by file state.
    pub on_reactions: BTreeMap<String, usize>,
    /// `missing = 'not_in_backup'` on any message (stats' "missing files on
    /// live messages").
    pub missing_on_messages: usize,
    pub no_path_on_messages: usize,
    /// Attachment placeholders in item text with no record at all.
    pub unrecorded_placeholders: usize,
}

/// Messages flagged `is_audio_message`. Every part comes from the same
/// walk over the items, so:
///
/// - `total = drawn + unsent + not_messages + on_reactions`;
/// - `drawn = voice + other_media + hidden_only + no_record + no_attachment`,
///   which is the `audio_message` label's count;
/// - the `media:voice` label's count is `voice + voice_on_other_messages`.
#[derive(Debug, Clone, Serialize, PartialEq, Eq, Default)]
pub struct AudioMessages {
    pub total: usize,
    /// Items drawn as messages (the `audio_message` label).
    pub drawn: usize,
    /// Unsent: drawn as the unsent placeholder, without the label.
    pub unsent: usize,
    /// Items that are events or unknown item types.
    pub not_messages: usize,
    /// Reaction messages with the flag (drawn on their targets).
    pub on_reactions: usize,
    /// Drawn, with a visible voice attachment (media:voice).
    pub voice: usize,
    /// Drawn, whose visible attachments are another media kind, by the
    /// first one's kind.
    pub other_media: BTreeMap<String, usize>,
    /// Drawn, whose only attachments are hidden.
    pub hidden_only: usize,
    /// Drawn, with an attachment placeholder but no record (file:no_record).
    pub no_record: usize,
    /// Drawn, with neither.
    pub no_attachment: usize,
    /// Items with a visible voice attachment that are not flagged as voice
    /// messages (a recording sent as a file): also counted by media:voice.
    pub voice_on_other_messages: usize,
}

/// Reaction rows. Every row is an add, a removal or of an unknown kind
/// (`rows = adds + removals + unknown_kind`), and sits either on a target in
/// the archive or on one that is not (`on_targets` + `target_missing`, each
/// folded per target as the view does).
#[derive(Debug, Clone, Serialize, PartialEq, Eq, Default)]
pub struct Reactions {
    /// Rows in `reaction`.
    pub rows: usize,
    pub adds: usize,
    pub removals: usize,
    pub unknown_kind: usize,
    /// On targets in the archive.
    pub on_targets: ReactionTally,
    /// On targets not in the archive (hidden); its rows are the
    /// `problem:reaction_target_missing` count.
    pub target_missing: ReactionTally,
}

/// Messages with `reply_to_guid` (stats' `replies`).
#[derive(Debug, Clone, Serialize, PartialEq, Eq, Default)]
pub struct Replies {
    pub with_reply_to: usize,
    /// Items drawn as replies (the `reply` label).
    pub on_items: usize,
    /// Reactions inside a thread: drawn on their target, not as replies.
    pub on_reactions: usize,
    /// `reply_to_guid` equal to the message's own GUID (thread originators).
    pub self_reference: usize,
    /// Items drawn with the original quoted (the `reply:quote` label).
    pub quoted: usize,
    /// Items whose original is not in the archive.
    pub target_missing: usize,
    /// Distinct originals not in the archive.
    pub target_missing_distinct: usize,
    /// Of those, originals a reaction also points at.
    pub target_missing_also_reacted_to: usize,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq, Default)]
pub struct Problem {
    pub count: usize,
    pub guids: Vec<String>,
}

/// Options for a run.
#[derive(Debug, Clone, Copy)]
pub struct Options {
    /// GUIDs listed per problem (`usize::MAX` for all).
    pub guids: usize,
}

impl Default for Options {
    fn default() -> Self {
        Self { guids: 20 }
    }
}

/// Every item, in each conversation's order, then the unfiled ones, with the
/// conversation it was drawn in (`None` for unfiled). Each item is visited
/// once per conversation it is in.
pub fn for_each_item(
    db: &Connection,
    mut f: impl FnMut(Option<i64>, &Item) -> Result<()>,
) -> Result<Timeline> {
    let timeline = Timeline::build(db)?;
    for (chat, ids) in &timeline.chats {
        for item in load(db, ids)? {
            f(Some(*chat), &item)?;
        }
    }
    for item in load(db, &timeline.unfiled)? {
        f(None, &item)?;
    }
    Ok(timeline)
}

/// Runs the check over the whole archive.
pub fn run(db: &Connection, opts: Options) -> Result<Report> {
    let mut features: BTreeMap<String, usize> =
        FEATURES.iter().map(|(l, _)| ((*l).to_owned(), 0)).collect();
    let mut problems: BTreeMap<String, Problem> = BTreeMap::new();
    let mut seen: HashSet<i64> = HashSet::new();
    let mut several = 0usize;
    let mut add_problem = |name: &str, guid: &str| {
        let p = problems.entry(name.to_owned()).or_default();
        p.count += 1;
        if p.guids.len() < opts.guids {
            p.guids.push(guid.to_owned());
        }
    };
    let mut unfiled = Vec::new();
    let mut details = Details::default();
    let mut missing_targets: HashSet<String> = HashSet::new();

    let timeline = for_each_item(db, |chat, item| {
        let gallery = media::entries_of(0, item);
        details.media.in_conversations += gallery.len();
        if !seen.insert(item.id) {
            several += 1;
            return Ok(());
        }
        if chat.is_none() {
            unfiled.push(item.guid.clone());
        }
        let has = |l: &str| item.features.contains(&l);
        for m in &gallery {
            details.media.gallery += 1;
            if m.media == "video" {
                details.media.videos += 1;
            } else {
                details.media.images += 1;
            }
        }
        if has("edited") {
            let e = &mut details.edits;
            e.edited += 1;
            if item.history.is_empty() {
                e.without_history += 1;
            } else {
                e.with_history += 1;
                e.versions += item.history.iter().map(|h| h.versions.len()).sum::<usize>();
            }
        }
        if !item.unsent_parts.is_empty() {
            details.edits.unsent_part_items += 1;
        }
        if let Body::Message {
            card: Some(c),
            balloon,
            ..
        } = &item.body
        {
            let bl = &mut details.balloons;
            let t = if *balloon == Some("url") {
                &mut bl.url
            } else {
                &mut bl.app
            };
            t.total += 1;
            *t.by_kind.entry(c.kind.to_owned()).or_default() += 1;
            match c.read {
                "content" => t.content += 1,
                r => {
                    t.no_content += 1;
                    match r {
                        "no_payload" => t.no_payload += 1,
                        "unreadable" => t.unreadable += 1,
                        "opaque" => t.opaque += 1,
                        _ => t.empty += 1,
                    }
                }
            }
            if let Some(p) = &c.poll {
                let pl = &mut bl.polls;
                if p.update {
                    pl.updates += 1;
                } else {
                    pl.polls += 1;
                    pl.vote_messages += p.vote_messages;
                    pl.votes += p.options.iter().map(|o| o.votes).sum::<usize>();
                    for v in p.options.iter().flat_map(|o| &o.voters) {
                        match v.source {
                            "you" => pl.voters_you += 1,
                            "sender" => pl.voters_sender += 1,
                            _ => pl.voters_payload += 1,
                        }
                        pl.voter_handles_are_addresses += usize::from(v.handle_is_address);
                    }
                }
                pl.options += p.options.len();
            }
        }
        if let (Some(e), Some(name)) = (&item.effect, item.effect_name) {
            let fx = &mut details.effects;
            let map = if e.starts_with("com.apple.MobileSMS.expressivesend.") {
                &mut fx.bubble
            } else {
                &mut fx.screen
            };
            *map.entry(name.to_owned()).or_default() += 1;
        }
        details.parts.multi_part_items += usize::from(has("parts"));
        let numbered = match &item.body {
            Body::Message { parts, .. } => parts.len(),
            _ => 1,
        };
        let rb = &mut details.reaction_badges;
        let mut badges: BTreeMap<i64, bool> = BTreeMap::new();
        for r in &item.reactions {
            match (r.from_me, item.from_me) {
                (true, true) => rb.mine_on_mine += 1,
                (true, false) => rb.mine_on_theirs += 1,
                (false, true) => rb.theirs_on_mine += 1,
                (false, false) => rb.theirs_on_theirs += 1,
            }
            rb.sender_mismatch += usize::from(sender_mismatch(r));
            // As the UI does: a part past the last goes on the last.
            let on = if usize::try_from(r.part).is_ok_and(|p| p < numbered) {
                r.part
            } else {
                i64::try_from(numbered.saturating_sub(1)).unwrap_or(0)
            };
            *badges.entry(on).or_default() |= r.from_me;
        }
        rb.badges += badges.len();
        rb.blue += badges.values().filter(|&&mine| mine).count();
        rb.gray += badges.values().filter(|&&mine| !mine).count();
        for r in item.reactions.iter().filter(|r| r.kind == "sticker") {
            details.files.stickers.add(r.sticker.as_ref());
        }
        if let Body::Message {
            attachments,
            parts,
            card,
            balloon,
            ..
        } = &item.body
        {
            let fl = &mut details.files;
            if *balloon == Some("url") {
                let image = card.as_ref().and_then(|c| c.image.as_ref());
                let files = card.as_ref().map_or(0, |c| c.files);
                fl.link_previews.add(image);
                fl.link_previews.no_image_other_files += usize::from(image.is_none() && files > 0);
            }
            for p in parts {
                let Part::Attachment { index } = p else {
                    continue;
                };
                let Some(a) = attachments.get(*index) else {
                    continue;
                };
                fl.drawn += 1;
                let Some(u) = &a.urls else {
                    fl.no_file += 1;
                    continue;
                };
                fl.with_urls += 1;
                fl.thumb += usize::from(u.thumb.is_some());
                fl.animated += usize::from(u.anim.is_some());
                fl.not_inline += usize::from(!u.inline);
                match &u.view {
                    Some(v) if *v == u.original => fl.view_original += 1,
                    Some(_) => fl.view_preview += 1,
                    None => {}
                }
                match &u.play {
                    Some(v) if *v == u.original => fl.play_original += 1,
                    Some(_) => fl.play_converted += 1,
                    None => {}
                }
                fl.view += usize::from(u.view.is_some());
                fl.play += usize::from(u.play.is_some());
                fl.download_only += usize::from(u.view.is_none() && u.play.is_none());
            }
        }
        let pt = &mut details.parts;
        for r in &item.reactions {
            pt.reactions_drawn += 1;
            if usize::try_from(r.part).is_ok_and(|p| p < numbered) {
                pt.reactions_in_range += 1;
            } else {
                pt.reactions_out_of_range += 1;
            }
        }
        if has("reply:quote") {
            details.replies.quoted += 1;
        }
        if has("reply") {
            details.replies.on_items += 1;
            if has("problem:reply_target_missing")
                && let Some(t) = &item.reply_to
            {
                details.replies.target_missing += 1;
                missing_targets.insert(t.clone());
            }
        }
        let a = &mut details.audio_messages;
        match &item.body {
            Body::Message {
                attachments,
                unrecorded_attachments,
                audio_message,
                ..
            } => {
                details.attachments.unrecorded_placeholders += unrecorded_attachments;
                let voice = attachments.iter().any(|x| x.media == "voice");
                if *audio_message {
                    a.drawn += 1;
                    if voice {
                        a.voice += 1;
                    } else if let Some(x) = attachments.first() {
                        *a.other_media.entry(x.media.to_owned()).or_default() += 1;
                    } else if has("file:hidden") {
                        a.hidden_only += 1;
                    } else if *unrecorded_attachments > 0 {
                        a.no_record += 1;
                    } else {
                        a.no_attachment += 1;
                    }
                } else if voice {
                    a.voice_on_other_messages += 1;
                }
            }
            Body::Unsent { audio_message } => a.unsent += usize::from(*audio_message),
            Body::Event { .. } | Body::Unknown { .. } => {
                a.not_messages += usize::from(item_is_audio(db, item.id)?);
            }
        }
        for l in &item.features {
            *features.entry((*l).to_owned()).or_default() += 1;
            if l.starts_with("problem:") {
                add_problem(l, &item.guid);
            }
        }
        Ok(())
    })?;
    for guid in &unfiled {
        *features.entry("problem:orphan".into()).or_default() += 1;
        add_problem("problem:orphan", guid);
    }

    // Reactions whose target is not in the archive: hidden in the UI.
    let mut stmt = db.prepare(
        "SELECT m.guid FROM reaction r JOIN message m ON m.id = r.message_id
         WHERE NOT EXISTS (SELECT 1 FROM message t WHERE t.guid = r.target_guid)
         ORDER BY m.sent_at, m.id",
    )?;
    let orphaned: Vec<String> = stmt
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    for guid in &orphaned {
        *features
            .entry("problem:reaction_target_missing".into())
            .or_default() += 1;
        add_problem("problem:reaction_target_missing", guid);
    }

    let count = |sql: &str| {
        db.query_row(sql, [], |r| r.get::<_, i64>(0))
            .map(|n| n as usize)
    };

    // Conversations.
    let c = &mut details.conversations;
    c.chats = count("SELECT COUNT(*) FROM chat")?;
    c.listed = timeline.chats.len();
    c.no_messages = count(
        "SELECT COUNT(*) FROM chat c WHERE NOT EXISTS (SELECT 1 FROM message_chat mc WHERE mc.chat_id = c.id)",
    )?;
    c.reactions_only = c.chats - c.listed - c.no_messages;

    // Attachments, one per record.
    let a = &mut details.attachments;
    a.records = count("SELECT COUNT(*) FROM attachment")?;
    a.ownerless = count(
        "SELECT COUNT(*) FROM attachment a WHERE NOT EXISTS (SELECT 1 FROM message_attachment ma WHERE ma.attachment_id = a.id)",
    )?;
    let mut stmt = db.prepare(
        "SELECT a.missing, a.sha256, a.hide_attachment,
                (SELECT group_concat(d.status) FROM derivative d WHERE d.sha256 = a.sha256),
                COUNT(*),
                MIN(EXISTS (SELECT 1 FROM reaction r WHERE r.message_id = ma.message_id))
         FROM attachment a JOIN message_attachment ma ON ma.attachment_id = a.id
         GROUP BY a.id",
    )?;
    let mut q = stmt.query([])?;
    while let Some(r) = q.next()? {
        let missing: Option<String> = r.get(0)?;
        let sha256: Option<String> = r.get(1)?;
        let hidden: bool = r.get(2)?;
        let derivs: Vec<String> = r
            .get::<_, Option<String>>(3)?
            .map(|s| s.split(',').map(str::to_owned).collect())
            .unwrap_or_default();
        let owners: i64 = r.get(4)?;
        let only_reactions: bool = r.get(5)?;
        let state = file_state(missing.as_deref(), sha256.as_deref(), &derivs).to_owned();
        a.on_several_messages += usize::from(owners > 1);
        a.missing_on_messages += usize::from(missing.as_deref() == Some("not_in_backup"));
        a.no_path_on_messages += usize::from(missing.as_deref() == Some("no_path"));
        let map = if only_reactions {
            &mut a.on_reactions
        } else if hidden {
            &mut a.on_items_hidden
        } else {
            &mut a.on_items_visible
        };
        *map.entry(state).or_default() += 1;
    }
    drop(q);
    drop(stmt);

    // Audio messages: the archive's own total, and those that are reactions.
    details.audio_messages.total =
        count("SELECT COUNT(*) FROM message WHERE is_audio_message = 1")?;
    details.audio_messages.on_reactions = count(
        "SELECT COUNT(*) FROM message m JOIN reaction r ON r.message_id = m.id
         WHERE m.is_audio_message = 1",
    )?;

    // Reactions, folded per target as the view does.
    let rx = &mut details.reactions;
    let mut reacted_missing: HashSet<String> = HashSet::new();
    for (target, exists, raw) in all_reactions(db)? {
        rx.rows += raw.len();
        let tally = standing_reactions(raw).1;
        rx.adds += tally.adds;
        rx.removals += tally.removals;
        rx.unknown_kind += tally.unknown_kind;
        if exists {
            rx.on_targets += tally;
        } else {
            rx.target_missing += tally;
            reacted_missing.insert(target);
        }
    }

    // Reaction rows whose "from me" disagrees with their sender, drawn or
    // not; a sender is a handle row with an address, as the view reads it.
    details.reaction_badges.sender_mismatch_rows = count(
        "SELECT COUNT(*) FROM reaction r
         JOIN message m ON m.id = r.message_id
         LEFT JOIN handle h ON h.id = m.sender_handle_id
         WHERE (m.is_from_me != 0) = (h.address IS NOT NULL)",
    )?;

    // Each conversation's media list, as the viewer and gallery read it.
    for ids in timeline
        .chats
        .values()
        .chain(std::iter::once(&timeline.unfiled))
    {
        if !ids.is_empty() {
            details.media.listed += media::list(db, ids)?.len();
        }
    }

    // Replies.
    let rp = &mut details.replies;
    rp.with_reply_to = count("SELECT COUNT(*) FROM message WHERE reply_to_guid IS NOT NULL")?;
    rp.on_reactions = count(
        "SELECT COUNT(*) FROM message m JOIN reaction r ON r.message_id = m.id WHERE m.reply_to_guid IS NOT NULL",
    )?;
    rp.self_reference = count(
        "SELECT COUNT(*) FROM message m WHERE m.reply_to_guid = m.guid
         AND NOT EXISTS (SELECT 1 FROM reaction r WHERE r.message_id = m.id)",
    )?;
    rp.target_missing_distinct = missing_targets.len();
    rp.target_missing_also_reacted_to = missing_targets
        .iter()
        .filter(|t| reacted_missing.contains(*t))
        .count();
    let messages = count("SELECT COUNT(*) FROM message")?;
    let reactions = count("SELECT COUNT(*) FROM reaction")?;
    let items = seen.len();
    // Every message is either an item or a reaction; anything else could
    // not be built.
    let render_errors = messages.saturating_sub(items + reactions);
    let mut report = Report {
        messages,
        items,
        reactions,
        conversations: timeline.chats.len(),
        items_in_several_conversations: several,
        render_errors,
        features,
        problems,
        details,
        sums: Vec::new(),
    };
    report.sums = sums(&report);
    Ok(report)
}

/// One identity the report must satisfy: a name, the total, and the sum of
/// its parts.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Sum {
    pub name: &'static str,
    pub total: usize,
    pub parts: usize,
    /// `total == parts`.
    pub holds: bool,
}

impl Sum {
    fn new(name: &'static str, total: usize, parts: usize) -> Self {
        Self {
            name,
            total,
            parts,
            holds: total == parts,
        }
    }
}

fn no_content(t: &BalloonTally) -> usize {
    t.no_payload + t.unreadable + t.empty + t.opaque
}

/// Every way the report's counts must add up. `render` prints them and the
/// demo test asserts them, so a gap shows on a real run as a line marked
/// "DIFFERS" instead of a sum someone has to work out by hand.
pub fn sums(r: &Report) -> Vec<Sum> {
    let d = &r.details;
    let feature = |l: &str| r.features.get(l).copied().unwrap_or(0);
    let problem = |l: &str| r.problems.get(l).map_or(0, |p| p.count);
    let c = &d.conversations;
    let a = &d.attachments;
    let per_state = |m: &BTreeMap<String, usize>| m.values().sum::<usize>();
    let missing = |m: &BTreeMap<String, usize>| m.get("missing").copied().unwrap_or(0);
    let au = &d.audio_messages;
    let rx = &d.reactions;
    let rows = |t: &ReactionTally| t.adds + t.removals + t.unknown_kind;
    let rp = &d.replies;
    vec![
        Sum::new(
            "messages = items + reactions + render errors",
            r.messages,
            r.items + r.reactions + r.render_errors,
        ),
        Sum::new(
            "conversations.chats = listed + no_messages + reactions_only",
            c.chats,
            c.listed + c.no_messages + c.reactions_only,
        ),
        Sum::new(
            "attachments.records = ownerless + visible + hidden + on reactions",
            a.records,
            a.ownerless
                + per_state(&a.on_items_visible)
                + per_state(&a.on_items_hidden)
                + per_state(&a.on_reactions),
        ),
        Sum::new(
            "attachments.missing_on_messages = missing visible + hidden + on reactions",
            a.missing_on_messages,
            missing(&a.on_items_visible) + missing(&a.on_items_hidden) + missing(&a.on_reactions),
        ),
        Sum::new(
            "audio_messages.total = drawn + unsent + not_messages + on_reactions",
            au.total,
            au.drawn + au.unsent + au.not_messages + au.on_reactions,
        ),
        Sum::new(
            "audio_message label = audio_messages.drawn",
            feature("audio_message"),
            au.drawn,
        ),
        Sum::new(
            "audio_messages.drawn = voice + other_media + hidden_only + no_record + no_attachment",
            au.drawn,
            au.voice
                + au.other_media.values().sum::<usize>()
                + au.hidden_only
                + au.no_record
                + au.no_attachment,
        ),
        Sum::new(
            "media:voice label = audio_messages.voice + voice_on_other_messages",
            feature("media:voice"),
            au.voice + au.voice_on_other_messages,
        ),
        Sum::new(
            "reactions (messages) = reactions.rows",
            r.reactions,
            rx.rows,
        ),
        Sum::new(
            "reactions.rows = adds + removals + unknown_kind",
            rx.rows,
            rx.adds + rx.removals + rx.unknown_kind,
        ),
        Sum::new(
            "reactions.rows = on_targets rows + target_missing rows",
            rx.rows,
            rows(&rx.on_targets) + rows(&rx.target_missing),
        ),
        Sum::new(
            "problem:reaction_target_missing = reactions.target_missing rows",
            problem("problem:reaction_target_missing"),
            rows(&rx.target_missing),
        ),
        Sum::new(
            "replies.with_reply_to = on_items + on_reactions + self_reference",
            rp.with_reply_to,
            rp.on_items + rp.on_reactions + rp.self_reference,
        ),
        Sum::new(
            "reply label = reply:quote + problem:reply_target_missing",
            feature("reply"),
            feature("reply:quote") + feature("problem:reply_target_missing"),
        ),
        Sum::new(
            "replies.on_items = quoted + target_missing",
            rp.on_items,
            rp.quoted + rp.target_missing,
        ),
        Sum::new(
            "edited label = edits.with_history + without_history",
            feature("edited"),
            d.edits.with_history + d.edits.without_history,
        ),
        Sum::new(
            "edit_history label = edits.with_history",
            feature("edit_history"),
            d.edits.with_history,
        ),
        Sum::new(
            "parts.reactions_drawn = in_range + out_of_range",
            d.parts.reactions_drawn,
            d.parts.reactions_in_range + d.parts.reactions_out_of_range,
        ),
        Sum::new(
            "parts.reactions_drawn = mine/theirs on mine/theirs",
            d.parts.reactions_drawn,
            d.reaction_badges.mine_on_mine
                + d.reaction_badges.mine_on_theirs
                + d.reaction_badges.theirs_on_mine
                + d.reaction_badges.theirs_on_theirs,
        ),
        Sum::new(
            "reaction_badges.badges = blue + gray",
            d.reaction_badges.badges,
            d.reaction_badges.blue + d.reaction_badges.gray,
        ),
        Sum::new(
            "balloon:url = balloons.url.total",
            feature("balloon:url"),
            d.balloons.url.total,
        ),
        Sum::new(
            "balloon:app = balloons.app.total",
            feature("balloon:app"),
            d.balloons.app.total,
        ),
        Sum::new(
            "balloons.url.total = content + no_content",
            d.balloons.url.total,
            d.balloons.url.content + d.balloons.url.no_content,
        ),
        Sum::new(
            "balloons.app.total = content + no_content",
            d.balloons.app.total,
            d.balloons.app.content + d.balloons.app.no_content,
        ),
        Sum::new(
            "link_preview:content = balloons.url.content",
            feature("link_preview:content"),
            d.balloons.url.content,
        ),
        Sum::new(
            "link_preview:url_only = balloons.url.no_content",
            feature("link_preview:url_only"),
            d.balloons.url.no_content,
        ),
        Sum::new(
            "app:content = balloons.app.content",
            feature("app:content"),
            d.balloons.app.content,
        ),
        Sum::new(
            "app:no_content = balloons.app.no_content",
            feature("app:no_content"),
            d.balloons.app.no_content,
        ),
        Sum::new(
            "balloons.url.no_content = no_payload + unreadable + empty + opaque",
            d.balloons.url.no_content,
            no_content(&d.balloons.url),
        ),
        Sum::new(
            "balloons.app.no_content = no_payload + unreadable + empty + opaque",
            d.balloons.app.no_content,
            no_content(&d.balloons.app),
        ),
        Sum::new(
            "balloons.url.total = its kinds",
            d.balloons.url.total,
            d.balloons.url.by_kind.values().sum(),
        ),
        Sum::new(
            "balloons.app.total = its kinds",
            d.balloons.app.total,
            d.balloons.app.by_kind.values().sum(),
        ),
        Sum::new(
            "problem:balloon_unreadable = url.unreadable + app.unreadable",
            problem("problem:balloon_unreadable"),
            d.balloons.url.unreadable + d.balloons.app.unreadable,
        ),
        Sum::new(
            "files.drawn = with_urls + no_file",
            d.files.drawn,
            d.files.with_urls + d.files.no_file,
        ),
        Sum::new(
            "files.with_urls = view + play + download_only",
            d.files.with_urls,
            d.files.view + d.files.play + d.files.download_only,
        ),
        Sum::new(
            "files.view = view_preview + view_original",
            d.files.view,
            d.files.view_preview + d.files.view_original,
        ),
        Sum::new(
            "files.play = play_converted + play_original",
            d.files.play,
            d.files.play_converted + d.files.play_original,
        ),
        Sum::new(
            "balloon:url = files.link_previews by image",
            feature("balloon:url"),
            d.files.link_previews.with_image
                + d.files.link_previews.image_missing
                + d.files.link_previews.no_image,
        ),
        Sum::new(
            "files.stickers = with_image + image_missing + no_image",
            d.files.stickers.total,
            d.files.stickers.with_image
                + d.files.stickers.image_missing
                + d.files.stickers.no_image,
        ),
        Sum::new(
            "media.gallery = images + videos",
            d.media.gallery,
            d.media.images + d.media.videos,
        ),
        Sum::new(
            "media.listed = in_conversations",
            d.media.listed,
            d.media.in_conversations,
        ),
        Sum::new(
            "polls.votes = voters_you + voters_sender + voters_payload",
            d.balloons.polls.votes,
            d.balloons.polls.voters_you
                + d.balloons.polls.voters_sender
                + d.balloons.polls.voters_payload,
        ),
        Sum::new(
            "app:poll = balloons.polls.polls + updates",
            feature("app:poll"),
            d.balloons.polls.polls + d.balloons.polls.updates,
        ),
        Sum::new(
            "effect:bubble = effects.bubble by name",
            feature("effect:bubble"),
            d.effects.bubble.values().sum(),
        ),
        Sum::new(
            "effect:screen = effects.screen by name",
            feature("effect:screen"),
            d.effects.screen.values().sum(),
        ),
        Sum::new(
            "problem:empty = its four reasons",
            feature("problem:empty"),
            [
                "problem:empty:no_body",
                "problem:empty:body_undecoded",
                "problem:empty:blank_text",
                "problem:empty:only_hidden_attachments",
            ]
            .iter()
            .map(|l| feature(l))
            .sum(),
        ),
    ]
}

/// The report as an aligned table.
pub fn render(r: &Report) -> String {
    use std::fmt::Write as _;
    let n = |v: usize| crate::stats::thousands(v as u64);
    let mut out = String::new();
    let _ = writeln!(
        out,
        "Render check (counts and GUIDs only; no message content)"
    );
    for (label, v) in [
        ("messages", r.messages),
        ("items drawn", r.items),
        ("reactions (on their messages)", r.reactions),
        ("conversations", r.conversations),
        (
            "items in several conversations",
            r.items_in_several_conversations,
        ),
        ("render errors", r.render_errors),
    ] {
        let _ = writeln!(out, "  {label:<34}{:>12}", n(v));
    }
    let _ = writeln!(out, "\nItems per kind and state");
    for (label, desc) in FEATURES {
        if label.starts_with("problem:") {
            continue;
        }
        let v = r.features.get(*label).copied().unwrap_or(0);
        let _ = writeln!(out, "  {label:<28}{:>12}  {desc}", n(v));
    }
    let _ = writeln!(out, "\nProblems");
    for (label, desc) in FEATURES.iter().filter(|(l, _)| l.starts_with("problem:")) {
        let p = r.problems.get(*label).cloned().unwrap_or_default();
        let _ = writeln!(out, "  {label:<40}{:>9}  {desc}", n(p.count));
        for g in &p.guids {
            let _ = writeln!(out, "      {g}");
        }
        if p.count > p.guids.len() {
            let _ = writeln!(
                out,
                "      … {} more (--guids N or --all-guids)",
                n(p.count - p.guids.len())
            );
        }
    }
    let _ = writeln!(out, "\nDetails (reconciling with `stats`)");
    if let Ok(v) = serde_json::to_value(&r.details) {
        flatten(&mut out, "", &v);
    }
    let _ = writeln!(out, "\nSums (each total = the sum of its parts)");
    for s in &r.sums {
        let mark = if s.holds { "ok" } else { "DIFFERS" };
        let _ = writeln!(
            out,
            "  {:<88}{:>9} = {:>9}  {mark}",
            s.name,
            n(s.total),
            n(s.parts)
        );
    }
    out
}

/// Whether a message is flagged `is_audio_message` (events and unknown
/// items do not carry the flag in their view).
fn item_is_audio(db: &Connection, id: i64) -> Result<bool> {
    Ok(db.query_row(
        "SELECT is_audio_message FROM message WHERE id = ?1",
        [id],
        |r| r.get(0),
    )?)
}

/// Writes every number in `v` as `  path.to.key   value`.
fn flatten(out: &mut String, prefix: &str, v: &serde_json::Value) {
    use std::fmt::Write as _;
    match v {
        serde_json::Value::Object(map) => {
            for (k, v) in map {
                let p = if prefix.is_empty() {
                    k.clone()
                } else {
                    format!("{prefix}.{k}")
                };
                flatten(out, &p, v);
            }
        }
        serde_json::Value::Number(n) => {
            let n = n
                .as_u64()
                .map_or_else(|| n.to_string(), crate::stats::thousands);
            let _ = writeln!(out, "  {prefix:<52}{n:>12}");
        }
        _ => {}
    }
}

//! The demo archive covers every kind and state the view knows (decision
//! 0010): its "All message kinds" conversations hold one example of each,
//! after a label message naming it, and check-render reports only counts and
//! GUIDs.

mod common;

use std::collections::{BTreeSet, HashMap};

use fixture_gen::{Variant, generate_variant, scenario};
use imessage_ap::{
    archive, attachments, derive,
    dirs::Dirs,
    ingest,
    view::{self, FEATURES, OUTSIDE_CHATS, PENDING, TRANSIENT, check},
};
use rusqlite::Connection;

const KINDS_CHATS: [&str; 2] = ["All message kinds", "All message kinds (group)"];

fn demo_archive(tmp: &tempfile::TempDir) -> Dirs {
    let backup = tmp.path().join("backup");
    generate_variant(&backup, Variant::Demo { large: false }).unwrap();
    let dirs = Dirs::under(&tmp.path().join("data"));
    ingest::run(&backup, &dirs).unwrap();
    attachments::run(&backup, &dirs, &attachments::Options::default()).unwrap();
    derive::run(&dirs, &derive::Options::default()).unwrap();
    dirs
}

/// The label a "▶ <label>: …" message names.
fn named_label(item: &view::Item) -> Option<String> {
    match &item.body {
        view::Body::Message { text: Some(t), .. } if item.from_me => t
            .strip_prefix("▶ ")
            .and_then(|r| r.split_once(": "))
            .map(|(l, _)| l.to_owned()),
        _ => None,
    }
}

#[test]
fn every_kind_has_an_example_after_its_label() {
    let tmp = tempfile::tempdir().unwrap();
    let dirs = demo_archive(&tmp);
    let db = archive::open_read_only(&dirs).unwrap();
    let chats: HashMap<i64, String> = db
        .prepare("SELECT id, display_name FROM chat WHERE display_name IN (?1, ?2)")
        .unwrap()
        .query_map(KINDS_CHATS, |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(chats.len(), 2);

    let timeline = view::Timeline::build(&db).unwrap();
    let known: BTreeSet<&str> = FEATURES.iter().map(|(l, _)| *l).collect();
    let mut in_chats: BTreeSet<&'static str> = BTreeSet::new();
    let mut labels_seen = 0;
    for (chat, name) in &chats {
        let items = view::load(&db, &timeline.chats[chat]).unwrap();
        for (i, item) in items.iter().enumerate() {
            in_chats.extend(item.features.iter().copied());
            if let Some(label) = named_label(item) {
                labels_seen += 1;
                assert!(
                    known.contains(label.as_str()),
                    "{name}: label {label:?} is not in FEATURES"
                );
                let next = items
                    .get(i + 1)
                    .unwrap_or_else(|| panic!("{name}: nothing after {label}"));
                assert!(
                    next.features.iter().any(|f| *f == label),
                    "{name}: the item after the {label:?} label has {:?}",
                    next.features
                );
            }
        }
    }
    assert!(labels_seen > 40, "{labels_seen}");

    let report = check::run(&db, check::Options::default()).unwrap();
    assert_eq!(report.render_errors, 0);
    let missing: Vec<&str> = FEATURES
        .iter()
        .map(|(l, _)| *l)
        .filter(|l| !TRANSIENT.contains(l))
        .filter(|l| {
            if OUTSIDE_CHATS.contains(l) {
                report.features[*l] == 0
            } else {
                !in_chats.contains(l)
            }
        })
        .collect();
    assert!(
        missing.is_empty(),
        "kinds with no example in the demo's \"All message kinds\" chats: {missing:?}. \
         Add one to fixtures/generator/src/scenario/demo.rs, or (for a kind not built yet) \
         list it in view::PENDING instead of FEATURES."
    );
    // Pending kinds are not produced yet.
    for (p, _) in PENDING {
        assert!(!report.features.contains_key(*p), "{p}");
    }
}

#[test]
fn check_render_prints_counts_and_guids_only() {
    let tmp = tempfile::tempdir().unwrap();
    let dirs = demo_archive(&tmp);
    let db = archive::open_read_only(&dirs).unwrap();
    let report = check::run(&db, check::Options { guids: usize::MAX }).unwrap();
    let table = check::render(&report);
    let json = serde_json::to_string(&report).unwrap();

    let s = scenario::build_demo(false);
    let mut words: BTreeSet<String> = BTreeSet::new();
    for m in &s.messages {
        for t in m.text.iter().chain(&m.subject) {
            let t = t.replace('\u{FFFC}', "");
            if t.trim().chars().count() >= 6 {
                words.insert(t.trim().to_owned());
            }
        }
    }
    for h in &s.handles {
        words.insert(h.id.to_owned());
    }
    for c in &s.contacts {
        words.extend(c.first.iter().chain(&c.last).map(|n| (*n).to_owned()));
    }
    for a in &s.attachments {
        words.insert(a.transfer_name.clone());
    }
    for w in &words {
        assert!(!table.contains(w.as_str()), "table shows {w:?}");
        assert!(!json.contains(w.as_str()), "JSON shows {w:?}");
    }

    // Counts that must match the archive.
    let conn = Connection::open(dirs.archive_db()).unwrap();
    assert_eq!(
        report.messages,
        common::count(&conn, "SELECT COUNT(*) FROM message")
    );
    assert_eq!(report.items + report.reactions, report.messages);
    assert_eq!(report.problems["problem:orphan"].count, 1);

    // The details add up to the archive's own totals, and the demo holds an
    // example of each part.
    let d = &report.details;
    let r = &d.replies;
    assert_eq!(
        r.on_items + r.on_reactions + r.self_reference,
        r.with_reply_to
    );
    assert_eq!(
        r.with_reply_to,
        common::count(
            &conn,
            "SELECT COUNT(*) FROM message WHERE reply_to_guid IS NOT NULL"
        )
    );
    assert!(r.on_reactions >= 1 && r.target_missing >= 1);
    let c = &d.conversations;
    assert_eq!(c.listed + c.no_messages + c.reactions_only, c.chats);
    assert_eq!(c.listed, report.conversations);
    assert!(c.no_messages >= 1 && c.reactions_only >= 1);
    let a = &d.attachments;
    let per_file: usize = [&a.on_items_visible, &a.on_items_hidden, &a.on_reactions]
        .iter()
        .flat_map(|m| m.values())
        .sum();
    assert_eq!(a.ownerless + per_file, a.records);
    assert_eq!(
        a.missing_on_messages,
        [&a.on_items_visible, &a.on_items_hidden, &a.on_reactions]
            .iter()
            .filter_map(|m| m.get("missing"))
            .sum::<usize>()
    );
    assert!(a.unrecorded_placeholders >= 2);
    let au = &d.audio_messages;
    let other: usize = au.other_media.values().sum();
    assert_eq!(
        au.total,
        common::count(
            &conn,
            "SELECT COUNT(*) FROM message WHERE is_audio_message = 1"
        )
    );
    // An example of each part: a voice message, one stored as M4A, one with
    // no file record, an unsent one, and a recording sent as a plain file.
    assert!(au.voice >= 1 && other >= 1 && au.no_record >= 1);
    assert!(au.unsent >= 1 && au.voice_on_other_messages >= 1);
    let rx = &d.reactions;
    assert_eq!(
        rx.rows,
        common::count(&conn, "SELECT COUNT(*) FROM reaction")
    );
    assert!(
        rx.on_targets.removals_matched >= 1
            && rx.on_targets.removals_without_add >= 1
            && rx.on_targets.removals_other_kind >= 1
    );
    // The reactions whose target is missing: one add and one removal, both
    // counted among the adds and removals.
    assert_eq!((rx.target_missing.adds, rx.target_missing.removals), (1, 1));
    assert_eq!(report.problems["problem:reaction_target_missing"].count, 2);

    // Badge colours: the group chat has a badge of each side, and one
    // reaction stored with no sender that is not from me.
    let rb = &report.details.reaction_badges;
    assert!(
        rb.mine_on_mine + rb.theirs_on_mine >= 2
            && rb.mine_on_theirs >= 1
            && rb.theirs_on_theirs >= 2,
        "{rb:?}"
    );
    assert!(rb.blue >= 1 && rb.gray >= 2, "{rb:?}");
    assert_eq!((rb.sender_mismatch, rb.sender_mismatch_rows), (1, 1));
    assert_eq!(report.problems["problem:reaction_sender_mismatch"].count, 1);

    // Link previews and app balloons, by what their payload gave.
    let bl = &report.details.balloons;
    for kind in ["link", "music", "place"] {
        assert!(
            bl.url.by_kind.get(kind).copied().unwrap_or(0) >= 1,
            "url {kind}"
        );
    }
    for kind in [
        "app",
        "apple_pay",
        "check_in",
        "poll",
        "handwriting",
        "digital_touch",
    ] {
        assert!(
            bl.app.by_kind.get(kind).copied().unwrap_or(0) >= 1,
            "app {kind}"
        );
    }
    assert!(
        bl.url.no_payload >= 1 && bl.url.unreadable == 1 && bl.app.opaque == 2,
        "{bl:?}"
    );
    assert_eq!(
        (
            bl.polls.polls,
            bl.polls.options,
            bl.polls.vote_messages,
            bl.polls.votes
        ),
        (2, 6, 6, 5)
    );
    // Voters: you twice; Rowan, Avery and Bram from the vote message's
    // sender. Avery's and Bram's payload handles are their addresses;
    // Rowan's is not. Bram's changed vote counts once.
    assert_eq!(
        (
            bl.polls.voters_you,
            bl.polls.voters_sender,
            bl.polls.voters_payload,
            bl.polls.voter_handles_are_addresses
        ),
        (2, 3, 0, 2)
    );
    assert_eq!(report.problems["problem:balloon_unreadable"].count, 1);
    // What the app loads (decision 0014): every drawn file but the missing
    // ones has URLs; previews and conversions before originals.
    let fl = &report.details.files;
    assert!(fl.drawn > 0 && fl.no_file >= 2, "{fl:?}");
    assert!(
        fl.thumb > 0 && fl.view_preview >= 1 && fl.view_original >= 1,
        "{fl:?}"
    );
    assert!(fl.play_converted >= 2 && fl.play_original >= 1, "{fl:?}");
    assert!(fl.download_only >= 1 && fl.not_inline >= 1, "{fl:?}");
    // Both link-preview images are drawn: the one stored with no type was
    // typed by its bytes at import (decision 0016).
    assert_eq!(
        (
            fl.link_previews.with_image,
            fl.link_previews.no_image_other_files
        ),
        (2, 0),
        "{fl:?}"
    );
    // The animated GIF moves; the one-frame GIF keeps its thumbnail.
    assert_eq!(fl.animated, 1, "{fl:?}");
    assert_eq!(
        (fl.stickers.total, fl.stickers.with_image),
        (1, 1),
        "{fl:?}"
    );
    assert!(PENDING.is_empty(), "{PENDING:?}");
    // Every named effect has an example.
    let fx = &report.details.effects;
    assert_eq!(fx.bubble.len(), 4, "{fx:?}");
    assert_eq!(fx.screen.len(), 9, "{fx:?}");
    assert!(!fx.bubble.contains_key("other") && !fx.screen.contains_key("other"));

    // Every total equals the sum of its parts, and the table says so.
    let differs: Vec<_> = report.sums.iter().filter(|s| !s.holds).collect();
    assert!(differs.is_empty(), "{differs:#?}");
    assert!(report.sums.len() >= 14);
    assert!(table.contains("Sums (each total = the sum of its parts)"));
    assert!(!table.contains("DIFFERS"));
}

#[test]
fn reactions_follow_removals_and_replacements() {
    let tmp = tempfile::tempdir().unwrap();
    let backup = tmp.path().join("backup");
    generate_variant(&backup, Variant::V1).unwrap();
    let dirs = Dirs::under(&tmp.path().join("data"));
    ingest::run(&backup, &dirs).unwrap();
    let db = archive::open_read_only(&dirs).unwrap();
    // In v1, Avery loves "Yes — 10am works…", takes it back, then likes it.
    let s = scenario::build();
    let target = s
        .messages
        .iter()
        .find(|m| {
            m.text
                .as_deref()
                .is_some_and(|t| t.starts_with("Yes — 10am"))
        })
        .unwrap();
    let id: i64 = db
        .query_row(
            "SELECT id FROM message WHERE guid = ?1",
            [&target.guid],
            |r| r.get(0),
        )
        .unwrap();
    let item = view::load(&db, &[id]).unwrap().remove(0);
    let kinds: Vec<&str> = item.reactions.iter().map(|r| r.kind).collect();
    assert_eq!(kinds, ["liked"]);
    assert!(item.features.contains(&"reaction:removed"));
    assert!(item.features.contains(&"message") && item.features.contains(&"text"));
}

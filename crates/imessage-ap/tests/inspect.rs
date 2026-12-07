//! `imessage-ap inspect` (decision 0015) on the demo backup: it counts what
//! the backup holds about stickers and chat backgrounds, prints no text,
//! name, address, file name or GUID from it, and writes nothing.

use std::collections::BTreeSet;

use fixture_gen::{Variant, generate_variant, scenario};
use imessage_ap::inspect;

#[test]
fn inspect_counts_stickers_and_backgrounds_and_prints_nothing_personal() {
    let tmp = tempfile::tempdir().unwrap();
    let backup = tmp.path().join("backup");
    generate_variant(&backup, Variant::Demo { large: false }).unwrap();
    let listing = |dir: &std::path::Path| {
        let mut v: Vec<_> = walk(dir);
        v.sort();
        v
    };
    let before = listing(&backup);

    let report = inspect::run(&backup).unwrap();
    let json = serde_json::to_string(&report).unwrap();
    assert_eq!(listing(&backup), before, "inspect wrote into the backup");

    let s = scenario::build_demo(false);
    let stickers = s.attachments.iter().filter(|a| a.is_sticker).count();
    let st = &report.stickers;
    assert_eq!(st.attachments, stickers);
    assert_eq!(st.archived_as_reactions + st.archived_as_items, st.messages);
    assert!(st.archived_as_reactions >= 1 && st.target_in_backup >= 1);
    let bg = &report.backgrounds;
    assert_eq!((bg.changed_events, bg.removed_events), (1, 1));
    assert_eq!(bg.chats, s.chats.len());
    assert!(
        bg.sms_folders
            .contains_key("MediaDomain/Library/SMS/Attachments")
    );

    let mut words: BTreeSet<String> = BTreeSet::new();
    for m in &s.messages {
        words.insert(m.guid.clone());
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
        words.insert(a.guid.clone());
    }
    for w in &words {
        assert!(!json.contains(w.as_str()), "inspect shows {w:?}");
    }
}

fn walk(dir: &std::path::Path) -> Vec<(String, u64)> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).unwrap() {
        let e = e.unwrap();
        let m = e.metadata().unwrap();
        if m.is_dir() {
            out.extend(walk(&e.path()));
        } else {
            out.push((e.path().display().to_string(), m.len()));
        }
    }
    out
}

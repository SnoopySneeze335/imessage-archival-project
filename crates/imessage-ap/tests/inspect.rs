//! `imessage-ap inspect` (decision 0015) on the demo backup: it counts what
//! the backup holds about stickers and chat backgrounds, prints no text,
//! name, address, file name or GUID from it, and writes nothing.

use std::collections::BTreeSet;

use fixture_gen::{Variant, generate_variant, scenario};
use imessage_ap::inspect::{self, Census, safe_key};
use plist::{Dictionary, Uid, Value};

/// An invented number and address, and a name, from the demo scenario.
fn demo_person() -> (String, String, String) {
    let s = scenario::build_demo(false);
    let number = s
        .handles
        .iter()
        .find(|h| h.id.starts_with('+'))
        .unwrap()
        .id
        .to_owned();
    let address = s
        .handles
        .iter()
        .find(|h| h.id.contains('@'))
        .unwrap()
        .id
        .to_owned();
    let name = s.contacts.iter().find_map(|c| c.first).unwrap().to_owned();
    (number, address, name)
}

#[test]
fn keys_that_could_hold_personal_data_are_not_printed() {
    let (number, address, _) = demo_person();
    for k in ["pgensx", "bundle-id", "$class", "NS.keys", "ams", "sid"] {
        assert!(safe_key(k), "{k}");
    }
    for k in [
        number.as_str(),
        address.as_str(),
        "A77A0001-0000-0000-0000-000000000001",
        "chat100000000000000002",
        "a name with spaces",
    ] {
        assert!(!safe_key(k), "{k}");
    }
}

/// A keyed archive (as iOS stores many of these columns) holding an
/// archived dictionary, and a plain property list.
#[test]
fn census_shows_key_names_and_numbers_never_values() {
    let (number, address, name) = demo_person();
    let mut class = Dictionary::new();
    class.insert("$classname".into(), Value::String("NSDictionary".into()));
    let mut dict = Dictionary::new();
    dict.insert(
        "NS.keys".into(),
        Value::Array(vec![Value::Uid(Uid::new(2)), Value::Uid(Uid::new(3))]),
    );
    dict.insert(
        "NS.objects".into(),
        Value::Array(vec![Value::Uid(Uid::new(4)), Value::Uid(Uid::new(5))]),
    );
    dict.insert("$class".into(), Value::Uid(Uid::new(6)));
    let mut top = Dictionary::new();
    top.insert("root".into(), Value::Uid(Uid::new(1)));
    let mut root = Dictionary::new();
    root.insert("$archiver".into(), Value::String("NSKeyedArchiver".into()));
    root.insert("$top".into(), Value::Dictionary(top));
    root.insert(
        "$objects".into(),
        Value::Array(vec![
            Value::String("$null".into()),
            Value::Dictionary(dict),
            Value::String("pgensx".into()),
            Value::String(number.clone()),
            Value::Real(0.25),
            Value::String(name.clone()),
            Value::Dictionary(class),
        ]),
    );
    let mut plain = Dictionary::new();
    plain.insert("sid".into(), Value::Integer(7.into()));
    plain.insert(address.clone(), Value::String(name.clone()));

    let mut c = Census::default();
    for v in [Value::Dictionary(root), Value::Dictionary(plain)] {
        let mut buf = Vec::new();
        v.to_writer_binary(&mut buf).unwrap();
        c.add_blob(Some(buf));
    }
    c.add_blob(Some(b"not a plist".to_vec()));
    let json = serde_json::to_string(&c).unwrap();
    assert_eq!((c.present, c.unreadable), (3, 1));
    let x = &c.keys["NSDictionary.pgensx"];
    assert_eq!((x.min, x.max), (Some(0.25), Some(0.25)));
    assert!(c.keys.contains_key("sid") && c.keys.contains_key("NSDictionary.<other>"));
    for w in [number, address, name, "NSKeyedArchiver".to_owned()] {
        assert!(!json.contains(&w), "{w} in {json}");
    }
}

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

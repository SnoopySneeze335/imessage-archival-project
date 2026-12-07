//! Property-list blobs stored on messages.
//!
//! - `message_summary_info`: a binary plist iOS writes on edited and unsent
//!   messages. `otr` lists the body parts, `ec` maps a part index to its edit
//!   history (`d`: Apple-epoch seconds as a real, `t`: that version's
//!   `attributedBody` typedstream; item 0 is the original), `ep` lists edited
//!   parts and `rp` unsent parts.
//! - `payload_data` of a link preview: an `NSKeyedArchiver` archive whose root
//!   holds `richLinkMetadata` (an `LPLinkMetadata`).
//! - `payload_data` of app balloons, polls and votes: [`keyed_archive`] of
//!   the dictionary each app writes.

use plist::{Dictionary, Uid, Value};

use crate::{scenario::apple_s, typedstream::attributed_body};

fn binary(value: Value) -> Vec<u8> {
    let mut buf = Vec::new();
    value
        .to_writer_binary(&mut buf)
        .expect("plist serializes to memory");
    buf
}

fn uid(n: u64) -> Value {
    Value::Uid(Uid::new(n))
}

/// `message_summary_info` for a one-part message. `history` is every version
/// of part 0 in order, as (Unix seconds, text), the original first; `unsent`
/// marks part 0 as unsent. `unsent_parts` lists parts unsent while the rest
/// stayed; the message then has parts up to the highest one listed.
pub fn summary_info(history: &[(i64, &str)], unsent: bool, unsent_parts: &[u64]) -> Vec<u8> {
    let len = history
        .last()
        .map_or(0, |(_, t)| t.encode_utf16().count() as u64);
    let mut part = Dictionary::new();
    part.insert("le".into(), len.into());
    part.insert("lo".into(), 0u64.into());
    let mut otr = Dictionary::new();
    otr.insert("0".into(), part.into());
    for n in 1..=unsent_parts.iter().copied().max().unwrap_or(0) {
        let mut p = Dictionary::new();
        p.insert("le".into(), 0u64.into());
        p.insert("lo".into(), len.into());
        otr.insert(n.to_string(), p.into());
    }

    let mut root = Dictionary::new();
    root.insert("otr".into(), otr.into());
    if !history.is_empty() {
        let events: Vec<Value> = history
            .iter()
            .map(|&(at, text)| {
                let mut e = Dictionary::new();
                e.insert("d".into(), Value::Real(apple_s(at) as f64));
                e.insert("t".into(), Value::Data(attributed_body(text)));
                e.into()
            })
            .collect();
        let mut ec = Dictionary::new();
        ec.insert("0".into(), Value::Array(events));
        root.insert("ec".into(), ec.into());
        root.insert("ep".into(), Value::Array(vec![0u64.into()]));
    }
    if unsent {
        root.insert("rp".into(), Value::Array(vec![0u64.into()]));
    } else if !unsent_parts.is_empty() {
        root.insert(
            "rp".into(),
            Value::Array(unsent_parts.iter().map(|&n| n.into()).collect()),
        );
    }
    binary(root.into())
}

/// Link-preview `payload_data` as the Messages app archives it.
pub fn link_preview(url: &str, title: &str, summary: &str, site_name: &str) -> Vec<u8> {
    let class = |name: &str, chain: &[&str]| {
        let mut c = Dictionary::new();
        c.insert(
            "$classes".into(),
            Value::Array(chain.iter().map(|&s| s.into()).collect()),
        );
        c.insert("$classname".into(), name.into());
        Value::from(c)
    };
    let mut payload = Dictionary::new();
    payload.insert("richLinkMetadata".into(), uid(2));
    payload.insert("$class".into(), uid(9));
    let mut meta = Dictionary::new();
    meta.insert("title".into(), uid(3));
    meta.insert("summary".into(), uid(4));
    meta.insert("URL".into(), uid(5));
    meta.insert("originalURL".into(), uid(5));
    meta.insert("siteName".into(), uid(7));
    meta.insert("$class".into(), uid(8));
    let mut nsurl = Dictionary::new();
    nsurl.insert("NS.base".into(), uid(0));
    nsurl.insert("NS.relative".into(), uid(6));
    nsurl.insert("$class".into(), uid(10));

    let objects = vec![
        "$null".into(),
        payload.into(),
        meta.into(),
        title.into(),
        summary.into(),
        nsurl.into(),
        url.into(),
        site_name.into(),
        class("LPLinkMetadata", &["LPLinkMetadata", "NSObject"]),
        class(
            "RichLinkPluginPayload",
            &["RichLinkPluginPayload", "NSObject"],
        ),
        class("NSURL", &["NSURL", "NSObject"]),
    ];
    let mut top = Dictionary::new();
    top.insert("root".into(), uid(1));
    let mut root = Dictionary::new();
    root.insert("$archiver".into(), "NSKeyedArchiver".into());
    root.insert("$objects".into(), Value::Array(objects));
    root.insert("$top".into(), top.into());
    root.insert("$version".into(), 100_000u64.into());
    binary(root.into())
}

/// An `NSURL` inside a [`keyed_archive`] tree.
pub fn nsurl(url: &str) -> Value {
    let mut d = Dictionary::new();
    d.insert("$nsurl".into(), url.into());
    d.into()
}

/// An `NSKeyedArchiver` archive of `root`. Every dictionary, string and
/// number becomes an object referenced by UID, as the archiver writes them;
/// a dictionary made by [`nsurl`] becomes an `NSURL` (`NS.base`,
/// `NS.relative`).
pub fn keyed_archive(root: Value) -> Vec<u8> {
    fn add(objects: &mut Vec<Value>, v: Value) -> u64 {
        let i = objects.len() as u64;
        objects.push(Value::Boolean(false)); // reserved
        let obj = match v {
            Value::Dictionary(d) => {
                let mut out = Dictionary::new();
                if let Some(Value::String(u)) = d.get("$nsurl") {
                    out.insert("NS.base".into(), uid(0));
                    let r = add(objects, u.clone().into());
                    out.insert("NS.relative".into(), uid(r));
                } else {
                    for (k, val) in d {
                        let r = add(objects, val);
                        out.insert(k, uid(r));
                    }
                }
                Value::Dictionary(out)
            }
            Value::Array(items) => {
                let uids = items.into_iter().map(|x| uid(add(objects, x))).collect();
                let mut out = Dictionary::new();
                out.insert("NS.objects".into(), Value::Array(uids));
                Value::Dictionary(out)
            }
            other => other,
        };
        objects[i as usize] = obj;
        i
    }
    let mut objects = vec![Value::from("$null")];
    let r = add(&mut objects, root);
    let mut top = Dictionary::new();
    top.insert("root".into(), uid(r));
    let mut archive = Dictionary::new();
    archive.insert("$archiver".into(), "NSKeyedArchiver".into());
    archive.insert("$objects".into(), Value::Array(objects));
    archive.insert("$top".into(), top.into());
    archive.insert("$version".into(), 100_000u64.into());
    binary(archive.into())
}

/// A dictionary from string pairs, for [`keyed_archive`] trees.
pub fn dict(pairs: &[(&str, Value)]) -> Value {
    let mut d = Dictionary::new();
    for (k, v) in pairs {
        d.insert((*k).into(), v.clone());
    }
    d.into()
}

/// An iMessage app balloon's payload: the app's name, its URL and the
/// captions in `userInfo`, as `MSMessage` archives them.
pub fn app_balloon(
    app_name: &str,
    url: &str,
    user_info: &[(&str, &str)],
    ldtext: Option<&str>,
) -> Vec<u8> {
    let info: Vec<(&str, Value)> = user_info
        .iter()
        .map(|(k, v)| (*k, Value::from(*v)))
        .collect();
    let mut pairs = vec![
        ("an", Value::from(app_name)),
        ("URL", nsurl(url)),
        ("userInfo", dict(&info)),
    ];
    if let Some(t) = ldtext {
        pairs.push(("ldtext", t.into()));
    }
    keyed_archive(dict(&pairs))
}

/// A poll's payload (or a vote's): its JSON in a `data:,` URL, base64url.
pub fn poll_payload(json: &serde_json::Value) -> Vec<u8> {
    let url = format!("data:,{}", base64_url(json.to_string().as_bytes()));
    keyed_archive(dict(&[("URL", nsurl(&url))]))
}

/// A link preview of Apple Music or Maps: `richLinkMetadata` with a nested
/// dictionary (`specialization`, as iOS writes it, flattened).
pub fn rich_link(url: &str, title: &str, nested_key: &str, nested: &[(&str, Value)]) -> Vec<u8> {
    keyed_archive(dict(&[(
        "richLinkMetadata",
        dict(&[
            ("URL", nsurl(url)),
            ("originalURL", nsurl(url)),
            ("title", title.into()),
            (nested_key, dict(nested)),
        ]),
    )]))
}

fn base64_url(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for c in bytes.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        for k in 0..4 {
            if k <= c.len() {
                out.push(A[((n >> (18 - 6 * k)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

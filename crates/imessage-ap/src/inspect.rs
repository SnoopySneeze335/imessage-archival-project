//! `imessage-ap inspect`: a read-only look at what a backup stores about
//! placed stickers and chat backgrounds (decision 0015), to decide how 4c-2b
//! draws them.
//!
//! It prints counts, Apple's property-list key names and the range of
//! numeric values only: never text, names, addresses, file names, GUIDs or
//! string values. A key name that does not look like an identifier Apple
//! chose (it is long, has an `@`, many digits or the shape of a GUID) is
//! counted under `<other>` instead of printed. The backup is opened with
//! `mode=ro&immutable=1`, as the ingester opens it, and nothing is written
//! anywhere.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use anyhow::Result;
use plist::Value;
use rusqlite::Connection;
use serde::Serialize;

use crate::backup::{self, Backup};

/// What one run found.
#[derive(Debug, Clone, Serialize, Default)]
pub struct Report {
    pub stickers: Stickers,
    pub backgrounds: Backgrounds,
}

/// Sticker attachments (`attachment.is_sticker = 1`) and the messages that
/// carry them.
#[derive(Debug, Clone, Serialize, Default)]
pub struct Stickers {
    pub attachments: usize,
    /// Sticker attachments linked to a message.
    pub linked: usize,
    /// Distinct messages carrying a sticker attachment.
    pub messages: usize,
    /// Those messages by `associated_message_type` (0 = an ordinary message).
    pub by_associated_type: BTreeMap<String, usize>,
    /// By the form of `associated_message_guid`: `p:N/`, `bp:`, `bare` or
    /// `none`.
    pub by_target_form: BTreeMap<String, usize>,
    /// Of those naming a target: the target is a message in this backup.
    pub target_in_backup: usize,
    pub target_not_in_backup: usize,
    /// How the archive files them: reactions (types 1000 and 2000-3999,
    /// drawn on their target) or timeline items (drawn as messages).
    pub archived_as_reactions: usize,
    pub archived_as_items: usize,
    /// Items that name a target anyway: a sticker placed on a message that
    /// the archive draws as its own message.
    pub items_naming_a_target: usize,
    /// Messages with a non-zero `associated_message_range_location` or
    /// `_length`.
    pub range_location_nonzero: usize,
    pub range_length_nonzero: usize,
    /// Messages with a `balloon_bundle_id`.
    pub with_balloon: usize,
    pub sticker_user_info: Census,
    pub attribution_info: Census,
    /// On the messages carrying a sticker.
    pub message_summary_info: Census,
    pub payload_data: Census,
}

/// Chat backgrounds: the events iOS records and the files a backup holds.
#[derive(Debug, Clone, Serialize, Default)]
pub struct Backgrounds {
    /// "Changed the background" events (`item_type` 3, `group_action_type` 4).
    pub changed_events: usize,
    /// "Removed the background" events (`group_action_type` 6).
    pub removed_events: usize,
    /// Changed events with an attachment, and those attachments.
    pub changed_events_with_attachments: usize,
    pub event_attachments: usize,
    /// Event attachments whose file is in the backup.
    pub event_attachment_files_in_backup: usize,
    /// Event attachments by UTI.
    pub event_attachment_types: BTreeMap<String, usize>,
    pub event_payload_data: Census,
    pub event_message_summary_info: Census,
    /// Chats, and the keys in their `properties` property list.
    pub chats: usize,
    pub chat_properties: Census,
    /// Files in the backup under `Library/SMS/`, by domain and first folder.
    pub sms_folders: BTreeMap<String, usize>,
    /// Files under any folder whose name mentions a background or
    /// wallpaper, by that folder's path (other folder names shown as `<x>`).
    pub background_folders: BTreeMap<String, FolderFiles>,
}

/// Files under one background folder.
#[derive(Debug, Clone, Serialize, Default)]
pub struct FolderFiles {
    pub files: usize,
    /// Files directly in the folder.
    pub direct: usize,
    /// Subfolders by how many files each holds (`1`, `2`, `3+`): more than
    /// one per chat would mean earlier backgrounds are kept.
    pub subfolders_by_files: BTreeMap<String, usize>,
    /// By file extension.
    pub extensions: BTreeMap<String, usize>,
}

/// The keys found in one property-list column.
#[derive(Debug, Clone, Serialize, Default)]
pub struct Census {
    /// Rows where the column is not empty.
    pub present: usize,
    /// Of those, rows that are not a property list.
    pub unreadable: usize,
    /// Key path → how often it appears, its value types and numeric range.
    pub keys: BTreeMap<String, KeyStat>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct KeyStat {
    pub count: usize,
    pub types: BTreeMap<&'static str, usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
}

const OTHER: &str = "<other>";

/// A key name that is safe to print: short, made of identifier characters,
/// with no `@`, few digits and not the shape of a GUID.
pub fn safe_key(k: &str) -> bool {
    let digits = k.chars().filter(char::is_ascii_digit).count();
    !k.is_empty()
        && k.len() <= 40
        && digits < 5
        && k.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '$' | ':'))
        && !(k.len() >= 32 && k.chars().filter(char::is_ascii_hexdigit).count() >= 32)
}

/// A folder or domain name that is safe to print: letters only (and `-`,
/// `.` for domains).
fn safe_name(s: &str, domain: bool) -> bool {
    !s.is_empty()
        && s.len() <= 40
        && s.chars()
            .all(|c| c.is_ascii_alphabetic() || (domain && matches!(c, '-' | '.')))
}

fn value_type(v: &Value) -> &'static str {
    match v {
        Value::Array(_) => "array",
        Value::Dictionary(_) => "dict",
        Value::Boolean(_) => "bool",
        Value::Data(_) => "data",
        Value::Date(_) => "date",
        Value::Real(_) => "real",
        Value::Integer(_) => "integer",
        Value::String(_) => "string",
        Value::Uid(_) => "uid",
        _ => "other",
    }
}

impl Census {
    fn add_blob(&mut self, blob: Option<Vec<u8>>) {
        let Some(blob) = blob.filter(|b| !b.is_empty()) else {
            return;
        };
        self.present += 1;
        match Value::from_reader(std::io::Cursor::new(blob)) {
            Ok(v) => self.add_value(&v),
            Err(_) => self.unreadable += 1,
        }
    }

    fn add_value(&mut self, v: &Value) {
        let Some(d) = v.as_dictionary() else {
            self.key("", v);
            return;
        };
        // An NSKeyedArchiver archive: the keys of the objects inside it.
        if let Some(objects) = d.get("$objects").and_then(Value::as_array) {
            let resolve = |v: &Value| -> Option<Value> {
                match v {
                    Value::Uid(u) => objects.get(usize::try_from(u.get()).ok()?).cloned(),
                    v => Some(v.clone()),
                }
            };
            for o in objects {
                let Some(od) = o.as_dictionary() else {
                    continue;
                };
                for (k, v) in od {
                    self.key(&format!("$objects[].{}", name(k)), v);
                }
                // An archived dictionary: its keys are strings among the
                // objects. Only key names that pass `safe_key` are shown.
                if let (Some(ks), Some(vs)) = (
                    od.get("NS.keys").and_then(Value::as_array),
                    od.get("NS.objects").and_then(Value::as_array),
                ) {
                    for (k, v) in ks.iter().zip(vs) {
                        let key = resolve(k);
                        let key = key.as_ref().and_then(Value::as_string).unwrap_or("");
                        if let Some(v) = resolve(v) {
                            self.key(&format!("NSDictionary.{}", name(key)), &v);
                        }
                    }
                }
            }
            if let Some(top) = d.get("$top").and_then(Value::as_dictionary) {
                for (k, v) in top {
                    self.key(&format!("$top.{}", name(k)), v);
                }
            }
            return;
        }
        for (k, v) in d {
            let path = name(k);
            self.key(&path, v);
            if let Some(inner) = v.as_dictionary() {
                for (k2, v2) in inner {
                    self.key(&format!("{path}.{}", name(k2)), v2);
                }
            }
        }
    }

    fn key(&mut self, path: &str, v: &Value) {
        let s = self.keys.entry(path.to_owned()).or_default();
        s.count += 1;
        *s.types.entry(value_type(v)).or_default() += 1;
        let n = match v {
            Value::Integer(i) => i
                .as_signed()
                .map(|i| i as f64)
                .or_else(|| i.as_unsigned().map(|u| u as f64)),
            Value::Real(r) => Some(*r),
            _ => None,
        };
        if let Some(n) = n.filter(|n| n.is_finite()) {
            s.min = Some(s.min.map_or(n, |m| m.min(n)));
            s.max = Some(s.max.map_or(n, |m| m.max(n)));
        }
    }
}

fn name(k: &str) -> String {
    if safe_key(k) {
        k.to_owned()
    } else {
        OTHER.to_owned()
    }
}

/// Where an `associated_message_guid` points: its form and the bare GUID.
fn target_form(guid: Option<&str>) -> (&'static str, Option<&str>) {
    match guid {
        None | Some("") => ("none", None),
        Some(g) if g.starts_with("p:") => ("p:N/", g.split_once('/').map(|(_, t)| t)),
        Some(g) if g.starts_with("bp:") => ("bp:", Some(&g[3..])),
        Some(g) => ("bare", Some(g)),
    }
}

fn is_reaction(kind: i64) -> bool {
    kind == 1000 || (2000..4000).contains(&kind)
}

/// Runs the inspection over a backup folder.
pub fn run(backup_dir: &Path) -> Result<Report> {
    let backup = Backup::open(backup_dir)?;
    let (sms, _) = backup.open_sms_db()?;
    let manifest = backup::open_read_only(&backup_dir.join("Manifest.db"))?;
    let mut report = Report::default();
    stickers(&sms, &mut report.stickers)?;
    backgrounds(&sms, &backup, &mut report.backgrounds)?;
    files(&manifest, &mut report.backgrounds)?;
    Ok(report)
}

fn has_column(db: &Connection, table: &str, column: &str) -> Result<bool> {
    let mut stmt = db.prepare(&format!("PRAGMA table_info({table})"))?;
    let names: Vec<String> = stmt
        .query_map([], |r| r.get(1))?
        .collect::<Result<_, _>>()?;
    Ok(names.iter().any(|n| n == column))
}

/// `column` if the table has it, else `NULL`, so older schemas still read.
fn col(db: &Connection, table: &str, column: &str) -> Result<String> {
    Ok(if has_column(db, table, column)? {
        column.to_owned()
    } else {
        "NULL".to_owned()
    })
}

fn stickers(db: &Connection, st: &mut Stickers) -> Result<()> {
    let sui = col(db, "attachment", "sticker_user_info")?;
    let ai = col(db, "attachment", "attribution_info")?;
    let mut stmt = db.prepare(&format!(
        "SELECT a.ROWID, {sui}, {ai}, j.message_id FROM attachment a
         LEFT JOIN message_attachment_join j ON j.attachment_id = a.ROWID
         WHERE a.is_sticker = 1"
    ))?;
    let mut q = stmt.query([])?;
    let mut seen_attachments: HashSet<i64> = HashSet::new();
    let mut messages: HashSet<i64> = HashSet::new();
    while let Some(r) = q.next()? {
        let id: i64 = r.get(0)?;
        if seen_attachments.insert(id) {
            st.attachments += 1;
            st.sticker_user_info.add_blob(r.get(1)?);
            st.attribution_info.add_blob(r.get(2)?);
        }
        if let Some(m) = r.get::<_, Option<i64>>(3)? {
            st.linked += 1;
            messages.insert(m);
        }
    }
    drop(q);
    drop(stmt);
    st.messages = messages.len();

    let msi = col(db, "message", "message_summary_info")?;
    let loc = col(db, "message", "associated_message_range_location")?;
    let len = col(db, "message", "associated_message_range_length")?;
    let guids: HashSet<String> = {
        let mut s = db.prepare("SELECT guid FROM message")?;
        s.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?
    };
    let mut stmt = db.prepare(&format!(
        "SELECT associated_message_type, associated_message_guid, {loc}, {len},
                balloon_bundle_id, {msi}, payload_data
         FROM message WHERE ROWID = ?1"
    ))?;
    for m in &messages {
        let mut q = stmt.query([m])?;
        let Some(r) = q.next()? else { continue };
        let kind: i64 = r.get::<_, Option<i64>>(0)?.unwrap_or(0);
        let guid: Option<String> = r.get(1)?;
        *st.by_associated_type.entry(kind.to_string()).or_default() += 1;
        let (form, target) = target_form(guid.as_deref());
        *st.by_target_form.entry(form.to_owned()).or_default() += 1;
        if let Some(t) = target {
            let t = t.get(..36).unwrap_or(t);
            if guids.contains(t) {
                st.target_in_backup += 1;
            } else {
                st.target_not_in_backup += 1;
            }
        }
        if is_reaction(kind) {
            st.archived_as_reactions += 1;
        } else {
            st.archived_as_items += 1;
            st.items_naming_a_target += usize::from(target.is_some());
        }
        st.range_location_nonzero += usize::from(r.get::<_, Option<i64>>(2)?.unwrap_or(0) != 0);
        st.range_length_nonzero += usize::from(r.get::<_, Option<i64>>(3)?.unwrap_or(0) != 0);
        st.with_balloon += usize::from(r.get::<_, Option<String>>(4)?.is_some());
        st.message_summary_info.add_blob(r.get(5)?);
        st.payload_data.add_blob(r.get(6)?);
    }
    Ok(())
}

fn backgrounds(db: &Connection, backup: &Backup, bg: &mut Backgrounds) -> Result<()> {
    let msi = col(db, "message", "message_summary_info")?;
    let mut stmt = db.prepare(&format!(
        "SELECT ROWID, group_action_type, payload_data, {msi} FROM message
         WHERE item_type = 3 AND group_action_type IN (4, 6)"
    ))?;
    let mut changed: Vec<i64> = Vec::new();
    let mut q = stmt.query([])?;
    while let Some(r) = q.next()? {
        let kind: i64 = r.get(1)?;
        if kind == 4 {
            bg.changed_events += 1;
            changed.push(r.get(0)?);
        } else {
            bg.removed_events += 1;
        }
        bg.event_payload_data.add_blob(r.get(2)?);
        bg.event_message_summary_info.add_blob(r.get(3)?);
    }
    drop(q);
    drop(stmt);

    let mut stmt = db.prepare(
        "SELECT a.filename, a.uti FROM message_attachment_join j
         JOIN attachment a ON a.ROWID = j.attachment_id WHERE j.message_id = ?1",
    )?;
    for m in &changed {
        let mut q = stmt.query([m])?;
        let mut any = false;
        while let Some(r) = q.next()? {
            any = true;
            bg.event_attachments += 1;
            let filename: Option<String> = r.get(0)?;
            let uti: Option<String> = r.get(1)?;
            let uti = uti
                .filter(|u| safe_key(u))
                .unwrap_or_else(|| OTHER.to_owned());
            *bg.event_attachment_types.entry(uti).or_default() += 1;
            if let Some(f) = filename
                && backup.attachment_file(&f).1
            {
                bg.event_attachment_files_in_backup += 1;
            }
        }
        bg.changed_events_with_attachments += usize::from(any);
    }
    drop(stmt);

    let mut stmt = db.prepare("SELECT properties FROM chat")?;
    let mut q = stmt.query([])?;
    while let Some(r) = q.next()? {
        bg.chats += 1;
        bg.chat_properties.add_blob(r.get(0)?);
    }
    Ok(())
}

fn files(manifest: &Connection, bg: &mut Backgrounds) -> Result<()> {
    let mut stmt = manifest.prepare("SELECT domain, relativePath FROM Files WHERE flags = 1")?;
    let mut q = stmt.query([])?;
    // Background folder → subfolder (by position) → files.
    let mut sub: HashMap<String, HashMap<String, usize>> = HashMap::new();
    while let Some(r) = q.next()? {
        let domain: String = r.get(0)?;
        let path: String = r.get(1)?;
        let shown_domain = if safe_name(&domain, true) {
            domain.clone()
        } else {
            "<domain>".to_owned()
        };
        let parts: Vec<&str> = path.split('/').collect();
        if let Some(rest) = path.strip_prefix("Library/SMS/") {
            let first = rest.split('/').next().unwrap_or("");
            let first = if rest.contains('/') {
                if safe_name(first, false) {
                    first
                } else {
                    "<x>"
                }
            } else {
                "(files)"
            };
            *bg.sms_folders
                .entry(format!("{shown_domain}/Library/SMS/{first}"))
                .or_default() += 1;
        }
        // Folders only: the last component is the file's own name.
        let Some(at) = parts[..parts.len().saturating_sub(1)].iter().position(|c| {
            let c = c.to_ascii_lowercase();
            c.contains("background") || c.contains("wallpaper")
        }) else {
            continue;
        };
        let shown: Vec<&str> = parts[..=at]
            .iter()
            .map(|c| if safe_name(c, false) { *c } else { "<x>" })
            .collect();
        let key = format!("{shown_domain}/{}", shown.join("/"));
        let f = bg.background_folders.entry(key.clone()).or_default();
        f.files += 1;
        let file = parts.last().copied().unwrap_or("");
        let ext = file
            .rsplit_once('.')
            .map(|(_, e)| e.to_ascii_lowercase())
            .filter(|e| e.len() <= 5 && e.chars().all(|c| c.is_ascii_alphanumeric()))
            .unwrap_or_else(|| "(none)".to_owned());
        *f.extensions.entry(ext).or_default() += 1;
        if at + 2 == parts.len() {
            f.direct += 1;
        } else {
            // Grouped by the real subfolder name, which is never printed.
            *sub.entry(key)
                .or_default()
                .entry(format!("{domain}/{}", parts[..=at + 1].join("/")))
                .or_default() += 1;
        }
    }
    for (key, groups) in sub {
        let f = bg.background_folders.entry(key).or_default();
        for n in groups.values() {
            let bucket = match n {
                1 => "1",
                2 => "2",
                _ => "3+",
            };
            *f.subfolders_by_files.entry(bucket.to_owned()).or_default() += 1;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_that_could_hold_personal_data_are_not_printed() {
        for k in ["pgensx", "bundle-id", "$class", "NS.keys", "ams", "sid"] {
            assert!(safe_key(k), "{k}");
        }
        for k in [
            "+12065550120",
            "someone@example.com",
            "A77A0001-0000-0000-0000-000000000001",
            "chat100000000000000002",
            "a name with spaces",
        ] {
            assert!(!safe_key(k), "{k}");
        }
        assert!(safe_name("Attachments", false));
        assert!(!safe_name("+12065550120", false));
        assert!(!safe_name("IMG_2001.PNG", false));
    }

    #[test]
    fn census_shows_key_names_and_numbers_never_values() {
        use plist::{Dictionary, Uid};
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
                Value::String("+12065550120".into()),
                Value::Real(0.25),
                Value::String("Rowan Pike".into()),
                Value::Dictionary(class),
            ]),
        );
        let mut plain = Dictionary::new();
        plain.insert("sid".into(), Value::Integer(7.into()));
        plain.insert(
            "someone@example.com".into(),
            Value::String("Rowan Pike".into()),
        );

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
        for w in ["+12065550120", "Rowan", "example.com", "NSKeyedArchiver"] {
            assert!(!json.contains(w), "{w} in {json}");
        }
    }

    #[test]
    fn target_forms() {
        assert_eq!(target_form(Some("p:0/ABC")), ("p:N/", Some("ABC")));
        assert_eq!(target_form(Some("bp:ABC")), ("bp:", Some("ABC")));
        assert_eq!(target_form(Some("ABC")), ("bare", Some("ABC")));
        assert_eq!(target_form(None), ("none", None));
    }
}

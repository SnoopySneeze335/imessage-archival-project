//! Schema 6 (decision 0016) against the demo backup: animated GIFs get an
//! animated copy and one-frame GIFs none, files stored with no type are
//! typed by their bytes, and a schema 5 archive reaches the same result
//! through `migrate`, `attachments` and `derive`, each resumable and doing
//! nothing the second time. Needs ImageMagick and ffmpeg, as the
//! attachment tests.

mod common;

use std::path::{Path, PathBuf};

use common::{archive_db, canonical_dump, count, downgrade_to_v5};
use fixture_gen::{Variant, generate_variant};
use imessage_ap::{
    archive, attachments,
    derive::{self, Options},
    dirs::Dirs,
    ingest,
    media::convert::Kind,
    stats,
};
use tempfile::TempDir;

fn backup(dir: &TempDir) -> PathBuf {
    let b = dir.path().join("backup");
    if !b.exists() {
        generate_variant(&b, Variant::Demo { large: false }).unwrap();
    }
    b
}

/// Ingested and copied, nothing derived yet.
fn imported(dir: &TempDir, name: &str) -> PathBuf {
    let b = backup(dir);
    let data = dir.path().join(name);
    ingest::run(&b, &Dirs::under(&data)).unwrap();
    attachments::run(&b, &Dirs::under(&data), &attachments::Options::default()).unwrap();
    data
}

fn anim_row(data: &Path, name: &str) -> (String, Option<String>, Option<String>) {
    archive_db(data)
        .query_row(
            "SELECT d.status, d.action, d.path FROM derivative d
             JOIN attachment a ON a.sha256 = d.sha256
             WHERE a.transfer_name = ?1 AND d.kind = 'anim'",
            [name],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap_or_else(|e| panic!("{name}: {e}"))
}

#[test]
fn gifs_are_queued_and_animated_copies_made() {
    let dir = tempfile::tempdir().unwrap();
    let data = imported(&dir, "data");
    // Queued at copy: both GIFs, by their records.
    assert_eq!(anim_row(&data, "trail-dance.gif").0, "pending");
    assert_eq!(anim_row(&data, "still.gif").0, "pending");

    // The plan reads frames only.
    let plan = derive::plan(
        &Dirs::under(&data),
        &Options {
            kinds: vec![Kind::Anim],
            ..Options::default()
        },
    )
    .unwrap();
    let rows = &plan.rows["anim"];
    assert_eq!((rows["transcode"].files, rows["still"].files), (1, 1));
    assert!(rows["transcode"].output_bytes.1 > 0);

    let run = derive::run(
        &Dirs::under(&data),
        &Options {
            kinds: vec![Kind::Anim],
            ..Options::default()
        },
    )
    .unwrap();
    let k = &run.counts.kinds["anim"];
    assert_eq!((k.made, k.still, k.failed, k.pending_at_end), (1, 1, 0, 0));

    let (status, action, path) = anim_row(&data, "trail-dance.gif");
    assert_eq!(
        (status.as_str(), action.as_deref()),
        ("done", Some("transcode"))
    );
    let path = path.unwrap();
    assert!(
        path.starts_with("derived/anim/") && path.ends_with(".webp"),
        "{path}"
    );
    let webp = std::fs::read(data.join(&path)).unwrap();
    assert_eq!(&webp[8..16], b"WEBPVP8X");
    assert_eq!(
        anim_row(&data, "still.gif"),
        ("done".to_owned(), Some("still".to_owned()), None)
    );

    let a = stats::collect(&Dirs::under(&data)).unwrap().archive;
    let s = &a.derivatives["anim"];
    assert_eq!((s.done, s.made, s.still, s.original), (2, 1, 1, 0));
    assert_eq!(s.bytes, webp.len() as u64);

    // Nothing left: a second run starts no file.
    let again = derive::run(&Dirs::under(&data), &Options::default()).unwrap();
    assert_eq!(again.counts.kinds["anim"].pending_at_start, 0);
}

#[test]
fn untyped_files_are_typed_by_their_bytes_at_copy() {
    let dir = tempfile::tempdir().unwrap();
    let data = imported(&dir, "data");
    let a = stats::collect(&Dirs::under(&data)).unwrap().archive;
    // The link-preview PNG stored as `.pluginPayloadAttachment`.
    assert_eq!(a.blobs_typed_by_bytes, 1);
    let db = archive_db(&data);
    let (kind, byte_type): (String, String) = db
        .query_row(
            "SELECT b.media_kind, b.byte_type FROM blob b JOIN attachment a ON a.sha256 = b.sha256
             WHERE a.transfer_name LIKE '%.pluginPayloadAttachment'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(
        (kind.as_str(), byte_type.as_str()),
        ("web_image", "image/png")
    );
    // Files whose record named a type are not read for one; other files
    // that are not media keep `other` with what their bytes showed.
    assert_eq!(
        count(
            &db,
            "SELECT COUNT(*) FROM blob WHERE byte_type IS NOT NULL AND typed_by_bytes = 0
             AND media_kind != 'other'"
        ),
        0
    );
    assert_eq!(
        count(
            &db,
            "SELECT COUNT(*) FROM blob WHERE media_kind = 'other' AND byte_type IS NULL"
        ),
        0
    );
    assert_eq!(a.blobs_by_kind.values().sum::<u64>(), a.blobs);
    // Its thumbnail was made with the others.
    assert_eq!(a.derivatives["thumb"].pending, 0);
}

/// The upgrade on snoopyserver: a schema 5 archive is migrated, then
/// `attachments` types the untyped files and makes their thumbnails, and
/// `derive` makes the animated copies. The result equals a fresh import, and
/// running each step again does nothing.
#[test]
fn a_schema_5_archive_reaches_a_fresh_import() {
    let dir = tempfile::tempdir().unwrap();
    let b = backup(&dir);
    let want = imported(&dir, "fresh");
    derive::run(&Dirs::under(&want), &Options::default()).unwrap();

    let data = imported(&dir, "old");
    derive::run(&Dirs::under(&data), &Options::default()).unwrap();
    downgrade_to_v5(&archive_db(&data));

    // Migration queues the GIFs it can tell from their records.
    drop(archive::open(&Dirs::under(&data)).unwrap());
    let db = archive_db(&data);
    assert_eq!(
        count(
            &db,
            "SELECT COUNT(*) FROM derivative WHERE kind = 'anim' AND status = 'pending'"
        ),
        2
    );
    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM blob WHERE typed_by_bytes = 1"),
        0
    );
    drop(db);

    let run = attachments::run(&b, &Dirs::under(&data), &attachments::Options::default()).unwrap();
    assert_eq!(run.counts.files_read, 0);
    assert!(run.counts.blobs_checked >= 1);
    assert_eq!(run.counts.blobs_typed_by_bytes, 1);
    assert_eq!(run.counts.blobs_unreadable, 0);
    assert_eq!(run.counts.thumbnails_made, 1);

    let again =
        attachments::run(&b, &Dirs::under(&data), &attachments::Options::default()).unwrap();
    assert_eq!(
        (again.counts.blobs_checked, again.counts.thumbnails_made),
        (0, 0)
    );

    let d = derive::run(&Dirs::under(&data), &Options::default()).unwrap();
    assert_eq!(
        d.counts.kinds["anim"].made + d.counts.kinds["anim"].still,
        2
    );
    assert!(canonical_dump(&archive_db(&data)) == canonical_dump(&archive_db(&want)));
    let d = derive::run(&Dirs::under(&data), &Options::default()).unwrap();
    assert_eq!(d.counts.files_started, 0);
}

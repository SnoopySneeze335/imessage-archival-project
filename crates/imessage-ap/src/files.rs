//! Serving attachment files and what was made from them (decision 0014).
//!
//! `GET /api/files/{sha256}/{variant}` answers with one file: a thumbnail,
//! a preview, a video or voice conversion, or the original. Only paths
//! recorded in archive.db are served: the hash names a blob row and the
//! variant a derivative row, so no part of the URL becomes a path.
//!
//! Originals sit on the blob store, which may be spinning disks that sleep;
//! thumbnails, previews and conversions sit in the derived store. The view
//! (`view::file_urls`) points the app at derived files first, so an
//! original is read only when the reader opens, plays or downloads it.

use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

use anyhow::Result;
use rusqlite::{Connection, OptionalExtension};

use crate::{
    blobs,
    dirs::Dirs,
    view::{Body, Item, inline_mime},
};

/// The variants a file is served as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Variant {
    Thumb,
    Preview,
    Video,
    Audio,
    /// The animated copy of an animated GIF (decision 0016).
    Anim,
    Original,
}

impl Variant {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "thumb" => Self::Thumb,
            "preview" => Self::Preview,
            "video" => Self::Video,
            "audio" => Self::Audio,
            "anim" => Self::Anim,
            "original" => Self::Original,
            _ => return None,
        })
    }

    /// The derivative kind this variant is, if any.
    fn derivative(self) -> Option<&'static str> {
        match self {
            Self::Thumb => Some("thumb"),
            Self::Preview => Some("preview"),
            Self::Video => Some("video"),
            Self::Audio => Some("audio"),
            Self::Anim => Some("anim"),
            Self::Original => None,
        }
    }
}

/// A file to send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    pub path: PathBuf,
    pub content_type: String,
    /// May be shown in the page; otherwise it is sent as a download.
    pub inline: bool,
    /// The original's file name, for downloads.
    pub name: Option<String>,
    /// The file is the original from the blob store.
    pub original: bool,
}

/// A hash as the blob store names files: 64 lowercase hex digits.
pub fn valid_sha256(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Finds the file for `sha256` and `variant`, or `None` when the archive
/// has no such blob or the derivative is not done.
pub fn resolve(
    db: &Connection,
    dirs: &Dirs,
    sha256: &str,
    variant: Variant,
) -> Result<Option<Resolved>> {
    if !valid_sha256(sha256) {
        return Ok(None);
    }
    let Some((media, byte_type)) = db
        .query_row(
            "SELECT media_kind, byte_type FROM blob WHERE sha256 = ?1",
            [sha256],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?)),
        )
        .optional()?
    else {
        return Ok(None);
    };
    // The first attachment that brought this file names its type.
    let (mime, name): (Option<String>, Option<String>) = db
        .query_row(
            "SELECT mime_type, transfer_name FROM attachment WHERE sha256 = ?1
             ORDER BY (mime_type IS NULL), id LIMIT 1",
            [sha256],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .unwrap_or_default();
    let original = original_type(
        &media,
        mime.as_deref(),
        byte_type.as_deref(),
        name.as_deref(),
    );
    let blob = || Resolved {
        path: blobs::blob_path(dirs, sha256),
        content_type: original.0.clone(),
        inline: original.1,
        name: name.clone(),
        original: true,
    };
    let Some(kind) = variant.derivative() else {
        return Ok(Some(blob()));
    };
    let row: Option<Option<String>> = db
        .query_row(
            "SELECT path FROM derivative WHERE sha256 = ?1 AND kind = ?2 AND status = 'done'",
            [sha256, kind],
            |r| r.get(0),
        )
        .optional()?;
    Ok(match row {
        None => None,
        // A GIF with one frame has no animated copy, and the original is
        // not served in its place: the thumbnail is what to draw.
        Some(None) if variant == Variant::Anim => None,
        // Browsers use the original as it is: no copy was made.
        Some(None) => {
            let mut r = blob();
            match variant {
                Variant::Video => {
                    // H.264 in an MP4 or QuickTime file (decision 0007);
                    // Chrome plays either when told it is MP4.
                    r.content_type = "video/mp4".into();
                    r.inline = true;
                }
                Variant::Audio if !r.inline => r.content_type = "audio/mp4".into(),
                _ => {}
            }
            Some(r).filter(|r| r.inline)
        }
        Some(Some(rel)) => {
            let path = dirs.derived_file(&rel);
            let content_type = match path.extension().and_then(|e| e.to_str()) {
                Some("webp") => "image/webp",
                Some("jpg" | "jpeg") => "image/jpeg",
                Some("png") => "image/png",
                Some("mp4") => "video/mp4",
                Some("m4a") => "audio/mp4",
                _ => "application/octet-stream",
            };
            Some(Resolved {
                path,
                inline: content_type != "application/octet-stream",
                content_type: content_type.into(),
                name: None,
                original: false,
            })
        }
    })
}

/// The content type an original is sent with, and whether the page may
/// show it. Only images, video and audio of known types are shown; every
/// other file, an HTML or SVG file included, is only downloaded. The
/// record's type comes first, then the type the bytes show for a file
/// typed by them (decision 0016), then the file name's extension.
fn original_type(
    media: &str,
    mime: Option<&str>,
    byte_type: Option<&str>,
    name: Option<&str>,
) -> (String, bool) {
    if let Some(m) = mime.filter(|m| inline_mime(Some(m))) {
        return (m.to_ascii_lowercase(), true);
    }
    if media != "other"
        && let Some(t) = byte_type.filter(|t| inline_mime(Some(t)))
    {
        return (t.to_owned(), true);
    }
    if matches!(media, "web_image" | "image" | "video" | "audio") {
        let ext = name
            .and_then(|n| n.rsplit_once('.'))
            .map(|(_, e)| e.to_ascii_lowercase());
        let guess = match ext.as_deref() {
            Some("jpg" | "jpeg") => Some("image/jpeg"),
            Some("png") => Some("image/png"),
            Some("gif") => Some("image/gif"),
            Some("webp") => Some("image/webp"),
            Some("heic") => Some("image/heic"),
            Some("heif") => Some("image/heif"),
            Some("mp4" | "m4v") => Some("video/mp4"),
            Some("mov") => Some("video/quicktime"),
            Some("mp3") => Some("audio/mpeg"),
            Some("m4a") => Some("audio/mp4"),
            Some("aac") => Some("audio/aac"),
            _ => None,
        };
        if let Some(g) = guess {
            return (g.into(), true);
        }
    }
    ("application/octet-stream".into(), false)
}

/// The `Content-Disposition` for a file: shown in the page, or downloaded
/// under its original name (or "attachment" when it has none).
pub fn disposition(r: &Resolved, download: bool) -> String {
    if r.inline && !download {
        return "inline".into();
    }
    let name = r.name.as_deref().unwrap_or("attachment");
    // A plain-ASCII fallback, and the exact name per RFC 5987.
    let ascii: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_graphic() && c != '"' && c != '\\' || c == ' ' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let encoded: String = name
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect();
    format!("attachment; filename=\"{ascii}\"; filename*=UTF-8''{encoded}")
}

/// Width and height of a WebP image, read from its header. Thumbnails are
/// WebP on the derived store, so this reads a few bytes from the SSD.
pub fn webp_size(path: &Path) -> Option<[u32; 2]> {
    let mut head = [0u8; 30];
    File::open(path).ok()?.read_exact(&mut head).ok()?;
    if &head[0..4] != b"RIFF" || &head[8..12] != b"WEBP" {
        return None;
    }
    let le24 = |b: &[u8]| u32::from(b[0]) | u32::from(b[1]) << 8 | u32::from(b[2]) << 16;
    match &head[12..16] {
        // Lossy: a frame header after the 3-byte start code.
        b"VP8 " if head[23..26] == [0x9d, 0x01, 0x2a] => Some([
            u32::from(u16::from_le_bytes([head[26], head[27]]) & 0x3fff),
            u32::from(u16::from_le_bytes([head[28], head[29]]) & 0x3fff),
        ]),
        // Lossless: 14-bit sizes minus one, after the 0x2f signature.
        b"VP8L" if head[20] == 0x2f => {
            let bits = u32::from_le_bytes([head[21], head[22], head[23], head[24]]);
            Some([(bits & 0x3fff) + 1, ((bits >> 14) & 0x3fff) + 1])
        }
        // Extended: canvas size, 24 bits each, minus one.
        b"VP8X" => Some([le24(&head[24..27]) + 1, le24(&head[27..30]) + 1]),
        _ => None,
    }
}

/// Fills each attachment's and sticker's `thumb_size` from its thumbnail.
pub fn fill_thumb_sizes<'a>(dirs: &Dirs, items: impl IntoIterator<Item = &'a mut Item>) {
    let size = |a: &mut crate::view::AttachmentView| {
        if let (Some(u), Some(h)) = (&a.urls, &a.sha256)
            && u.thumb.is_some()
        {
            let rel = blobs::derived_relative_path("thumb", h, "webp");
            a.thumb_size = webp_size(&dirs.derived_file(&rel));
        }
    };
    for item in items {
        if let Body::Message {
            attachments, card, ..
        } = &mut item.body
        {
            attachments.iter_mut().for_each(size);
            if let Some(img) = card.as_mut().and_then(|c| c.image.as_mut()) {
                size(img);
            }
        }
        for r in &mut item.reactions {
            if let Some(s) = r.sticker.as_mut() {
                size(s);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_are_checked() {
        assert!(valid_sha256(&"a".repeat(64)));
        assert!(!valid_sha256(&"A".repeat(64)));
        assert!(!valid_sha256("../../etc/passwd"));
        assert!(!valid_sha256(&"a".repeat(63)));
    }

    #[test]
    fn only_media_are_shown_inline() {
        assert_eq!(
            original_type("web_image", Some("image/jpeg"), None, None),
            ("image/jpeg".into(), true)
        );
        assert_eq!(
            original_type("other", Some("text/html"), None, Some("page.html")),
            ("application/octet-stream".into(), false)
        );
        assert_eq!(
            original_type("other", Some("image/svg+xml"), None, Some("x.svg")),
            ("application/octet-stream".into(), false)
        );
        assert_eq!(
            original_type("video", None, None, Some("clip.MOV")),
            ("video/quicktime".into(), true)
        );
        assert_eq!(
            original_type("other", Some("application/pdf"), None, Some("a.pdf")),
            ("application/octet-stream".into(), false)
        );
        // A link-preview image stored with no type: its bytes name it.
        assert_eq!(
            original_type(
                "web_image",
                Some("application/octet-stream"),
                Some("image/png"),
                Some("x.pluginPayloadAttachment")
            ),
            ("image/png".into(), true)
        );
        // The bytes never make a file the record calls other inline.
        assert_eq!(
            original_type("other", None, Some("image/png"), Some("x.bin")),
            ("application/octet-stream".into(), false)
        );
    }

    #[test]
    fn downloads_keep_their_name() {
        let r = Resolved {
            path: PathBuf::new(),
            content_type: "application/octet-stream".into(),
            inline: false,
            name: Some("Plan \"v2\" é.pdf".into()),
            original: true,
        };
        let d = disposition(&r, false);
        assert!(
            d.starts_with("attachment; filename=\"Plan _v2_ _.pdf\""),
            "{d}"
        );
        assert!(
            d.ends_with("filename*=UTF-8''Plan%20%22v2%22%20%C3%A9.pdf"),
            "{d}"
        );
        let shown = Resolved { inline: true, ..r };
        assert_eq!(disposition(&shown, false), "inline");
        assert!(disposition(&shown, true).starts_with("attachment"));
    }
}

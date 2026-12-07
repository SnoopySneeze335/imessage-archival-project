# 0014. Serving attachment files

- Status: accepted
- Date: 2026-12-06
- Milestone: 4c-1, Viewer

## Context

Until 4c the viewer drew attachments as labelled chips. The real archive
holds 25,040 attachment files in 19,801 blobs on the blob store (the HDD
array on snoopyserver, decision 0009), and 16,764 thumbnails, 5,665
previews and 691 video and voice conversions on the derived store (the
SSD); 685 videos and 6 images need no copy and are used as they are. The array's
disks spin down when idle, so a page that touched originals while
scrolling would wake them and wait for them. Safari plays video and audio
only from servers that answer HTTP range requests. A stored attachment can
be any file, including HTML or SVG, which must never run as a page of the
app.

## Decision

**One route, keyed by content.** `GET /api/files/{sha256}/{variant}`, behind
the session (decision 0008), with `variant` one of `thumb`, `preview`,
`video`, `audio` or `original`. The hash must be 64 lowercase hex digits and
name a `blob` row; a derived variant must have a `derivative` row with
status `done`. The file path comes from those rows only, never from the
URL. When a derivative's action was `original` (browsers use the file as
it is, decision 0007), the variant serves the blob. Anything else is 404.

- Range, conditional and `HEAD` requests are answered by tower-http's
  `ServeFile`. The response's `Content-Type` is set from the records, not
  guessed from the path.
- The URL names the content, so responses are
  `Cache-Control: private, max-age=31536000, immutable`.
- Only images, video and audio of known types are sent `inline`. Every
  other original is sent as `application/octet-stream` with
  `Content-Disposition: attachment` and its original file name; with
  `nosniff` on every response, a stored HTML or SVG file never runs in the
  app's origin. `?download` sends any original as a download.
- Request logs carry the route pattern only, so no hash or file name is
  logged.

**Derived files first.** The view gives each attachment with a file its
`urls` (`view::file_urls`):

| Media | Inline | Full screen | Plays |
| --- | --- | --- | --- |
| `web_image` | thumbnail | the original | |
| `image` (HEIC, ...) | thumbnail | the preview; the original only while no preview is done | |
| `video` | thumbnail as the poster | | the conversion, or the original when none was needed |
| `voice` | | | the conversion |
| `audio` | | | the original |
| `other` | | | (download only) |

So drawing a conversation reads only thumbnails from the SSD; an original
is read when the reader opens a `web_image`, plays a video that needed no
conversion or an audio file, or downloads it. Video and audio players
have no source until the reader presses Play: Safari ignores
`preload="none"` and fetches a file that is merely on screen (WebKit CI
caught it). The tap sets the source and calls `play()`, which is also the
gesture Safari needs to play with sound. Missing, no
path and not-yet-copied files have no URLs and are drawn as a placeholder
with the file's name and type.

**Thumbnail sizes.** The server reads each thumbnail's width and height from
its WebP header (a few bytes on the SSD) when it sends a window or thread,
so the app sizes images before they load and the virtualized transcript
does not jump. check-render does not read them.

**Stickers and link previews.** A sticker reaction carries the first
attachment of its reaction message as its image. A link preview's card
carries the message's first image attachment. iOS may store preview images
without a type (`.pluginPayloadAttachment`), which the importer classifies
as `other`; those are not drawn, and check-render counts them
(`files.link_previews.no_image_other_files`) so the real archive shows
whether they need their type detected at import.

**check-render** gains `details.files`: drawn attachments with and without a
file, what each loads (thumbnail; full-screen preview or original; played
conversion or original; download only), link previews and sticker
reactions by image. New sums tie them together. `attachment:url` moves from
`view::PENDING` to `FEATURES`, so `PENDING` is empty.

## Consequences

- No archive schema change and no ingester change, so no count check.
- Scrolling never wakes the array; opening a photo saved as JPEG or PNG
  does, once, and the browser caches it.
- A full-screen viewer that moves between a conversation's media, zoom and
  the media gallery come in 4c-2.
- If many link previews turn out to have untyped images, detecting their
  type at import is an ingester change with its own count check.
- Serving any file differently (another origin, inline documents, a
  different cache policy) needs a new decision record.

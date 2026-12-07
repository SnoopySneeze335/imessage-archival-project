# 0016. Animated GIFs, files typed by their bytes, and hiding the list

- Status: accepted
- Date: 2026-12-07
- Milestone: 4c-2b-1, Viewer

## Context

The 4c-1 review found two things the viewer could not draw:

- **GIFs stood still.** Inline images are drawn from their thumbnail, a
  WebP of the first frame (decision 0014), so a GIF moved only once it was
  opened full screen. Drawing the original GIF inline instead would read the
  blob store (the HDD array on snoopyserver, decision 0009) while scrolling,
  which decision 0014 rules out, and GIFs are often several MB.
- **Link-preview images were not drawn.** The 4c-1 render check counted
  2,374 of 2,480 link previews whose only files the importer classed as
  `other`: iOS stores preview images as `.pluginPayloadAttachment` with no
  MIME type or a dynamic UTI, so `MediaKind::classify` (MIME type, UTI,
  extension) had nothing to go on. The files are ordinary JPEGs and PNGs.

Both are importer or derive changes, so they come with a count check. The
4c-2a review also asked for the conversation list to be hidden on a desktop,
so a conversation can fill the window.

## Decision

**Files are typed by their bytes when the record names no type.** A file
whose record classifies as `other` has its first 32 bytes read
(`media::sniff`): JPEG, PNG, GIF and WebP become `web_image`; HEIC/HEIF and
AVIF `image`; MP4 and QuickTime brands `video`; M4A `audio`; CAF `voice`.
Anything else stays `other`. The record still comes first: bytes never
override a type the record names, and a file the record calls `other` that
reads as an image is shown, while one the bytes do not recognise is still
only downloaded.

- `blob.byte_type` records what the bytes showed (`application/octet-stream`
  when nothing matched), and `blob.typed_by_bytes` whether they decided
  `media_kind`. Only files classed `other` by their record are read, so a
  fresh import and an upgraded archive end up with the same rows.
- New files are read right after they are copied. Files already in the
  archive are read by `attachments` (`type_by_bytes`), once each: a blob
  with `media_kind = 'other'` and no `byte_type` is still to do, so an
  interrupted run resumes where it stopped. These reads are a few dozen
  bytes each from the blob store.
- A file typed this way gets the thumbnail and conversions its new kind
  needs, queued and made as for any new file. The file route sends its
  original with the type its bytes showed (decision 0014's rules for what
  may be shown inline are unchanged).

**Animated GIFs get an animated copy on the derived store.** A new
derivative kind, `anim`, is an animated WebP of at most 480 px on its
longest side (quality 75), made by ImageMagick from the coalesced frames.

- It is queued for every `web_image` whose attachment record names a GIF
  (MIME type, UTI or `.gif` name), and for files typed as GIF by their
  bytes. Migration 6 queues the GIFs already in the archive by the same
  record rule.
- `derive --kind gif` makes them. It counts frames first by walking the
  GIF's blocks (no decoding): a GIF with one frame, or a file named GIF
  that is not one, is marked done with the new action `still` and no file;
  its thumbnail is all there is to draw.
- `/api/files/{sha256}/anim` serves the copy; a `still` has no copy and
  the route answers 404 rather than serving the original. The view adds
  `urls.anim` and the label `attachment:animated`; check-render counts
  `files.animated`.
- The app draws `anim` in place of the thumbnail, in a `<picture>` whose
  `prefers-reduced-motion: reduce` source is the thumbnail, so nothing
  moves for a reader who asked for less motion. Full screen still opens
  the original GIF (decision 0014), which reads the blob store once.

**Schema 6.** SQLite cannot change a CHECK constraint in place, so the
migration rebuilds `derivative` with every row and column kept, adding
`anim` to its kinds and `still` to its actions, then adds the two `blob`
columns and queues the GIFs. `stats` gains `blobs_by_kind`,
`blobs_typed_by_bytes` and an `anim` entry under `derivatives`, whose
`still` count appears only when it is not 0.

**The list can be hidden on a desktop.** A button beside the search field
hides the conversation list, and a button at the left of the conversation's
title (or in the empty pane) brings it back. The choice is kept in
`localStorage` (`imessage-ap.sidebar`), like the theme (decision 0011), and
works over plain HTTP. At phone widths the buttons are not shown and the
stored choice is ignored: the list still slides into the conversation.

## Consequences

- Upgrading an archive is `migrate`, then `attachments` (with the backup
  mounted; it copies nothing new, reads the untyped files and makes their
  thumbnails), then `derive`. Each step resumes after a stop and does
  nothing when run again.
- Drawing a conversation still reads only the derived store: thumbnails,
  and now animated copies. The derived store grows by roughly a quarter to
  a half of the GIFs' size; `derive --plan --kind gif` projects it before
  anything is made.
- The count check differs from `jan4-baseline.json` in the schema version,
  the extra import run, the new `stats` keys and the thumbnails and
  derivatives the typed files and GIFs add; record counts do not change.
- Typing more formats by their bytes, drawing originals inline, or serving
  animated copies full screen needs a new decision record.

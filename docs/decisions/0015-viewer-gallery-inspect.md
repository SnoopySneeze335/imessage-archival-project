# 0015. The full-screen viewer, the media gallery and `inspect`

- Status: accepted
- Date: 2026-12-06
- Milestone: 4c-2a, Viewer

## Context

4c-1 (decision 0014) opened one photo at a time, in a viewer that filled the
screen with the image's box, so a click beside the photo landed on the image
and did not close it. The spec asks for a full-screen viewer and a media
gallery grouped by month for each conversation. The real archive has about
17,800 drawn attachments with files (4c-1 run), in 883 conversations, most
of them photos and videos.

The 4c-1 review also asked whether a backup stores where a placed sticker
sits on a bubble, and whether it keeps chat backgrounds, including earlier
ones. Neither question can be answered from the code or the fixture: only
the real backup can tell, and only as counts.

4c-2 was split in two: 4c-2a (this record) changes the view and the web app
only; 4c-2b changes what is imported and converted (animated GIFs inline,
typed link-preview images) with a count check, and draws stickers and
backgrounds from what `inspect` finds.

## Decision

**One list per conversation.** `GET /api/conversations/{id}/media` returns
the conversation's photos and videos, oldest first: every attachment drawn
as a part (decision 0012) that is an image with a `view` URL or a video
with a `play` URL (decision 0014). Stickers, voice messages, audio,
documents, link-preview images and files that are not here are not in it.
Each entry carries its item's position (decision 0011), its part, its time
and its URLs. The list is read from the same `load` the windows use, for
the messages that have an attachment link only, and kept with the
conversation index until an import changes the archive. Reading it opens no
file; the response has no thumbnail sizes, since the gallery crops its tiles.

check-render counts the same set as it walks the items
(`details.media.gallery = images + videos`) and reads every conversation's
list the way the app does (`media.listed = media.in_conversations`, which
counts an item once per conversation it is in), so the two cannot drift.

**The viewer** opens from a photo in a bubble or a tile in the gallery and
moves through the whole conversation's list: the arrow keys, the side
buttons on a desktop, a swipe on a phone. Until the list arrives it shows
the photo opened alone. It shows "N of M" and the time, and offers
Download (the original, as a download) and "Show in conversation", which
closes it and scrolls to the item as threads do. A photo opened from a
thread whose message is in another conversation is shown alone.

- The photo is drawn fitted to the screen, and its box is exactly the
  photo: a click or tap anywhere else closes the viewer (the 4c-1 review).
- Zoom: double-click or double-tap toggles 2.5×, the wheel and a pinch zoom
  around the pointer up to 6×; dragging pans a zoomed photo and stops at
  its edges. Videos are not zoomed and load nothing until Play, as inline.
- What it reads is decision 0014's table: previews where derive made one,
  the original for a photo browsers show as it is. A neighbour is loaded
  ahead only when its full-screen file is a preview or thumbnail (the SSD),
  so moving through photos never reads an original the reader did not open.

**Details and gallery.** The conversation's title opens a details panel, as
in Messages on iOS: its participants (addresses until names arrive in 4d)
and its photos and videos grouped by month in the display timezone, newest
month and newest photo first, four square tiles to a row. The grid is
virtualized and draws thumbnails only. 4c-2b may add the chat's
backgrounds to this panel.

**`imessage-ap inspect --backup <dir>`** reads a backup's sms.db and
Manifest.db read-only (`mode=ro&immutable=1`) and prints JSON: for sticker
attachments, how their messages are typed and linked to a target and how
the archive files them, and which property-list keys appear in
`sticker_user_info`, `attribution_info`, `message_summary_info` and
`payload_data`; for backgrounds, the changed and removed events, their
attachments by UTI and whether the files are in the backup, the keys in
`chat.properties`, files under `Library/SMS/` by first folder, and files
under any folder named for backgrounds or wallpapers, with how many files
each subfolder holds. It prints key names, value types and numeric ranges,
never string values; a key name that is long, has an `@`, five or more
digits or the shape of a GUID is counted as `<other>`; folder names that
are not plain words show as `<x>`. A test runs it on the demo backup and
fails if any of the demo's text, numbers, names, file names or GUIDs
appear, or if it wrote anything into the backup.

**Spotlight** follows its message when the transcript scrolls while it
plays (the 4c-1 review).

## Consequences

- No archive schema or ingester change: a render check, no count check.
- The first viewer or gallery open in a conversation reads its media
  messages once (a few hundred milliseconds for the largest); later opens
  reuse the list.
- Moving through photos saved as JPEG or PNG reads each original as it is
  shown, which may wake the array once; previews (HEIC photos) never do.
- 4c-2b decides from `inspect`'s counts whether placed stickers can be drawn
  where they were placed, and whether backgrounds can be shown, and records
  the outcome.
- Changing what the list holds, or reading originals ahead, needs a new
  decision record.

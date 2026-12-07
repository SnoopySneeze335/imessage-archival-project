# Reference schemas

Schemas, with no data, of the two databases the ingester reads, taken from
the real Jan 4, 2026 backup (iOS 26.1) with the sqlite3 shell's `.schema`.

| File | Database inside the backup |
| --- | --- |
| `sms-schema.sql` | Messages: `HomeDomain/Library/SMS/sms.db` (file `3d/3d0d7e5f…`) |
| `addressbook-schema.sql` | Contacts: `HomeDomain/Library/AddressBook/AddressBook.sqlitedb` (file `31/31bb7ba8…`) |

The fixture generator (`fixtures/generator`) builds its databases from these
files, and its build fails unless the result has exactly these tables,
indexes and triggers. See `fixtures/generator/src/reference.rs` for the few
statements that cannot be executed verbatim (SQLite-internal tables, FTS4
tables with Apple's tokenizer, triggers calling Apple-only functions) and
how each is reproduced.

When a newer iOS version changes the schema, replace these files with a fresh
`.schema` dump (never `.dump`, which includes data) and fix the generator
until its schema check passes again.

## Count-check baseline

`jan4-baseline.json` is the `imessage-ap stats --json` output for the real
Jan 4, 2026 backup. It holds counts only: no message content, names or
addresses. The device name is replaced with `<device name>`; `stats` prints the
real one, so leave it out when updating this file.

| | |
| --- | --- |
| Source backup | Jan 4, 2026 local backup (`backup_date` 1767575013 = 2026-01-04 17:03 PST) |
| iOS version | 26.1 |
| Reader | `imessage-database` 5.0.1, archive schema v5 (Milestone 3b, decision 0007) |
| Checked | 2026-11-08 (schema v1); 2026-11-15 after migrating to v2 and re-importing; 2026-11-15 fresh v3 import plus attachment files; 2026-11-16 v4 thumbnail retry; 2026-11-16 v5 derive queue |

The v2 check migrated the v1 archive in place and re-imported the backup. The
re-import added no records and no versions (0 messages changed) and found the
same 5,381 issues, so every migrated message matched what the v2 ingester
reads. It added the 3,029 edit-history entries that schema v1 did not parse.
All other counts are unchanged from v1.

The v3 check started from an empty data directory: one `ingest`, then
`attachments` in four runs (`--limit 2000`, a run stopped with `docker stop`,
a run that resumed and finished, and a final run that read 0 files). Record
counts are unchanged from v2; `import_runs_succeeded` is 1 because the data
directory was fresh, and attachment runs are not counted there.

- 25,040 files copied, exactly the 25,040 attachments with a file. The other
  2,654 are the 2,652 missing files and 2 records with no path.
- `attachment_bytes_copied` is 49,086,254,711, exactly the crate's
  `attachment_bytes_on_disk`. `blob_bytes` is lower (43,430,863,802) because
  5,239 copies were duplicates of 19,801 distinct files.
- 16,764 thumbnails, one for every image and video blob, none pending. The
  v3 run failed 28 of them on undamaged files: 27 HEIF image sequences and
  1 MP4 with a `chnl` v1 box ([decision 0006](../decisions/0006-decoder-workarounds.md)).
  The first `attachments` run on schema v4 retried exactly those 28, read
  0 files and made all 28, so `thumbnails_failed` and `derivatives_failed`
  are now 0.

The v5 check migrated the v4 archive and ran `derive` with `--cpus=2`
following the real-check steps of the Milestone 3b PR: kind by kind, with a
`--limit` run, a run stopped with `docker stop`, and a final run. No backup
was mounted. Every record and file count is unchanged from v4. All 7,047 pending
derivatives were done, with 0 failed and 0 pending:

| Kind | Done | Made | Used as is | Size |
| --- | --- | --- | --- | --- |
| `preview` (images) | 5,671 | 5,665 | 6 | 1.16 GB |
| `video` | 1,266 | 581 | 685 | 4.91 GB |
| `audio` (voice) | 110 | 110 | 0 | 24 MB |
| `thumb` (from 3a) | 16,764 | 16,764 | 0 | 0.20 GB |

- `derivative_bytes` is 6,295,910,761 (6.30 GB), the sum of the four.
- 685 of the 1,266 videos were already H.264 with browser-ready audio, so
  they need no copy ([decision 0007](../decisions/0007-derive-queue.md)).
- The outputs came in under the plan's estimates: previews 1.16 GB against
  1.4–2.6 GB, and video 4.91 GB against 10–20 GB, mostly because over half
  the videos needed no conversion.

After any change to the ingester, or an upgrade of `imessage-database`, run
the count check again and compare it with this file (see AGENTS.md). Every
difference must be explained in the PR. An expected change, such as a newer
crate decoding more, means replacing this file in that PR and updating the
table above.

The headline counts match the diagnostics SPEC.md first listed, which came from an
unknown legacy imessage-exporter build:

| Measure | Legacy build (old SPEC.md) | Baseline (5.0.1) |
| --- | --- | --- |
| Messages | 371,159 | 371,159 |
| Not linked to a chat | 33 | 33 (26 orphans + 7 recently deleted) |
| Chats | 1,002 | 1,002 |
| Attachment records | 27,694 | 27,694 |
| Files missing (incl. no path) | 2,654 | 2,654 |
| No path | 2 | 2 |
| Attachments with a file | (25,040 implied) | 25,040 |
| Attachment data referenced / on disk | 67.54 / 45.72 GiB | 67.53 / 45.71 GiB (72.52 / 49.09 GB) |

Three handle and chat counts differ. Both builds read the same data but group
it differently:

| Measure | Legacy build (old SPEC.md) | Baseline (5.0.1) |
| --- | --- | --- |
| Handle rows | 1,432 | 1,431 |
| Duplicated chats | 23 | 31 |
| Handles with more than one ID | 87 | 313 |

Duplicate handles removed are 334 in both. The differences, and the archive's
own unique-address and duplicate-chat counts, are explained in
[decision 0003](../decisions/0003-count-check-differences.md); SPEC.md now
shows the 5.0.1 figures. The legacy data sizes were binary gigabytes (GiB);
`imessage-ap stats` and SPEC.md use decimal GB.

## Render check baseline

`imessage-ap check-render` runs every message through the view the web app
draws from ([decision 0010](../decisions/0010-render-model.md)) and prints
counts, with GUIDs for problems. The GUIDs stay with the user; only counts
are recorded here.

### 4a-1 (2026-11-17)

Run on the real archive after moving `archive.db` and `derived/` to the SSD
paths ([decision 0009](../decisions/0009-store-locations.md)):

- The move was checked first. `derived/` held 23,120 files and 6,295,910,761
  bytes before and after, which equals the baseline thumb 16,764 + preview
  5,665 + video 581 + audio 110 files. The `archive.db` copy was byte
  identical (`cmp`). The appdata share is `shareUseCache="only"` on pool
  `ssd_cache` with no secondary storage.
- `stats --json` against `jan4-baseline.json` (`.archive` without `sources`)
  showed no differences, and `derive --plan` showed 0 files.
- Over plain HTTP the viewer showed 371,159 messages, 1,002 conversations,
  27,694 attachments and 1 backup.

| Measure | Count | Note |
| --- | --- | --- |
| Messages | 371,159 | = items + reactions |
| Items drawn | 355,107 | |
| Reactions | 16,052 | |
| Render errors | 0 | |
| Items in several conversations | 0 | |
| `unknown`, `problem:unknown_item_type`, `problem:unknown_associated_type` | 0, 0, 0 | |
| `recovered` | 7 | as in the baseline |
| `problem:orphan` | 26 | as in the baseline |
| `problem:reaction_target_missing` | 69 | as in decision 0003 |
| Event kinds | 999 | |
| `media:other` | 179 | |
| Conversations listed | 883 | of 1,002 chats: see 3 below |
| `problem:empty` | 43 | see 1 |
| `file:missing`, `file:no_path` (items) | 38, 2 | see 2 |
| `audio_message`, `media:voice` (items) | 113, 110 | see 2 |
| `reaction:removed` | 0 | see 4 |
| `reply` (items) | 69,091 | baseline `replies` is 73,219: see 5 |
| `problem:reply_target_missing` | 306 | see 6 |

Six of these needed explaining. Each now has its own counts in
check-render's `details` section (and in `problem:empty:*`), so the next run
answers it directly. Every new count has a case in the demo archive and a
test that the parts add up to the totals.

1. **43 empty messages.** Messages with no text, no subject, no shown
   attachment and no balloon. The next run splits them by reason:
   `problem:empty:no_body` (no text and no attributedBody in any version),
   `body_undecoded` (a body the crate could not decode), `blank_text`, and
   `only_hidden_attachments`. Messages whose text holds an attachment
   placeholder (U+FFFC) but which have no attachment record are no longer
   empty. They are drawn as an "attachment not in the backup" placeholder,
   `file:no_record`, and counted in `attachments.unrecorded_placeholders`.
2. **66 missing files against 38 items.** `file:*` labels count items, and
   only visible attachments. `details.attachments` now counts files, split
   into on items and visible, on items and hidden, and on reactions, with
   `missing_on_messages` and `no_path_on_messages` matching `stats`. One item
   can hold several missing files (the demo has one with two).
   `details.audio_messages` splits the 113 voice messages into `voice`,
   `other_media` by kind, `hidden_only`, `no_record` (a voice message iOS
   deleted without keeping it), `no_attachment` and `unsent`.
3. **883 of 1,002 chats listed.** The list holds chats with at least one
   item. `details.conversations` counts the other 119 as `no_messages` or
   `reactions_only` (a reaction delivered into another chat row for the same
   person). They stay unlisted.
4. **No reaction removals took effect.** `details.reactions` counts reaction
   rows as adds and removals, and each removal as `removals_matched`,
   `removals_without_add` or `removals_other_kind`. If iOS deletes a tapback
   when it is taken back, removal rows come out as `removals_without_add`.
5. **4,128 fewer replies than `stats`.** `stats` counts every message with
   `reply_to_guid`. Reactions inside a thread carry one too, but they are
   drawn on their target, not as replies. `details.replies` gives
   `on_items + on_reactions + self_reference = with_reply_to`.
6. **306 replies whose original is missing.** The view looks the original up
   across the whole archive, so these originals are in no imported backup.
   The likely cause is that they were deleted on the phone before Jan 4, and
   Recently Deleted keeps messages for only 30 days. `details.replies` counts
   the distinct missing originals (`target_missing_distinct`), and how many of
   them a reaction also points at (`target_missing_also_reacted_to`). The demo
   has a case. Milestone 4b draws these replies with a "message not
   available" quote, not as an error.

### 4a-1 re-check (2026-12-06)

Second run on the real archive. Totals are unchanged: 371,159 messages =
355,107 items + 16,052 reactions, 0 render errors. Four of the six
breakdowns reconcile; two are known counting gaps in `check-render`, to be
fixed in 4a-2.

Reconciles:

- **Empty messages:** 37, all `blank_text`; `no_body`, `body_undecoded` and
  `only_hidden_attachments` are 0. The reasons sum to the total. The 6 fewer
  than the 43 in the first run match the placeholder change (`file:no_record`
  is 19).
- **Missing files:** `missing_on_messages` 66 = 47 on visible items + 19 on
  hidden items; `no_path_on_messages` 2. The 47 visible files sit on 38 items
  (`file:missing` 38). Visible, hidden, reaction and ownerless files sum to
  the 27,694 records.
- **Unlisted chats:** 1,002 - 883 = 119 = 118 `no_messages` + 1
  `reactions_only`.
- **Replies on reactions:** 69,091 on items + 4,128 on reactions + 0 self
  references = 73,219 with `reply_to_guid`. 306 replies have a missing
  original (57 distinct, 9 also reacted to).

Known counting gaps, not explained:

1. **Voice messages.** `details.audio_messages` parts sum to 115 (109 voice
   + 4 other media + 2 unsent) against `audio_message` 113. The 2 unsent are
   the likely difference, but this is not confirmed. Also `media:voice` is
   110 against `details.audio_messages.voice` 109, with no known cause.
2. **Reaction rows.** 15,921 adds + 62 removals = 15,983 of 16,052 rows. The
   69 `target_missing` rows are counted in neither adds nor removals. All 62
   removals are `removals_without_add`, and `reaction:removed` is 0, as
   predicted.


### 4a-2: what the next run should show

4a-2 closes both gaps. check-render now lists every identity under `sums`
(in `--json`) and in a "Sums" section at the end of the table, each with
the total, the sum of its parts and `ok` or `DIFFERS`.

- **Voice messages.** Every part is counted in the same walk over the items.
  `audio_messages.total` (115 in the re-check) = `drawn` + `unsent` +
  `not_messages` + `on_reactions`, and `drawn` equals the `audio_message`
  label (113). The two unsent voice messages are expected under `unsent`,
  which used to be a separate query. `media:voice` (110) = `voice` (109) +
  `voice_on_other_messages`, expected 1: a voice file on a message not
  flagged as a voice message.
- **Reaction rows.** Every row is folded. `reactions.rows` (16,052) = `adds`
  + `removals` + `unknown_kind`, and also `on_targets` rows + `target_missing`
  rows. The 69 rows on missing targets are now split into their own adds and
  removals, and equal `problem:reaction_target_missing`.

The JSON shape changed: `audio_messages` gains `drawn`, `not_messages`,
`on_reactions` and `voice_on_other_messages`; `reactions` has top-level
`adds`, `removals` and `unknown_kind`, the old flattened tally moved under
`on_targets`, and `target_missing` is now a tally, not a count.

### 4a-2 (2026-12-06)

Run with the 4a-2 image (PR #12). Totals are unchanged: 371,159 messages =
355,107 items + 16,052 reactions, 883 conversations, 0 render errors. Both
counting gaps from the 4a-1 re-check are closed:

- **Voice messages.** `audio_messages.total` 115 = 113 `drawn` + 2 `unsent` +
  0 `not_messages` + 0 `on_reactions`. `drawn` 113 = 109 `voice` + 4
  `other_media` (all `audio`) + 0 `hidden_only` + 0 `no_record` + 0
  `no_attachment`. The second gap was `voice_on_other_messages`, 1: a voice
  file on a message not flagged as a voice message, so `media:voice` 110 =
  109 + 1.
- **Reaction rows.** 16,052 = 15,989 adds + 63 removals + 0 unknown kinds.
  On targets in the archive: 15,921 adds + 62 removals, all 62 without an
  earlier add, 0 replaced, 15,921 standing. On missing targets: 68 adds + 1
  removal = the 69 rows of `problem:reaction_target_missing`.

No tapback was ever replaced (`replaced` 0) and no removal matched an add.
That suggests iOS keeps only the newest reaction row per person and deletes
a reaction's add when it is taken back, leaving the 63 removal rows without
one. Either way, nothing is drawn for them.

### 4b-1: what the next run should show

4b-1 ([decision 0012](../decisions/0012-parts-quotes-threads.md)) changes
how items are drawn, not which messages are items. Every 4a-2 count stays
the same: 371,159 = 355,107 + 16,052, 0 render errors, 306
`problem:reply_target_missing`, 37 `problem:empty` (all `blank_text`), 19
`file:no_record`, 7 `recovered`, 999 events. New counts:

- `reply:quote` = 69,091 replies on items − 306 = **68,785**, matching
  `details.replies.quoted`.
- `details.parts.reactions_drawn` should be **15,921**, the standing
  reactions on targets in the archive, split into `reactions_in_range` and
  `reactions_out_of_range`. A large `out_of_range` means the part numbering
  differs from iOS's.
- `details.edits`: `edited` = `with_history` + `without_history`, and
  `versions`, the history rows on drawn items. The baseline's 3,029 counts
  `message_edit` rows, so `versions` should be at most 3,029.
- `unsent_part`, `parts` and `thread` are counted for the first time.


### 4b-1 (2026-12-06)

Run with the 4b-1 image (PR #13). Every 4a-2 count stayed the same:
371,159 messages = 355,107 items + 16,052 reactions, 883 conversations, 0
render errors, 37 `problem:empty` (all `blank_text`), 19 `file:no_record`,
7 `recovered`. The 4b-1 sums all add up from the shared counts:

- **Replies.** 73,219 with `reply_to_guid` = 69,091 on items + 4,128 on
  reactions + 0 self references. `reply` 69,091 = `reply:quote` 68,785 + 306
  with a missing original (57 distinct, 9 also reacted to), and
  `replies.quoted` is 68,785, as predicted.
- **Edits.** `edited` 1,500 = 1,490 `with_history` + 10 `without_history`;
  `edit_history` 1,490. `versions` is 3,029, exactly the baseline's
  `message_edit` rows, so every history row lands on a drawn item.
- **Parts.** 3,344 items have more than one part. `reactions_drawn` 15,921
  (the standing reactions) = 15,910 in range + 11 out of range. The 11 are
  drawn on the last part; so few means the part numbering rebuilt from the
  stored text matches iOS's.
- **First counts.** `thread` 17,670 originals with replies; `unsent_part` 9,
  matching `edits.unsent_part_items`.

### 4b-2: what the next run should show

4b-2 ([decision 0013](../decisions/0013-balloons-and-effects.md)) adds
cards and effects, and fixes the tapback badge colour. Which messages are
items does not change: 371,159 = 355,107 + 16,052, 883 conversations, 0
render errors, and every 4b-1 count stays the same, with one exception: a
poll vote is no longer counted as `balloon:app`, so `balloon:app` drops by
the number of votes that carried the Polls bundle ID.

- **Badge colour.** `details.reaction_badges` splits the 15,921 drawn
  reactions into `mine_on_mine`, `mine_on_theirs`, `theirs_on_mine` and
  `theirs_on_theirs`, and the badges they make into `blue` and `gray`.
  `theirs_on_theirs` is how many reactions were drawn blue by mistake
  before. `sender_mismatch` (drawn) and `sender_mismatch_rows` (every row)
  count reactions whose "from me" disagrees with their sender; both are
  expected to be 0, which would confirm the bug was only in the colour. Any
  that are not 0 are listed with GUIDs under
  `problem:reaction_sender_mismatch`.
- **Balloons.** `details.balloons.url` and `.app` split `balloon:url` and
  `balloon:app` by kind and by how the payload was read (`content`,
  `no_payload`, `unreadable`, `empty`, `opaque`). `link_preview:content` +
  `link_preview:url_only` = `balloon:url`; `app:content` + `app:no_content`
  = `balloon:app`. `problem:balloon_unreadable` lists payloads no parser
  read. `details.balloons.polls` counts polls, options and votes.
- **Effects.** `details.effects.bubble` and `.screen` count effects by name;
  each sums to `effect:bubble` or `effect:screen`. A name `other` means a
  style ID this version does not name.

### 4b-2 (2026-12-06)

Run with the 4b-2 image (PR #14). Which messages are items did not change:
371,159 messages = 355,107 items + 16,052 reactions, 883 conversations, 0
render errors. The shared output held the totals and the new 4b-2 details;
every identity below was recomputed from those counts and holds.

- **Badge colour.** The 15,921 drawn reactions are 112 `mine_on_mine` +
  6,089 `mine_on_theirs` + 6,711 `theirs_on_mine` + 3,009
  `theirs_on_theirs`. They make 15,042 badges = 6,079 blue + 8,963 gray.
  `sender_mismatch` and `sender_mismatch_rows` are both 0 (and
  `problem:reaction_sender_mismatch` is 0), so the 4b-1 bug was only in the
  colour: 3,009 reactions on other people's messages were drawn blue.
- **Link previews.** `balloon:url` 2,480 = 2,386 `link_preview:content` +
  94 `link_preview:url_only`. The 94 are 48 `no_payload` + 6 `unreadable` +
  40 `empty`, and `problem:balloon_unreadable` is 6. By kind: 2,299 `link`,
  122 `place`, 46 `app_store`, 7 `music`, 6 `collaboration`.
- **App balloons.** `balloon:app` 1,935 = 1,856 `app:content` + 79
  `app:no_content`. The 79 are 77 `opaque` (the 77 Digital Touch cards) + 1
  `no_payload` + 1 `empty`; none unreadable. By kind: 1,529 `app`, 248
  `fitness`, 77 `digital_touch`, 44 `find_my`, 13 `slideshow`, 12
  `apple_pay`, 11 `check_in`, 1 `poll`. No handwriting.
- **Polls.** 1 poll (`app:poll` 1) with 2 options and 0 updates; 4 vote
  messages, all read (`votes` 4, `poll_vote` 4).
- **Effects.** `effect:bubble` 38 = 27 `slam` + 6 `invisible_ink` + 3
  `loud` + 2 `gentle`. `effect:screen` 58 = 24 `echo` + 17 `lasers` + 7
  `confetti` + 4 `balloons` + 4 `fireworks` + 1 `sparkles` + 1 `spotlight`.
  No `other`.

4b-1's `balloon:app` was not recorded, so the drop by the 4 poll votes
that 4b-2 predicted cannot be confirmed from these notes.

### 4c-1: what the next run should show

4c-1 ([decision 0014](../decisions/0014-serving-attachments.md)) gives every
drawn file its URLs and adds poll voters. Which messages are items does not
change: 371,159 = 355,107 + 16,052, 883 conversations, 0 render errors, and
every 4b-2 count stays the same. `view::PENDING` is empty, and
`attachment:url` is counted as a feature for the first time.

- **Files.** `details.files` counts attachments drawn as parts (attachments
  on link-preview and app-balloon messages are not parts). `drawn` =
  `with_urls` + `no_file`. `no_file` should be about the 47 missing
  visible files from the 4a-1 re-check, plus up to the 2 with no path, less
  any that sit on balloon messages; anything far from that needs a look.
  `with_urls` = `view` + `play` + `download_only`; `view` = `view_preview`
  + `view_original`; `play` = `play_converted` + `play_original`.
  `play_original` counts videos and audio files used as they are (685 video
  blobs needed no conversion), and `view_original` photos browsers show as
  they are. `thumb` should be close to `view` + the videos.
- **Link previews.** `files.link_previews.total` = `balloon:url` (2,480) =
  `with_image` + `image_missing` + `no_image`. `no_image_other_files` is
  the key count: link previews whose message has attachments, none of them
  typed as an image. A large number means iOS stores preview images
  without a type and they need detecting at import.
- **Sticker reactions.** `files.stickers.total` = `with_image` +
  `image_missing` + `no_image`, counted on drawn reactions.
- **Poll voters.** `balloons.polls.votes` (4) = `voters_you` +
  `voters_sender` + `voters_payload`. `voter_handles_are_addresses` says how
  many of the voters named by their message's sender have a payload handle
  equal to that sender's address, which shows what iOS stores as
  `participantHandle`.

### 4c-1 (2026-12-06)

Run with the 4c-1 image (PR #15). Which messages are items did not change:
371,159 messages = 355,107 items + 16,052 reactions, 883 conversations, 0
render errors; `file:no_record` 19 and `balloon:url` 2,480 as before. The
shared output held the totals, the file labels and `details.files`; every
identity below was recomputed from those counts and holds.

- **Files.** 17,854 attachments drawn as parts = 17,814 with URLs + 40
  with no file, and the 40 are `file:missing` 38 + `file:no_path` 2. Of the
  17,981 visible files (17,932 ok + 47 missing + 2 no path), 127 are not
  drawn as parts, 9 of them missing: a link-preview or app-balloon message
  is one card part, so its files are not parts. So `no_file` matches the
  missing visible files drawn as parts, as predicted.
- **What each file loads.** 17,814 = 16,123 to view + 1,515 to play + 176
  download only. View: 5,902 previews + 10,221 originals (photos browsers
  show as they are). Play: 1,488 through a `video` or `audio` variant + 27
  originals. The 1,488 include the videos derive marked `original` (no
  conversion needed): their `video` variant serves the blob, so they read
  the original when played but are counted as converted; the 27 are audio
  files and videos with no `video` derivative. 17,501 have a thumbnail.
  353 originals are not sent inline (documents, unknown types and formats
  browsers cannot show); `media:other` is 179.
- **Link previews.** 2,480 = 1 with an image + 0 missing + 2,479 with no
  image attachment, and 2,374 of those 2,479 have attachments typed `other`.
  Decision 0014 expected this: iOS stores preview images untyped
  (`.pluginPayloadAttachment`), so they need their type detected at import
  (4c-2).
- **Sticker reactions.** All 681 drawn sticker reactions have their image.
- **Poll voters.** 4 votes = 1 by you + 3 named by their sender + 0 by the
  payload alone. All 3 payload handles equal the sender's address, so iOS
  stores the voter's own address as `participantHandle`.

### 4c-2a: what the next run should show

4c-2a ([decision 0015](../decisions/0015-viewer-gallery-inspect.md)) adds
the viewer's media list. Which messages are items does not change: 371,159
= 355,107 + 16,052, 883 conversations, 0 render errors, and every 4c-1
count stays the same.

- **Media.** `details.media.gallery` = `images` + `videos`: the photos with
  a full-screen view and the videos with something to play, among the
  attachments drawn as parts. It should be a little under `files.view` +
  the videos in `files.play` (about 16,000 to 17,500), since sticker parts
  and voice and audio files are left out. `media.listed` (every
  conversation's list, read the way the app reads it) must equal
  `media.in_conversations` (the same set, counted once per conversation an
  item is in, so at least `gallery`).

`inspect` is new and prints counts and Apple's key names only. What to look
at:

- **Stickers.** `messages` = `archived_as_reactions` + `archived_as_items`.
  Stickers drawn as separate messages are the `archived_as_items`; how many
  of them name a target (`items_naming_a_target`, `by_target_form`) and
  which keys `sticker_user_info`, `attribution_info` and
  `message_summary_info` hold (position, scale or rotation would show as
  numeric keys with ranges) decide whether 4c-2b can place them on the
  bubble.
- **Backgrounds.** `changed_events` and `removed_events` should match
  check-render's `event:background_changed` and `event:background_removed`.
  `changed_events_with_attachments` and `event_attachment_files_in_backup`
  say whether each change kept its picture; `background_folders` and its
  `subfolders_by_files` say whether the backup holds background files and
  whether a chat keeps more than one; `chat_properties.keys` shows how a
  chat names its current background.

### 4c-2a (2026-12-07)

`check-render` was not run with the 4c-2a image; the 4c-2b-1 run checks the
two media sums along with its own (below).

`inspect` on the Jan 4 backup, counts and key names only:

- **Stickers.** 1,208 sticker attachments on 1,203 messages = 687 archived
  as reactions + 516 as items. By `associated_message_type`: 516 standalone
  stickers (0), 683 placed on a message (1000) and 4 sticker tapbacks
  (2007). The 687 name their target as `p:N/` 678, `bp:` 7 and bare 2; 681
  targets are in the backup and 6 are not (the 681 drawn sticker reactions
  of the 4c-1 run). `associated_message_range_length` is set on all 687,
  `range_location` on 3. No standalone sticker names a target, and none has
  a balloon.
- **Where a placed sticker sits.** `sticker_user_info` is on all 1,208, and
  exactly 683 carry `sxs`, `sys`, `ssa`, `sro`, `spw`, `sli` and `sai`:
  the placed stickers. 674 of the 683 store them as strings, so the ranges
  `inspect` reports come from the 9 numeric ones: `sxs` 0.18–1.22, `sys`
  −0.002–0.91, `ssa` 0.33–4.57, `sro` −0.33–0.98, `spw` 103–334, `sli` and
  `sai` 0. These read as a position relative to the bubble, a scale, a
  rotation in radians and the bubble's width when placed, so 4c-2b-2 can
  draw placed stickers where they were put.
- **Backgrounds.** 2 `background_changed` events and 0 removed; neither
  change has an attachment, so the backup keeps no earlier backgrounds. Of
  1,002 chats, 1 has `backgroundProperties` (and a `backgroundChannelGUID`);
  the only candidate files are 2 extension-less files in
  `HomeDomain/Library/MessagesMetaData/TranscriptBackgroundCache`, which
  nothing ties to that chat. Backgrounds stay out of v1 (decision in
  4c-2b-2).

### 4c-2b-1: what the next run should show

4c-2b-1 ([decision 0016](../decisions/0016-animated-gifs-typed-files.md))
types untyped files by their bytes and adds animated copies of GIFs. Run
the count check first (`ingest`, then `stats --json`), then `attachments`,
`derive`, `stats --json` again and `check-render --json`.

**Count check against `jan4-baseline.json`**, after `ingest` and before
`attachments`. Record counts do not change:

| Key | Baseline | Expected |
| --- | --- | --- |
| `archive_schema_version` | 5 | 6 |
| `import_runs_succeeded` | 1 | 2 (the re-import, which adds 0 records) |
| `blobs_by_kind`, `blobs_typed_by_bytes` | (new) | by kind, summing to 19,801; 0 typed yet |
| `derivatives.anim` | (new) | `pending` = the GIFs migration 6 queued from their records |
| `derivatives_pending` | 0 | the same number |

Everything else matches the baseline. After `attachments` and `derive`:
`blobs_typed_by_bytes` is the number of untyped files read as media
(expected about 2,400, mostly link-preview images), `blobs_by_kind.other`
drops by it, `thumbnails_made` and `derivatives.thumb` rise by those that
are images or videos, `derivatives.preview` and `.video` by any HEIC or
video among them, `derivatives.anim` splits into `made` (animated) and
`still`, and `derivative_bytes` rises by all of it. `blobs`, `blob_bytes`
and every record count stay the same, and `derivatives_pending` is 0.

**check-render.** Which messages are items does not change: 371,159 =
355,107 + 16,052, 883 conversations, 0 render errors.

- The two 4c-2a media sums hold: `media.gallery = images + videos`, and
  `media.listed = in_conversations`.
- `files.link_previews.with_image` rises from 1 towards 2,375, and
  `no_image_other_files` falls from 2,374 by the same amount; what is left
  are files whose bytes are not an image.
- `files.animated` and `attachment:animated` count GIFs drawn moving;
  `media:web_image` rises and `media:other` falls by any typed file drawn
  as a part, and `media.gallery` rises with them.


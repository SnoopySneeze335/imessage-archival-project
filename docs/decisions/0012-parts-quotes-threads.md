# 0012. Message parts, reply quotes, threads, edits and placeholders

- Status: accepted
- Date: 2026-12-06
- Milestone: 4b-1, Viewer

## Context

4a drew every message as one bubble, with attachments, reactions, replies
and edits as labelled chips or flags. The real archive (counts only) has
16,052 reaction rows, 73,219 messages with `reply_to_guid` (306 whose
original is in no backup), 3,029 edit-history rows, 7 recovered messages,
37 blank messages and 19 attachment placeholders with no record. 4b-1 draws
them as Messages does, with nothing new in archive.db, so no count check is
needed.

## Decision

**Parts.** The view splits a message into parts, numbered as iOS numbers
the body that reactions (`target_part`) and replies (`reply_to_part`) refer
to: each text run between attachment placeholders (U+FFFC), and each
placeholder in order. The k-th placeholder takes the k-th attachment record;
a placeholder with no record left is `no_record`; records beyond the
placeholders follow at the end. Blank text runs are not parts. Hidden
attachments keep their number but are not drawn. A link preview or app
balloon is one part. Each drawn part is its own bubble; the tail goes on the
last.

This rebuilds iOS's numbering from the stored text instead of re-reading
`attributedBody`, so it can drift from iOS. Any drift is counted: a reaction
naming a part past the last is drawn on the last part and counted in
check-render's `details.parts.reactions_out_of_range`.

**Reactions** sit as a badge on the corner of the part they name: up to three
different glyphs and a count. Tapping lists who reacted with what (addresses
until names arrive in 4d). Sticker reactions show a glyph until 4c can show
the image. Removals and reactions on missing targets draw nothing, as in 4a.

**Replies and threads.** `reply_to_guid` is iOS's thread original, so every
reply quotes the original, at the part `reply_to_part` names (the first part
when that number is past the last). The server builds the quote: the sender,
and the part's text cut to 200 characters, or what the part is ("Photo",
"Voice message"), or "Unsent message". An original in no backup gives an
unavailable quote, drawn "Message not available" and still counted under
`problem:reply_target_missing`. Quoted originals are loaded without their
own quotes, so quotes never nest.

Each original carries its reply count ("N replies"). `GET
/api/messages/{guid}/thread` returns the original (when in the archive), up
to 500 replies oldest first and the total, each with its conversation and
position from the conversation index (decision 0011). "Show in conversation"
scrolls to that position, opening the other conversation first if needed,
and highlights the item.

**Edits.** Edited items carry every version of each edited part from
`message_edit`, oldest first. "Edited" under the message opens them. An
edited message with no stored history still says "Edited", and check-render
counts it (`details.edits.without_history`).

**Unsent parts** come from the `rp` list in the current version's
`message_summary_info` (the version from the newest backup, decision 0004).
The note reads "You unsent part of this message". It is read for every
message, not only edited ones, because iOS need not set `date_edited` when a
part is unsent. A message whose every part is unsent stays an `unsent` item.

**Placeholders.**

| Case | Drawn as |
| --- | --- |
| `problem:empty:blank_text` | A bubble in the sender's colour: "Blank message" |
| `problem:empty:no_body` | The same bubble: "No content in the backup" |
| `problem:empty:body_undecoded` | The same bubble: "This message couldn't be read" |
| `problem:empty:only_hidden_attachments` | The same bubble: "Hidden attachment" |
| `file:no_record` | A part: "Attachment not in the backup" ("Voice message not in the backup" for a voice message) |
| `recovered` | The message, with "Recovered from Recently Deleted" under it |
| `unsent` | A centred line: "You unsent a message" (or "a voice message") |

No item is hidden. Every problem keeps its place and time in the
conversation and stays counted with its GUIDs.

**check-render** gains `details.edits` and `details.parts`, `quoted` under
`details.replies`, and these sums:

- `reply` = `reply:quote` + `problem:reply_target_missing`
- `replies.on_items` = `quoted` + `target_missing`
- `edited` = `with_history` + `without_history`, and `edit_history` =
  `with_history`
- `parts.reactions_drawn` = `in_range` + `out_of_range`

## Consequences

- A window costs a few more queries: quoted originals, reply counts, edit
  history and current versions, all by primary key or the existing indexes.
- If iOS's part numbering differs from the stored text, reactions land on
  the last part instead of being lost, and `reactions_out_of_range` shows how
  often.
- The PENDING list shrinks to `link_preview:content` (4b-2) and
  `attachment:url` (4c).
- Changing how parts are numbered or how a placeholder is drawn needs a new
  decision record.

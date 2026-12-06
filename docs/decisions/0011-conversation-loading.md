# 0011. Loading the conversation list and conversations

- Status: accepted
- Date: 2026-12-06
- Milestone: 4a-2, Viewer

## Context

The viewer has to open any of about 880 conversations and scroll smoothly
through ones with 10,000 or more messages, on a Windows PC and an iPhone,
from an archive of 371,159 messages. The spec asks for long conversations to
"load in windows", and for the list to sort by most recent or alphabetically
with search at its top.

The archive has an index on `message (chat_id, sent_at)` but none on
`message_chat (chat_id)`, which is what decides the conversations
`check-render` draws (decision 0010). Adding an index means an archive
schema change and a count check. Keyset paging (`before=<time>`) would also
only let the app walk a conversation from one end; it could not jump to a
point or draw a scrollbar for the whole conversation.

## Decision

**An in-memory index of every conversation's items.** The server builds
`view::conversations::Index` the first time the list or a window is asked
for: the same `Timeline` that `check-render` walks (every conversation's
message ids in order, reactions left out), plus each chat's name, style and
participants. For the real archive it holds about 355,000 ids, a few MB.

- The index is keyed on the newest `import_run` id and the newest `message`
  id, read on every request. An import changes the key and the next request
  rebuilds the index. Nothing else writes messages.
- No archive schema change, so no count check.

**The list** (`GET /api/conversations`) holds every chat with at least one
item, plus "Unfiled" when some message is in no chat: exactly the
conversations `check-render` counts as listed. Each entry carries its name
(or none, so the app shows the addresses until names arrive in 4d), the
participants' addresses, whether it is a group, its item count and its
newest item. The server sorts by newest item; sorting A-Z and searching by
name or number happen in the browser, over the whole list.

**Windows by position** (`GET /api/conversations/{id}/items?start=&end=`,
at most 300 items). The app knows each conversation's item count from the
list, so the virtualized transcript (TanStack Virtual) has the full height
from the start, opens at the newest message, and loads aligned windows of
100 around what is on screen as the reader scrolls or drags the scrollbar.

**Layout on the server.** Each item in a window carries `separator` (a gap
of an hour or more since the item before), `run_start` and `run_end` (a
sender's run of bubbles; events break runs). The window is read with one
neighbour on each side, so the flags are the same in every window; a test
checks that. Times are formatted in the browser in the display timezone.

**The theme** (system, light or dark) is kept in the browser's
`localStorage`, which works over plain HTTP. The settings page in Milestone
4d may move it into user.db with the other settings.

## Consequences

- The first request after a start, or after an import, waits for the index
  to build (one read of every conversation, as `check-render` does); it is
  logged with its time. Later requests read only the window asked for.
- Any part of a long conversation is one request away, which Milestone 5's
  jump-to-result needs too: it can open a window around a message's
  position.
- The list count and `check-render`'s `conversations` cannot drift apart,
  since both come from `Timeline`.
- Changing what a conversation lists, or moving to an archive index for
  paging, needs a new decision record.

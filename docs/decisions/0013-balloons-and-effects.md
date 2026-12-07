# 0013. Link previews, app balloons and effects

- Status: accepted
- Date: 2026-12-06
- Milestone: 4b-2, Viewer

## Context

Until 4b-2, link previews and iMessage app balloons were drawn as chips
("Link preview", "App message"), and messages sent with an effect carried
only a flag. What each one shows is in the message's `payload_data`, which
every backup stores and archive.db keeps per version (decision 0004). The
rules forbid any outbound request at runtime, including link-preview
fetching, and v1 does not draw handwriting or Digital Touch strokes.

## Decision

**Cards from the stored payload only.** The view reads the current
version's `payload_data` (the newest backup's, decision 0004) and parses it
with imessage-database's own parsers. Nothing is fetched by the server or
the browser. Each balloon becomes one `card` on its message, with a kind:

| Balloon | Kind | Drawn from |
| --- | --- | --- |
| Link preview (`URLBalloonProvider`) | `link`, or `music`, `app_store`, `place`, `collaboration` when the payload says so | title, summary, site name, URL |
| Apple Cash | `apple_pay` | the app's caption and centre text |
| Check In | `check_in` | expected / was expected / checked in, and its time |
| Polls | `poll` | options, and votes counted from the vote messages |
| Find My, Fitness, Photos, Business Chat, any other app | `find_my`, ..., `app` | app name, captions |
| Handwriting, Digital Touch | `handwriting`, `digital_touch` | a labelled card; the drawing is not shown in v1 |

A card names how its payload was read: `content`, `no_payload`,
`unreadable`, `empty` or `opaque` (handwriting and Digital Touch, not
parsed). A card with nothing to show still draws its app's name and a note,
never an error. A link preview with nothing read draws the first `http(s)`
URL in the message text and its host.

**Links open only when tapped.** A card's URL is passed on only when it is
`http` or `https`. It is drawn as a link with `target="_blank"`,
`rel="noopener noreferrer"` and no referrer, so it opens in a new tab only
when the reader taps it. Preview images and icons are attachments of the
message and wait for Milestone 4c; until then the card shows a glyph for its
kind.

**Polls.** A poll's votes are messages in the poll's chat that name it in
`associated_message_guid` (bare or with a `p:N/` prefix), read in the order
they were sent; the newest poll update that reads gives the options. A vote
(`associated_message_type` 4000) is drawn as its own text, not as a balloon,
as imessage-database classifies it.

Each option also lists its voters (added in 4c-1, from the 4b-2 review). A
vote payload names each voter by a `participantHandle`; the vote message it
came in says who sent it. A vote message you sent shows "You"; one from
someone else that names a single handle shows the sender's address (names
arrive in 4d); otherwise the handle as stored. check-render counts voters
by which of the three named them (`polls.voters_you`, `voters_sender`,
`voters_payload`, summing to `votes`) and how many payload handles equal
the sender's address, so the real archive shows what iOS puts there.

**Effects.** Each effect has a name from its style ID (`slam`, `loud`,
`gentle`, `invisible_ink`; `confetti`, `balloons`, `fireworks`, `lasers`,
`heart`, `sparkles`, `echo`, `spotlight`, `shooting_star`; `other` for one
this version does not name). The message says "Sent with ..." and offers
Replay; nothing plays by itself. Loud and gentle keep their final size,
invisible ink stays blurred until tapped, and screen effects play once over
the page, in CSS only. With "reduce motion" set, Replay is not offered.

**Labels and check-render.** `link_preview:content` leaves `view::PENDING`.
New labels: `link_preview:url_only`, `app:content`, `app:no_content`,
`app:poll` and `problem:balloon_unreadable` (a payload no parser read, with
its GUIDs). check-render's `details.balloons` counts link previews and app
balloons by kind and by how their payload was read, and polls by options and
votes; `details.effects` counts effects by name. New sums tie each label to
its details.

## Consequences

- A window reads one more blob per balloon, and one indexed query per poll.
  No archive schema change, so no count check.
- `problem:balloon_unreadable` on the real archive lists payloads this
  version of imessage-database cannot read; they are drawn as labelled cards
  and can be revisited after a crate upgrade.
- `view::PENDING` holds only `attachment:url` (4c).
- Drawing handwriting or Digital Touch, or fetching anything for a card,
  needs a new decision record; fetching is a v1 non-goal.

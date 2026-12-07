// One timeline item. A message is drawn as its parts, each its own bubble
// in iOS's order, with reactions on the part they name, the quoted original
// above a reply, and "Edited", "N replies" and other notes below.
// Attachments are drawn by Media.tsx. Link previews and app balloons are
// cards (Balloon.tsx); effects are in Effects.tsx.
import { type ReactNode, useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import type { Body, EmptyReason, Part, Placed, Quote, Reaction } from "./api";
import { eventText, exactTime, formatAddress, mediaName, senderName } from "./format";
import { Paperclip, Person } from "./icons";
import { BalloonCard } from "./Balloon";
import { EffectNote, isBubbleEffect } from "./Effects";
import { MediaPart, StickerImage, isVisual } from "./Media";

/** What a message with nothing to show says, by reason. */
export const EMPTY_NOTES: Record<EmptyReason, string> = {
  blank_text: "Blank message",
  no_body: "No content in the backup",
  body_undecoded: "This message couldn't be read",
  only_hidden_attachments: "Hidden attachment",
};

const TAPBACKS: Record<string, string> = {
  loved: "♥",
  liked: "👍",
  disliked: "👎",
  laughed: "HA",
  emphasized: "‼",
  questioned: "?",
  sticker: "🏷",
};

const TAPBACK_NAMES: Record<string, string> = {
  loved: "Loved",
  liked: "Liked",
  disliked: "Disliked",
  laughed: "Laughed at",
  emphasized: "Emphasized",
  questioned: "Questioned",
  emoji: "Reacted",
  sticker: "Placed a sticker",
};

function glyph(r: Reaction): string {
  return r.kind === "emoji" ? (r.emoji ?? "🙂") : (TAPBACKS[r.kind] ?? "•");
}

/** A reaction as drawn: its sticker's image, or its glyph. */
function Glyph({ r, size }: { r: Reaction; size: number }) {
  if (r.kind === "sticker" && r.sticker?.urls) return <StickerImage a={r.sticker} size={size} />;
  return <>{glyph(r)}</>;
}

function who(r: Reaction): string {
  if (r.from_me) return "You";
  return r.sender ? formatAddress(r.sender.address) : "Someone";
}

function Chip({ label, note }: { label: string; note?: string | undefined }) {
  return (
    <span className="chip">
      <Paperclip />
      <span>{label}</span>
      {note && <span className="chip-note">{note}</span>}
    </span>
  );
}

/** Where the open reaction list sits: fixed to the viewport, beside its badge. */
type ListPos = { top: number; left: number };

const GAP = 6;
const MARGIN = 8;

/**
 * Tapback badges on a bubble's corner; tapping lists who reacted.
 *
 * The badge is blue when one of the reactions is yours and gray otherwise,
 * whoever sent the message, as in Messages. The list is drawn into
 * `document.body` with fixed positioning: each row of the virtualized
 * transcript is moved with a transform, which makes it its own stacking
 * context, so nothing drawn inside a row can sit above the rows after it.
 * It follows the badge as the transcript scrolls, and closes on a tap
 * outside, Escape, or once the badge leaves the screen.
 */
function Reactions({ reactions, side }: { reactions: Reaction[]; side: "me" | "them" }) {
  const [open, setOpen] = useState(false);
  const [pos, setPos] = useState<ListPos | null>(null);
  const button = useRef<HTMLButtonElement>(null);
  const list = useRef<HTMLUListElement>(null);
  // Up to three different glyphs; each sticker is its own image.
  const shown: { key: string; r: Reaction }[] = [];
  for (const [i, r] of reactions.entries()) {
    const key = r.kind === "sticker" && r.sticker?.urls ? `sticker-${i}` : glyph(r);
    if (!shown.some((s) => s.key === key)) shown.push({ key, r });
  }
  const mine = reactions.some((r) => r.from_me);

  // Placed beside the badge, and placed again whenever anything scrolls or
  // the window resizes: the virtualized transcript moves its own scroll
  // position as rows are measured, so the list follows the badge rather
  // than closing. It closes once the badge is unmounted or off screen.
  useLayoutEffect(() => {
    if (!open) {
      setPos(null);
      return;
    }
    let frame = 0;
    const place = () => {
      frame = 0;
      const btn = button.current;
      const ul = list.current;
      if (!btn || !ul) return;
      const b = btn.getBoundingClientRect();
      const vw = document.documentElement.clientWidth;
      const vh = window.innerHeight;
      if (!btn.isConnected || b.bottom < 0 || b.top > vh || b.right < 0 || b.left > vw) {
        setOpen(false);
        return;
      }
      const w = ul.offsetWidth;
      const h = ul.offsetHeight;
      // Below the badge, or above it when there is no room below.
      let top = b.bottom + GAP;
      if (top + h > vh - MARGIN && b.top - GAP - h >= MARGIN) top = b.top - GAP - h;
      // Toward the middle of the transcript, never off either edge.
      let left = side === "them" ? b.left : b.right - w;
      left = Math.max(MARGIN, Math.min(left, vw - w - MARGIN));
      setPos((p) => (p && p.top === top && p.left === left ? p : { top, left }));
    };
    const schedule = () => {
      if (!frame) frame = requestAnimationFrame(place);
    };
    place();
    // Capture catches the transcript's own scrolling, not only the page's.
    window.addEventListener("scroll", schedule, true);
    window.addEventListener("resize", schedule);
    return () => {
      if (frame) cancelAnimationFrame(frame);
      window.removeEventListener("scroll", schedule, true);
      window.removeEventListener("resize", schedule);
    };
  }, [open, side]);

  useEffect(() => {
    if (!open) return;
    const close = () => setOpen(false);
    const onPointer = (e: PointerEvent) => {
      const t = e.target as Node | null;
      if (t && (button.current?.contains(t) || list.current?.contains(t))) return;
      close();
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") close();
    };
    document.addEventListener("pointerdown", onPointer, true);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("pointerdown", onPointer, true);
      document.removeEventListener("keydown", onKey);
    };
  }, [open]);

  return (
    <span className="reactions-wrap">
      <button
        ref={button}
        type="button"
        className={`reactions ${mine ? "mine" : "others"}`}
        data-testid="reactions"
        data-mine={mine}
        aria-expanded={open}
        aria-label={`${reactions.length} reaction${reactions.length === 1 ? "" : "s"}`}
        onClick={(e) => {
          e.stopPropagation();
          setOpen((o) => !o);
        }}
      >
        {shown.slice(0, 3).map(({ key, r }) => (
          <span key={key} className="tapback">
            <Glyph r={r} size={18} />
          </span>
        ))}
        {reactions.length > 1 && <span className="count">{reactions.length}</span>}
      </button>
      {open &&
        createPortal(
          <ul
            ref={list}
            className="reaction-list"
            data-testid="reaction-list"
            aria-label="Reactions"
            style={pos ? { top: pos.top, left: pos.left } : { top: 0, left: 0, visibility: "hidden" }}
            onClick={(e) => e.stopPropagation()}
          >
            {reactions.map((r, i) => (
              <li key={i}>
                <span className="tapback">
                  <Glyph r={r} size={22} />
                </span>{" "}
                {who(r)}
                <span className="muted"> · {TAPBACK_NAMES[r.kind] ?? r.kind}</span>
              </li>
            ))}
          </ul>,
          document.body,
        )}
    </span>
  );
}

function quoteLine(q: Quote): string {
  if (!q.available) return "Message not available";
  if (q.body === "unsent") return "Unsent message";
  if (q.body === "event" || q.body === "unknown") return "Message";
  if (q.text) return q.text;
  if (q.media === "link") return "Link";
  if (q.media === "app") return "App message";
  if (q.media) return mediaName(q.media);
  return "Message";
}

function QuoteBox({ quote, onOpen }: { quote: Quote; onOpen: () => void }) {
  const from = quote.available ? (quote.from_me ? "You" : quote.sender ? formatAddress(quote.sender.address) : null) : null;
  return (
    <button
      type="button"
      className={`quote${quote.available ? "" : " unavailable"}`}
      data-testid="quote"
      onClick={(e) => {
        e.stopPropagation();
        onOpen();
      }}
    >
      {from && <span className="quote-from">{from}</span>}
      <span className="quote-text">{quoteLine(quote)}</span>
    </button>
  );
}

type MessageBody = Extract<Body, { kind: "message" }>;

/** The content of one part's bubble. */
function partContent(b: MessageBody, part: Part, first: boolean) {
  const subject = first && b.subject ? <strong className="subject">{b.subject}</strong> : null;
  switch (part.kind) {
    case "text":
      return (
        <>
          {subject}
          <span className="text">{part.text}</span>
        </>
      );
    case "attachment": {
      const a = b.attachments[part.index];
      if (!a) return <span className="unsupported">Attachment</span>;
      return (
        <>
          {subject}
          <MediaPart a={a} voice={b.audio_message && a.media === "voice"} />
        </>
      );
    }
    case "no_record":
      return (
        <>
          {subject}
          <span className="no-record" data-testid="no-record">
            <Paperclip />
            {b.audio_message ? "Voice message not in the backup" : "Attachment not in the backup"}
          </span>
        </>
      );
    case "balloon":
      if (b.card) {
        return (
          <>
            {subject}
            <BalloonCard card={b.card} text={b.text} />
          </>
        );
      }
      return (
        <>
          {subject}
          {b.text && <span className="text">{b.text}</span>}
          <span className="chips">
            <Chip label={b.balloon === "url" ? "Link preview" : "App message"} />
          </span>
        </>
      );
    case "hidden":
      return null;
  }
}

function bubbleColor(item: Placed): string {
  if (!item.from_me) return "them";
  return item.service === "SMS" || item.service === "RCS" ? "me sms" : "me";
}

function EditHistory({ item }: { item: Placed }) {
  const multi = item.history.length > 1;
  return (
    <ol className="history" data-testid="edit-history">
      {item.history.map((h) =>
        h.versions.map((v, i) => (
          <li key={`${h.part}-${i}`}>
            <span className="history-text">{v.text}</span>
            <span className="muted small">
              {multi ? `Part ${h.part + 1} · ` : ""}
              {i === 0 ? "Original" : i === h.versions.length - 1 ? "Current" : "Edit"} · {exactTime(v.at)}
            </span>
          </li>
        )),
      )}
    </ol>
  );
}

interface Props {
  item: Placed;
  group: boolean;
  revealed: boolean;
  onReveal: () => void;
  /** Opens the thread whose original has this GUID. */
  onThread?: ((guid: string) => void) | undefined;
  /** Drawn in a thread panel: no avatar column. */
  plain?: boolean;
}

export function Bubble({ item, group, revealed, onReveal, onThread, plain = false }: Props) {
  const [showHistory, setShowHistory] = useState(false);
  // Replays of a bubble effect, and whether invisible ink was tapped open.
  const [replay, setReplay] = useState(0);
  const [inkShown, setInkShown] = useState(false);
  const b = item.body;
  if (b.kind === "event") {
    return (
      <p className="event" data-testid="event">
        {eventText(item, b)}
      </p>
    );
  }
  if (b.kind === "unsent") {
    const what = b.audio_message ? "a voice message" : "a message";
    return (
      <p className="event unsent" data-testid="unsent">
        {item.from_me ? `You unsent ${what}` : `${senderLabel(item)} unsent ${what}`}
      </p>
    );
  }

  const time = exactTime(item.sent_at);
  const color = bubbleColor(item);
  // Each drawn part: its number and content. Hidden parts keep their number.
  const bubbles: { n: number; content: ReactNode; emoji: boolean; card?: boolean; media?: boolean }[] = [];
  if (b.kind === "unknown") {
    bubbles.push({ n: 0, content: <span className="unsupported">Unsupported message</span>, emoji: false });
  } else {
    const emoji = item.features.includes("emoji_only");
    b.parts.forEach((p, n) => {
      if (p.kind === "hidden") return;
      bubbles.push({
        n,
        content: partContent(b, p, bubbles.length === 0),
        emoji: emoji && p.kind === "text",
        card: p.kind === "balloon" && b.card !== null,
        // Photos and videos are drawn without a bubble, as in Messages.
        media: p.kind === "attachment" && !b.subject && (() => {
          const a = b.attachments[p.index];
          return a !== undefined && isVisual(a);
        })(),
      });
    });
    if (bubbles.length === 0) {
      bubbles.push({
        n: 0,
        content: (
          <>
            {b.subject && <strong className="subject">{b.subject}</strong>}
            {!b.subject && (
              <span className="unsupported" data-testid="empty-note">
                {b.empty ? EMPTY_NOTES[b.empty] : "Empty message"}
              </span>
            )}
          </>
        ),
        emoji: false,
      });
    }
  }

  // Reactions by the bubble they sit on; a part past the last drawn one
  // goes on the last.
  const lastN = bubbles[bubbles.length - 1]?.n ?? 0;
  const byPart = new Map<number, Reaction[]>();
  for (const r of item.reactions) {
    const on = bubbles.some((x) => x.n === r.part) ? r.part : lastN;
    byPart.set(on, [...(byPart.get(on) ?? []), r]);
  }

  const side = item.from_me ? "me" : "them";
  const showSender = group && !item.from_me && (item.run_start || plain);
  const notes: ReactNode[] = [];
  if (item.edited) {
    notes.push(
      item.history.length > 0 ? (
        <button
          key="edited"
          type="button"
          className="link-button"
          aria-expanded={showHistory}
          onClick={(e) => {
            e.stopPropagation();
            setShowHistory((s) => !s);
          }}
        >
          Edited
        </button>
      ) : (
        <span key="edited">Edited</span>
      ),
    );
  }
  if (item.unsent_parts.length > 0) {
    notes.push(
      <span key="unsent-part" className="unsent">
        {item.from_me ? "You" : senderLabel(item)} unsent part of this message
      </span>,
    );
  }
  if (item.recovered) {
    notes.push(
      <span key="recovered" data-testid="recovered">
        Recovered from Recently Deleted
      </span>,
    );
  }
  const fx = item.effect_name;
  if (item.effect) {
    notes.push(
      <EffectNote
        key="effect"
        name={fx ?? "other"}
        text={b.kind === "message" ? b.text : null}
        onReplayBubble={() => setReplay((r) => r + 1)}
      />,
    );
  }
  const bubbleFx = isBubbleEffect(fx) ? ` fx-b-${fx}${replay > 0 ? ` fx-play-${fx}` : ""}` : "";
  const ink = fx === "invisible_ink" && !inkShown;
  if (item.thread_replies > 0 && onThread) {
    notes.push(
      <button
        key="thread"
        type="button"
        className="link-button"
        data-testid="thread-link"
        onClick={(e) => {
          e.stopPropagation();
          onThread(item.guid);
        }}
      >
        {item.thread_replies === 1 ? "1 reply" : `${item.thread_replies} replies`}
      </button>,
    );
  }

  return (
    <div className={`line ${side}${item.run_end ? " run-end" : ""}`} data-testid="bubble-line">
      {group && !item.from_me && !plain && (
        <span className="line-avatar" aria-hidden="true">
          {item.run_end && <Person />}
        </span>
      )}
      <div className="stack">
        {showSender && <span className="sender">{senderLabel(item)}</span>}
        {item.quote && !plain && <QuoteBox quote={item.quote} onOpen={() => onThread?.(item.quote?.guid ?? "")} />}
        {bubbles.map((x, i) => {
          const reactions = byPart.get(x.n);
          const tail = item.run_end && !x.emoji && i === bubbles.length - 1;
          return (
            <div key={x.n} className={`part${reactions ? " reacted" : ""}`}>
              {reactions && <Reactions reactions={reactions} side={side} />}
              <div
                key={replay}
                className={`bubble ${x.emoji ? "emoji" : x.card ? "balloon-bubble" : x.media ? "media-bubble" : color}${tail && !x.card && !x.media ? " tail" : ""}${bubbleFx}${ink ? " ink" : ""}`}
                title={time}
                onClick={(e) => {
                  if (ink) {
                    e.stopPropagation();
                    setInkShown(true);
                    return;
                  }
                  onReveal();
                }}
                data-testid="bubble"
                data-part={x.n}
                data-ink={ink || undefined}
                aria-label={ink ? "Invisible ink: tap to reveal" : undefined}
              >
                {x.content}
              </div>
            </div>
          );
        })}
        {notes.length > 0 && <span className="notes">{notes}</span>}
        {showHistory && <EditHistory item={item} />}
        {revealed && <time className="exact">{time}</time>}
      </div>
    </div>
  );
}

function senderLabel(item: Placed): string {
  return item.from_me ? "You" : senderName(item);
}

// Bubble and screen effects, drawn with CSS only (decision 0013). Nothing
// plays by itself: "Sent with …" under the message has a Replay button.
// Loud and gentle keep their final size, and invisible ink stays hidden
// until tapped. With "reduce motion" set, Replay is not offered.
import { type CSSProperties, type ReactNode, useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";

export const EFFECT_NAMES: Record<string, string> = {
  slam: "Slam",
  loud: "Loud",
  gentle: "Gentle",
  invisible_ink: "Invisible Ink",
  confetti: "Confetti",
  echo: "Echo",
  fireworks: "Fireworks",
  balloons: "Balloons",
  heart: "Heart",
  lasers: "Lasers",
  shooting_star: "Shooting Star",
  sparkles: "Sparkles",
  spotlight: "Spotlight",
};

const BUBBLE = new Set(["slam", "loud", "gentle", "invisible_ink"]);

export function isBubbleEffect(name: string | null): boolean {
  return name !== null && BUBBLE.has(name);
}

/** How long a screen effect stays on screen, in ms. */
const SCREEN_MS = 3200;

/** Index-based positions, so every replay looks the same. */
function spread(i: number, n: number, salt: number): number {
  return ((i * 37 + salt * 11) % 97) / 97 + (i % 3) / (n * 3);
}

function particles(name: string, text: string | null): ReactNode {
  const n = name === "heart" || name === "spotlight" ? 1 : name === "echo" ? 14 : 24;
  const glyph: Record<string, string> = {
    balloons: "🎈",
    fireworks: "✺",
    sparkles: "✦",
    shooting_star: "★",
    heart: "♥",
  };
  return Array.from({ length: n }, (_, i) => (
    <span
      key={i}
      className="fx-p"
      style={
        {
          "--x": `${Math.round(100 * spread(i, n, 1))}%`,
          "--y": `${Math.round(100 * spread(i, n, 2))}%`,
          "--d": `${(i % 8) * 0.12}s`,
          "--h": `${(i * 47) % 360}`,
        } as CSSProperties
      }
    >
      {name === "echo" ? (text ?? "") : (glyph[name] ?? "")}
    </span>
  ));
}

/** Where on screen the message sits, in px: Spotlight lights it. */
interface Spot {
  x: number;
  y: number;
  r: number;
}

/** The centre and size of the bubbles in the message line holding `el`. */
function spotOf(el: Element): Spot | null {
  const line = el.closest('[data-testid="bubble-line"]');
  const bubbles = line ? Array.from(line.querySelectorAll('[data-testid="bubble"]')) : [];
  if (bubbles.length === 0) return null;
  const boxes = bubbles.map((b) => b.getBoundingClientRect());
  const left = Math.min(...boxes.map((b) => b.left));
  const right = Math.max(...boxes.map((b) => b.right));
  const top = Math.min(...boxes.map((b) => b.top));
  const bottom = Math.max(...boxes.map((b) => b.bottom));
  const r = Math.hypot(right - left, bottom - top) / 2 + 16;
  return { x: (left + right) / 2, y: (top + bottom) / 2, r };
}

/** A screen effect played over the whole page once, then removed. */
function ScreenEffect({
  name,
  text,
  anchor,
  onDone,
}: {
  name: string;
  text: string | null;
  /** The message's Replay button; Spotlight follows its message. */
  anchor: Element | null;
  onDone: () => void;
}) {
  const done = useRef(onDone);
  done.current = onDone;
  const [spot, setSpot] = useState<Spot | null>(() => (anchor ? spotOf(anchor) : null));
  useEffect(() => {
    const t = window.setTimeout(() => done.current(), SCREEN_MS);
    return () => window.clearTimeout(t);
  }, []);
  // The page may scroll while the effect plays: keep the light on the
  // message (any scrolling element, so listen in the capture phase).
  useEffect(() => {
    if (!anchor || name !== "spotlight") return;
    let frame = 0;
    const update = () => {
      if (frame) return;
      frame = requestAnimationFrame(() => {
        frame = 0;
        if (anchor.isConnected) setSpot(spotOf(anchor));
      });
    };
    window.addEventListener("scroll", update, true);
    window.addEventListener("resize", update);
    return () => {
      window.removeEventListener("scroll", update, true);
      window.removeEventListener("resize", update);
      cancelAnimationFrame(frame);
    };
  }, [anchor, name]);
  return createPortal(
    <div
      className={`fx-screen fx-${name}`}
      data-testid="screen-effect"
      aria-hidden="true"
      style={
        spot
          ? ({ "--fx-x": `${spot.x}px`, "--fx-y": `${spot.y}px`, "--fx-r": `${spot.r}px` } as CSSProperties)
          : undefined
      }
    >
      {particles(name, text)}
    </div>,
    document.body,
  );
}

/**
 * The "Sent with …" note and its Replay button. Replaying a bubble effect
 * calls `onReplayBubble`; a screen effect plays over the page.
 */
export function EffectNote({
  name,
  text,
  onReplayBubble,
}: {
  name: string;
  text: string | null;
  onReplayBubble: () => void;
}) {
  const [playing, setPlaying] = useState(0);
  const [anchor, setAnchor] = useState<Element | null>(null);
  const label = EFFECT_NAMES[name];
  return (
    <span className="effect-note" data-testid="effect-note">
      {label ? `Sent with ${label}` : "Sent with an effect"}
      {label && name !== "invisible_ink" && (
        <span className="replay-wrap">
          {" · "}
          <button
            type="button"
            className="link-button replay"
            onClick={(e) => {
              e.stopPropagation();
              if (isBubbleEffect(name)) onReplayBubble();
              else {
                setAnchor(e.currentTarget);
                setPlaying((p) => p + 1);
              }
            }}
          >
            Replay
          </button>
        </span>
      )}
      {playing > 0 && !isBubbleEffect(name) && (
        <ScreenEffect key={playing} name={name} text={text} anchor={anchor} onDone={() => setPlaying(0)} />
      )}
    </span>
  );
}

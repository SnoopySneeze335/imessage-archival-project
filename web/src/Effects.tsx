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

/** A screen effect played over the whole page once, then removed. */
function ScreenEffect({ name, text, onDone }: { name: string; text: string | null; onDone: () => void }) {
  const done = useRef(onDone);
  done.current = onDone;
  useEffect(() => {
    const t = window.setTimeout(() => done.current(), SCREEN_MS);
    return () => window.clearTimeout(t);
  }, []);
  return createPortal(
    <div className={`fx-screen fx-${name}`} data-testid="screen-effect" aria-hidden="true">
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
              else setPlaying((p) => p + 1);
            }}
          >
            Replay
          </button>
        </span>
      )}
      {playing > 0 && !isBubbleEffect(name) && (
        <ScreenEffect key={playing} name={name} text={text} onDone={() => setPlaying(0)} />
      )}
    </span>
  );
}

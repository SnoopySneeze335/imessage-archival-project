// Link previews and app balloons, drawn from what the server read out of the
// stored payload (decision 0013). Nothing is fetched: a link opens in a new
// tab only when the reader taps it, and preview images wait for 4c.
import type { Card } from "./api";
import { cardTime, formatAddress } from "./format";

const KIND_GLYPH: Record<string, string> = {
  link: "🔗",
  music: "♫",
  app_store: "Ⓐ",
  place: "📍",
  collaboration: "👥",
  apple_pay: "$",
  check_in: "✓",
  find_my: "◎",
  poll: "☰",
  handwriting: "✎",
  digital_touch: "☝",
  fitness: "◔",
  slideshow: "▶",
  business: "🏢",
  app: "▦",
};

const LINK_KINDS = new Set(["link", "music", "app_store", "place", "collaboration"]);

/** Why a card has nothing but its app's name. */
function emptyNote(card: Card): string {
  switch (card.read) {
    case "opaque":
      return card.kind === "handwriting"
        ? "Handwritten message (the drawing isn't shown yet)"
        : "Digital Touch message (the drawing isn't shown yet)";
    case "unreadable":
      return card.kind === "link" ? "Preview couldn't be read" : "This app message couldn't be read";
    case "no_payload":
      return card.kind === "link" ? "Preview not saved" : "Nothing saved for this message";
    default:
      return card.kind === "link" ? "No preview" : "Nothing to show";
  }
}

function checkInLine(c: NonNullable<Card["check_in"]>): string {
  const at = cardTime(c.at);
  switch (c.state) {
    case "expected":
      return `Expected around ${at}`;
    case "was_expected":
      return `Was expected around ${at}`;
    default:
      return `Checked in ${at}`;
  }
}

function urlLine(url: string): string {
  return url.replace(/^https?:\/\//i, "").replace(/\/$/, "");
}

function Poll({ poll }: { poll: NonNullable<Card["poll"]> }) {
  const total = poll.options.reduce((n, o) => n + o.votes, 0);
  return (
    <ol className="poll" data-testid="poll">
      {poll.options.map((o, i) => (
        <li key={i} className="poll-option">
          <span className="poll-bar" style={{ width: total ? `${(100 * o.votes) / total}%` : "0%" }} />
          <span className="poll-text">{o.text}</span>
          {!poll.update && <span className="poll-votes">{o.votes}</span>}
          {!poll.update && o.voters.length > 0 && (
            <span className="poll-voters" data-testid="poll-voters">
              {o.voters.map((v) => (v.me ? "You" : v.address ? formatAddress(v.address) : "Someone")).join(", ")}
            </span>
          )}
        </li>
      ))}
    </ol>
  );
}

export function BalloonCard({ card, text }: { card: Card; text: string | null }) {
  const isLink = LINK_KINDS.has(card.kind);
  const content = card.read === "content";
  const title = content ? card.title : isLink && card.url ? urlLine(card.url) : card.app_name;
  const header = !isLink ? (card.app_name ?? "App message") : null;
  // A link preview's image, from the archive: its thumbnail, never the web.
  const image = card.image?.urls?.thumb ?? null;
  const body = (
    <>
      {image ? (
        <img
          className="balloon-card-image"
          data-testid="card-image"
          src={image}
          alt=""
          loading="lazy"
          decoding="async"
          {...(card.image?.thumb_size
            ? { width: card.image.thumb_size[0], height: card.image.thumb_size[1] }
            : {})}
        />
      ) : (
        <span className={`balloon-card-icon kind-${card.kind}`} aria-hidden="true">
          {KIND_GLYPH[card.kind] ?? KIND_GLYPH.app}
        </span>
      )}
      <span className="balloon-card-body">
        {header && <span className="balloon-card-app">{header}</span>}
        {card.poll?.update && <span className="balloon-card-title">Changed the poll</span>}
        {title && !(header && title === header) && <span className="balloon-card-title">{title}</span>}
        {content && card.subtitle && <span className="balloon-card-subtitle">{card.subtitle}</span>}
        {content && card.summary && <span className="balloon-card-summary">{card.summary}</span>}
        {card.check_in && <span className="balloon-card-subtitle">{checkInLine(card.check_in)}</span>}
        {card.poll && <Poll poll={card.poll} />}
        {!content && <span className="balloon-card-note">{emptyNote(card)}</span>}
        {card.site && <span className="balloon-card-site">{card.site}</span>}
      </span>
    </>
  );
  // A message that says more than its link keeps its words above the card.
  const extra = text && text.trim() !== card.url ? text : null;
  return (
    <>
      {extra && <span className="text">{extra}</span>}
      {card.url ? (
        <a
          className={`balloon-card${isLink ? " link-card" : ""}`}
          data-testid="card"
          data-kind={card.kind}
          data-read={card.read}
          href={card.url}
          target="_blank"
          rel="noopener noreferrer"
          referrerPolicy="no-referrer"
          onClick={(e) => e.stopPropagation()}
        >
          {body}
        </a>
      ) : (
        <span className="balloon-card" data-testid="card" data-kind={card.kind} data-read={card.read}>
          {body}
        </span>
      )}
    </>
  );
}

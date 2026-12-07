// The conversation's details, opened from its title (decision 0015): who is
// in it, and its photos and videos by month, newest first. The grid is
// virtualized and draws thumbnails only, which sit on the SSD.
import { useVirtualizer } from "@tanstack/react-virtual";
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import type { Conversation, MediaEntry } from "./api";
import { conversationTitle, formatAddress, mediaName, monthKey, monthName } from "./format";
import { Paperclip, Play } from "./icons";

/** Tiles per row of the grid. */
const COLUMNS = 4;

type Row =
  { kind: "month"; key: string; label: string; count: number } | { kind: "tiles"; key: string; entries: MediaEntry[] };

/** Months newest first, each with its tiles in rows, newest first. */
export function galleryRows(media: MediaEntry[], columns = COLUMNS): Row[] {
  const months = new Map<string, MediaEntry[]>();
  for (let i = media.length - 1; i >= 0; i--) {
    const m = media[i];
    if (!m) continue;
    const k = monthKey(m.sent_at);
    const list = months.get(k);
    if (list) list.push(m);
    else months.set(k, [m]);
  }
  const rows: Row[] = [];
  for (const [k, list] of months) {
    rows.push({
      kind: "month",
      key: `m${k}`,
      label: monthName(list[0]?.sent_at ?? null),
      count: list.length,
    });
    for (let i = 0; i < list.length; i += columns) {
      rows.push({
        kind: "tiles",
        key: `t${k}-${i}`,
        entries: list.slice(i, i + columns),
      });
    }
  }
  return rows;
}

function Tile({ entry, onOpen }: { entry: MediaEntry; onOpen: () => void }) {
  const name = entry.name ?? mediaName(entry.media);
  return (
    <button
      type="button"
      className="gallery-tile"
      data-testid="gallery-tile"
      aria-label={`Open ${name}`}
      onClick={onOpen}
    >
      {entry.urls.thumb ? (
        <img src={entry.urls.thumb} alt="" loading="lazy" decoding="async" />
      ) : (
        <span className="gallery-tile-none">
          <Paperclip />
        </span>
      )}
      {entry.media === "video" && (
        <span className="gallery-video" aria-hidden="true">
          <Play />
        </span>
      )}
    </button>
  );
}

interface Props {
  conversation: Conversation;
  /** The conversation's media, oldest first; null while it loads. */
  media: MediaEntry[] | null;
  failed: boolean;
  onOpen: (entry: MediaEntry) => void;
  onClose: () => void;
}

export function InfoPanel({ conversation, media, failed, onOpen, onClose }: Props) {
  const scrollRef = useRef<HTMLDivElement>(null);
  const galleryRef = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(360);
  // Where the grid starts inside the scrolling panel (people come first).
  const [margin, setMargin] = useState(0);
  const rows = useMemo(() => (media ? galleryRows(media) : []), [media]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !document.querySelector('[data-testid="viewer"]')) onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  useEffect(() => {
    const el = scrollRef.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setWidth(el.clientWidth));
    ro.observe(el);
    setWidth(el.clientWidth);
    return () => ro.disconnect();
  }, []);

  useLayoutEffect(() => {
    setMargin(galleryRef.current?.offsetTop ?? 0);
  });

  const tile = Math.max(40, Math.floor((width - 32) / COLUMNS));
  const virtualizer = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: (i) => (rows[i]?.kind === "month" ? 40 : tile + 2),
    overscan: 4,
    scrollMargin: margin,
  });

  const people = conversation.addresses;
  return (
    <div className="thread-backdrop" onClick={onClose}>
      <section
        className="thread info"
        role="dialog"
        aria-label="Conversation details"
        data-testid="info-panel"
        onClick={(e) => e.stopPropagation()}
      >
        <header className="thread-head">
          <h3>{conversationTitle(conversation)}</h3>
          <button type="button" className="secondary" onClick={onClose}>
            Done
          </button>
        </header>
        <div className="info-scroll" ref={scrollRef}>
          <section className="info-section" aria-label="People">
            <h4>{people.length === 1 ? "Person" : `${people.length} people`}</h4>
            <ul className="info-people" data-testid="info-people">
              {people.map((a) => (
                <li key={a}>{formatAddress(a)}</li>
              ))}
              {people.length === 0 && <li className="muted">No participants recorded</li>}
            </ul>
          </section>
          <section className="info-section" aria-label="Photos and videos">
            <h4>
              Photos and videos
              {media && <span className="muted"> · {media.length}</span>}
            </h4>
            {failed && (
              <p className="error" role="alert">
                The photos could not be loaded.
              </p>
            )}
            {!media && !failed && <p className="muted">Loading…</p>}
            {media && media.length === 0 && <p className="muted">No photos or videos in this conversation.</p>}
          </section>
          {rows.length > 0 && (
            <div
              className="gallery"
              ref={galleryRef}
              data-testid="gallery"
              style={{ height: virtualizer.getTotalSize() }}
            >
              {virtualizer.getVirtualItems().map((v) => {
                const row = rows[v.index];
                if (!row) return null;
                return (
                  <div
                    key={row.key}
                    data-index={v.index}
                    ref={virtualizer.measureElement}
                    className="gallery-row"
                    style={{ transform: `translateY(${v.start - margin}px)` }}
                  >
                    {row.kind === "month" ? (
                      <h5 className="gallery-month" data-testid="gallery-month">
                        {row.label}
                      </h5>
                    ) : (
                      <div
                        className="gallery-tiles"
                        style={{
                          gridTemplateColumns: `repeat(${COLUMNS}, ${tile}px)`,
                        }}
                      >
                        {row.entries.map((e) => (
                          <Tile key={e.guid} entry={e} onOpen={() => onOpen(e)} />
                        ))}
                      </div>
                    )}
                  </div>
                );
              })}
            </div>
          )}
        </div>
      </section>
    </div>
  );
}

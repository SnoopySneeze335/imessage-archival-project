// The full-screen viewer (decision 0015): one photo or video at a time,
// moving through a conversation's media with the arrow keys, the side
// buttons or a swipe; zoom with a double-click or double-tap, the wheel or a
// pinch, and drag to pan. A click or tap anywhere but the photo closes it.
//
// It shows previews where derive made one, so moving through photos reads
// the SSD; a photo browsers show as it is (JPEG, PNG) is read from its
// original when it is shown, as in decision 0014. Neighbours are loaded
// ahead only when they are previews. Videos load nothing before Play.
import { type CSSProperties, useCallback, useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import type { Attachment, MediaEntry } from "./api";
import { exactTime, mediaName } from "./format";
import { ChevronLeft, ChevronRight } from "./icons";

const MAX_SCALE = 6;
/** A double-click or double-tap zooms to this. */
const TAP_SCALE = 2.5;
/** Pointer movement under this many pixels is a tap. */
const TAP_SLOP = 6;
const DOUBLE_TAP_MS = 300;
/** A horizontal swipe this long moves to the next or previous item. */
const SWIPE = 60;

/** An attachment drawn in a bubble, as a viewer entry (its place unknown). */
export function entryOf(a: Attachment): MediaEntry | null {
  if (!a.urls) return null;
  return {
    index: -1,
    part: 0,
    guid: a.guid,
    sent_at: null,
    from_me: false,
    media: a.media,
    name: a.name,
    bytes: a.bytes,
    urls: a.urls,
  };
}

/** Starts a player inside the reader's tap; see Media.tsx. */
export function startPlayer(el: HTMLMediaElement | null, src: string) {
  if (!el) return;
  el.src = src;
  el.controls = true;
  void el.play().catch(() => {
    // Autoplay refused (no sound device, a policy): the controls are there.
  });
}

/** Whether loading a URL reads only the derived store (the SSD). */
function derivedOnly(url: string | null): boolean {
  return url != null && /\/(preview|thumb)$/.test(url);
}

interface Zoom {
  s: number;
  x: number;
  y: number;
}

const NO_ZOOM: Zoom = { s: 1, x: 0, y: 0 };

interface Props {
  entries: MediaEntry[];
  /** The entry to open (its attachment GUID). */
  start: string;
  onClose: () => void;
  /** Scrolls the conversation to an entry; offered when its place is known. */
  onShow?: ((entry: MediaEntry) => void) | undefined;
}

export function Viewer({ entries, start, onClose, onShow }: Props) {
  const [guid, setGuid] = useState(start);
  const found = entries.findIndex((e) => e.guid === guid);
  const pos = found < 0 ? 0 : found;
  const entry = entries[pos];
  const [zoom, setZoom] = useState<Zoom>(NO_ZOOM);
  const zoomRef = useRef(zoom);
  zoomRef.current = zoom;
  const stageRef = useRef<HTMLDivElement>(null);
  const imgRef = useRef<HTMLImageElement>(null);
  const [playing, setPlaying] = useState(false);
  // The photo is drawn fitted to the stage, so its box is the photo itself.
  const [natural, setNatural] = useState<{ guid: string; w: number; h: number } | null>(null);
  const [stageSize, setStageSize] = useState<[number, number] | null>(null);
  const videoRef = useRef<HTMLVideoElement>(null);

  const go = useCallback(
    (step: number) => {
      const next = entries[pos + step];
      if (!next) return;
      setGuid(next.guid);
      setZoom(NO_ZOOM);
      setPlaying(false);
    },
    [entries, pos],
  );

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
      else if (e.key === "ArrowLeft") go(-1);
      else if (e.key === "ArrowRight") go(1);
      else return;
      e.preventDefault();
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [onClose, go]);

  // Neighbours that are previews load ahead; originals do not.
  useEffect(() => {
    for (const n of [entries[pos - 1], entries[pos + 1]]) {
      if (n && n.media !== "video" && derivedOnly(n.urls.view)) {
        const img = new Image();
        img.src = n.urls.view ?? "";
      }
    }
  }, [entries, pos]);

  /** Keeps a zoomed photo from being dragged off the screen. */
  const clamp = useCallback((z: Zoom): Zoom => {
    const stage = stageRef.current;
    const img = imgRef.current;
    const s = Math.min(MAX_SCALE, Math.max(1, z.s));
    if (!stage || !img || s === 1) return { s, x: 0, y: 0 };
    const mx = Math.max(0, (img.offsetWidth * s - stage.clientWidth) / 2);
    const my = Math.max(0, (img.offsetHeight * s - stage.clientHeight) / 2);
    return {
      s,
      x: Math.min(mx, Math.max(-mx, z.x)),
      y: Math.min(my, Math.max(-my, z.y)),
    };
  }, []);

  /** Zooms to `s`, keeping the point (px, py) of the stage where it is. */
  const zoomAt = useCallback(
    (s: number, px: number, py: number) => {
      const stage = stageRef.current;
      if (!stage) return;
      const r = stage.getBoundingClientRect();
      const cx = px - (r.left + r.width / 2);
      const cy = py - (r.top + r.height / 2);
      const z = zoomRef.current;
      const k = Math.min(MAX_SCALE, Math.max(1, s)) / z.s;
      setZoom(clamp({ s: z.s * k, x: cx - (cx - z.x) * k, y: cy - (cy - z.y) * k }));
    },
    [clamp],
  );

  useEffect(() => {
    const stage = stageRef.current;
    if (!stage) return;
    const ro = new ResizeObserver(() => setStageSize([stage.clientWidth, stage.clientHeight]));
    ro.observe(stage);
    return () => ro.disconnect();
  }, []);

  // A tap ends with a click the browser makes for touch screens. After a
  // tap that closes the viewer it would land on whatever is underneath (a
  // gallery tile, which would open the viewer again), so a touch closes it
  // at touchend, after cancelling that click. Gestures here come from
  // pointer events; the stage's buttons and the video keep their clicks.
  const closeOnTouchEnd = useRef(false);
  const close = useRef(onClose);
  close.current = onClose;
  useEffect(() => {
    const stage = stageRef.current;
    if (!stage) return;
    const onTouchEnd = (e: TouchEvent) => {
      if ((e.target as Element).closest("button, a, video")) return;
      e.preventDefault();
      if (closeOnTouchEnd.current) {
        closeOnTouchEnd.current = false;
        close.current();
      }
    };
    stage.addEventListener("touchend", onTouchEnd, { passive: false });
    return () => stage.removeEventListener("touchend", onTouchEnd);
  }, []);

  // The wheel zooms; it needs a listener that may cancel scrolling.
  useEffect(() => {
    const stage = stageRef.current;
    if (!stage) return;
    const onWheel = (e: WheelEvent) => {
      if (!imgRef.current) return;
      e.preventDefault();
      zoomAt(zoomRef.current.s * Math.exp(-e.deltaY * 0.002), e.clientX, e.clientY);
    };
    stage.addEventListener("wheel", onWheel, { passive: false });
    return () => stage.removeEventListener("wheel", onWheel);
  }, [zoomAt]);

  // Pointers: one drags (pan when zoomed, swipe when not), two pinch.
  const pointers = useRef(new Map<number, { x: number; y: number }>());
  const gesture = useRef({
    startX: 0,
    startY: 0,
    moved: false,
    pinch: 0,
    pinchScale: 1,
    lastTap: 0,
    origin: NO_ZOOM,
  });

  const onPointerDown = (e: React.PointerEvent) => {
    if ((e.target as HTMLElement).closest("button, a, video")) return;
    pointers.current.set(e.pointerId, { x: e.clientX, y: e.clientY });
    e.currentTarget.setPointerCapture(e.pointerId);
    const g = gesture.current;
    if (pointers.current.size === 1) {
      g.startX = e.clientX;
      g.startY = e.clientY;
      g.moved = false;
      g.origin = zoomRef.current;
    } else if (pointers.current.size === 2) {
      const [a, b] = [...pointers.current.values()];
      if (a && b) {
        g.pinch = Math.hypot(a.x - b.x, a.y - b.y);
        g.pinchScale = zoomRef.current.s;
        g.moved = true;
      }
    }
  };

  const onPointerMove = (e: React.PointerEvent) => {
    if (!pointers.current.has(e.pointerId)) return;
    pointers.current.set(e.pointerId, { x: e.clientX, y: e.clientY });
    const g = gesture.current;
    if (pointers.current.size >= 2) {
      const [a, b] = [...pointers.current.values()];
      if (a && b && g.pinch > 0) {
        const d = Math.hypot(a.x - b.x, a.y - b.y);
        zoomAt((g.pinchScale * d) / g.pinch, (a.x + b.x) / 2, (a.y + b.y) / 2);
      }
      return;
    }
    const dx = e.clientX - g.startX;
    const dy = e.clientY - g.startY;
    if (Math.hypot(dx, dy) > TAP_SLOP) g.moved = true;
    if (g.origin.s > 1) setZoom(clamp({ ...g.origin, x: g.origin.x + dx, y: g.origin.y + dy }));
  };

  const onPointerUp = (e: React.PointerEvent) => {
    if (!pointers.current.has(e.pointerId)) return;
    const wasPinch = pointers.current.size > 1;
    pointers.current.delete(e.pointerId);
    const g = gesture.current;
    if (wasPinch || pointers.current.size > 0) {
      if (pointers.current.size === 0) g.pinch = 0;
      // The remaining finger pans from where it is.
      const rest = [...pointers.current.values()][0];
      if (rest) {
        g.startX = rest.x;
        g.startY = rest.y;
        g.origin = zoomRef.current;
      }
      return;
    }
    const dx = e.clientX - g.startX;
    const dy = e.clientY - g.startY;
    if (g.moved) {
      if (g.origin.s === 1 && Math.abs(dx) > SWIPE && Math.abs(dx) > Math.abs(dy)) go(dx < 0 ? 1 : -1);
      return;
    }
    // A tap: outside the photo closes; on it, a second tap zooms.
    const media = imgRef.current ?? videoRef.current;
    const r = media?.getBoundingClientRect();
    const inside = r && e.clientX >= r.left && e.clientX <= r.right && e.clientY >= r.top && e.clientY <= r.bottom;
    if (!inside) {
      if (e.pointerType === "touch") {
        closeOnTouchEnd.current = true;
        // In case no touchend follows.
        window.setTimeout(() => {
          if (closeOnTouchEnd.current) close.current();
        }, 400);
      } else {
        onClose();
      }
      return;
    }
    if (!imgRef.current) return;
    const now = performance.now();
    if (now - g.lastTap < DOUBLE_TAP_MS) {
      g.lastTap = 0;
      if (zoomRef.current.s > 1) setZoom(NO_ZOOM);
      else zoomAt(TAP_SCALE, e.clientX, e.clientY);
    } else {
      g.lastTap = now;
    }
  };

  const onPointerCancel = (e: React.PointerEvent) => {
    pointers.current.delete(e.pointerId);
  };

  if (!entry) return null;
  const name = entry.name ?? mediaName(entry.media);
  const urls = entry.urls;
  const video = entry.media === "video";
  const style = {
    transform: `translate(${zoom.x}px, ${zoom.y}px) scale(${zoom.s})`,
  } as CSSProperties;
  if (natural?.guid === entry.guid && stageSize) {
    const k = Math.min(stageSize[0] / natural.w, stageSize[1] / natural.h);
    style.width = Math.max(1, Math.floor(natural.w * k));
    style.height = Math.max(1, Math.floor(natural.h * k));
  }

  return createPortal(
    <div
      className="viewer"
      data-testid="viewer"
      role="dialog"
      aria-modal="true"
      aria-label={name}
      // Portals bubble through React's tree: keep clicks out of the bubble.
      onClick={(e) => e.stopPropagation()}
    >
      <div className="viewer-bar">
        <span className="viewer-name">
          <span className="viewer-title">{name}</span>
          <span className="viewer-meta" data-testid="viewer-meta">
            {entry.sent_at != null ? `${exactTime(entry.sent_at)} · ` : ""}
            {entries.length > 1 ? `${pos + 1} of ${entries.length}` : ""}
          </span>
        </span>
        {onShow && entry.index >= 0 && (
          <button type="button" className="viewer-action" data-testid="viewer-show" onClick={() => onShow(entry)}>
            Show in conversation
          </button>
        )}
        <a className="viewer-action" href={`${urls.original}?download`} download data-testid="viewer-download">
          Download
        </a>
        <button type="button" className="viewer-action" onClick={onClose} data-testid="viewer-close">
          Close
        </button>
      </div>
      <div
        className={`viewer-stage${zoom.s > 1 ? " zoomed" : ""}`}
        ref={stageRef}
        data-testid="viewer-stage"
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={onPointerUp}
        onPointerCancel={onPointerCancel}
      >
        {video ? (
          <span className="viewer-video-wrap" key={entry.guid}>
            <video
              ref={videoRef}
              className="viewer-media"
              data-testid="viewer-video"
              poster={urls.thumb ?? undefined}
              playsInline
              preload="none"
              aria-label={name}
            />
            {!playing && (
              <button
                type="button"
                className="play-overlay"
                data-testid="viewer-play"
                aria-label={`Play ${name}`}
                disabled={!urls.play}
                onClick={() => {
                  if (!urls.play) return;
                  startPlayer(videoRef.current, urls.play);
                  setPlaying(true);
                }}
              >
                <span className="play-badge" aria-hidden="true">
                  ▶
                </span>
              </button>
            )}
          </span>
        ) : urls.view ? (
          <img
            key={entry.guid}
            ref={imgRef}
            className="viewer-media viewer-image"
            data-testid="viewer-image"
            src={urls.view}
            alt={name}
            draggable={false}
            style={style}
            onLoad={(e) => {
              const img = e.currentTarget;
              if (img.naturalWidth > 0 && img.naturalHeight > 0) {
                setNatural({ guid: entry.guid, w: img.naturalWidth, h: img.naturalHeight });
              }
            }}
          />
        ) : (
          <p className="viewer-note">This file can't be shown here. Download it to open it.</p>
        )}
        {pos > 0 && (
          <button
            type="button"
            className="viewer-nav prev"
            data-testid="viewer-prev"
            aria-label="Previous"
            onClick={() => go(-1)}
          >
            <ChevronLeft />
          </button>
        )}
        {pos < entries.length - 1 && (
          <button
            type="button"
            className="viewer-nav next"
            data-testid="viewer-next"
            aria-label="Next"
            onClick={() => go(1)}
          >
            <ChevronRight />
          </button>
        )}
      </div>
    </div>,
    document.body,
  );
}

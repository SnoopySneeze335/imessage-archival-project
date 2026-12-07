// Attachments drawn inline (decision 0014). Images and videos show their
// thumbnail, voice messages and audio play their conversion, and documents
// download. The original file is loaded only when the reader opens an
// image, plays a video with no conversion, or downloads it: originals may
// sit on disks that are asleep. A file not in the backup is a placeholder
// with its name and type.
import { type CSSProperties, useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import type { Attachment } from "./api";
import { mediaName } from "./format";
import { Paperclip } from "./icons";

/** Largest size an image or video is drawn at in a bubble, in CSS pixels. */
const MAX_W = 240;
const MAX_H = 300;
const STICKER_MAX = 120;
const VIDEO_MIN_W = 180;

const STATE_NOTES: Partial<Record<Attachment["state"], string>> = {
  missing: "Not in the backup",
  no_path: "Not in the backup",
  not_copied: "Not copied yet",
};

/** Whether an attachment is drawn as a picture rather than in a bubble. */
export function isVisual(a: Attachment): boolean {
  if (!a.urls) return false;
  if (a.media === "video") return a.urls.thumb !== null || a.urls.play !== null;
  return (a.media === "web_image" || a.media === "image" || a.media === "sticker") && a.urls.thumb !== null;
}

/** The size an image is drawn at, from its thumbnail's size. */
export function drawnSize(a: Attachment, max = MAX_W): [number, number] {
  const [w, h] = a.thumb_size ?? [max, Math.round((max * 3) / 4)];
  const limit = a.media === "sticker" ? STICKER_MAX : max;
  let k = Math.min(1, limit / w, (a.media === "sticker" ? STICKER_MAX : MAX_H) / h);
  // A video's controls need room: never narrower than VIDEO_MIN_W.
  if (a.media === "video") k = Math.max(k, Math.min(VIDEO_MIN_W / w, MAX_H / h));
  return [Math.max(1, Math.round(w * k)), Math.max(1, Math.round(h * k))];
}

function sizeText(bytes: number | null): string | null {
  if (bytes === null || bytes <= 0) return null;
  if (bytes < 1000) return `${bytes} B`;
  if (bytes < 1_000_000) return `${Math.round(bytes / 1000)} KB`;
  if (bytes < 1_000_000_000) return `${(bytes / 1_000_000).toFixed(1)} MB`;
  return `${(bytes / 1_000_000_000).toFixed(1)} GB`;
}

/** The file's type in words: its extension, or what kind of media it is. */
function typeText(a: Attachment): string {
  const ext = a.name?.includes(".") ? a.name.split(".").pop()?.toUpperCase() : null;
  return ext ? `${mediaName(a.media)} · ${ext}` : mediaName(a.media);
}

function Placeholder({ a, label }: { a: Attachment; label: string }) {
  const note = STATE_NOTES[a.state];
  return (
    <span className="file-placeholder" data-testid="file-placeholder" data-state={a.state}>
      <Paperclip />
      <span className="file-text">
        <span className="file-name">{a.name ?? label}</span>
        <span className="file-meta">
          {typeText(a)}
          {note ? ` · ${note}` : ""}
        </span>
      </span>
    </span>
  );
}

/** A full-screen view of one image: the preview, or the original. */
export function Viewer({ a, onClose }: { a: Attachment; onClose: () => void }) {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [onClose]);
  const urls = a.urls;
  if (!urls) return null;
  return createPortal(
    <div
      className="viewer"
      data-testid="viewer"
      role="dialog"
      aria-modal="true"
      aria-label={a.name ?? mediaName(a.media)}
      onClick={onClose}
    >
      <div className="viewer-bar" onClick={(e) => e.stopPropagation()}>
        <span className="viewer-name">{a.name ?? mediaName(a.media)}</span>
        <a className="viewer-action" href={`${urls.original}?download`} download data-testid="viewer-download">
          Download original
        </a>
        <button type="button" className="viewer-action" onClick={onClose}>
          Close
        </button>
      </div>
      {urls.view ? (
        <img className="viewer-image" src={urls.view} alt={a.name ?? mediaName(a.media)} onClick={(e) => e.stopPropagation()} />
      ) : (
        <p className="viewer-note">This file can't be shown here. Download it to open it.</p>
      )}
    </div>,
    document.body,
  );
}

function Picture({ a }: { a: Attachment }) {
  const [open, setOpen] = useState(false);
  const urls = a.urls;
  if (!urls?.thumb) return null;
  const [w, h] = drawnSize(a);
  const name = a.name ?? mediaName(a.media);
  return (
    <>
      <button
        type="button"
        className={`media-thumb${a.media === "sticker" ? " sticker" : ""}`}
        data-testid="media-image"
        aria-label={`Open ${name}`}
        onClick={(e) => {
          e.stopPropagation();
          setOpen(true);
        }}
      >
        <img src={urls.thumb} width={w} height={h} alt={name} loading="lazy" decoding="async" />
      </button>
      {open && <Viewer a={a} onClose={() => setOpen(false)} />}
    </>
  );
}

/**
 * Starts a player inside the reader's tap. The element has no `src` until
 * then: Safari ignores `preload="none"` and would fetch the file while it
 * is merely on screen, waking the disks the original sits on. Setting the
 * source and calling play() in the same tap is also what Safari needs to
 * play with sound.
 */
function startPlayer(el: HTMLMediaElement | null, src: string) {
  if (!el) return;
  el.src = src;
  el.controls = true;
  void el.play().catch(() => {
    // Autoplay refused (no sound device, a policy): the controls are there.
  });
}

function Video({ a }: { a: Attachment }) {
  const ref = useRef<HTMLVideoElement>(null);
  const [started, setStarted] = useState(false);
  const urls = a.urls;
  if (!urls) return null;
  const [w, h] = drawnSize(a);
  const style = { width: w, aspectRatio: `${w} / ${h}` } as CSSProperties;
  const play = urls.play;
  return (
    <span className="media-video-wrap" style={style} onClick={(e) => e.stopPropagation()}>
      <video
        ref={ref}
        className="media-video"
        data-testid="media-video"
        aria-label={a.name ?? "Video"}
        poster={urls.thumb ?? undefined}
        playsInline
        preload="none"
      />
      {!started && (
        <button
          type="button"
          className="play-overlay"
          data-testid="media-play"
          aria-label={`Play ${a.name ?? "video"}`}
          disabled={!play}
          onClick={() => {
            if (!play) return;
            startPlayer(ref.current, play);
            setStarted(true);
          }}
        >
          <span className="play-badge" aria-hidden="true">
            ▶
          </span>
        </button>
      )}
    </span>
  );
}

function Audio({ a, voice }: { a: Attachment; voice: boolean }) {
  const ref = useRef<HTMLAudioElement>(null);
  const [started, setStarted] = useState(false);
  const urls = a.urls;
  const label = voice ? "Voice message" : (a.name ?? "Audio");
  if (!urls?.play) return <Placeholder a={a} label={voice ? "Voice message" : "Audio"} />;
  const play = urls.play;
  return (
    <span className="media-audio" onClick={(e) => e.stopPropagation()}>
      <span className="media-audio-label">{label}</span>
      {!started && (
        <button
          type="button"
          className="audio-play"
          data-testid="media-audio-play"
          aria-label={`Play ${label}`}
          onClick={() => {
            startPlayer(ref.current, play);
            setStarted(true);
          }}
        >
          <span aria-hidden="true">▶</span> Play
        </button>
      )}
      <audio ref={ref} data-testid="media-audio" preload="none" hidden={!started} />
    </span>
  );
}

function Download({ a }: { a: Attachment }) {
  const urls = a.urls;
  if (!urls) return null;
  const size = sizeText(a.bytes);
  return (
    <a
      className="file-download"
      data-testid="file-download"
      href={`${urls.original}?download`}
      download={a.name ?? true}
      onClick={(e) => e.stopPropagation()}
    >
      <Paperclip />
      <span className="file-text">
        <span className="file-name">{a.name ?? mediaName(a.media)}</span>
        <span className="file-meta">
          {typeText(a)}
          {size ? ` · ${size}` : ""}
        </span>
      </span>
    </a>
  );
}

/** One attachment part. */
export function MediaPart({ a, voice }: { a: Attachment; voice: boolean }) {
  const label = voice ? "Voice message" : mediaName(a.media);
  if (!a.urls) return <Placeholder a={a} label={label} />;
  if (a.media === "voice" || a.media === "audio" || voice) return <Audio a={a} voice={voice} />;
  if (a.media === "video") return <Video a={a} />;
  if (isVisual(a)) return <Picture a={a} />;
  if (a.urls.view) {
    // An image with no thumbnail (it failed): open it from a file line.
    return <ViewLink a={a} />;
  }
  return <Download a={a} />;
}

function ViewLink({ a }: { a: Attachment }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <button
        type="button"
        className="file-download"
        data-testid="media-open"
        onClick={(e) => {
          e.stopPropagation();
          setOpen(true);
        }}
      >
        <Paperclip />
        <span className="file-text">
          <span className="file-name">{a.name ?? mediaName(a.media)}</span>
          <span className="file-meta">{typeText(a)} · No thumbnail</span>
        </span>
      </button>
      {open && <Viewer a={a} onClose={() => setOpen(false)} />}
    </>
  );
}

/** A sticker reaction's image, for badges and the reaction list. */
export function StickerImage({ a, size }: { a: Attachment; size: number }) {
  const src = a.urls?.thumb ?? a.urls?.view;
  if (!src) return null;
  return <img className="sticker-glyph" src={src} width={size} height={size} alt="Sticker" loading="lazy" decoding="async" />;
}

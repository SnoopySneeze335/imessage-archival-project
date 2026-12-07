// One conversation, virtualized: only the rows on screen exist in the page,
// and items load in windows around them, so a conversation of any length
// opens at its newest message and scrolls to any point (decision 0011).
import { useVirtualizer } from "@tanstack/react-virtual";
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import {
  ApiError,
  fetchItems,
  fetchMedia,
  type Attachment,
  type Conversation,
  type Located,
  type MediaEntry,
  type Placed,
} from "./api";
import { Bubble } from "./Bubble";
import { ShowList } from "./sidebar";
import { ThreadPanel } from "./ThreadPanel";
import { conversationTitle, formatAddress, separatorTime } from "./format";
import { ArrowDown, ChevronLeft } from "./icons";
import { InfoPanel } from "./InfoPanel";
import { OpenMedia, drawnSize, isVisual } from "./Media";
import { Viewer, entryOf } from "./Viewer";

/** Items per request; windows are aligned to it. */
const CHUNK = 100;
/** Within this many pixels of the end counts as "at the newest message". */
const BOTTOM_SLACK = 80;

/** A guess at a row's height before it is drawn and measured. */
function estimate(item: Placed | undefined, group: boolean): number {
  if (!item) return 44;
  let h = item.run_end ? 30 : 26;
  if (item.separator) h += 34;
  if (group && item.run_start && !item.from_me) h += 18;
  const b = item.body;
  if (b.kind === "message") {
    const text = (b.text ?? "").length + (b.subject ?? "").length;
    h += Math.max(0, Math.ceil(text / 34) - 1) * 21;
    h += Math.max(0, b.parts.length - 1) * 38;
    // Photos and videos are drawn at their thumbnail's size.
    for (const p of b.parts) {
      const a = p.kind === "attachment" ? b.attachments[p.index] : undefined;
      if (a && isVisual(a)) h += drawnSize(a)[1] - 20;
      else if (a && (a.media === "voice" || a.media === "audio")) h += 30;
    }
  }
  if (item.quote) h += 40;
  if (item.edited || item.recovered || item.thread_replies > 0 || item.unsent_parts.length > 0) h += 18;
  return h;
}

interface Props {
  conversation: Conversation;
  onBack: () => void;
  onSignedOut: () => void;
  /** An item to scroll to and highlight when the view opens or it changes. */
  focus?: number | null;
  /** Opens an item in another conversation. */
  onJump: (to: Located) => void;
  /** Shows the hidden conversation list (desktop); null while it is shown. */
  onShowList?: (() => void) | null;
}

export function ConversationView({
  conversation,
  onBack,
  onSignedOut,
  focus = null,
  onJump,
  onShowList = null,
}: Props) {
  const { id, group } = conversation;
  const total = conversation.items;
  const scrollRef = useRef<HTMLDivElement>(null);
  const items = useRef(new Map<number, Placed>());
  const requested = useRef(new Set<number>());
  const [, setVersion] = useState(0);
  const [failed, setFailed] = useState(false);
  const [attempt, setAttempt] = useState(0);
  const [atBottom, setAtBottom] = useState(true);
  const stick = useRef(true);
  const [revealed, setRevealed] = useState<number | null>(null);
  const [thread, setThread] = useState<string | null>(null);
  const [highlight, setHighlight] = useState<number | null>(null);
  const abort = useRef(new AbortController());
  // The conversation's photos and videos (decision 0015), read the first
  // time the viewer or the details panel needs them.
  const [media, setMedia] = useState<MediaEntry[] | null>(null);
  const [mediaFailed, setMediaFailed] = useState(false);
  const mediaAsked = useRef(false);
  const [viewer, setViewer] = useState<{
    start: string;
    alone: MediaEntry;
  } | null>(null);
  const [info, setInfo] = useState(false);

  useEffect(() => {
    const ctrl = new AbortController();
    abort.current = ctrl;
    const pending = requested.current;
    return () => {
      ctrl.abort();
      // Windows still loading are asked for again on the next mount.
      for (const c of pending) if (!loadedChunk(c)) pending.delete(c);
    };
  }, []);

  function loadedChunk(c: number): boolean {
    return items.current.has(c * CHUNK);
  }

  const virtualizer = useVirtualizer({
    count: total,
    getScrollElement: () => scrollRef.current,
    estimateSize: (i) => estimate(items.current.get(i), group),
    overscan: 12,
    paddingStart: 12,
    paddingEnd: 12,
    useFlushSync: false,
    initialOffset: () => total * 44,
  });

  const load = useCallback(
    (chunk: number) => {
      if (requested.current.has(chunk)) return;
      requested.current.add(chunk);
      const start = chunk * CHUNK;
      const end = Math.min(total, start + CHUNK);
      const signal = abort.current.signal;
      fetchItems(id, start, end, signal)
        .then((w) => {
          for (const it of w.items) items.current.set(it.index, it);
          setVersion((v) => v + 1);
        })
        .catch((err: unknown) => {
          if (signal.aborted) return;
          requested.current.delete(chunk);
          if (err instanceof ApiError && err.status === 401) onSignedOut();
          else setFailed(true);
        });
    },
    [id, total, onSignedOut],
  );

  const virtualItems = virtualizer.getVirtualItems();
  const first = virtualItems[0]?.index ?? 0;
  const last = virtualItems[virtualItems.length - 1]?.index ?? 0;

  // Load the windows on screen, and one on each side.
  useEffect(() => {
    if (total === 0) return;
    const from = Math.max(0, Math.floor(first / CHUNK) - 1);
    const to = Math.min(Math.floor((total - 1) / CHUNK), Math.floor(last / CHUNK) + 1);
    // Nearest the screen first.
    const order: number[] = [];
    for (let c = Math.floor(last / CHUNK); c >= from; c--) order.push(c);
    for (let c = Math.floor(last / CHUNK) + 1; c <= to; c++) order.push(c);
    order.forEach(load);
  }, [first, last, total, load, attempt]);

  // Until the reader scrolls up, stay at the newest message while rows
  // above it are measured.
  const totalSize = virtualizer.getTotalSize();
  useLayoutEffect(() => {
    const el = scrollRef.current;
    if (el && stick.current) el.scrollTop = el.scrollHeight;
  }, [totalSize]);

  const onScroll = () => {
    const el = scrollRef.current;
    if (!el) return;
    const bottom = el.scrollHeight - el.scrollTop - el.clientHeight <= BOTTOM_SLACK;
    stick.current = bottom;
    if (bottom !== atBottom) setAtBottom(bottom);
  };

  const goTo = useCallback(
    (index: number) => {
      stick.current = false;
      setAtBottom(false);
      setHighlight(index);
      virtualizer.scrollToIndex(index, { align: "center" });
      // Rows above may be measured after the jump: settle once they are.
      window.setTimeout(() => virtualizer.scrollToIndex(index, { align: "center" }), 300);
    },
    [virtualizer],
  );

  useEffect(() => {
    if (focus != null && focus < total) goTo(focus);
  }, [focus, total, goTo]);

  const loadMedia = useCallback(() => {
    if (mediaAsked.current) return;
    mediaAsked.current = true;
    setMediaFailed(false);
    const signal = abort.current.signal;
    fetchMedia(id, signal)
      .then((m) => setMedia(m.media))
      .catch((err: unknown) => {
        if (signal.aborted) return;
        mediaAsked.current = false;
        if (err instanceof ApiError && err.status === 401) onSignedOut();
        else setMediaFailed(true);
      });
  }, [id, onSignedOut]);

  const openMedia = useCallback(
    (a: Attachment) => {
      const alone = entryOf(a);
      if (!alone) return;
      setViewer({ start: a.guid, alone });
      loadMedia();
    },
    [loadMedia],
  );

  const openInfo = () => {
    setInfo(true);
    loadMedia();
  };

  // The viewer moves through the whole conversation once its media is
  // here and holds the photo opened; until then it shows that photo alone.
  const viewerEntries = viewer && media?.some((m) => m.guid === viewer.start) ? media : viewer ? [viewer.alone] : [];

  const showMedia = (entry: MediaEntry) => {
    setViewer(null);
    setInfo(false);
    goTo(entry.index);
  };

  const jump = (to: Located) => {
    setThread(null);
    if (to.conversation === id) goTo(to.index);
    else onJump(to);
  };

  const toLatest = () => {
    stick.current = true;
    setAtBottom(true);
    virtualizer.scrollToIndex(total - 1, { align: "end" });
  };

  const retry = () => {
    setFailed(false);
    setAttempt((a) => a + 1);
  };

  const title = conversationTitle(conversation);
  const subtitle = group
    ? `${conversation.addresses.length} people`
    : conversation.title && conversation.addresses[0]
      ? formatAddress(conversation.addresses[0])
      : null;

  return (
    <OpenMedia.Provider value={openMedia}>
      <section className="conversation" aria-label={title} data-testid="conversation">
        <header className="conversation-head">
          <button type="button" className="back" onClick={onBack} aria-label="Back to conversations">
            <ChevronLeft />
            <span>Back</span>
          </button>
          {onShowList && <ShowList onShow={onShowList} />}
          <button
            type="button"
            className="conversation-title"
            onClick={openInfo}
            data-testid="conversation-info-open"
            aria-label={`${title}: details, photos and videos`}
          >
            <h2>{title}</h2>
            {subtitle && <p className="muted small">{subtitle}</p>}
          </button>
        </header>
        {failed && (
          <p className="error load-error" role="alert">
            Some messages could not be loaded.{" "}
            <button type="button" className="secondary" onClick={retry}>
              Try again
            </button>
          </p>
        )}
        <div className="transcript" ref={scrollRef} onScroll={onScroll} data-testid="transcript" data-total={total}>
          <div className="transcript-inner" style={{ height: totalSize }}>
            {virtualItems.map((v) => {
              const item = items.current.get(v.index);
              return (
                <div
                  key={v.key}
                  data-index={v.index}
                  ref={virtualizer.measureElement}
                  className={`row${highlight === v.index ? " focused" : ""}`}
                  style={{ transform: `translateY(${v.start}px)` }}
                >
                  {item ? (
                    <>
                      {item.separator && (
                        <p className="separator" data-testid="separator">
                          {separatorTime(item.sent_at)}
                        </p>
                      )}
                      <Bubble
                        item={item}
                        group={group}
                        revealed={revealed === item.index}
                        onReveal={() => setRevealed((r) => (r === item.index ? null : item.index))}
                        onThread={setThread}
                      />
                    </>
                  ) : (
                    <div className="placeholder" aria-hidden="true" />
                  )}
                </div>
              );
            })}
          </div>
        </div>
        {thread && (
          <ThreadPanel
            guid={thread}
            group={group}
            onClose={() => setThread(null)}
            onJump={jump}
            onSignedOut={onSignedOut}
          />
        )}
        {!atBottom && (
          <button type="button" className="to-latest" onClick={toLatest} aria-label="Jump to the newest message">
            <ArrowDown />
          </button>
        )}
        {info && (
          <InfoPanel
            conversation={conversation}
            media={media}
            failed={mediaFailed}
            onOpen={(e) => setViewer({ start: e.guid, alone: e })}
            onClose={() => setInfo(false)}
          />
        )}
        {viewer && (
          <Viewer entries={viewerEntries} start={viewer.start} onClose={() => setViewer(null)} onShow={showMedia} />
        )}
      </section>
    </OpenMedia.Provider>
  );
}

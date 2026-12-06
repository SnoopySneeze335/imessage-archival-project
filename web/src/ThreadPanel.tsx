// A thread: the original and every reply, oldest first, each with a way to
// see it where it sits in its conversation.
import { useEffect, useState } from "react";
import { ApiError, fetchThread, type Located, type Placed, type Thread } from "./api";
import { Bubble } from "./Bubble";
import { exactTime } from "./format";

function placed(l: Located): Placed {
  return { ...l, separator: false, run_start: true, run_end: true };
}

interface Props {
  guid: string;
  group: boolean;
  onClose: () => void;
  onJump: (to: Located) => void;
  onSignedOut: () => void;
}

export function ThreadPanel({ guid, group, onClose, onJump, onSignedOut }: Props) {
  const [thread, setThread] = useState<Thread | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const ctrl = new AbortController();
    setThread(null);
    setError(null);
    fetchThread(guid, ctrl.signal)
      .then(setThread)
      .catch((err: unknown) => {
        if (ctrl.signal.aborted) return;
        if (err instanceof ApiError && err.status === 401) onSignedOut();
        else setError(err instanceof ApiError ? err.message : "The thread could not be loaded.");
      });
    return () => ctrl.abort();
  }, [guid, onSignedOut]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const entry = (l: Located) => (
    <li key={l.guid} className="thread-entry">
      <Bubble item={placed(l)} group={group} revealed={false} onReveal={() => undefined} plain />
      <button type="button" className="link-button jump" onClick={() => onJump(l)}>
        {exactTime(l.sent_at)} · Show in conversation
      </button>
    </li>
  );

  return (
    <div className="thread-backdrop" onClick={onClose}>
      <section
        className="thread"
        role="dialog"
        aria-label="Thread"
        data-testid="thread"
        onClick={(e) => e.stopPropagation()}
      >
        <header className="thread-head">
          <h3>{thread ? `${thread.total} ${thread.total === 1 ? "reply" : "replies"}` : "Thread"}</h3>
          <button type="button" className="secondary" onClick={onClose}>
            Done
          </button>
        </header>
        {error && (
          <p className="error pad" role="alert">
            {error}
          </p>
        )}
        {!thread && !error && <p className="muted pad">Loading…</p>}
        {thread && (
          <ol className="thread-list">
            {thread.original ? (
              entry(thread.original)
            ) : (
              <li className="thread-entry">
                <p className="quote unavailable static">Message not available</p>
              </li>
            )}
            {thread.replies.map(entry)}
            {thread.replies.length < thread.total && (
              <li className="muted small pad">
                {thread.total - thread.replies.length} more replies are not shown here.
              </li>
            )}
          </ol>
        )}
      </section>
    </div>
  );
}

// The app's one route: "/" (the list) or "/c/<id>" (a conversation). Real
// history entries, so Back and Safari's swipe-back close a conversation.
import { useCallback, useEffect, useState } from "react";

function current(): string | null {
  const m = /^\/c\/([^/]+)\/?$/.exec(window.location.pathname);
  return m?.[1] ? decodeURIComponent(m[1]) : null;
}

export function useRoute(): [string | null, (id: string | null) => void] {
  const [id, setId] = useState<string | null>(current);
  useEffect(() => {
    const on = () => setId(current());
    window.addEventListener("popstate", on);
    return () => window.removeEventListener("popstate", on);
  }, []);
  const go = useCallback((next: string | null) => {
    if (next === current()) return;
    if (next === null && window.history.state?.fromList) {
      // Opened from the list: going back keeps the history tidy.
      window.history.back();
      return;
    }
    const url = next === null ? "/" : `/c/${encodeURIComponent(next)}`;
    if (next !== null && current() !== null) {
      // Switching conversations (desktop): Back still returns to the list.
      window.history.replaceState(window.history.state, "", url);
    } else {
      window.history.pushState({ fromList: next !== null }, "", url);
    }
    setId(next);
  }, []);
  return [id, go];
}

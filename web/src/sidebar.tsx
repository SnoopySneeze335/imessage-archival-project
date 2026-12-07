// Whether the conversation list is shown beside the open conversation on a
// desktop, or hidden so the conversation fills the window. Kept in this
// browser only, like the theme (decision 0011). Phones always show the list
// first and slide to the conversation, whatever is stored.
import { useCallback, useState } from "react";
import { PanelLeft } from "./icons";

const KEY = "imessage-ap.sidebar";

function stored(): boolean {
  try {
    return window.localStorage.getItem(KEY) !== "hidden";
  } catch {
    // Storage blocked or unavailable: show the list.
    return true;
  }
}

/** [shown, set]: whether the list is shown on a desktop. */
export function useSidebar(): [boolean, (shown: boolean) => void] {
  const [shown, setShown] = useState<boolean>(stored);
  const set = useCallback((s: boolean) => {
    setShown(s);
    try {
      window.localStorage.setItem(KEY, s ? "shown" : "hidden");
    } catch {
      // Not kept; still applied for this visit.
    }
  }, []);
  return [shown, set];
}

/** Brings the hidden conversation list back (desktop only). */
export function ShowList({ onShow, floating = false }: { onShow: () => void; floating?: boolean }) {
  return (
    <button
      type="button"
      className={`sidebar-toggle${floating ? " floating" : ""}`}
      onClick={onShow}
      aria-label="Show conversations"
      title="Show conversations"
      data-testid="sidebar-show"
    >
      <PanelLeft />
    </button>
  );
}

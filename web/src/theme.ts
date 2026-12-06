// Light, dark, or follow the system. Kept in this browser only (plain HTTP
// is fine); the settings page in Milestone 4d may move it to the server.
import { useCallback, useEffect, useState } from "react";

export type Theme = "system" | "light" | "dark";

const KEY = "imessage-ap.theme";

function stored(): Theme {
  try {
    const v = window.localStorage.getItem(KEY);
    if (v === "light" || v === "dark" || v === "system") return v;
  } catch {
    // Storage blocked or unavailable: follow the system.
  }
  return "system";
}

export function applyTheme(theme: Theme) {
  const root = document.documentElement;
  if (theme === "system") delete root.dataset.theme;
  else root.dataset.theme = theme;
}

/** Applied before React renders, so there is no flash of the wrong theme. */
export function applyStoredTheme() {
  applyTheme(stored());
}

export function useTheme(): [Theme, (t: Theme) => void] {
  const [theme, setTheme] = useState<Theme>(stored);
  useEffect(() => applyTheme(theme), [theme]);
  const set = useCallback((t: Theme) => {
    setTheme(t);
    try {
      window.localStorage.setItem(KEY, t);
    } catch {
      // Not kept; still applied for this visit.
    }
  }, []);
  return [theme, set];
}

import { useMemo, useState } from "react";
import type { Conversation } from "./api";
import { conversationTitle, digits, listTime, preview } from "./format";
import { PanelLeft, People, Person, Search } from "./icons";
import type { Theme } from "./theme";

export type Sort = "recent" | "name";

interface Props {
  conversations: Conversation[];
  selected: string | null;
  onOpen: (id: string) => void;
  theme: Theme;
  onTheme: (t: Theme) => void;
  onSignOut: () => void;
  /** Hides the list so the conversation fills the window (desktop only). */
  onHide: () => void;
}

/** Matches the conversation's name or any participant's number or address. */
function matches(c: Conversation, title: string, query: string): boolean {
  const q = query.trim().toLowerCase();
  if (!q) return true;
  if (title.toLowerCase().includes(q)) return true;
  if (c.addresses.some((a) => a.toLowerCase().includes(q))) return true;
  const d = digits(q);
  return d.length >= 3 && c.addresses.some((a) => digits(a).includes(d));
}

export function ConversationList({ conversations, selected, onOpen, theme, onTheme, onSignOut, onHide }: Props) {
  const [query, setQuery] = useState("");
  const [sort, setSort] = useState<Sort>("recent");
  const titled = useMemo(() => conversations.map((c) => ({ c, title: conversationTitle(c) })), [conversations]);
  const shown = useMemo(() => {
    const list = titled.filter(({ c, title }) => matches(c, title, query));
    if (sort === "name") {
      list.sort((a, b) => {
        // Unfiled stays last.
        if ((a.c.id === "unfiled") !== (b.c.id === "unfiled")) return a.c.id === "unfiled" ? 1 : -1;
        return a.title.localeCompare(b.title, "en", { sensitivity: "base", numeric: true });
      });
    }
    return list;
  }, [titled, query, sort]);
  const now = Date.now();

  return (
    <nav className="sidebar" aria-label="Conversations">
      <header className="sidebar-head">
        <div className="sidebar-top">
          <h1>Messages</h1>
          <div className="sidebar-actions">
            <select
              aria-label="Theme"
              value={theme}
              onChange={(e) => onTheme(e.target.value as Theme)}
              className="theme-select"
            >
              <option value="system">System</option>
              <option value="light">Light</option>
              <option value="dark">Dark</option>
            </select>
            <button type="button" className="secondary" onClick={onSignOut}>
              Sign out
            </button>
          </div>
        </div>
        <div className="search-row">
          <label className="search">
            <Search />
            <input
              type="search"
              placeholder="Search"
              aria-label="Search conversations"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
            />
          </label>
          <button
            type="button"
            className="sidebar-toggle"
            onClick={onHide}
            aria-label="Hide conversations"
            title="Hide conversations"
            data-testid="sidebar-hide"
          >
            <PanelLeft />
          </button>
        </div>
        <div className="segmented" role="group" aria-label="Sort conversations">
          <button type="button" aria-pressed={sort === "recent"} onClick={() => setSort("recent")}>
            Recent
          </button>
          <button type="button" aria-pressed={sort === "name"} onClick={() => setSort("name")}>
            A–Z
          </button>
        </div>
      </header>
      <ul className="conversations" data-testid="conversation-list">
        {shown.map(({ c, title }) => (
          <li key={c.id}>
            <button
              type="button"
              className="conversation-row"
              aria-current={c.id === selected ? "true" : undefined}
              onClick={() => onOpen(c.id)}
              data-testid="conversation-row"
              data-id={c.id}
            >
              <span className={c.group ? "avatar group" : "avatar"} aria-hidden="true">
                {c.group ? <People /> : <Person />}
              </span>
              <span className="row-text">
                <span className="row-top">
                  <span className="row-title">{title}</span>
                  <span className="row-time">{listTime(c.last.sent_at, now)}</span>
                </span>
                <span className="row-preview">{preview(c.last)}</span>
              </span>
            </button>
          </li>
        ))}
        {shown.length === 0 && (
          <li className="muted empty-list" role="status">
            {conversations.length === 0 ? "No conversations." : "No conversations match."}
          </li>
        )}
      </ul>
    </nav>
  );
}

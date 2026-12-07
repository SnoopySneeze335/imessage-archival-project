// The server's JSON API. Same origin only; the session cookie is HttpOnly,
// so scripts never see it.

export interface Health {
  status: string;
  version: string;
}

export type AuthState = "setup" | "signed_out" | "signed_in";

export interface AuthStatus {
  state: AuthState;
  /** The request reached the server over HTTPS (directly or via a trusted proxy). */
  https: boolean;
  /** The demo archive of invented data. */
  demo: boolean;
  min_password_chars: number;
}

export interface ArchiveSummary {
  present: boolean;
  messages: number;
  chats: number;
  attachments: number;
  backups: number;
}

/** An error the server explained; `message` is safe to show. */
export class ApiError extends Error {
  readonly status: number;
  constructor(status: number, message: string) {
    super(message);
    this.status = status;
  }
}

async function request<T>(path: string, init?: RequestInit): Promise<T> {
  const res = await fetch(path, {
    ...init,
    credentials: "same-origin",
    headers: init?.body ? { "Content-Type": "application/json" } : undefined,
  });
  if (!res.ok) {
    let message = `Request failed (${res.status})`;
    try {
      const body = (await res.json()) as { error?: unknown };
      if (typeof body.error === "string") message = body.error;
    } catch {
      // No JSON body: keep the generic message.
    }
    throw new ApiError(res.status, message);
  }
  if (res.status === 204) return undefined as T;
  return (await res.json()) as T;
}

export function fetchHealth(signal?: AbortSignal): Promise<Health> {
  return request<Health>("/api/health", { signal });
}

export function fetchStatus(signal?: AbortSignal): Promise<AuthStatus> {
  return request<AuthStatus>("/api/auth/status", { signal });
}

export function setUp(code: string, password: string): Promise<void> {
  return request<void>("/api/auth/setup", {
    method: "POST",
    body: JSON.stringify({ code, password }),
  });
}

export function signIn(password: string): Promise<void> {
  return request<void>("/api/auth/login", {
    method: "POST",
    body: JSON.stringify({ password }),
  });
}

export function signOut(): Promise<void> {
  return request<void>("/api/auth/logout", { method: "POST" });
}

export function fetchArchive(signal?: AbortSignal): Promise<ArchiveSummary> {
  return request<ArchiveSummary>("/api/archive", { signal });
}

// ---- Conversations (decision 0011). Shapes mirror crates/imessage-ap/src/view.

export interface Handle {
  id: number;
  address: string;
}

export type MediaKind = "web_image" | "image" | "video" | "voice" | "audio" | "sticker" | "other";
export type FileState = "ok" | "missing" | "no_path" | "derivative_failed" | "not_copied" | "derivative_pending";

export interface Attachment {
  guid: string;
  name: string | null;
  mime_type: string | null;
  media: MediaKind;
  state: FileState;
  sha256: string | null;
  bytes: number | null;
  /** Where to load the file from; null when there is no file (decision 0014). */
  urls: FileUrls | null;
  /** The thumbnail's [width, height], to size the image before it loads. */
  thumb_size: [number, number] | null;
}

/**
 * URLs of an attachment's file. `thumb`, `view` and `play` point at what was
 * made from the original where something was; `original` is only loaded when
 * the reader opens or downloads it.
 */
export interface FileUrls {
  thumb: string | null;
  view: string | null;
  play: string | null;
  /** An animated GIF's animated copy, drawn inline instead of `thumb`
   *  unless the reader asks for reduced motion (decision 0016). */
  anim: string | null;
  original: string;
  inline: boolean;
}

export interface Reaction {
  kind: string;
  emoji: string | null;
  from_me: boolean;
  sender: Handle | null;
  part: number;
  /** A sticker reaction's image. */
  sticker: Attachment | null;
}

/** One part of a message, in iOS's order; reactions and quotes name parts by position. */
export type Part =
  | { kind: "text"; text: string }
  | { kind: "attachment"; index: number }
  | { kind: "hidden" }
  | { kind: "no_record" }
  | { kind: "balloon" };

/** A link preview or app balloon, read from its stored payload. */
export interface Card {
  kind: string;
  app_name: string | null;
  title: string | null;
  subtitle: string | null;
  summary: string | null;
  site: string | null;
  /** http(s) only; opened by the reader, never fetched. */
  url: string | null;
  check_in: {
    state: "expected" | "was_expected" | "checked_in";
    at: number;
  } | null;
  poll: {
    options: PollOption[];
    update: boolean;
    vote_messages: number;
  } | null;
  read: "content" | "no_payload" | "unreadable" | "empty" | "opaque";
  /** A link preview's image: an attachment of the message. */
  image: Attachment | null;
  files: number;
}

export type EmptyReason = "no_body" | "body_undecoded" | "blank_text" | "only_hidden_attachments";

export interface Quote {
  guid: string;
  /** false: the original is in no imported backup. */
  available: boolean;
  from_me: boolean;
  sender: Handle | null;
  text: string | null;
  media: string | null;
  body: "message" | "unsent" | "event" | "unknown";
}

export interface PartHistory {
  part: number;
  /** Oldest first; the last is current. */
  versions: { at: number; text: string }[];
}

export type Body =
  | {
      kind: "message";
      text: string | null;
      subject: string | null;
      attachments: Attachment[];
      unrecorded_attachments: number;
      balloon: "url" | "app" | null;
      app: string | null;
      card: Card | null;
      audio_message: boolean;
      parts: Part[];
      empty: EmptyReason | null;
    }
  | { kind: "unsent"; audio_message: boolean }
  | { kind: "event"; event: string; other: Handle | null; title: string | null }
  | { kind: "unknown"; item_type: number };

export interface Item {
  id: number;
  guid: string;
  /** Milliseconds since 1970, UTC. */
  sent_at: number | null;
  from_me: boolean;
  sender: Handle | null;
  service: string | null;
  body: Body;
  edited: boolean;
  recovered: boolean;
  reply_to: string | null;
  quote: Quote | null;
  thread_replies: number;
  history: PartHistory[];
  unsent_parts: number[];
  effect: string | null;
  effect_name: string | null;
  reactions: Reaction[];
  features: string[];
}

export interface Placed extends Item {
  index: number;
  separator: boolean;
  run_start: boolean;
  run_end: boolean;
}

export interface Conversation {
  /** A chat id, or "unfiled". */
  id: string;
  title: string | null;
  addresses: string[];
  group: boolean;
  service: string | null;
  items: number;
  last: Item;
}

export interface ConversationList {
  present: boolean;
  conversations: Conversation[];
}

export interface ItemWindow {
  total: number;
  start: number;
  items: Placed[];
}

/** Most items one window may hold (the server's MAX_WINDOW). */
export const MAX_WINDOW = 300;

export function fetchConversations(signal?: AbortSignal): Promise<ConversationList> {
  return request<ConversationList>("/api/conversations", { signal });
}

export function fetchItems(id: string, start: number, end: number, signal?: AbortSignal): Promise<ItemWindow> {
  const q = new URLSearchParams({ start: String(start), end: String(end) });
  return request<ItemWindow>(`/api/conversations/${encodeURIComponent(id)}/items?${q.toString()}`, { signal });
}

/** An item with the conversation and position it sits at. */
export interface Located extends Item {
  conversation: string;
  index: number;
}

export interface Thread {
  original: Located | null;
  replies: Located[];
  total: number;
}

export function fetchThread(guid: string, signal?: AbortSignal): Promise<Thread> {
  return request<Thread>(`/api/messages/${encodeURIComponent(guid)}/thread`, {
    signal,
  });
}

/** A poll's standing vote: you, or someone's address (names arrive in 4d). */
export interface Voter {
  address: string | null;
  me: boolean;
  source: "you" | "sender" | "payload";
  handle_is_address: boolean;
}

export interface PollOption {
  text: string;
  votes: number;
  voters: Voter[];
}

// ---- Media of a conversation (decision 0015).

/** A photo or video of a conversation, for the viewer and the gallery. */
export interface MediaEntry {
  /** Position of its item in the conversation; -1 when not known. */
  index: number;
  part: number;
  /** The attachment's GUID. */
  guid: string;
  sent_at: number | null;
  from_me: boolean;
  media: MediaKind;
  name: string | null;
  bytes: number | null;
  urls: FileUrls;
}

export interface MediaList {
  total: number;
  /** Oldest first. */
  media: MediaEntry[];
}

export function fetchMedia(id: string, signal?: AbortSignal): Promise<MediaList> {
  return request<MediaList>(`/api/conversations/${encodeURIComponent(id)}/media`, { signal });
}

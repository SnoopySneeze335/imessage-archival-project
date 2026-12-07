// Display helpers: titles, previews and times. Times show in the display
// timezone (a setting in Milestone 4d); the archive stores UTC.
import type { Body, Conversation, Item } from "./api";

export const TIME_ZONE = "America/Los_Angeles";

const timeFmt = new Intl.DateTimeFormat("en-US", {
  timeZone: TIME_ZONE,
  hour: "numeric",
  minute: "2-digit",
});
const weekdayFmt = new Intl.DateTimeFormat("en-US", {
  timeZone: TIME_ZONE,
  weekday: "long",
});
const shortDateFmt = new Intl.DateTimeFormat("en-US", {
  timeZone: TIME_ZONE,
  month: "numeric",
  day: "numeric",
  year: "2-digit",
});
const separatorFmt = new Intl.DateTimeFormat("en-US", {
  timeZone: TIME_ZONE,
  weekday: "short",
  month: "short",
  day: "numeric",
  year: "numeric",
});
const exactFmt = new Intl.DateTimeFormat("en-US", {
  timeZone: TIME_ZONE,
  weekday: "short",
  month: "short",
  day: "numeric",
  year: "numeric",
  hour: "numeric",
  minute: "2-digit",
  second: "2-digit",
});
const dayKeyFmt = new Intl.DateTimeFormat("en-CA", {
  timeZone: TIME_ZONE,
  year: "numeric",
  month: "2-digit",
  day: "2-digit",
});

function dayKey(ms: number): string {
  return dayKeyFmt.format(ms);
}

/** Whole calendar days between two instants, in the display timezone. */
function daysBetween(a: number, b: number): number {
  const ka = Date.parse(dayKey(a));
  const kb = Date.parse(dayKey(b));
  return Math.round((kb - ka) / 86_400_000);
}

/** The list's time column: a time today, "Yesterday", a weekday, or a date. */
export function listTime(ms: number | null, now = Date.now()): string {
  if (ms == null) return "";
  const days = daysBetween(ms, now);
  if (days <= 0) return timeFmt.format(ms);
  if (days === 1) return "Yesterday";
  if (days < 7) return weekdayFmt.format(ms);
  return shortDateFmt.format(ms);
}

/** A time separator: "Today 9:41 AM", "Yesterday 9:41 AM" or a full date. */
export function separatorTime(ms: number | null, now = Date.now()): string {
  if (ms == null) return "Date unknown";
  const days = daysBetween(ms, now);
  const time = timeFmt.format(ms);
  if (days <= 0) return `Today ${time}`;
  if (days === 1) return `Yesterday ${time}`;
  if (days < 7) return `${weekdayFmt.format(ms)} ${time}`;
  return `${separatorFmt.format(ms)} at ${time}`;
}

const cardTimeFmt = new Intl.DateTimeFormat("en-US", {
  timeZone: TIME_ZONE,
  month: "short",
  day: "numeric",
  hour: "numeric",
  minute: "2-digit",
});

/** A date and time without seconds, for cards ("Apr 20, 7:28 PM"). */
export function cardTime(ms: number): string {
  return cardTimeFmt.format(ms);
}

export function exactTime(ms: number | null): string {
  return ms == null ? "Date unknown" : exactFmt.format(ms);
}

/** A +1 number with ten digits as "(NNN) NNN-NNNN"; anything else as it is. */
export function formatAddress(address: string): string {
  const m = /^\+1(\d{3})(\d{3})(\d{4})$/.exec(address);
  return m ? `(${m[1]}) ${m[2]}-${m[3]}` : address;
}

/** The conversation's name: the group's own, or its people's addresses. */
export function conversationTitle(c: Conversation): string {
  if (c.title) return c.title;
  const people = c.addresses.map(formatAddress);
  if (people.length === 0) return "Unknown";
  if (people.length <= 3) return people.join(", ");
  return `${people.slice(0, 2).join(", ")} & ${people.length - 2} more`;
}

const MEDIA_NAMES: Record<string, string> = {
  web_image: "Photo",
  image: "Photo",
  video: "Video",
  voice: "Voice message",
  audio: "Audio",
  sticker: "Sticker",
  other: "Attachment",
};

export function mediaName(media: string): string {
  return MEDIA_NAMES[media] ?? "Attachment";
}

const EVENT_TEXT: Record<string, string> = {
  renamed: "named the conversation",
  added: "added someone",
  removed: "removed someone",
  left: "left the conversation",
  icon_changed: "changed the group photo",
  icon_removed: "removed the group photo",
  background_changed: "changed the background",
  background_removed: "removed the background",
  number_changed: "changed their number",
  location_sharing: "changed location sharing",
  audio_kept: "kept a voice message",
  shareplay: "started a FaceTime or SharePlay activity",
  other: "changed the group",
};

export function senderName(item: Item): string {
  if (item.from_me) return "You";
  return item.sender ? formatAddress(item.sender.address) : "Someone";
}

/** One gray line for a system event. */
export function eventText(item: Item, body: Extract<Body, { kind: "event" }>): string {
  const who = senderName(item);
  const other = body.other ? formatAddress(body.other.address) : null;
  switch (body.event) {
    case "renamed":
      return body.title ? `${who} named the conversation “${body.title}”` : `${who} removed the name`;
    case "added":
      return other ? `${who} added ${other}` : `${who} added someone`;
    case "removed":
      return other ? `${who} removed ${other}` : `${who} removed someone`;
    default:
      return `${who} ${EVENT_TEXT[body.event] ?? EVENT_TEXT.other}`;
  }
}

/** The list's preview line for an item. */
export function preview(item: Item): string {
  const b = item.body;
  switch (b.kind) {
    case "message": {
      if (b.balloon === "app" && b.card) return b.card.title ?? b.card.app_name ?? "App message";
      if (b.text) return b.text;
      if (b.subject) return b.subject;
      const first = b.attachments[0];
      if (b.audio_message) return "Voice message";
      if (first) return b.attachments.length > 1 ? `${b.attachments.length} attachments` : mediaName(first.media);
      if (b.balloon === "url") return "Link";
      if (b.balloon === "app") return "App message";
      if (b.unrecorded_attachments > 0) return "Attachment";
      return "Message";
    }
    case "unsent":
      return item.from_me ? "You unsent a message" : "Unsent message";
    case "event":
      return eventText(item, b);
    case "unknown":
      return "Unsupported message";
  }
}

/** Digits only, for matching phone numbers however they are typed. */
export function digits(s: string): string {
  return s.replace(/\D/g, "");
}

const monthFmt = new Intl.DateTimeFormat("en-US", {
  timeZone: TIME_ZONE,
  month: "long",
  year: "numeric",
});
const monthKeyFmt = new Intl.DateTimeFormat("en-CA", {
  timeZone: TIME_ZONE,
  year: "numeric",
  month: "2-digit",
});

/** "March 2024", in the display timezone. */
export function monthName(ms: number | null): string {
  return ms == null ? "Date unknown" : monthFmt.format(ms);
}

/** A key that sorts and groups by month in the display timezone ("2024-03"). */
export function monthKey(ms: number | null): string {
  return ms == null ? "" : monthKeyFmt.format(ms);
}

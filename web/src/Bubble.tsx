// One timeline item. Milestone 4a-2 draws text bubbles, runs and events;
// attachments, reactions, replies and edits get their full drawing in 4b
// and 4c. Until then they show as labelled chips, so every item draws.
import type { Attachment, Placed } from "./api";
import { eventText, exactTime, formatAddress, mediaName } from "./format";
import { Paperclip, Person } from "./icons";

const FILE_NOTES: Partial<Record<Attachment["state"], string>> = {
  missing: "not in the backup",
  no_path: "not in the backup",
  not_copied: "not copied yet",
};

function Chip({ label, note }: { label: string; note?: string | undefined }) {
  return (
    <span className="chip">
      <Paperclip />
      <span>{label}</span>
      {note && <span className="chip-note">{note}</span>}
    </span>
  );
}

function bubbleColor(item: Placed): string {
  if (!item.from_me) return "them";
  return item.service === "SMS" || item.service === "RCS" ? "me sms" : "me";
}

interface Props {
  item: Placed;
  group: boolean;
  revealed: boolean;
  onReveal: () => void;
}

export function Bubble({ item, group, revealed, onReveal }: Props) {
  const b = item.body;
  if (b.kind === "event") {
    return (
      <p className="event" data-testid="event">
        {eventText(item, b)}
      </p>
    );
  }
  if (b.kind === "unsent") {
    return (
      <p className="event unsent" data-testid="unsent">
        {item.from_me ? "You unsent a message" : `${senderLabel(item)} unsent a message`}
      </p>
    );
  }

  const emoji = item.features.includes("emoji_only");
  const time = exactTime(item.sent_at);
  let content;
  if (b.kind === "unknown") {
    content = <span className="unsupported">Unsupported message</span>;
  } else {
    const chips = [
      ...b.attachments.map((a) => (
        <Chip
          key={a.guid}
          label={
            a.media === "other" && a.name
              ? a.name
              : b.audio_message && a.media === "voice"
                ? "Voice message"
                : mediaName(a.media)
          }
          note={FILE_NOTES[a.state]}
        />
      )),
      ...Array.from({ length: b.unrecorded_attachments }, (_, i) => (
        <Chip key={`u${i}`} label={b.audio_message ? "Voice message" : "Attachment"} note="not in the backup" />
      )),
    ];
    if (b.balloon === "url") chips.push(<Chip key="link" label="Link preview" />);
    if (b.balloon === "app") chips.push(<Chip key="app" label="App message" />);
    content = (
      <>
        {b.subject && <strong className="subject">{b.subject}</strong>}
        {b.text && <span className="text">{b.text}</span>}
        {chips.length > 0 && <span className="chips">{chips}</span>}
        {!b.text && !b.subject && chips.length === 0 && <span className="unsupported">Empty message</span>}
      </>
    );
  }

  const side = item.from_me ? "me" : "them";
  const showSender = group && !item.from_me && item.run_start;
  return (
    <div className={`line ${side}${item.run_end ? " run-end" : ""}`} data-testid="bubble-line">
      {group && !item.from_me && (
        <span className="line-avatar" aria-hidden="true">
          {item.run_end && <Person />}
        </span>
      )}
      <div className="stack">
        {showSender && <span className="sender">{senderLabel(item)}</span>}
        <div
          className={`bubble ${emoji ? "emoji" : bubbleColor(item)}${item.run_end && !emoji ? " tail" : ""}`}
          title={time}
          onClick={onReveal}
          data-testid="bubble"
        >
          {content}
        </div>
        {revealed && <time className="exact">{time}</time>}
      </div>
    </div>
  );
}

function senderLabel(item: Placed): string {
  return item.sender ? formatAddress(item.sender.address) : "Someone";
}

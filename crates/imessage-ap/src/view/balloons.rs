//! Link previews, app balloons and message effects, drawn from what the
//! backup stored and nothing else (decision 0013). `payload_data` is parsed
//! with imessage-database's own parsers; nothing is fetched, and a URL is
//! only passed on for the reader to open when it is `http` or `https`.

use std::{collections::HashMap, io::Cursor};

use imessage_database::{
    message_types::{
        app::{AppMessage, CheckInKind},
        polls::{Poll, PollOption as CratePollOption},
        url::URLMessage,
        variants::{BalloonProvider, URLOverride},
    },
    util::{bundle_id::parse_balloon_bundle_id, plist::parse_ns_keyed_archiver},
};
use plist::Value;
use serde::Serialize;

/// Longest title or subtitle kept, in characters.
const TITLE_CHARS: usize = 200;
/// Longest summary kept, in characters.
const SUMMARY_CHARS: usize = 400;

/// What a link preview or app balloon shows. Every text field is optional;
/// the UI draws what is there.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Card {
    /// `link`, `music`, `app_store`, `place`, `collaboration` (link previews)
    /// or `apple_pay`, `check_in`, `find_my`, `poll`, `handwriting`,
    /// `digital_touch`, `fitness`, `slideshow`, `business`, `app`.
    pub kind: &'static str,
    /// The app's name, from the payload or, for Apple's own, its name.
    pub app_name: Option<String>,
    pub title: Option<String>,
    pub subtitle: Option<String>,
    pub summary: Option<String>,
    /// The site's name, or for a link with none, its host.
    pub site: Option<String>,
    /// An `http` or `https` URL the reader may open. Never fetched.
    pub url: Option<String>,
    pub check_in: Option<CheckIn>,
    pub poll: Option<PollView>,
    /// A link preview's image: the message's first image attachment (iOS
    /// stores preview images and icons as attachments of the message).
    pub image: Option<super::AttachmentView>,
    /// Attachments the balloon message has, shown or hidden (a link
    /// preview's image and icon are stored as attachments).
    pub files: usize,
    /// How the payload was read: `content`, `no_payload`, `unreadable`,
    /// `empty` or `opaque` (see [`Outcome`]).
    pub read: &'static str,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CheckIn {
    /// `expected`, `was_expected` or `checked_in`.
    pub state: &'static str,
    /// Milliseconds since 1970, UTC.
    pub at: i64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PollView {
    pub options: Vec<PollOption>,
    /// A later message that changed the poll's options, not the poll itself:
    /// its votes are counted on the original.
    pub update: bool,
    /// Vote messages read for the tally.
    pub vote_messages: usize,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PollOption {
    pub text: String,
    pub votes: usize,
    /// Who chose this option, in the order their votes counted.
    pub voters: Vec<Voter>,
}

/// One person's standing vote. The payload names each voter by a
/// `participantHandle`; the vote message it came in says who sent it.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Voter {
    /// The address to show (names arrive in 4d), or `None` for you.
    pub address: Option<String>,
    pub me: bool,
    /// How the voter was named: `you` (a vote message you sent), `sender`
    /// (the address of the person who sent the vote message) or `payload`
    /// (the handle as the payload gives it, when the message names no
    /// single sender).
    pub source: &'static str,
    /// Whether the payload's handle is the sender's address as stored.
    pub handle_is_address: bool,
}

/// A vote message: its payload, and who sent it.
#[derive(Debug, Clone, Default)]
pub struct VoteMessage {
    pub payload: Vec<u8>,
    pub from_me: bool,
    /// The sender's address, for votes from someone else.
    pub sender: Option<String>,
}

/// How much of a payload became the card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Something to show beyond the app's name.
    Content,
    /// No `payload_data` in the current version.
    NoPayload,
    /// A payload no parser could read.
    Unreadable,
    /// A payload read, but holding nothing to show.
    Empty,
    /// A kind whose payload is a drawing (handwriting, Digital Touch): not
    /// parsed in v1, shown as a labelled card.
    Opaque,
}

impl Outcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Outcome::Content => "content",
            Outcome::NoPayload => "no_payload",
            Outcome::Unreadable => "unreadable",
            Outcome::Empty => "empty",
            Outcome::Opaque => "opaque",
        }
    }
}

const URL_PROVIDER: &str = "com.apple.messages.URLBalloonProvider";
const POLLS: &str = "com.apple.messages.Polls";

/// The card kind a balloon bundle ID names. Link previews are refined by
/// their payload in [`card`].
pub fn kind_of(bundle: &str) -> &'static str {
    match parse_balloon_bundle_id(Some(bundle)).unwrap_or(bundle) {
        URL_PROVIDER => "link",
        "com.apple.Handwriting.HandwritingProvider" => "handwriting",
        "com.apple.DigitalTouchBalloonProvider" => "digital_touch",
        "com.apple.PassbookUIService.PeerPaymentMessagesExtension" => "apple_pay",
        "com.apple.ActivityMessagesApp.MessagesExtension" => "fitness",
        "com.apple.mobileslideshow.PhotosMessagesApp" => "slideshow",
        "com.apple.SafetyMonitorApp.SafetyMonitorMessages" => "check_in",
        "com.apple.findmy.FindMyMessagesApp" => "find_my",
        "com.apple.icloud.apps.messages.business.extension" => "business",
        POLLS => "poll",
        _ => "app",
    }
}

/// Whether a bundle ID is the Polls app's.
pub fn is_poll(bundle: &str) -> bool {
    kind_of(bundle) == "poll"
}

/// Apple's own apps, by card kind: the name the card shows when the payload
/// names none.
fn apple_name(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "apple_pay" => "Apple Cash",
        "check_in" => "Check In",
        "find_my" => "Find My",
        "poll" => "Poll",
        "handwriting" => "Handwriting",
        "digital_touch" => "Digital Touch",
        "fitness" => "Fitness",
        "slideshow" => "Photos",
        "business" => "Business Chat",
        "music" => "Apple Music",
        "app_store" => "App Store",
        "place" => "Maps",
        _ => return None,
    })
}

/// The last part of a third-party extension's bundle ID, as a fallback name
/// (`com.example.game.MessagesExtension` gives `game`).
fn bundle_name(bundle: &str) -> Option<String> {
    let id = parse_balloon_bundle_id(Some(bundle)).unwrap_or(bundle);
    id.split('.')
        .rev()
        .find(|s| !s.is_empty() && *s != "MessagesExtension" && !s.ends_with("Extension"))
        .map(str::to_owned)
}

fn clean(s: Option<&str>, max: usize) -> Option<String> {
    let s = s?.trim();
    if s.is_empty() {
        return None;
    }
    Some(match s.char_indices().nth(max) {
        Some((i, _)) => format!("{}…", s[..i].trim_end()),
        None => s.to_owned(),
    })
}

/// A URL the reader may open: `http` or `https` only.
pub fn openable(url: Option<&str>) -> Option<String> {
    let u = url?.trim();
    let lower = u.to_ascii_lowercase();
    (lower.starts_with("https://") || lower.starts_with("http://"))
        .then(|| u.to_owned())
        .filter(|u| u.len() <= 2048 && !u.chars().any(char::is_whitespace))
}

/// The host of an `http(s)` URL, without `www.`.
fn host(url: &str) -> Option<String> {
    let rest = url.split_once("://")?.1;
    let host = rest.split(['/', '?', '#']).next()?;
    let host = host.rsplit('@').next()?.split(':').next()?;
    let host = host.strip_prefix("www.").unwrap_or(host);
    (!host.is_empty()).then(|| host.to_ascii_lowercase())
}

/// The first `http(s)` URL in a message's text: what a link preview with
/// nothing parsed shows.
pub fn url_in_text(text: Option<&str>) -> Option<String> {
    text?.split_whitespace().find_map(|w| {
        openable(Some(
            w.trim_matches(|c| matches!(c, '<' | '>' | '"' | '\'')),
        ))
    })
}

fn read_plist(payload: &[u8]) -> Option<Value> {
    Value::from_reader(Cursor::new(payload)).ok()
}

fn empty(kind: &'static str) -> Card {
    Card {
        kind,
        app_name: apple_name(kind).map(str::to_owned),
        title: None,
        subtitle: None,
        summary: None,
        site: None,
        url: None,
        check_in: None,
        poll: None,
        image: None,
        files: 0,
        read: "content",
    }
}

impl Card {
    fn has_content(&self) -> bool {
        self.title.is_some()
            || self.subtitle.is_some()
            || self.summary.is_some()
            || self.check_in.is_some()
            || self.poll.as_ref().is_some_and(|p| !p.options.is_empty())
            || (self.kind != "link" && self.site.is_some())
    }
}

/// Builds the card for a balloon message. `text` is the message's text (a
/// link preview's URL when nothing else is read). For a poll, `updates`
/// are later poll payloads (newest last) and `votes` the vote payloads in
/// the order they were sent.
pub fn card(
    bundle: &str,
    payload: Option<&[u8]>,
    text: Option<&str>,
    updates: &[Vec<u8>],
    votes: &[VoteMessage],
) -> (Card, Outcome) {
    let kind = kind_of(bundle);
    let (mut card, outcome) = match kind {
        "handwriting" | "digital_touch" => (empty(kind), Outcome::Opaque),
        _ => match payload {
            None => (empty(kind), Outcome::NoPayload),
            Some(bytes) => match kind {
                "link" => link(bytes),
                "poll" => poll(bytes, updates, votes),
                _ => app(kind, bundle, bytes),
            },
        },
    };
    if card.app_name.is_none() && kind == "app" {
        card.app_name = bundle_name(bundle);
    }
    if card.kind == "link" {
        if card.url.is_none() {
            card.url = url_in_text(text);
        }
        if card.site.is_none() {
            card.site = card.url.as_deref().and_then(host);
        }
    }
    let outcome = match outcome {
        Outcome::Content if !card.has_content() => Outcome::Empty,
        o => o,
    };
    card.read = outcome.as_str();
    (card, outcome)
}

fn link(bytes: &[u8]) -> (Card, Outcome) {
    let fail = (empty("link"), Outcome::Unreadable);
    let Some(raw) = read_plist(bytes) else {
        return fail;
    };
    let Ok(parsed) = parse_ns_keyed_archiver(&raw) else {
        return fail;
    };
    let Ok(over) = URLMessage::get_url_message_override(&parsed) else {
        return fail;
    };
    let card = match over {
        URLOverride::Normal(m) => Card {
            title: clean(m.title, TITLE_CHARS),
            summary: clean(m.summary, SUMMARY_CHARS),
            site: clean(m.site_name, TITLE_CHARS),
            url: openable(m.get_url()),
            ..empty("link")
        },
        URLOverride::AppleMusic(m) => Card {
            title: clean(m.track_name.or(m.album), TITLE_CHARS),
            subtitle: clean(m.artist, TITLE_CHARS),
            summary: clean(m.track_name.and(m.album), TITLE_CHARS),
            site: Some("Apple Music".into()),
            url: openable(m.url),
            ..empty("music")
        },
        URLOverride::AppStore(m) => Card {
            title: clean(m.app_name, TITLE_CHARS),
            subtitle: clean(m.description, TITLE_CHARS),
            summary: clean(m.genre, TITLE_CHARS),
            site: Some("App Store".into()),
            url: openable(m.get_url()),
            ..empty("app_store")
        },
        URLOverride::SharedPlacemark(m) => Card {
            title: clean(m.place_name.or(m.placemark.name), TITLE_CHARS),
            subtitle: clean(m.placemark.address, TITLE_CHARS),
            site: Some("Maps".into()),
            url: openable(m.get_url()),
            ..empty("place")
        },
        URLOverride::Collaboration(m) => Card {
            title: clean(m.title, TITLE_CHARS),
            app_name: clean(m.app_name, TITLE_CHARS),
            site: clean(m.app_name, TITLE_CHARS),
            url: openable(m.get_url()),
            ..empty("collaboration")
        },
    };
    (card, Outcome::Content)
}

fn app(kind: &'static str, bundle: &str, bytes: &[u8]) -> (Card, Outcome) {
    let fail = (empty(kind), Outcome::Unreadable);
    let Some(raw) = read_plist(bytes) else {
        return fail;
    };
    let Ok(parsed) = parse_ns_keyed_archiver(&raw) else {
        return fail;
    };
    let Ok(m) = AppMessage::from_map(&parsed) else {
        return fail;
    };
    let check_in = (kind == "check_in")
        .then(|| m.check_in_kind())
        .flatten()
        .map(|(k, at)| CheckIn {
            state: match k {
                CheckInKind::Expected => "expected",
                CheckInKind::WasExpected => "was_expected",
                CheckInKind::CheckedIn => "checked_in",
            },
            at: at.timestamp_millis(),
        });
    let card = Card {
        app_name: clean(m.app_name, TITLE_CHARS)
            .or_else(|| apple_name(kind).map(str::to_owned))
            .or_else(|| bundle_name(bundle)),
        title: clean(m.title.or(m.caption), TITLE_CHARS),
        subtitle: clean(
            m.subtitle
                .or(if m.title.is_some() { m.caption } else { None })
                .or(m.subcaption),
            TITLE_CHARS,
        ),
        summary: clean(m.ldtext.or(m.trailing_caption), SUMMARY_CHARS),
        url: openable(m.url),
        check_in,
        ..empty(kind)
    };
    (card, Outcome::Content)
}

fn poll(bytes: &[u8], updates: &[Vec<u8>], votes: &[VoteMessage]) -> (Card, Outcome) {
    let fail = (empty("poll"), Outcome::Unreadable);
    let Some(raw) = read_plist(bytes) else {
        return fail;
    };
    let Ok(mut p) = Poll::from_payload(&raw) else {
        return fail;
    };
    // The newest update that reads holds every option.
    if let Some(u) = updates
        .iter()
        .rev()
        .filter_map(|b| read_plist(b))
        .find_map(|v| Poll::from_payload(&v).ok())
    {
        p = u;
    }
    let mut counted = 0;
    // Who each payload handle is, from the latest vote message naming it.
    let mut who: HashMap<String, Voter> = HashMap::new();
    for v in votes {
        let Some(value) = read_plist(&v.payload) else {
            continue;
        };
        // The same payload counted on an empty copy of the poll gives the
        // handles this one message names.
        let mut one = Poll {
            options: p
                .options
                .keys()
                .map(|k| {
                    (
                        k.clone(),
                        CratePollOption {
                            text: String::new(),
                            creator: String::new(),
                            votes: Vec::new(),
                        },
                    )
                })
                .collect(),
            order: Vec::new(),
        };
        if p.count_votes(&value).is_err() || one.count_votes(&value).is_err() {
            continue;
        }
        counted += 1;
        let mut handles: Vec<String> = one
            .options
            .into_values()
            .flat_map(|o| o.votes.into_iter().map(|v| v.voter))
            .collect();
        handles.sort();
        handles.dedup();
        let single = handles.len() == 1;
        for h in handles {
            let voter = if v.from_me {
                Voter {
                    address: None,
                    me: true,
                    source: "you",
                    handle_is_address: false,
                }
            } else {
                match (&v.sender, single) {
                    (Some(a), true) => Voter {
                        handle_is_address: *a == h,
                        address: Some(a.clone()),
                        me: false,
                        source: "sender",
                    },
                    _ => Voter {
                        address: Some(h.clone()),
                        me: false,
                        source: "payload",
                        handle_is_address: false,
                    },
                }
            };
            who.insert(h, voter);
        }
    }
    let options = p
        .order
        .iter()
        .filter_map(|id| p.options.get(id))
        .map(|o| PollOption {
            text: clean(Some(&o.text), TITLE_CHARS).unwrap_or_default(),
            votes: o.votes.len(),
            voters: o
                .votes
                .iter()
                .map(|v| {
                    who.get(&v.voter).cloned().unwrap_or(Voter {
                        address: Some(v.voter.clone()),
                        me: false,
                        source: "payload",
                        handle_is_address: false,
                    })
                })
                .collect(),
        })
        .collect();
    let card = Card {
        poll: Some(PollView {
            options,
            update: false,
            vote_messages: counted,
        }),
        ..empty("poll")
    };
    (card, Outcome::Content)
}

/// A bubble or screen effect: (`bubble` or `screen`, its name).
pub fn effect(id: &str) -> (&'static str, &'static str) {
    if let Some(name) = id.strip_prefix("com.apple.MobileSMS.expressivesend.") {
        let name = match name {
            "impact" => "slam",
            "loud" => "loud",
            "gentle" => "gentle",
            "invisibleink" => "invisible_ink",
            _ => "other",
        };
        return ("bubble", name);
    }
    let name = match id.strip_prefix("com.apple.messages.effect.") {
        Some("CKConfettiEffect") => "confetti",
        Some("CKEchoEffect") => "echo",
        Some("CKFireworksEffect") => "fireworks",
        Some("CKHappyBirthdayEffect") => "balloons",
        Some("CKHeartEffect") => "heart",
        Some("CKLasersEffect") => "lasers",
        Some("CKShootingStarEffect") => "shooting_star",
        Some("CKSparklesEffect") => "sparkles",
        Some("CKSpotlightEffect") => "spotlight",
        _ => "other",
    };
    ("screen", name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_from_bundle_ids() {
        assert_eq!(kind_of(URL_PROVIDER), "link");
        assert_eq!(
            kind_of(
                "com.apple.messages.MSMessageExtensionBalloonPlugin:0000000000:com.apple.PassbookUIService.PeerPaymentMessagesExtension"
            ),
            "apple_pay"
        );
        assert_eq!(
            kind_of(
                "com.apple.messages.MSMessageExtensionBalloonPlugin:EXAMPLE001:com.example.fixturegame.MessagesExtension"
            ),
            "app"
        );
        assert_eq!(
            bundle_name("com.apple.messages.MSMessageExtensionBalloonPlugin:EXAMPLE001:com.example.fixturegame.MessagesExtension").as_deref(),
            Some("fixturegame")
        );
    }

    #[test]
    fn only_web_urls_are_openable() {
        assert!(openable(Some("https://example.org/a")).is_some());
        assert!(openable(Some("HTTP://example.org")).is_some());
        for bad in [
            "javascript:alert(1)",
            "data:,x",
            "file:///etc/passwd",
            "?game=1",
            "https://a b",
        ] {
            assert_eq!(openable(Some(bad)), None, "{bad}");
        }
        assert_eq!(
            host("https://www.Example.org:8443/x?y").as_deref(),
            Some("example.org")
        );
        assert_eq!(
            url_in_text(Some("see <https://example.org/x> now")).as_deref(),
            Some("https://example.org/x")
        );
    }

    #[test]
    fn unreadable_and_missing_payloads() {
        let (c, o) = card(URL_PROVIDER, None, Some("https://example.org/a"), &[], &[]);
        assert_eq!(o, Outcome::NoPayload);
        assert_eq!(c.url.as_deref(), Some("https://example.org/a"));
        assert_eq!(c.site.as_deref(), Some("example.org"));
        let (_, o) = card(URL_PROVIDER, Some(b"not a plist"), None, &[], &[]);
        assert_eq!(o, Outcome::Unreadable);
        let (c, o) = card(
            "com.apple.Handwriting.HandwritingProvider",
            Some(b"x"),
            None,
            &[],
            &[],
        );
        assert_eq!((c.kind, o), ("handwriting", Outcome::Opaque));
        assert_eq!(c.app_name.as_deref(), Some("Handwriting"));
    }

    #[test]
    fn effects_by_name() {
        assert_eq!(
            effect("com.apple.MobileSMS.expressivesend.impact"),
            ("bubble", "slam")
        );
        assert_eq!(
            effect("com.apple.messages.effect.CKHappyBirthdayEffect"),
            ("screen", "balloons")
        );
        assert_eq!(
            effect("com.apple.messages.effect.CKNew"),
            ("screen", "other")
        );
    }
}

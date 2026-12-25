pub mod files;
pub mod pictures;
pub mod staff;
#[cfg(test)]
mod trial;

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Style {
    pub main: Option<String>,
    pub accent: Option<String>,
    pub back: Option<String>,
    pub ink: Option<String>,
    pub ink2: Option<String>,
    pub frame: Option<String>,
    pub effect: Option<String>,
    pub plate: Option<String>,
    pub font: Option<String>,
    pub lettering: Option<String>,
    pub theme: Option<String>,
    pub badges: Option<bool>,
}

pub type Choice = (&'static str, &'static str);

pub const FRAMES: [Choice; 17] = [
    ("", "None"),
    ("ring", "Ring"),
    ("double", "Double ring"),
    ("dashes", "Dashes"),
    ("rainbow", "Rainbow"),
    ("ears", "Cat ears"),
    ("crown", "Crown"),
    ("halo", "Halo"),
    ("bow", "Bow"),
    ("petals", "Petals"),
    ("hearts", "Hearts"),
    ("stars", "Stars"),
    ("sparkles", "Sparkles"),
    ("leaves", "Leaves"),
    ("snow", "Snowflakes"),
    ("embers", "Embers"),
    ("orbit", "Orbit"),
];
pub const EFFECTS: [Choice; 14] = [
    ("", "None"),
    ("sparkles", "Sparkles"),
    ("stars", "Stars"),
    ("hearts", "Hearts"),
    ("petals", "Petals"),
    ("leaves", "Leaves"),
    ("snow", "Snow"),
    ("rain", "Rain"),
    ("embers", "Embers"),
    ("bubbles", "Bubbles"),
    ("notes", "Music notes"),
    ("paws", "Paws"),
    ("ghosts", "Ghosts"),
    ("pixels", "Pixels"),
];
pub const PLATES: [Choice; 9] = [
    ("", "None"),
    ("fade", "Fade"),
    ("solid", "Solid"),
    ("stripes", "Stripes"),
    ("dots", "Dots"),
    ("stars", "Stars"),
    ("hearts", "Hearts"),
    ("paws", "Paws"),
    ("petals", "Petals"),
];
pub const FONTS: [Choice; 5] = [("", "MimiClip's"), ("bold", "Bold"), ("plain", "Plain"), ("slim", "Slim"), ("mono", "Typewriter")];
pub const LETTERINGS: [Choice; 7] = [
    ("", "One colour"),
    ("fade", "Two colours"),
    ("glow", "Glow"),
    ("outline", "Outline"),
    ("shadow", "Shadow"),
    ("pop", "Pop"),
    ("rainbow", "Rainbow"),
];
pub const CARDS: [Choice; 5] = [("", "MimiClip's"), ("night", "Night"), ("day", "Day"), ("fade", "Your colours"), ("glass", "Glass")];

pub fn rgb(text: Option<&String>) -> Option<[u8; 3]> {
    let hex = text?.strip_prefix('#').filter(|h| h.len() == 6 && h.is_ascii())?;
    let part = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    Some([part(0)?, part(2)?, part(4)?])
}

pub fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Presence {
    Online,
    Idle,
    Busy,
    #[default]
    Offline,
}

impl Presence {
    fn of(word: &str) -> Presence {
        match word {
            "online" => Presence::Online,
            "idle" => Presence::Idle,
            "busy" => Presence::Busy,
            _ => Presence::Offline,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Presence::Online => "Online",
            Presence::Idle => "Away",
            Presence::Busy => "Do not disturb",
            Presence::Offline => "Offline",
        }
    }
}

pub const PRESENCES: [Choice; 4] = [("online", "Online"), ("idle", "Away"), ("busy", "Do not disturb"), ("invisible", "Invisible")];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Card {
    pub key: String,
    pub id: String,
    pub name: String,
    pub avatar: Option<String>,
    pub style: Style,
    pub badges: Vec<String>,
    pub chosen: Vec<String>,
    pub state: String,
    pub emoji: String,
    pub says: String,
    pub since: i64,
    pub nick: String,
}

const GROUP_COLOURS: [&str; 6] = ["#ff8fd0", "#8fc7ff", "#7de2b1", "#ffd166", "#c08bff", "#ff9a6b"];

impl Card {
    pub fn dressed(mut self) -> Card {
        let n = self.key.bytes().fold(0_usize, |n, b| n.wrapping_mul(31).wrapping_add(b.into()));
        self.style.main = Some(GROUP_COLOURS[n % GROUP_COLOURS.len()].into());
        self
    }

    pub fn shown(&self) -> &str {
        if self.nick.is_empty() { &self.name } else { &self.nick }
    }

    pub fn presence(&self) -> Presence {
        Presence::of(&self.state)
    }

    pub fn status(&self) -> String {
        [self.emoji.as_str(), self.says.as_str()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" ")
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Relation {
    You,
    Friend,
    Asked,
    Asking,
    #[default]
    #[serde(other)]
    None,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Link {
    pub kind: String,
    pub value: String,
    pub url: Option<String>,
    pub who: String,
}

pub struct Network {
    pub kind: &'static str,
    pub name: &'static str,
    pub hint: &'static str,
    pub colour: [u8; 3],
}

const fn network(kind: &'static str, name: &'static str, hint: &'static str, colour: [u8; 3]) -> Network {
    Network { kind, name, hint, colour }
}

pub const NETWORKS: [Network; 27] = [
    network("steam", "Steam", "your profile's address or name", [102, 192, 244]),
    network("discord", "Discord", "username", [88, 101, 242]),
    network("twitch", "Twitch", "channel name", [145, 70, 255]),
    network("youtube", "YouTube", "@handle or address", [255, 0, 0]),
    network("kick", "Kick", "channel name", [83, 252, 24]),
    network("tiktok", "TikTok", "@name", [254, 44, 85]),
    network("x", "X", "@name", [231, 233, 234]),
    network("bluesky", "Bluesky", "name.bsky.social", [16, 131, 254]),
    network("instagram", "Instagram", "@name", [225, 48, 108]),
    network("facebook", "Facebook", "name or address", [24, 119, 242]),
    network("snapchat", "Snapchat", "name", [255, 252, 0]),
    network("reddit", "Reddit", "username", [255, 69, 0]),
    network("github", "GitHub", "username", [201, 209, 217]),
    network("spotify", "Spotify", "your profile's address", [30, 215, 96]),
    network("soundcloud", "SoundCloud", "name or address", [255, 85, 0]),
    network("lastfm", "Last.fm", "username", [213, 16, 7]),
    network("patreon", "Patreon", "name or address", [255, 66, 77]),
    network("kofi", "Ko-fi", "name", [255, 94, 91]),
    network("xbox", "Xbox", "gamertag", [16, 185, 16]),
    network("playstation", "PlayStation", "online ID", [0, 112, 209]),
    network("nintendo", "Nintendo", "SW-0000-0000-0000", [230, 0, 18]),
    network("epic", "Epic Games", "display name", [220, 220, 220]),
    network("battlenet", "Battle.net", "Name#1234", [20, 142, 255]),
    network("riot", "Riot Games", "Name#TAG", [235, 0, 41]),
    network("faceit", "FACEIT", "nickname", [255, 85, 0]),
    network("roblox", "Roblox", "username", [226, 35, 26]),
    network("website", "Website", "https://…", [150, 160, 180]),
];

pub fn network_of(kind: &str) -> Option<&'static Network> {
    NETWORKS.iter().find(|n| n.kind == kind)
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default)]
pub struct Privacy {
    pub add_me: String,
    pub message_me: String,
    pub group_me: String,
    pub see_me: String,
    pub show_time: String,
    pub see_badges: String,
    pub findable: bool,
    pub show_online: bool,
    pub show_read: bool,
}

impl Default for Privacy {
    fn default() -> Self {
        Privacy {
            add_me: "everyone".into(),
            message_me: "friends".into(),
            group_me: String::new(),
            see_me: "friends".into(),
            show_time: String::new(),
            see_badges: String::new(),
            findable: false,
            show_online: true,
            show_read: true,
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct TopGame {
    pub name: String,
    pub says: String,
    pub hours: u32,
    pub picture: Option<String>,
    #[serde(skip)]
    pub file: Option<PathBuf>,
}

impl TopGame {
    pub fn sent(&self) -> Option<&str> {
        self.picture.as_deref().and_then(files::name_of)
    }
}

impl PartialEq for TopGame {
    fn eq(&self, other: &TopGame) -> bool {
        (&self.name, &self.says, self.hours, &self.file, self.sent()) == (&other.name, &other.says, other.hours, &other.file, other.sent())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Person {
    #[serde(flatten)]
    pub card: Card,
    pub relation: Relation,
    pub note: String,
    pub blocked: bool,
    pub stopped: bool,
    pub limited: bool,
    pub pronouns: String,
    pub about: String,
    pub banner: Option<String>,
    pub top: Vec<TopGame>,
    pub games: Vec<String>,
    pub links: Vec<Link>,
    pub shared: u32,
    pub utc: Option<i32>,
    pub presence: String,
    pub privacy: Privacy,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Attached {
    pub url: String,
    pub kind: String,
    pub size: u64,
    pub width: u32,
    pub height: u32,
    pub secs: f64,
}

impl Attached {
    pub fn is_video(&self) -> bool {
        self.kind.starts_with("video/")
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Post {
    pub id: String,
    pub n: i64,
    pub kind: String,
    pub title: String,
    pub text: String,
    pub game: String,
    pub who: String,
    pub made: i64,
    pub edited: i64,
    pub pinned: bool,
    pub by: Card,
    pub file: Option<Attached>,
    pub cover: Option<Attached>,
    pub config_name: String,
    pub config_size: u64,
    pub config: String,
    pub config_start: String,
    pub hidden: String,
    pub likes: u32,
    pub liked: bool,
    pub comments: u32,
    pub talk: String,
    pub people: Vec<Card>,
    pub waiting: Vec<Tagged>,
    pub me: String,
    #[serde(rename = "match")]
    pub findable: Option<bool>,
    pub watch: Option<String>,
    pub leaves: i64,
}

impl Post {
    pub fn count(&mut self, n: Numbers) {
        (self.likes, self.liked, self.comments, self.talk) = (n.likes, n.liked, n.comments, n.talk);
    }

    pub fn show(&mut self, on: Shown) {
        (self.people, self.waiting, self.me, self.findable) = (on.people, on.waiting, on.me, on.findable);
    }

    pub fn is_held(&self) -> bool {
        self.hidden.starts_with("Hidden while")
    }

    pub fn is_theme(&self) -> bool {
        self.kind == "config" && self.config_name.rsplit_once('.').is_some_and(|(_, end)| end.eq_ignore_ascii_case("css"))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Tagged {
    #[serde(flatten)]
    pub card: Card,
    pub how: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Shown {
    pub people: Vec<Card>,
    pub waiting: Vec<Tagged>,
    pub me: String,
    #[serde(rename = "match")]
    pub findable: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Numbers {
    pub likes: u32,
    pub liked: bool,
    pub comments: u32,
    pub talk: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Comment {
    pub n: i64,
    pub by: Card,
    pub text: String,
    pub made: i64,
    pub hidden: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Comments {
    pub list: Vec<Comment>,
    pub more: bool,
    pub wall: String,
    #[serde(flatten)]
    pub numbers: Numbers,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct SmallPost {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub cover: Option<Attached>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Buzz {
    pub kind: String,
    pub post: SmallPost,
    pub mine: bool,
    pub by: Card,
    pub many: u32,
    pub made: i64,
    pub seen: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Asked {
    pub post: SmallPost,
    pub by: Card,
    pub how: String,
    pub made: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Activity {
    pub asks: Vec<Asked>,
    pub buzz: Vec<Buzz>,
}

pub const TALK: [Choice; 3] = [("friends", "My friends"), ("everyone", "Everyone who sees it"), ("nobody", "Nobody")];
pub const WHO: [Choice; 4] =
    [("friends", "My friends"), ("public", "Everyone on MimiClip"), ("link", "Only people with its code"), ("private", "Only me")];
pub const KINDS: [Choice; 4] = [("", "Everything"), ("clip", "Clips"), ("shot", "Screenshots"), ("config", "Setups & configs")];

pub fn valid_post(id: &str) -> bool {
    id.len() == 16 && id.bytes().all(|b| b.is_ascii_lowercase() || (b'2'..=b'7').contains(&b))
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Page {
    pub posts: Vec<Post>,
    pub more: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Moment {
    pub at: i64,
    pub secs: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Message {
    pub n: i64,
    pub from: String,
    pub with: String,
    pub text: String,
    pub file: Option<Attached>,
    pub cover: Option<Attached>,
    pub post: Option<String>,
    pub ask: Option<Moment>,
    pub answers: Option<i64>,
    pub made: i64,
    pub edited: i64,
    pub event: String,
    pub name: String,
    pub group: String,
    pub quiet: bool,
}

impl Message {
    pub fn line(&self) -> Option<String> {
        let (who, text) = (&self.name, &self.text);
        Some(match self.event.as_str() {
            "" => return None,
            "made" => format!("{who} made this group"),
            "joined" if text.is_empty() => format!("{who} joined"),
            "joined" => format!("{text} added {who}"),
            "left" => format!("{who} left"),
            "removed" => format!("{who} was removed"),
            "named" => format!("{who} named the group “{text}”"),
            "picture" if text == "off" => format!("{who} took the group's picture away"),
            "picture" => format!("{who} changed the group's picture"),
            "owner" => format!("{who} looks after the group now"),
            "older" if text == "off" => "New people can't read older messages any more".into(),
            "older" => "New people can read older messages now".into(),
            _ => format!("{who} changed something"),
        })
    }

    pub fn preview(&self) -> String {
        if let Some(line) = self.line() {
            return line;
        }
        if self.ask.is_some() {
            return "Can you send me your clip of this moment?".into();
        }
        if !self.text.is_empty() {
            return self.text.split_whitespace().collect::<Vec<_>>().join(" ");
        }
        match &self.file {
            Some(f) if f.is_video() && self.answers.is_some() => "Sent a clip of that moment".into(),
            Some(f) if f.is_video() => "Sent a clip".into(),
            Some(_) => "Sent a picture".into(),
            None => "Shared a post".into(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Chat {
    pub with: Card,
    pub unread: u32,
    pub muted: bool,
    pub last: Option<Message>,
    pub people: u32,
}

impl Chat {
    pub fn is_group(&self) -> bool {
        self.people > 0
    }

    pub fn last_words(&self, me: &str) -> String {
        match &self.last {
            None => String::new(),
            Some(m) if m.line().is_some() => m.preview(),
            Some(m) if m.from == me => format!("You: {}", m.preview()),
            Some(m) if self.is_group() => format!("{}: {}", m.name, m.preview()),
            Some(m) => m.preview(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Member {
    #[serde(flatten)]
    pub card: Card,
    pub friend: bool,
    pub mine: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Invite {
    pub with: Card,
    pub by: Card,
    pub people: Vec<Member>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Group {
    pub key: String,
    pub name: String,
    pub avatar: Option<String>,
    pub owner: String,
    pub shared: bool,
    pub older: bool,
    pub people: Vec<Card>,
    pub left: Vec<Card>,
    pub asked: Vec<Member>,
}

impl Group {
    pub fn card(&self) -> Card {
        Card { key: self.key.clone(), name: self.name.clone(), avatar: self.avatar.clone(), ..Default::default() }.dressed()
    }

    pub fn find(&self, key: &str) -> Option<&Card> {
        self.people.iter().chain(&self.left).find(|c| c.key == key)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Chats {
    pub chats: Vec<Chat>,
    pub groups: Option<Vec<Chat>>,
    pub asks: Vec<Invite>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct History {
    pub messages: Vec<Message>,
    pub more: bool,
    pub seen: i64,
    pub wall: Option<String>,
    pub group: Option<Group>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Circle {
    pub friends: Vec<Card>,
    pub asking: Vec<Card>,
    pub asked: Vec<Card>,
    pub blocked: Vec<Card>,
}

impl Circle {
    pub fn sort(&mut self) {
        self.friends.sort_by_key(|f| (f.presence() == Presence::Offline, f.shown().to_lowercase()));
    }

    pub fn drop(&mut self, key: &str) {
        for list in [&mut self.friends, &mut self.asking, &mut self.asked, &mut self.blocked] {
            list.retain(|c| c.key != key);
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Found {
    pub people: Vec<Card>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct OwnId {
    pub id: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Paying {
    pub id: String,
    pub url: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Ids {
    pub id: String,
    pub mine: Vec<OwnId>,
    pub free: u32,
    pub next_free: Option<i64>,
    pub free_months: u32,
    pub picks: u32,
    pub price: u32,
    pub currency: String,
    pub can_buy: bool,
    pub paying: Option<Paying>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct IdCheck {
    pub id: String,
    pub free: bool,
    pub why: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Space {
    pub used: u64,
    pub most: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Notice {
    pub id: i64,
    pub text: String,
    pub posts: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Waiting {
    pub messages: u32,
    pub group_asks: u32,
    pub asking: u32,
    pub buzz: u32,
    pub clip_asks: u32,
    pub utc: Option<i32>,
    pub notices: Vec<Notice>,
    pub staff: Option<staff::Open>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum News {
    #[serde(alias = "group_message")]
    Message(Message),
    #[serde(rename = "group_chat")]
    GroupChat {
        key: String,
    },
    #[serde(rename = "group_ask")]
    GroupAsk {
        name: String,
        by: String,
    },
    Edited(Message),
    Gone {
        n: i64,
        with: String,
    },
    Seen {
        by: String,
        upto: i64,
    },
    Presence {
        key: String,
        state: String,
        emoji: String,
        says: String,
    },
    Friend(Card),
    Unfriend(String),
    Asking(Card),
    Post {
        id: String,
        by: String,
        kind: String,
        title: String,
        #[serde(default)]
        theme: bool,
    },
    Buzz {
        kind: String,
        post: String,
        title: String,
        mine: bool,
        name: String,
        #[serde(default)]
        text: String,
    },
    Ask {
        post: String,
        title: String,
        how: String,
        name: String,
    },
    Notice(Notice),
    Id(String),
    Staff(staff::Open),
    Role(staff::Role),
}

pub fn encode(text: &str) -> String {
    text.bytes().fold(String::new(), |mut out, b| {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out += &format!("%{b:02X}");
        }
        out
    })
}

pub fn address(path: &str, query: &[(&str, &str)]) -> String {
    let parts: Vec<String> = query.iter().filter(|(_, v)| !v.is_empty()).map(|(k, v)| format!("{k}={}", encode(v))).collect();
    if parts.is_empty() { path.to_string() } else { format!("{path}?{}", parts.join("&")) }
}

pub fn price(pence: u32, currency: &str) -> String {
    let amount = format!("{}.{:02}", pence / 100, pence % 100);
    match currency {
        "gbp" => format!("£{amount}"),
        "eur" => format!("€{amount}"),
        "usd" => format!("${amount}"),
        other => format!("{amount} {}", other.to_uppercase()),
    }
}

fn local(at: i64) -> jiff::ZonedDateTime {
    jiff::Timestamp::from_second(at).unwrap_or(jiff::Timestamp::UNIX_EPOCH).to_zoned_datetime(jiff::tz::TimeZone::system())
}

fn day_between(at: &jiff::ZonedDateTime, now: &jiff::ZonedDateTime) -> String {
    let days = at.date().until(now.date()).map_or(0, |s| s.get_days());
    match days {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        _ if at.year() == now.year() => at.strftime("%-d %B").to_string(),
        _ => at.strftime("%-d %B %Y").to_string(),
    }
}

pub fn day(at: i64) -> String {
    day_between(&local(at), &jiff::ZonedDateTime::now())
}

pub fn day_inside(at: i64) -> String {
    let d = day(at);
    if d.starts_with(|c: char| c.is_ascii_alphabetic()) { d.to_lowercase() } else { d }
}

pub fn on_day(at: i64) -> String {
    let d = day_inside(at);
    if d.starts_with(|c: char| c.is_ascii_alphabetic()) { d } else { format!("on {d}") }
}

pub fn clock(at: i64) -> String {
    local(at).strftime("%H:%M").to_string()
}

pub fn utc_minutes() -> i32 {
    jiff::ZonedDateTime::now().offset().seconds() / 60
}

pub fn local_time(theirs: i32) -> String {
    time_at(jiff::Timestamp::now(), theirs, utc_minutes())
}

fn time_at(now: jiff::Timestamp, theirs: i32, mine: i32) -> String {
    let there = |minutes: i32| jiff::tz::Offset::from_seconds(minutes * 60).unwrap_or(jiff::tz::Offset::UTC).to_datetime(now);
    let (t, m) = (there(theirs), there(mine));
    let mut text = t.strftime("%H:%M").to_string();
    if t.date() != m.date() {
        text += if t > m { " tomorrow" } else { " yesterday" };
    }
    let apart = (theirs - mine).abs();
    if apart > 0 {
        let hours = if apart >= 60 { format!("{} h", apart / 60) } else { String::new() };
        let minutes = if apart % 60 > 0 { format!("{} min", apart % 60) } else { String::new() };
        let long = [hours, minutes].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ");
        text += &format!("  ·  {long} {} you", if theirs > mine { "ahead of" } else { "behind" });
    }
    text
}

pub fn when(at: i64) -> String {
    let secs = jiff::Timestamp::now().as_second() - at;
    match secs {
        ..60 => "just now".into(),
        60..3600 => format!("{} min ago", secs / 60),
        3600..86400 => format!("{} h ago", secs / 3600),
        _ => day(at),
    }
}

pub fn capital(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map_or_else(String::new, |c| c.to_uppercase().chain(letters).collect())
}

pub fn links_in(text: &str) -> Vec<&str> {
    text.split_whitespace()
        .filter_map(|w| {
            let w = w.trim_matches(|c: char| "()<>[]{}\"'“”‘’,;!".contains(c)).trim_end_matches(['.', ':', '?']);
            safe_link(w).then_some(w)
        })
        .collect()
}

pub fn group_code(text: &str) -> Option<&str> {
    let part = |p: &str| p.len() == 4 && p.bytes().all(|b| b.is_ascii_uppercase() || (b'2'..=b'7').contains(&b));
    let mut words = text.split_whitespace().map(|w| w.trim_matches(|c: char| !c.is_ascii_alphanumeric()));
    words.find(|w| w.split('-').count() == 4 && w.split('-').all(part))
}

pub fn safe_link(link: &str) -> bool {
    let Some(rest) = link.strip_prefix("https://") else { return false };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    link.len() <= 2000
        && host.contains('.')
        && host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
        && !link.contains(|c: char| c.is_control() || c.is_whitespace() || "\"\\<>`".contains(c))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_times_read_well() {
        let noon = "2026-12-23T12:00:00Z".parse::<jiff::Timestamp>().unwrap();
        assert_eq!(time_at(noon, 0, 0), "12:00");
        assert_eq!(time_at(noon, 60, 0), "13:00  ·  1 h ahead of you");
        assert_eq!(time_at(noon, 330, 60), "17:30  ·  4 h 30 min ahead of you");
        assert_eq!(time_at(noon, -30, 0), "11:30  ·  30 min behind you");
        assert_eq!(time_at(noon, 780, 0), "01:00 tomorrow  ·  13 h ahead of you");
        assert_eq!(time_at(noon, -720, 780), "00:00 yesterday  ·  25 h behind you");
        assert!((-720..=840).contains(&utc_minutes()));
    }

    #[test]
    fn a_server_without_local_time_still_works() {
        let p: Person = serde_json::from_str(r#"{"key":"a","privacy":{"add_me":"nobody"}}"#).unwrap();
        assert!(p.utc.is_none() && p.privacy.show_time.is_empty() && p.privacy.add_me == "nobody");
    }

    #[test]
    fn posts_from_an_older_server_have_no_likes_or_comments() {
        let old: Post = serde_json::from_str(r#"{"id":"x","kind":"clip","title":"Ace"}"#).unwrap();
        assert!(old.talk.is_empty() && old.watch.is_none() && old.findable.is_none() && old.leaves == 0);
        let new: Post = serde_json::from_str(
            r#"{"id":"x","likes":3,"liked":true,"comments":2,"talk":"friends","people":[{"key":"b","name":"Ben"}],"waiting":[{"key":"c","name":"Cleo","how":"asked"}],"match":true,"watch":"https://m/w/x","leaves":9}"#,
        )
        .unwrap();
        assert_eq!((new.likes, new.liked, new.comments, new.people[0].shown(), new.findable), (3, true, 2, "Ben", Some(true)));
        assert_eq!((new.waiting[0].card.shown(), new.waiting[0].how.as_str(), new.leaves), ("Cleo", "asked", 9));
        let said: Comments =
            serde_json::from_str(r#"{"list":[{"n":1,"by":{"name":"Ben"},"text":"hi","made":5}],"more":true,"wall":"","likes":1,"liked":false,"comments":1,"talk":"everyone"}"#)
                .unwrap();
        assert_eq!((said.list[0].by.shown(), said.more, said.numbers.comments, said.numbers.talk.as_str()), ("Ben", true, 1, "everyone"));
    }

    #[test]
    fn a_group_code_is_found_in_a_message() {
        assert_eq!(group_code("Join with this code: ABCD-EFGH-JKLM-N2Q7."), Some("ABCD-EFGH-JKLM-N2Q7"));
        for no in ["", "ABCD-EFGH-JKLM", "MIMI-ABCD-EFGH-JKLM-N2Q7", "abcd-efgh-jklm-npqr", "ABCD-EFGH-JKLM-N1Q8", "ABCDEFGHJKLMNPQR"] {
            assert_eq!(group_code(no), None, "{no}");
        }
    }

    fn news(line: &str) -> Option<News> {
        serde_json::from_str(line).ok()
    }

    #[test]
    fn everything_the_server_says_live_is_understood() {
        let m = news(r#"{"message":{"n":7,"from":"a","with":"a","text":"hi","file":null,"cover":null,"post":null,"made":5,"edited":0}}"#);
        assert!(matches!(m, Some(News::Message(m)) if m.n == 7 && m.text == "hi" && m.file.is_none()));
        assert_eq!(news(r#"{"gone":{"n":7,"with":"a"}}"#), Some(News::Gone { n: 7, with: "a".into() }));
        assert_eq!(news(r#"{"seen":{"by":"a","upto":9}}"#), Some(News::Seen { by: "a".into(), upto: 9 }));
        assert_eq!(news(r#"{"unfriend":"a"}"#), Some(News::Unfriend("a".into())));
        assert_eq!(news(r#"{"id":"mimi"}"#), Some(News::Id("mimi".into())));
        assert_eq!(news(r#"{"group_chat":{"key":"g"}}"#), Some(News::GroupChat { key: "g".into() }));
        assert_eq!(
            news(r#"{"group_ask":{"key":"g","name":"Squad","by":"Anna"}}"#),
            Some(News::GroupAsk { name: "Squad".into(), by: "Anna".into() })
        );
        let m = news(r#"{"group_message":{"n":8,"from":"a","with":"g","text":"Anna","event":"joined","name":"Ben","group":"Squad"}}"#);
        assert!(matches!(m, Some(News::Message(m)) if m.group == "Squad" && m.preview() == "Anna added Ben"));
        assert!(matches!(news(r#"{"notice":{"id":3,"text":"hello"}}"#), Some(News::Notice(n)) if n.id == 3 && n.posts.is_empty()));
        assert!(matches!(news(r#"{"notice":{"id":3,"text":"hello","posts":["p"]}}"#), Some(News::Notice(n)) if n.posts == ["p"]));
        let b = news(r#"{"buzz":{"kind":"like","post":"p","title":"Ace","mine":true,"name":"Anna","key":"a","many":2}}"#);
        assert!(matches!(b, Some(News::Buzz { kind, mine: true, text, .. }) if kind == "like" && text.is_empty()));
        let a = news(r#"{"ask":{"post":"p","title":"Ace","how":"tagged","name":"Anna","key":"a"}}"#);
        assert!(matches!(a, Some(News::Ask { how, .. }) if how == "tagged"));
        let s = news(r#"{"staff":{"reports":2,"appeals":1,"fresh":{"kind":"post","reason":"scam"}}}"#);
        assert!(matches!(s, Some(News::Staff(s)) if s.reports == 2 && s.appeals == 1 && s.fresh.as_ref().unwrap().reason == "scam"));
        assert_eq!(news(r#"{"role":"moderator"}"#), Some(News::Role(staff::Role::Moderator)));
        assert_eq!(news(r#"{"role":"member"}"#), Some(News::Role(staff::Role::Member)));
        assert!(
            matches!(news(r#"{"presence":{"key":"a","state":"busy","emoji":"","says":""}}"#), Some(News::Presence { state, .. }) if state == "busy")
        );
        for odd in ["{}", "7", r#"{"dance":1}"#, r#"{"message":7}"#] {
            assert_eq!(news(odd), None, "{odd}");
        }
    }

    #[test]
    fn people_come_with_and_without_their_details() {
        let p: Person = serde_json::from_str(
            r##"{"key":"k","id":"12","name":"Anna","avatar":null,"style":{"main":"#ff00aa","frame":"ring"},"badges":["first"],"state":"online","emoji":"","says":"","relation":"friend","nick":"An","note":"n"}"##,
        )
        .unwrap();
        assert_eq!((p.card.shown(), p.card.presence(), p.relation), ("An", Presence::Online, Relation::Friend));
        assert_eq!(rgb(p.card.style.main.as_ref()), Some([255, 0, 170]));
        let odd: Person = serde_json::from_str(r#"{"relation":"cousin","style":{"new_thing":"x"}}"#).unwrap();
        assert_eq!(odd.relation, Relation::None, "a newer server can say more");
        assert_eq!(hex([255, 0, 170]), "#ff00aa");
        for bad in ["ff00aa", "#ff00a", "#gg0000", "#ééé"] {
            assert_eq!(rgb(Some(&bad.to_string())), None, "{bad}");
        }
    }

    #[test]
    fn addresses_are_safe_to_send() {
        assert_eq!(
            address("/v1/feed", &[("from", "me"), ("game", "Rock & Röll?"), ("kind", "")]),
            "/v1/feed?from=me&game=Rock%20%26%20R%C3%B6ll%3F"
        );
        assert_eq!(address("/v1/news", &[]), "/v1/news");
        assert!(valid_post("abcdefgh234567ab") && !valid_post("ABCDEFGH234567AB") && !valid_post("abc"));
    }

    #[test]
    fn only_plain_https_links_can_be_opened() {
        assert_eq!(links_in("see (https://a.example/x?y=1), or https://b.example. bye"), ["https://a.example/x?y=1", "https://b.example"]);
        for bad in [
            "http://a.example",
            "https://",
            "https://nodot",
            "https://user@evil.example",
            "https://pаypal.example",
            "javascript:alert(1)",
            "file:///c:/x",
            "https://a.b:80",
            "https://a.example/\" --new",
            "https://a.example/x\\y",
            "https://a.example/<x>",
        ] {
            assert!(!safe_link(bad), "{bad}");
        }
    }

    #[test]
    fn times_and_prices_read_well() {
        let now = local(1_800_000_000);
        assert_eq!(day_between(&now, &now), "Today");
        assert_eq!(on_day(jiff::Timestamp::now().as_second()), "today");
        assert!(on_day(jiff::Timestamp::now().as_second() + 120 * 86400).starts_with("on "));
        assert_eq!(day_between(&local(1_800_000_000 - 86400), &now), "Yesterday");
        assert!(day_between(&local(1_700_000_000), &now).ends_with("2023"));
        assert_eq!(when(jiff::Timestamp::now().as_second() + 30), "just now", "clocks can disagree a little");
        assert_eq!((price(300, "gbp"), price(305, "usd"), price(99, "sek")), ("£3.00".into(), "$3.05".into(), "0.99 SEK".into()));
    }

    #[test]
    fn a_message_without_words_still_says_something() {
        let m = |kind: &str| Message { file: Some(Attached { kind: kind.into(), ..Default::default() }), ..Default::default() };
        assert_eq!(m("video/mp4").preview(), "Sent a clip");
        assert_eq!(m("image/png").preview(), "Sent a picture");
        assert_eq!(Message { text: "a\n\nb".into(), ..m("image/png") }.preview(), "a b");
        assert_eq!(Message { post: Some("x".into()), ..Default::default() }.preview(), "Shared a post");
    }
}

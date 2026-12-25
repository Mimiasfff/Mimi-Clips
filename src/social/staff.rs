use super::{Attached, Card, Person, Post};
use crate::account::Stopped;
use serde::Deserialize;

pub const FOR_GOOD: u32 = 36_500;
pub const LONGEST: u32 = 3650;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Owner,
    Moderator,
    #[default]
    #[serde(other)]
    Member,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct May {
    pub warn: bool,
    pub posts: bool,
    pub profiles: bool,
    pub days: u32,
    pub appeals: bool,
    pub team: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Fresh {
    pub kind: String,
    pub reason: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Open {
    pub reports: u32,
    pub appeals: u32,
    pub feedback: u32,
    pub fresh: Option<Fresh>,
}

impl Open {
    pub fn all(&self) -> u32 {
        self.reports + self.appeals + self.feedback
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Numbers {
    pub accounts: u32,
    pub joined: u32,
    pub active: u32,
    pub stopped: u32,
    pub posts: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Disk {
    pub free: u64,
    pub size: u64,
    pub spare: u64,
    pub uploads: u64,
}

impl Disk {
    pub fn is_full(&self) -> bool {
        self.free <= self.spare
    }

    pub fn is_low(&self) -> bool {
        self.free < self.spare * 2
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Traffic {
    pub today: u64,
    pub month: u64,
    pub most: u64,
}

impl Traffic {
    pub fn is_used_up(&self) -> bool {
        self.most > 0 && self.today >= self.most
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Overview {
    pub role: Role,
    pub may: May,
    pub reports: u32,
    pub appeals: u32,
    pub feedback: Option<u32>,
    pub numbers: Option<Numbers>,
    pub disk: Option<Disk>,
    pub traffic: Option<Traffic>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Face {
    #[serde(flatten)]
    pub card: Card,
    pub role: Role,
    pub stopped: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Case {
    pub id: i64,
    pub kind: String,
    pub title: String,
    pub about: Option<Face>,
    pub closed: i64,
    pub n: u32,
    pub made: i64,
    pub reasons: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Cases {
    pub reports: Vec<Case>,
    pub more: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Telling {
    pub id: i64,
    pub from: Option<Face>,
    pub reason: String,
    pub text: String,
    pub made: i64,
    pub copy: usize,
    pub web: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Line {
    pub n: i64,
    pub from: Option<Face>,
    pub made: i64,
    pub text: String,
    pub file: Option<Attached>,
    pub lost: bool,
    pub there: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Kept {
    pub title: String,
    pub text: String,
    pub post: String,
    pub made: i64,
    pub game: String,
    pub config_name: String,
    pub config: String,
    pub group: Option<String>,
    pub messages: Vec<Line>,
    pub id: String,
    pub name: String,
    pub about: String,
    pub status: String,
    pub pronouns: String,
    pub games: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Report {
    pub id: i64,
    pub kind: String,
    pub n: u32,
    pub closed: i64,
    pub outcome: String,
    pub closed_by: Option<Face>,
    pub about: Option<Face>,
    pub may: May,
    pub reports: Vec<Telling>,
    pub copies: Vec<Kept>,
    pub post: Option<Post>,
    pub comment: i64,
    pub held: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Appeal {
    pub id: i64,
    pub from: Option<Face>,
    pub text: String,
    pub made: i64,
    pub closed: i64,
    pub outcome: String,
    pub hold: Option<Stopped>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Appeals {
    pub appeals: Vec<Appeal>,
    pub more: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Told {
    pub id: i64,
    pub from: Option<Face>,
    pub kind: String,
    pub text: String,
    pub details: String,
    pub made: i64,
    pub closed: i64,
    pub answer: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Feedback {
    pub feedback: Vec<Told>,
    pub more: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Count {
    pub n: u32,
    pub open: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Somebody {
    #[serde(flatten)]
    pub face: Face,
    pub made: i64,
    pub reports: Count,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct People {
    pub people: Vec<Somebody>,
    pub more: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Past {
    pub id: i64,
    pub kind: String,
    pub reason: String,
    pub made: i64,
    pub closed: i64,
    pub outcome: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Entry {
    pub id: i64,
    pub by: Option<Face>,
    pub server: bool,
    pub did: String,
    pub about: Option<Face>,
    pub why: String,
    pub made: i64,
    pub report: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct History {
    pub actions: Vec<Entry>,
    pub more: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Record {
    pub person: Person,
    pub number: u32,
    pub role: Role,
    pub made: i64,
    pub young: bool,
    pub hold: Option<Stopped>,
    pub may: May,
    pub sent: Count,
    pub reports: Vec<Past>,
    pub record: Vec<Entry>,
    pub posts: Vec<Post>,
    pub more: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Mate {
    #[serde(flatten)]
    pub face: Face,
    pub two_step: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Choices {
    pub posts: u32,
    pub profiles: u32,
    pub days: u32,
    pub appeals: u32,
    pub two_step: u32,
    pub hide_at: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Team {
    pub team: Vec<Mate>,
    pub choices: Choices,
}

pub fn is_serious(reason: &str) -> bool {
    matches!(reason, "child" | "threat" | "selfharm")
}

pub fn short(reason: &str) -> &'static str {
    match reason {
        "child" => "Child safety",
        "sexual" => "Sexual content",
        "threat" => "Threats or bullying",
        "hate" => "Hate",
        "violence" => "Extreme violence",
        "selfharm" => "Self-harm",
        "scam" => "Scam, spam or cheats",
        "private" => "Private details",
        "copyright" => "Someone else's work",
        "fake" => "Pretending to be someone",
        _ => "Something else",
    }
}

pub fn told_about(kind: &str) -> &'static str {
    match kind {
        "problem" => "A problem",
        "idea" => "An idea",
        _ => "Something else",
    }
}

pub fn usual_why(reason: &str) -> &'static str {
    match reason {
        "child" => "Harming or sexualising anyone under 18 is never allowed.",
        "sexual" => "Sexual pictures, and private pictures shared without consent, aren't allowed here.",
        "threat" => "Threats, bullying and stalking aren't allowed here.",
        "hate" => "Hate against a group of people isn't allowed here.",
        "violence" => "Terrorism and extreme violence aren't allowed here.",
        "selfharm" => "Encouraging suicide or self-harm isn't allowed here.",
        "scam" => "Scams, spam and cheats aren't allowed here.",
        "private" => "Sharing someone's private details isn't allowed here.",
        "copyright" => "It belongs to someone else.",
        "fake" => "Pretending to be someone else isn't allowed here.",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_come_with_everything_needed_to_decide() {
        let r: Report = serde_json::from_str(
            r#"{"id":9,"kind":"message","n":2,"closed":0,"outcome":"","closed_by":null,
            "about":{"key":"b","id":"2","name":"Ben","avatar":null,"style":{},"badges":[],"chosen":[],"role":"member","stopped":true},
            "may":{"warn":true,"posts":true,"profiles":true,"days":30,"appeals":false,"team":false},
            "reports":[{"id":9,"from":null,"reason":"threat","text":"","made":5,"copy":0}],
            "copies":[{"group":"Squad","messages":[
                {"n":7,"from":{"key":"b","name":"Ben","role":"member","stopped":true},"made":4,"text":"hi","file":null,"lost":false,"there":true},
                {"n":0,"from":null,"made":4,"text":"","file":{"url":"/f/x","kind":"image/png","size":3,"width":2,"height":1,"secs":0},"lost":true,"there":false}]}],
            "post":null,"held":false}"#,
        )
        .unwrap();
        assert!(r.about.as_ref().is_some_and(|a| a.stopped && a.card.name == "Ben" && a.role == Role::Member));
        assert_eq!((r.may.days, r.may.warn, r.may.appeals), (30, true, false));
        assert_eq!((r.copies[0].group.as_deref(), r.copies[0].messages.len()), (Some("Squad"), 2));
        assert!(r.copies[0].messages[0].there && r.copies[0].messages[1].lost && r.copies[0].messages[1].from.is_none());
    }

    #[test]
    fn a_reported_comment_brings_its_words_and_its_post() {
        let r: Report = serde_json::from_str(
            r#"{"id":4,"kind":"comment","n":1,"about":{"key":"b","name":"Ben"},"may":{"posts":true},
            "reports":[{"id":4,"from":null,"reason":"hate","text":"","made":5,"copy":0,"web":true}],
            "copies":[{"text":"boo","made":3,"post":"abcdefgh234567ab","title":"Ace"}],"post":null,"comment":7,"held":true}"#,
        )
        .unwrap();
        assert!(r.reports[0].web && r.held && r.comment == 7);
        assert_eq!((r.copies[0].text.as_str(), r.copies[0].title.as_str(), r.copies[0].made), ("boo", "Ace", 3));
        assert_eq!(r.copies[0].post, "abcdefgh234567ab");
    }

    #[test]
    fn a_record_says_who_someone_is_and_what_happened() {
        let r: Record = serde_json::from_str(
            r#"{"person":{"key":"b","id":"ben","name":"Ben","limited":true},"number":2,"role":"moderator","made":5,"hold":{"until":9,"why":"x"},
            "may":{"warn":false},"sent":{"n":3,"open":1},"reports":[{"id":1,"kind":"post","reason":"scam","made":2,"closed":0,"outcome":""}],
            "record":[{"id":4,"by":null,"server":true,"did":"Warned them","about":null,"why":"y","made":3,"report":0}],
            "posts":[{"id":"abcdefgh234567ab","n":1,"kind":"clip","title":"t","hidden":"rude"}],"more":true}"#,
        )
        .unwrap();
        assert!(r.person.limited && !r.young && r.more && r.role == Role::Moderator);
        assert_eq!((r.hold.map(|h| h.until), r.sent.open, r.record[0].server), (Some(9), 1, true));
        assert_eq!(r.posts[0].hidden, "rude");
        let mate: Mate = serde_json::from_str(r#"{"key":"a","id":"1","name":"Anna","role":"owner","two_step":true}"#).unwrap();
        assert!(mate.two_step && mate.face.role == Role::Owner && mate.face.card.name == "Anna");
        let one: Somebody =
            serde_json::from_str(r#"{"key":"a","name":"Anna","role":"king","stopped":true,"made":4,"reports":{"n":2,"open":1}}"#).unwrap();
        assert!(one.face.role == Role::Member && one.face.stopped && one.reports.open == 1, "a newer server can say more");
    }

    #[test]
    fn the_server_page_knows_when_the_disk_gets_full() {
        let o: Overview = serde_json::from_str(
            r#"{"role":"owner","may":{"team":true},"reports":0,"appeals":0,"feedback":2,"numbers":{"accounts":3},
            "disk":{"free":60,"size":100,"spare":10,"uploads":4}}"#,
        )
        .unwrap();
        let disk = o.disk.unwrap();
        assert!(o.feedback == Some(2) && !disk.is_low() && !disk.is_full());
        assert!(Disk { free: 19, ..disk }.is_low() && !Disk { free: 11, ..disk }.is_full() && Disk { free: 10, ..disk }.is_full());
        let old: Overview = serde_json::from_str(r#"{"role":"owner","reports":1,"appeals":0,"numbers":{"accounts":3}}"#).unwrap();
        assert!(old.disk.is_none() && old.feedback.is_none() && old.traffic.is_none(), "an older server doesn't say");
        let t = |today, most| Traffic { today, month: today, most };
        assert!(t(5, 5).is_used_up() && !t(4, 5).is_used_up() && !t(9, 0).is_used_up(), "0 is no limit");
        assert_eq!((told_about("idea"), told_about("brand new")), ("An idea", "Something else"));
    }

    #[test]
    fn every_reason_has_words() {
        for reason in ["child", "sexual", "threat", "hate", "violence", "selfharm", "scam", "private", "copyright", "fake"] {
            assert_ne!(short(reason), short("other"), "{reason}");
            assert!(usual_why(reason).ends_with('.'), "{reason}");
        }
        assert!(usual_why("other").is_empty() && usual_why("brand new").is_empty());
        assert!(is_serious("child") && !is_serious("scam"));
    }
}

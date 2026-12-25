use super::groups::some;
use super::look::{self, Look};
use super::watch::{Cover, Playing};
use super::*;
use crate::social::pictures::Size;
use crate::social::staff::{
    self, Appeal, Appeals, Case, Cases, Choices, Count, Disk, Entry, FOR_GOOD, Face, Feedback, History, Kept, LONGEST, Line, May, Overview,
    Past, Record, Report, Role, Somebody, Team, Told, short, told_about,
};
use crate::social::{Attached, Page, files};
use cases::past_line;
use deeds::{Deed, What, person_buttons};
use desks::server_desk;
use std::collections::HashSet;

mod cases;
mod deeds;
mod desks;
mod records;

const PAGE: usize = 50;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Desk {
    #[default]
    Reports,
    Appeals,
    Feedback,
    People,
    History,
    Team,
    Server,
}

impl Desk {
    const ALL: [(Desk, &str); 7] = [
        (Desk::Reports, "Reports"),
        (Desk::Appeals, "Appeals"),
        (Desk::Feedback, "Feedback"),
        (Desk::People, "People"),
        (Desk::History, "History"),
        (Desk::Team, "Team"),
        (Desk::Server, "Server"),
    ];

    fn open_to(self, about: &Overview) -> bool {
        match self {
            Desk::Appeals => about.may.appeals,
            Desk::Feedback => about.feedback.is_some(),
            Desk::Team => about.may.team,
            Desk::Server => about.numbers.is_some(),
            _ => true,
        }
    }
}

#[derive(Default)]
struct Pages<T> {
    all: Vec<T>,
    more: bool,
    loaded: bool,
}

impl<T> Pages<T> {
    fn take(&mut self, new: Vec<T>, more: bool, older: bool, same: impl Fn(&T, &T) -> bool) {
        if !older {
            self.all.clear();
        }
        for one in new {
            if !self.all.iter().any(|a| same(a, &one)) {
                self.all.push(one);
            }
        }
        (self.more, self.loaded) = (more, true);
    }

    fn skip(&self, older: bool) -> String {
        if older { self.all.len().to_string() } else { String::new() }
    }

    fn secs(&self) -> u64 {
        if self.all.len() > PAGE { 3600 } else { 60 }
    }
}

struct Chosen {
    id: i64,
    copy: usize,
    report: Option<Box<Report>>,
}

struct Looking {
    key: String,
    record: Option<Box<Record>>,
}

#[derive(Default)]
pub(super) struct Staff {
    desk: Desk,
    about: Option<Overview>,
    pub locked: bool,
    closed: bool,
    cases: Pages<Case>,
    case: Option<Chosen>,
    answered: bool,
    appeals: Pages<Appeal>,
    answers: HashMap<i64, String>,
    done: bool,
    feedback: Pages<Told>,
    replies: HashMap<i64, String>,
    typed: String,
    wanted: String,
    show: &'static str,
    people: Pages<Somebody>,
    person: Option<Looking>,
    pictures: bool,
    acts: Pages<Entry>,
    team: Option<Team>,
    draft: Option<Choices>,
    joining: String,
    post: Option<Box<Post>>,
    deed: Option<Deed>,
    shown: HashSet<String>,
    clip: Option<(String, Playing)>,
}

impl Staff {
    fn put_away(&mut self) {
        self.clip = None;
        files::forget(self.shown.drain());
    }

    pub(super) fn leave(&mut self) {
        if self.clip.is_some() || !self.shown.is_empty() {
            self.put_away();
        }
    }

    pub(super) fn is_asking(&self) -> bool {
        self.deed.is_some()
    }

    #[cfg(all(test, windows))]
    pub(super) fn looked_at(&self) -> Vec<PathBuf> {
        self.shown.iter().map(|n| files::folder().join(n)).collect()
    }

    #[cfg(all(test, windows))]
    pub(super) fn listed(&self) -> usize {
        self.cases.all.len()
    }
}

impl Drop for Staff {
    fn drop(&mut self) {
        self.put_away();
    }
}

enum Want {
    Do(What),
    Person(String),
    Case(i64),
    Post(Box<Post>),
    Act(people::Act),
    Follow(String),
    Pictures,
    OlderPosts,
}

fn rank(role: Role) -> u8 {
    match role {
        Role::Member => 0,
        Role::Moderator => 1,
        Role::Owner => 2,
    }
}

fn titled(kind: &str, who: Option<&Face>) -> String {
    match (kind, who.map(|f| f.card.shown())) {
        ("post", Some(name)) => format!("Post by {name}"),
        ("message", Some(name)) => format!("Message from {name}"),
        ("comment", Some(name)) => format!("Comment by {name}"),
        (_, Some(name)) => format!("{name}'s profile"),
        ("post", None) => "Post, account gone".into(),
        ("message", None) => "Message, account gone".into(),
        ("comment", None) => "Comment, account gone".into(),
        (_, None) => "An account that's gone".into(),
    }
}

fn kind_name(kind: &str) -> &'static str {
    match kind {
        "post" => "Post",
        "message" => "Message",
        "comment" => "Comment",
        _ => "Profile",
    }
}

fn seen_by(who: &str) -> &'static str {
    match who {
        "public" => "For everyone on MimiClip",
        "link" => "For people with its code",
        "private" => "Only for themself",
        _ => "For their friends",
    }
}

fn how_many(reports: Count) -> String {
    let all = reports.n as usize;
    match reports.open as usize {
        0 => some(all, "report", "reports"),
        open if open == all => some(open, "open report", "open reports"),
        open => format!("{}, {open} open", some(all, "report", "reports")),
    }
}

fn until(hold: &Stopped) -> String {
    if hold.until > 4_000_000_000 {
        "Suspended for good".into()
    } else {
        format!("Suspended until {} at {}", social::day_inside(hold.until), social::clock(hold.until))
    }
}

fn dim(ui: &mut egui::Ui, text: impl Into<String>) -> egui::Response {
    ui.label(RichText::new(text).font(font(12.5)).color(DIM()))
}

fn small_link(ui: &mut egui::Ui, text: &str) -> bool {
    let words = RichText::new(text).font(font_semi(12.5)).color(BLUE());
    ui.add(egui::Label::new(words).sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn marks(ui: &mut egui::Ui, role: Role, stopped: bool) {
    match role {
        Role::Owner => theme::pill(ui, "Owner", BG0(), PINK()),
        Role::Moderator => theme::pill(ui, "Moderator", BG0(), BLUE()),
        Role::Member => {}
    }
    if stopped {
        theme::pill(ui, "Suspended", WHITE(), RED().gamma_multiply(0.6));
    }
}

fn words_in_a_row(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = 18.0;
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.horizontal_wrapped(add);
    });
}

fn entry_box(ui: &mut egui::Ui, e: &Entry, about: bool) -> Option<Want> {
    let mut want = None;
    egui::Frame::new().fill(BG1()).corner_radius(theme::corner(R_MD)).inner_margin(egui::Margin::symmetric(14, 10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.spacing_mut().interact_size.y = 20.0;
        ui.horizontal(|ui| {
            ui.label(RichText::new(&e.did).font(font_semi(14.0)).color(WHITE()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| dim(ui, social::when(e.made)));
        });
        words_in_a_row(ui, |ui| {
            let by = match &e.by {
                Some(f) => format!("By {}", f.card.shown()),
                None if e.server => "On the server itself".into(),
                None => "By someone whose account is gone".into(),
            };
            dim(ui, by);
            if let Some(f) = e.about.as_ref().filter(|_| about) {
                dim(ui, "· about");
                if small_link(ui, f.card.shown()) {
                    want = Some(Want::Person(f.card.key.clone()));
                }
            }
            if e.report > 0 {
                dim(ui, "·");
                if small_link(ui, "See the report") {
                    want = Some(Want::Case(e.report));
                }
            }
        });
        if !e.why.is_empty() {
            ui.add(egui::Label::new(RichText::new(&e.why).font(font(13.0)).color(TEXT())).wrap().selectable(true));
        }
    });
    want
}

impl App {
    pub(in crate::app) fn on_team(&self) -> bool {
        self.accounts.me.as_ref().map_or(self.community.waiting.staff.is_some(), |m| m.role != Role::Member)
    }

    pub(in crate::app) fn community_count(&self) -> usize {
        let staff = self.community.waiting.staff.as_ref().filter(|_| self.cfg.account.moderation);
        self.community.count() + staff.map_or(0, staff::Open::all) as usize
    }

    pub(super) fn staff_news(&mut self, open: staff::Open) {
        if let Some(fresh) = &open.fresh {
            let a = &self.cfg.account;
            let (wanted, text) = match fresh.kind.as_str() {
                "appeal" => (a.notify_reports, "Someone appealed a decision".to_string()),
                "feedback" => (a.notify_feedback, format!("New feedback: {}", told_about(&fresh.reason).to_lowercase())),
                kind => {
                    let text = format!("New report about a {}: {}", kind_name(kind).to_lowercase(), short(&fresh.reason).to_lowercase());
                    (a.notify_reports, text)
                }
            };
            if a.moderation && wanted {
                self.say_who(text.clone(), BLUE());
                self.pop_up(!self.window_focused, "Moderation", &text);
            }
        }
        self.community.waiting.staff = Some(open);
        self.community.staff.locked = false;
        self.community.failed.remove("staff");
        for what in ["staff", "cases", "case", "appeals", "told"] {
            self.community.fresh.remove(what);
        }
    }

    pub(super) fn role_changed(&mut self) {
        self.community.staff = Staff::default();
        self.community.waiting.staff = None;
        self.staff_again();
        self.refresh_account(true);
    }

    pub(super) fn staff_again(&mut self) {
        for what in ["staff", "cases", "case", "appeals", "told", "folks", "record", "acts", "team"] {
            self.community.fresh.remove(what);
        }
    }

    pub(super) fn moderate(&mut self, key: &str) {
        (self.community.person, self.community.open) = (None, None);
        self.view = View::Community;
        self.community.tab = FirstPage::Staff;
        self.open_record(key);
    }

    pub(super) fn may_take_down(&self, post: &Post) -> bool {
        post.who == "public" && self.community.staff.about.is_none_or(|a| a.may.posts)
    }

    pub(super) fn take_down(&mut self, post: &Post) {
        let face = Face { card: post.by.clone(), ..Default::default() };
        self.community.staff.deed = Some(Deed::on(What::Down(post.id.clone()), Some(&face), May::default()));
    }

    fn over(&self, face: &Face) -> bool {
        let me = self.accounts.me.as_ref();
        me.is_some_and(|m| m.key != face.card.key && rank(m.role) > rank(face.role))
    }

    fn staff_look(&self) -> Look {
        let look = self.look();
        Look { pictures: look.pictures && self.cfg.account.report_pictures, ..look }
    }

    fn record_look(&self) -> Look {
        let look = self.look();
        Look { pictures: look.pictures && (self.cfg.account.report_pictures || self.community.staff.pictures), ..look }
    }

    fn load_overview(&mut self) {
        self.ask(
            "staff",
            "",
            |c| c.get::<Overview>("/v1/staff"),
            |app, about| {
                app.community.staff.locked = false;
                app.community.staff.about = Some(about);
                let feedback = about.feedback.unwrap_or(0);
                app.community.waiting.staff = Some(staff::Open { reports: about.reports, appeals: about.appeals, feedback, fresh: None });
            },
        );
    }

    pub(super) fn staff_tab(&mut self, ui: &mut egui::Ui) {
        let safe = self.accounts.me.as_ref().is_some_and(|m| m.two_factor);
        if self.community.staff.locked && safe {
            self.community.staff.locked = false;
            self.community.failed.remove("staff");
            self.community.fresh.remove("staff");
        }
        if self.community.stale("staff", 60) {
            self.load_overview();
        }
        if self.community.staff.locked {
            return self.two_step_first(ui);
        }
        let Some(about) = self.community.staff.about else {
            self.list_line(ui, "staff", true);
            return;
        };
        if !self.community.staff.desk.open_to(&about) {
            self.community.staff.desk = Desk::Reports;
        }
        let now = self.community.staff.desk;
        let (mut go, mut again) = (None, false);
        let narrow = ui.available_width() < 760.0;
        let row = |ui: &mut egui::Ui| {
            let open = self.community.waiting.staff.clone().unwrap_or_default();
            for (desk, label) in Desk::ALL.into_iter().filter(|(d, _)| d.open_to(&about)) {
                let n = match desk {
                    Desk::Reports => open.reports,
                    Desk::Appeals => open.appeals,
                    Desk::Feedback => open.feedback,
                    _ => 0,
                };
                let text = if n > 0 { format!("{label} · {n}") } else { label.to_string() };
                let r = theme::choice(ui, &text, desk == now);
                r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, desk == now, label));
                if r.clicked() {
                    go = Some(desk);
                }
            }
            let side = if narrow { Layout::left_to_right(Align::Center) } else { Layout::right_to_left(Align::Center) };
            ui.with_layout(side, |ui| again = icons::button(ui, Icon::Refresh, "Look again", 34.0, DIM(), BG2()).clicked());
        };
        if narrow {
            ui.horizontal_wrapped(row)
        } else {
            ui.horizontal(row)
        };
        if again {
            self.staff_again();
        }
        if let Some(desk) = go {
            let s = &mut self.community.staff;
            if desk == Desk::People && desk == now {
                s.person = None;
            }
            if desk != now {
                s.put_away();
                s.desk = desk;
            }
        }
        ui.add_space(8.0);
        match self.community.staff.desk {
            Desk::Reports => self.reports_desk(ui),
            Desk::Appeals => self.appeals_desk(ui),
            Desk::Feedback => self.feedback_desk(ui),
            Desk::People => self.people_desk(ui, &about),
            Desk::History => self.history_desk(ui),
            Desk::Team => self.team_desk(ui),
            Desk::Server => server_desk(ui, &about),
        }
    }

    fn two_step_first(&mut self, ui: &mut egui::Ui) {
        ui.add_space(40.0);
        ui.vertical_centered(|ui| {
            ui.set_max_width(480.0_f32.min(ui.available_width()));
            ui.label(RichText::new("Turn on two-step sign-in first").font(font_bold(20.0)).color(WHITE()));
            ui.label(
                RichText::new("Moderators can read messages that someone reported, so their accounts need extra protection. It takes a minute, with any authenticator app.")
                    .color(DIM()),
            );
            ui.add_space(10.0);
            if theme::primary_button(ui, "Open account settings", PINK(), true).clicked() {
                let ctx = self.ctx.clone();
                self.open_setting(&ctx, SettingsPage::Account, "Two-step sign-in");
            }
        });
    }

    fn staff_wants(&mut self, want: Want) {
        match want {
            Want::Do(_) => {}
            Want::Person(key) => self.open_record(&key),
            Want::Case(id) => self.open_case(id),
            Want::Post(post) => self.community.staff.post = Some(post),
            Want::Act(act) => self.do_act(act),
            Want::Follow(link) => self.follow(&link),
            Want::Pictures => self.community.staff.pictures = true,
            Want::OlderPosts => self.older_posts(),
        }
    }

    pub(super) fn staff_dialogs(&mut self, ctx: &egui::Context) {
        self.staff_post_dialog(ctx);
        self.deed_dialog(ctx);
    }

    #[cfg(debug_assertions)]
    pub(super) fn dev_staff(&mut self, which: &str) -> bool {
        let (desk, act) = which.split_once('-').unwrap_or((which, ""));
        let s = &mut self.community.staff;
        s.desk = match desk {
            "appeals" => Desk::Appeals,
            "feedback" => Desk::Feedback,
            "people" | "record" => Desk::People,
            "history" => Desk::History,
            "team" => Desk::Team,
            "server" => Desk::Server,
            _ => Desk::Reports,
        };
        if s.about.is_none() {
            return false;
        }
        let what = match act {
            "stop" => Some(What::Stop),
            "clear" => Some(What::Clear),
            "close" => Some(What::Close),
            "join" => Some(What::Join),
            "delete" => Some(What::Delete),
            _ => None,
        };
        if desk == "record" {
            let Some(person) = &s.person else {
                let first = s.people.all.first().map(|p| p.face.card.key.clone());
                first.into_iter().for_each(|key| self.open_record(&key));
                return false;
            };
            let Some(p) = &person.record else { return false };
            let face = Face { card: p.person.card.clone(), role: p.role, stopped: p.hold.is_some() };
            s.deed = what.map(|w| Deed::on(w, Some(&face), p.may));
            return true;
        }
        let Some(nth) = desk.strip_prefix("case") else { return true };
        let Some(chosen) = &s.case else {
            let id = s.cases.all.get(nth.parse::<usize>().unwrap_or(0)).map(|c| c.id);
            id.into_iter().for_each(|id| self.open_case(id));
            return false;
        };
        let Some(r) = &chosen.report else { return false };
        s.deed = what.map(|w| Deed::on(w, r.about.as_ref(), r.may).about_report(r));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_join_without_doubles() {
        let mut p: Pages<i32> = Pages::default();
        assert!(!p.loaded && p.skip(true) == "0" && p.skip(false).is_empty());
        p.take(vec![5, 4], true, false, |a, b| a == b);
        p.take(vec![4, 3], false, true, |a, b| a == b);
        assert_eq!((p.all.as_slice(), p.more, p.skip(true).as_str()), ([5, 4, 3].as_slice(), false, "3"));
        p.take(vec![6], false, false, |a, b| a == b);
        assert_eq!(p.all, [6]);
    }

    #[test]
    fn reports_say_what_they_are_about() {
        let ben = Face { card: Card { name: "Ben".into(), ..Default::default() }, ..Default::default() };
        assert_eq!(titled("post", Some(&ben)), "Post by Ben");
        assert_eq!(titled("message", Some(&ben)), "Message from Ben");
        assert_eq!(titled("person", Some(&ben)), "Ben's profile");
        assert_eq!(titled("message", None), "Message, account gone");
        assert!(rank(Role::Owner) > rank(Role::Moderator) && rank(Role::Moderator) > rank(Role::Member));
    }
}

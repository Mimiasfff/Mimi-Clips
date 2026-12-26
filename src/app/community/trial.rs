use super::*;
use crate::account::{Me, Saved, Shelf, Trouble};
use crate::social::staff::{Overview, Role as Rank};
use crate::social::{Chats, History, Message, Page};
use egui::accesskit::Role;
use std::sync::atomic::{AtomicBool, AtomicU64};

mod accounts;
mod clips;
mod groups;
mod handy;
mod lookout;
mod posts;
mod streaming;
mod team;
mod voice;

struct Screen {
    ctx: egui::Context,
    app: App,
    frame: eframe::Frame,
    start: Instant,
    seen: Vec<(String, Rect, Role)>,
    drops: Vec<PathBuf>,
    copied: Vec<[usize; 2]>,
    texts: Vec<String>,
    size: Vec2,
    floor: f32,
    focused: bool,
    secrets: Vec<String>,
    leaks: Vec<String>,
    again: u32,
}

fn written<'a>(shape: &'a egui::Shape, all: &mut Vec<&'a str>) {
    match shape {
        egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| written(s, all)),
        egui::Shape::Text(t) => all.push(t.galley.text()),
        _ => {}
    }
}

#[derive(Debug)]
struct Dropped(PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

const MIDDLE: Pos2 = Pos2::new(660.0, 420.0);
const FIELDS: [Role; 3] = [Role::TextInput, Role::MultilineTextInput, Role::PasswordInput];

impl Screen {
    fn open() -> Screen {
        assert!(crate::desktop::profile().is_some(), "never the real settings");
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = App::new(&eframe::CreationContext::_new_kittest(ctx.clone()));
        app.cfg.import.suggest = false;
        assert!(!app.cfg.notifications && app.cfg.account.volume == 0, "nothing may pop up or make a sound");
        let mut s = Screen {
            ctx,
            app,
            frame: eframe::Frame::_new_kittest(),
            start: Instant::now(),
            seen: Vec::new(),
            drops: Vec::new(),
            copied: Vec::new(),
            texts: Vec::new(),
            size: Vec2::new(1320.0, 840.0),
            floor: 780.0,
            focused: true,
            secrets: Vec::new(),
            leaks: Vec::new(),
            again: 0,
        };
        s.run(4);
        s
    }

    fn pass(&mut self, events: Vec<egui::Event>) {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.start.elapsed().as_secs_f64()),
            focused: self.focused,
            events,
            dropped_files: self.drops.drain(..).map(|p| Arc::new(Dropped(p)) as egui::DroppedFileHandle).collect(),
            ..Default::default()
        };
        let (app, frame) = (&mut self.app, &mut self.frame);
        let mut out = self.ctx.run_ui(input, |ui| {
            eframe::App::logic(app, ui.ctx(), frame);
            eframe::App::ui(app, ui, frame);
        });
        if !self.secrets.is_empty() {
            let mut texts = Vec::new();
            out.shapes.iter().for_each(|c| written(&c.shape, &mut texts));
            texts.retain(|t| self.secrets.iter().any(|s| t.contains(s)));
            self.leaks.extend(texts.into_iter().map(str::to_string));
        }
        let told = &out.platform_output;
        self.again = if told.num_completed_passes > 1 { self.again + 1 } else { 0 };
        assert!(self.again < 40, "everything is laid out twice on every frame: {:?}", told.request_discard_reasons);
        for c in &told.commands {
            match c {
                egui::OutputCommand::CopyImage(p) => self.copied.push(p.resolution()),
                egui::OutputCommand::CopyText(t) => self.texts.push(t.clone()),
                _ => {}
            }
        }
        if let Some(tree) = out.platform_output.accesskit_update.take() {
            self.seen.clear();
            let names: HashMap<_, _> = tree.nodes.iter().filter_map(|(id, n)| Some((*id, n.value().or(n.label())?.to_string()))).collect();
            for (_, n) in &tree.nodes {
                let Some(r) = n.bounds() else { continue };
                let rect = Rect::from_min_max(Pos2::new(r.x0 as f32, r.y0 as f32), Pos2::new(r.x1 as f32, r.y1 as f32));
                let words = [n.label(), n.value(), n.placeholder()];
                self.seen.extend(words.into_iter().flatten().map(|w| (w.to_string(), rect, n.role())));
                self.seen.extend(n.labelled_by().iter().filter_map(|id| names.get(id)).map(|w| (w.clone(), rect, n.role())));
            }
        }
        out.drop_without_applying_deltas();
    }

    fn run(&mut self, frames: u32) {
        for _ in 0..frames {
            self.pass(Vec::new());
            std::thread::sleep(Duration::from_millis(12));
        }
    }

    fn nearest(&self, fits: impl Fn(&str, Rect, Role) -> bool) -> Option<Rect> {
        let all = self.seen.iter().filter(|(l, r, role)| r.is_positive() && fits(l, *r, *role)).map(|s| s.1);
        all.min_by(|a, b| a.center().distance(MIDDLE).total_cmp(&b.center().distance(MIDDLE)))
    }

    fn find(&self, label: &str) -> Option<Rect> {
        self.nearest(|l, _, role| l == label && !FIELDS.contains(&role))
    }

    fn entry(&self, hint: &str) -> Option<Rect> {
        self.nearest(|l, _, role| l == hint && FIELDS.contains(&role))
    }

    fn click_a(&mut self, kind: Role, label: &str) {
        let find = |s: &Screen| s.nearest(|l, _, role| l == label && role == kind);
        self.until(label, |s| find(s).is_some());
        self.scroll_to(find);
        let r = find(self).unwrap();
        self.press(r.center(), egui::PointerButton::Primary);
    }

    fn tab(&mut self, label: &str) {
        self.until(label, |s| s.nearest(|l, _, role| l == label && role == Role::Tab).is_some());
        let r = self.nearest(|l, _, role| l == label && role == Role::Tab).unwrap();
        self.press(r.center(), egui::PointerButton::Primary);
    }

    fn scroll_to(&mut self, find: impl Fn(&Screen) -> Option<Rect>) {
        for _ in 0..60 {
            let Some(r) = find(self) else { return self.run(1) };
            if r.top() > 130.0 && r.bottom() < self.floor {
                return self.run(12);
            }
            let up = if r.top() <= 130.0 { 120.0 } else { -120.0 };
            self.pass(vec![
                egui::Event::PointerMoved(Pos2::new(r.center().x, 600.0)),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: Vec2::new(0.0, up),
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Wheel,
                    modifiers: Default::default(),
                },
            ]);
            self.run(3);
        }
    }

    fn until(&mut self, what: &str, ready: impl Fn(&mut Screen) -> bool) {
        self.within(12, what, ready);
    }

    fn within(&mut self, secs: u64, what: &str, ready: impl Fn(&mut Screen) -> bool) {
        let end = Instant::now() + Duration::from_secs(secs);
        while !ready(self) {
            if Instant::now() > end {
                let all: Vec<&str> = self.seen.iter().map(|s| s.0.as_str()).filter(|s| !s.is_empty()).collect();
                let toasts: Vec<&str> = self.app.toasts.iter().map(|t| t.text.as_str()).collect();
                panic!("waited for {what}. Said: {toasts:?}, failed: {:?}. On screen: {all:?}", self.app.community.failed);
            }
            self.run(1);
        }
    }

    fn until_told(&mut self, what: &str, by_the_server: impl Fn() -> bool) {
        self.until(what, |_| {
            std::thread::sleep(Duration::from_millis(100));
            by_the_server()
        });
    }

    fn sees(&mut self, label: &str) {
        self.until(label, |s| s.seen.iter().any(|(l, _, _)| l.contains(label)));
    }

    fn gone(&mut self, label: &str) {
        self.until(&format!("no {label}"), |s| s.find(label).is_none());
    }

    fn press(&mut self, at: Pos2, button: egui::PointerButton) {
        self.pass(vec![egui::Event::PointerMoved(at)]);
        self.pass(vec![egui::Event::PointerMoved(at)]);
        for pressed in [true, false] {
            self.pass(vec![egui::Event::PointerButton { pos: at, button, pressed, modifiers: Default::default() }]);
        }
        self.run(3);
    }

    fn twice(&mut self, at: Pos2) {
        let button =
            |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        self.run(1);
        std::thread::sleep(Duration::from_millis(350));
        self.pass(vec![egui::Event::PointerMoved(at)]);
        for pressed in [true, false, true, false] {
            self.pass(vec![button(pressed)]);
        }
        self.run(3);
    }

    fn drag(&mut self, from: Pos2, to: Pos2) {
        let button =
            |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        self.pass(vec![egui::Event::PointerMoved(from)]);
        self.pass(vec![button(from, true)]);
        for i in 1..=8 {
            self.pass(vec![egui::Event::PointerMoved(from.lerp(to, i as f32 / 8.0))]);
        }
        self.pass(vec![button(to, false)]);
        self.run(3);
    }

    fn click(&mut self, label: &str) {
        self.until(label, |s| s.find(label).is_some());
        self.run(6);
        let r = self.find(label).unwrap_or_else(|| panic!("{label} went away"));
        self.press(r.center(), egui::PointerButton::Primary);
    }

    fn reach(&mut self, label: &str) {
        self.until(label, |s| s.find(label).is_some());
        self.scroll_to(|s| s.find(label));
        self.click(label);
    }

    fn choose(&mut self, now: &str, wanted: &str) {
        self.reach(now);
        let choice = |s: &Screen| s.nearest(|l, _, role| l == wanted && role != Role::ComboBox);
        self.until(wanted, |s| choice(s).is_some());
        let r = choice(self).unwrap();
        self.press(r.center(), egui::PointerButton::Primary);
    }

    fn click_in(&mut self, row: &str, label: &str) {
        self.until(row, |s| s.find(row).is_some());
        self.run(6);
        let area = self.find(row).unwrap();
        let inside = self.nearest(|l, r, _| l == label && area.contains(r.center()));
        self.press(inside.unwrap_or_else(|| panic!("no {label} in {row}")).center(), egui::PointerButton::Primary);
    }

    fn field(&mut self, hint: &str, text: &str) {
        self.until(hint, |s| s.entry(hint).is_some());
        self.scroll_to(|s| s.entry(hint));
        let r = self.entry(hint).unwrap();
        self.press(r.left_center() + Vec2::new(12.0, 0.0), egui::PointerButton::Primary);
        self.write(text);
    }

    fn write(&mut self, text: &str) {
        self.key(egui::Key::A, egui::Modifiers { ctrl: true, command: true, ..Default::default() });
        for letter in text.chars() {
            self.pass(vec![egui::Event::Text(letter.into())]);
        }
        self.run(2);
    }

    fn key(&mut self, key: egui::Key, modifiers: egui::Modifiers) {
        let press = |pressed| egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers };
        self.pass(vec![egui::Event::ModifiersChanged(modifiers), press(true)]);
        self.pass(vec![press(false), egui::Event::ModifiersChanged(Default::default())]);
        self.run(2);
    }

    fn fail(&mut self, what: &'static str) {
        self.until(what, |s| s.app.community.working(what));
        let c = &mut self.app.community;
        let (slot, number) = c.busy.iter_mut().find(|(s, _)| s.0 == what).unwrap();
        *number += 1 << 40;
        let result = Err(Trouble::from("Made-up trouble".to_string()));
        c.tx.send(Reply { number: *number, slot: slot.clone(), result }).unwrap();
        self.run(3);
        assert!(!self.app.community.working(what), "it waits before it tries again by itself");
    }

    fn enter(&mut self) {
        self.key(egui::Key::Enter, egui::Modifiers::NONE);
    }
}

#[test]
#[ignore = "needs the account server running at MIMICLIP_TEST_SERVER and a test profile"]
fn sidebar_profile_previews_edits_and_hides() {
    let at = std::env::var("MIMICLIP_TEST_SERVER").unwrap();
    crate::desktop::profile().expect("never the real settings");
    let client = Client::new(&at);
    let session = client.join("star", &"ef".repeat(32)).unwrap();
    session.store().unwrap();
    let mut s = Screen::open();
    s.app.cfg.account.live = false;
    s.app.cfg.account.pictures = false;
    s.click("View profile");
    s.sees("Edit profile");
    assert!(s.app.view == View::Library);
    assert!(s.find("Add friend").is_none());
    s.click("Close");
    s.gone("Edit profile");
    assert!(s.app.view == View::Library);
    s.click("View profile");
    s.click("Edit profile");
    s.sees("Display name");
    assert!(s.app.view == View::Community && s.app.community.tab == FirstPage::Me);
    s.app.cfg.account.sidebar_profile = false;
    s.gone("View profile");
    s.app.cfg.account.sidebar_profile = true;
    s.app.cfg.account.enabled = false;
    s.run(3);
    assert!(s.find("View profile").is_none() && s.find("Sign in to Community").is_none());
}

#[test]
#[ignore = "needs the account server running at MIMICLIP_TEST_SERVER and a test profile"]
fn a_person_can_click_through_everything() {
    let at = std::env::var("MIMICLIP_TEST_SERVER").unwrap();
    let dir = crate::desktop::profile().expect("never the real settings");
    let open = Client::new(&at);
    let key = "ef".repeat(32);
    let vic = open.join("vic", &key).unwrap().client();
    let session = open.join("uma", &key).unwrap();
    session.store().unwrap();
    let uma = session.client();
    let (u, v) = (uma.get::<Me>("/v1/me").unwrap(), vic.get::<Me>("/v1/me").unwrap());
    let from_vic = |body: Json| vic.act("/v1/chat/send", body).unwrap();
    let find =
        |c: &Client, with: &str| -> Vec<Message> { c.get::<History>(&social::address("/v1/chat", &[("with", with)])).unwrap().messages };
    let mine = || uma.get::<Page>("/v1/feed?from=me").unwrap().posts;

    let mut s = Screen::open();
    s.click("Community");
    s.sees("Nothing yet. When your friends post something");
    s.tab("Friends");
    s.sees("Nobody yet.");
    s.field("Their user ID or name", &v.id);
    s.click("Find");
    s.click("Add friend");
    s.sees("Asked");
    vic.act("/v1/friends/accept", json!({ "key": u.key })).unwrap();
    s.until("vic as a friend", |s| s.app.community.circle.as_ref().is_some_and(|c| c.friends.len() == 1));
    s.click("Clear");
    s.click_in("vic's profile", "Message");
    s.field("Message vic", "hello from the screen");
    s.enter();
    s.until_told("the message to arrive", || find(&vic, &u.key).iter().any(|m| m.text == "hello from the screen"));
    s.sees("hello from the screen");

    from_vic(json!({ "to": u.key, "text": "look: https://example.com/a?b=1 ok" }));
    s.click("https://example.com/a?b=1");
    s.sees("Open example.com?");
    s.click("Cancel");
    s.gone("Open it");
    let png = dir.join("shot.png");
    image::RgbaImage::from_pixel(640, 360, image::Rgba([90, 60, 200, 255])).save(&png).unwrap();
    let up = |c: &Client, what: &str| c.upload(what, &png, &AtomicBool::new(false), &AtomicU64::new(0)).unwrap();
    from_vic(json!({ "to": u.key, "text": "", "file": up(&vic, "shot"), "cover": up(&vic, "cover") }));
    s.click("Open the picture");
    s.sees("Save");
    assert!(s.find("Copy code").is_none(), "a picture in a chat has no code of its own");
    s.click("Close");
    s.gone("Close");

    let row = s.find("hello from the screen").unwrap();
    s.press(row.center(), egui::PointerButton::Secondary);
    s.click("Edit");
    s.sees("Changing a message");
    let n = find(&uma, &v.key).iter().find(|m| m.text == "hello from the screen").unwrap().n;
    s.field("Message vic", " ");
    s.enter();
    s.until("the server to refuse it", |s| s.app.toasts.iter().any(|t| t.text.contains("Write something first")));
    s.sees("Changing a message");
    s.field("Message vic", "hello again");
    s.enter();
    s.until_told("the change to arrive", || find(&vic, &u.key).iter().any(|m| m.n == n && m.text == "hello again" && m.edited > 0));
    s.gone("Changing a message");
    s.sees("hello again");
    let row = s.find("hello again").unwrap();
    s.press(row.center(), egui::PointerButton::Primary);
    s.click("Message options");
    s.click("Delete");
    s.sees("Delete this message?");
    s.click("Delete");
    s.until_told("the message to go", || find(&vic, &u.key).iter().all(|m| m.n != n));
    s.gone("hello again");

    s.click("Chat options");
    s.click("Mute");
    s.sees("Muted");
    s.until_told("the server to know it's muted", || uma.get::<Chats>("/v1/chats").unwrap().chats[0].muted);

    s.tab("LFG");
    s.sees("maybe one day..");
    s.app.cfg.account.lfg = false;
    s.gone("LFG");
    s.gone("maybe one day..");
    s.app.cfg.account.lfg = true;
    s.tab("Posts");
    s.click("Post");
    s.click("Your setup");
    s.sees("See exactly what goes");
    s.click("Post");
    s.until_told("the post", || mine().len() == 1);
    s.gone("Your setup");
    s.click("Mine");
    s.click("Post: My MimiClip setup");
    s.sees("Use this setup");
    s.click("Edit");
    s.field("My MimiClip setup", "Better title");
    s.click("Save");
    s.until_told("the new title", || mine()[0].title == "Better title");
    s.click("Pin");
    s.click("Unpin");
    s.click("Delete");
    s.sees("Delete this post?");
    s.click("Delete");
    s.until_told("no posts", || mine().is_empty());
    let binds = json!({ "kind": "config", "title": "Binds of vic", "text": "", "game": "", "who": "public", "config_name": "a.cfg", "config": "bind x jump" });
    vic.act("/v1/posts", binds).unwrap();
    s.click("Everyone");
    s.click("Post: Binds of vic");
    s.sees("bind x jump");
    s.app.open_person(&v.key);
    s.click("Message");
    s.until("the chat and nothing over it", |s| s.app.community.open.is_none() && s.entry("Message vic").is_some());
    let binds = vic.get::<Page>("/v1/feed?from=me").unwrap().posts[0].id.clone();
    from_vic(json!({ "to": u.key, "text": "", "post": binds }));
    s.fail("embed");
    assert!(s.find("Post: Binds of vic").is_none());
    s.app.community.failed.clear();
    s.click("Post: Binds of vic");
    s.sees("bind x jump");
    s.app.open_person(&v.key);
    s.fail("person");
    s.sees("Made-up trouble");
    s.click("Try again");
    s.click("Message");
    s.until("nothing over the chat", |s| s.app.community.open.is_none() && s.app.community.person.is_none());
    s.tab("Posts");
    s.app.community.feed.again();
    s.fail("feed");
    s.sees("Made-up trouble");
    s.click("Try again");
    s.gone("Try again");
    s.sees("Post: Binds of vic");

    s.tab("My profile");
    s.field("uma", "Uma the Great");
    s.click("Save changes");
    s.until_told("the new name", || uma.get::<Person>("/v1/profile").unwrap().card.name == "Uma the Great");
    s.gone("Save changes");
    s.reach("Add one of your top games");
    s.click("Add Celeste");
    s.gone("Add Celeste");
    s.click("Add Rocket League");
    s.write("Something Homemade");
    s.enter();
    s.key(egui::Key::Escape, egui::Modifiers::NONE);
    s.gone("Add Hades");
    s.reach("Remove: Rocket League");
    s.field("About Something Homemade", "my own");
    s.reach("Move up: Something Homemade");
    s.click("Save changes");
    let top = |c: &Client| c.get::<Person>(&social::address("/v1/person", &[("key", &u.key)])).unwrap().top;
    s.until_told("the top games", || top(&vic).len() == 2);
    let theirs = top(&vic);
    assert_eq!((&theirs[0].name[..], &theirs[0].says[..], theirs[0].hours, theirs[0].sent()), ("Something Homemade", "my own", 0, None));
    assert_eq!((&theirs[1].name[..], theirs[1].hours, theirs[1].sent().is_some()), ("Celeste", 750, true));
    s.gone("Save changes");
    s.reach("Remove: Something Homemade");
    s.click("Undo changes");
    s.reach("Move down: Something Homemade");
    s.reach("Picture of Celeste");
    s.click("No picture");
    s.click("Save changes");
    s.until_told("the new order", || top(&vic)[0].name == "Celeste");
    assert!(top(&vic).iter().all(|g| g.picture.is_none()));
    s.gone("Save changes");

    s.click("ID and privacy");
    s.field("Letters and numbers", "Uma2026");
    s.sees("Uma2026 is free to take.");
    s.reach("Use Uma2026");
    s.until_told("the new ID", || uma.get::<Me>("/v1/me").unwrap().id == "Uma2026");
    let time_of = |c: &Client, id: &str| c.get::<Person>(&format!("/v1/person?id={id}")).unwrap().utc;
    assert!(time_of(&vic, "Uma2026").is_none());
    s.choose("Nobody", "My friends");
    s.until_told("the local time", || time_of(&vic, "Uma2026") == Some(social::utc_minutes()));
    s.app.community.waiting.utc = Some(social::utc_minutes() - 60);
    vic.act("/v1/privacy", json!({ "show_time": "everyone", "utc": 330 })).unwrap();

    s.tab("Friends");
    s.click("vic's profile");
    s.sees("Local time");
    s.click("More");
    s.click("Nickname and note…");
    s.field("Nickname", "Vicky");
    s.click("Save");
    s.until_told("the nickname", || uma.get::<Circle>("/v1/friends").unwrap().friends[0].nick == "Vicky");
    s.click("More");
    s.click("Report");
    s.sees("Report");
    let scam = s.app.accounts.about.as_ref().map(|a| a.reasons["scam"].clone()).unwrap();
    s.click(&scam);
    s.click("Send report");
    s.gone("Send report");
    s.tab("Posts");
    s.click("Post: Binds of vic");
    s.sees("bind x jump");
    s.app.open_person(&v.key);
    s.click("More");
    s.click("Block");
    s.sees("Block Vicky?");
    s.click("Block");
    s.gone("Block Vicky?");
    s.until("their post to go", |s| s.app.community.open.is_none() && s.find("Post: Binds of vic").is_none());
    s.until_told("the block", || uma.get::<Circle>("/v1/friends").unwrap().blocked.len() == 1);
    s.key(egui::Key::Escape, egui::Modifiers::NONE);

    s.app.cfg.account.enabled = false;
    s.run(4);
    assert!(s.find("Community").is_none(), "off means gone");
    assert!(s.app.client().is_none() && s.app.view == View::Library);
    for c in [uma, vic] {
        c.act("/v1/delete", json!({ "key": key })).unwrap();
    }
}

fn admin(words: &[&str]) -> String {
    let tool = std::env::var("MIMICLIP_TEST_ADMIN").unwrap();
    let out = crate::process::command("node").arg(tool).args(words).output().unwrap();
    assert!(out.status.success(), "{words:?}");
    String::from_utf8(out.stdout).unwrap()
}

fn clips_of(s: &mut Screen) -> [Clip; 2] {
    s.until("both clips", |s| s.app.lib.clips.iter().filter(|c| c.meta.probe.is_some()).count() == 2);
    ["Plain", "Two tracks"].map(|name| s.app.lib.clips.iter().find(|c| c.title() == name).unwrap().clone())
}

fn pick_beside(s: &mut Screen, label: &str, wanted: &str) {
    s.until(label, |s| s.find(label).is_some());
    s.run(12);
    let r = s.find(label).unwrap();
    let list = s.nearest(|_, l, role| role == Role::ComboBox && (l.center().y - r.center().y).abs() < 14.0).unwrap();
    s.press(list.center(), egui::PointerButton::Primary);
    let choice = |s: &Screen| s.nearest(|l, _, role| l == wanted && role != Role::ComboBox);
    s.until(wanted, |s| choice(s).is_some());
    let r = choice(s).unwrap();
    s.press(r.center(), egui::PointerButton::Primary);
}

fn befriend(a: &Client, b: &Client) {
    let key = |c: &Client| c.get::<Me>("/v1/me").unwrap().key;
    a.act("/v1/friends/ask", json!({ "key": key(b) })).unwrap();
    b.act("/v1/friends/accept", json!({ "key": key(a) })).unwrap();
}

fn post_of(who: &Client, id: &str) -> Post {
    who.get(&social::address("/v1/post", &[("id", id)])).unwrap()
}

fn say_password(s: &mut Screen, password: &str) {
    let secret = |s: &Screen| s.nearest(|l, _, role| l == "Your password" && FIELDS.contains(&role));
    s.until("the password field", |s| secret(s).is_some());
    let r = secret(s).unwrap();
    s.press(r.center(), egui::PointerButton::Primary);
    s.write(password);
}

#[test]
#[ignore = "needs the account server running at MIMICLIP_TEST_SERVER and a test profile"]
fn new_settings_have_a_light_until_they_are_used() {
    let open = Client::new(&std::env::var("MIMICLIP_TEST_SERVER").unwrap());
    open.join("lux", &"ef".repeat(32)).unwrap().store().unwrap();
    let mut s = Screen::open();
    let light = |s: &Screen, name: &str| s.find(&format!("New: {name}"));
    let left = |s: &Screen| s.app.fresh.all().iter().map(|e| e.name).collect::<Vec<_>>();
    let all = left(&s);
    assert!(s.app.fresh.calls() && all.len() > 10, "they came from 0.2.1: {all:?}");
    s.click("Settings");
    assert!(!s.app.fresh.calls(), "the sidebar's light is out once Settings was opened");
    s.sees(&format!("{} new settings", all.len()));

    s.tab("Export");
    s.until("the light", |s| light(s, "Captions").is_some());
    s.run(300);
    assert!(light(&s, "Captions").is_some(), "looking isn't using");
    s.reach("A few words at a time");
    s.gone("New: Captions");
    assert!(s.app.cfg.captions.short && !left(&s).contains(&"Captions") && s.app.fresh.is_on(SettingsPage::Export));
    s.click_a(Role::Switch, "Montages");
    s.gone("New: Montages");
    assert!(!s.app.cfg.mix.montages && !s.app.fresh.is_on(SettingsPage::Export), "the whole card was used");

    s.tab("Automatic clips");
    s.until("a light at the explanation", |s| light(s, "Loud moments").is_some());
    s.click_a(Role::Switch, "Turn on automatic clips");
    s.run(6);
    let r = light(&s, "Loud moments").expect("the light moves on to the card");
    s.press(r.center(), egui::PointerButton::Primary);
    s.gone("New: Loud moments");

    s.tab("Account");
    s.until("being signed in", |s| s.find("Add another account").is_some() && light(s, "Recovery codes").is_some());
    for name in ["Switch accounts", "Likes, comments and tags", "Show likes and comments", "Posting clips", "Watch links"] {
        assert!(light(&s, name).is_some(), "{name} has its own light");
    }
    s.reach("Smallest");
    s.gone("New: Posting clips");
    assert!(light(&s, "Watch links").is_some(), "the others stay on");

    let some = left(&s).len();
    s.click(&format!("{some} new settings"));
    s.click("Recovery codes in Account");
    s.until("the card", |s| light(s, "Recovery codes").is_some_and(|r| r.top() > 100.0 && r.bottom() < 780.0));
    s.click("New: Recovery codes");
    s.gone("Recovery codes in Account");
    s.click("All settings");
    s.tab("Updates");
    s.click_a(Role::Switch, "Point out new settings with a blinking blue light after an update");
    s.tab("Account");
    s.run(6);
    assert!(light(&s, "Watch links").is_none(), "switched off");
    s.app.cfg.point_out_new = true;
    s.until("the light again", |s| light(s, "Watch links").is_some());
    drop(s);

    let mut s = Screen::open();
    assert_eq!(left(&s).len(), some - 1, "it remembers what was used");
    assert!(!s.app.fresh.calls());
    s.click("Settings");
    s.click("Turn these lights off");
    s.run(3);
    assert!(left(&s).is_empty() && s.find("Turn these lights off").is_none());
    drop(s);
    assert!(Screen::open().app.fresh.all().is_empty());
}

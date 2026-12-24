use super::*;
use crate::account::{Me, Trouble};
use crate::social::{Chats, History, Message, Page};
use egui::accesskit::Role;
use std::sync::atomic::{AtomicBool, AtomicU64};

struct Screen {
    ctx: egui::Context,
    app: App,
    frame: eframe::Frame,
    start: Instant,
    seen: Vec<(String, Rect, Role)>,
    drops: Vec<PathBuf>,
    copied: Vec<[usize; 2]>,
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
        let app = App::new(&eframe::CreationContext::_new_kittest(ctx.clone()));
        assert!(!app.cfg.notifications && app.cfg.account.volume == 0, "nothing may pop up or make a sound");
        let mut s = Screen {
            ctx,
            app,
            frame: eframe::Frame::_new_kittest(),
            start: Instant::now(),
            seen: Vec::new(),
            drops: Vec::new(),
            copied: Vec::new(),
        };
        s.run(4);
        s
    }

    fn pass(&mut self, events: Vec<egui::Event>) {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1320.0, 840.0))),
            time: Some(self.start.elapsed().as_secs_f64()),
            focused: true,
            events,
            dropped_files: self.drops.drain(..).map(|p| Arc::new(Dropped(p)) as egui::DroppedFileHandle).collect(),
            ..Default::default()
        };
        let (app, frame) = (&mut self.app, &mut self.frame);
        let mut out = self.ctx.run_ui(input, |ui| {
            eframe::App::logic(app, ui.ctx(), frame);
            eframe::App::ui(app, ui, frame);
        });
        for c in &out.platform_output.commands {
            if let egui::OutputCommand::CopyImage(p) = c {
                self.copied.push(p.resolution());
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

    fn tab(&mut self, label: &str) {
        self.until(label, |s| s.nearest(|l, _, role| l == label && role == Role::Tab).is_some());
        let r = self.nearest(|l, _, role| l == label && role == Role::Tab).unwrap();
        self.press(r.center(), egui::PointerButton::Primary);
    }

    fn scroll_to(&mut self, find: impl Fn(&Screen) -> Option<Rect>) {
        for _ in 0..60 {
            let Some(r) = find(self) else { return self.run(1) };
            if r.top() > 130.0 && r.bottom() < 780.0 {
                return self.run(12);
            }
            let up = if r.top() <= 130.0 { 120.0 } else { -120.0 };
            self.pass(vec![
                egui::Event::PointerMoved(Pos2::new(900.0, 600.0)),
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
        let end = Instant::now() + Duration::from_secs(12);
        while !ready(self) {
            if Instant::now() > end {
                let all: Vec<&str> = self.seen.iter().map(|s| s.0.as_str()).filter(|s| !s.is_empty()).collect();
                panic!("waited for {what}. On screen: {all:?}");
            }
            self.run(1);
        }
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
        for pressed in [true, false] {
            self.pass(vec![egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers }]);
        }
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
    let session = client.sign_up("star", &"ef".repeat(32), "1999-04", "").unwrap();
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
    let vic = open.sign_up("vic", &key, "1999-04", "").unwrap().client();
    let session = open.sign_up("uma", &key, "1999-04", "").unwrap();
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
    s.until("the message to arrive", |_| find(&vic, &u.key).iter().any(|m| m.text == "hello from the screen"));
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
    s.until("the change to arrive", |_| find(&vic, &u.key).iter().any(|m| m.n == n && m.text == "hello again" && m.edited > 0));
    s.gone("Changing a message");
    s.sees("hello again");
    let row = s.find("hello again").unwrap();
    s.press(row.center(), egui::PointerButton::Primary);
    s.click("Message options");
    s.click("Delete");
    s.sees("Delete this message?");
    s.click("Delete");
    s.until("the message to go", |_| find(&vic, &u.key).iter().all(|m| m.n != n));
    s.gone("hello again");

    s.click("Chat options");
    s.click("Mute");
    s.sees("Muted");
    s.until("the server to know it's muted", |_| uma.get::<Chats>("/v1/chats").unwrap().chats[0].muted);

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
    s.until("the post", |_| mine().len() == 1);
    s.gone("Your setup");
    s.click("Mine");
    s.click("Post: My MimiClip setup");
    s.sees("Use this setup");
    s.click("Edit");
    s.field("My MimiClip setup", "Better title");
    s.click("Save");
    s.until("the new title", |_| mine()[0].title == "Better title");
    s.click("Pin");
    s.click("Unpin");
    s.click("Delete");
    s.sees("Delete this post?");
    s.click("Delete");
    s.until("no posts", |_| mine().is_empty());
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
    s.until("the new name", |_| uma.get::<Person>("/v1/profile").unwrap().card.name == "Uma the Great");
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
    s.until("the top games", |_| top(&vic).len() == 2);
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
    s.until("the new order", |_| top(&vic)[0].name == "Celeste");
    assert!(top(&vic).iter().all(|g| g.picture.is_none()));
    s.gone("Save changes");

    s.click("ID and privacy");
    s.field("Letters and numbers", "Uma2026");
    s.sees("Uma2026 is free to take.");
    s.reach("Use Uma2026");
    s.until("the new ID", |_| uma.get::<Me>("/v1/me").unwrap().id == "Uma2026");
    let time_of = |c: &Client, id: &str| c.get::<Person>(&format!("/v1/person?id={id}")).unwrap().utc;
    assert!(time_of(&vic, "Uma2026").is_none());
    s.choose("Nobody", "My friends");
    s.until("the local time", |_| time_of(&vic, "Uma2026") == Some(social::utc_minutes()));
    s.app.community.waiting.utc = Some(social::utc_minutes() - 60);
    vic.act("/v1/privacy", json!({ "show_time": "everyone", "utc": 330 })).unwrap();

    s.tab("Friends");
    s.click("vic's profile");
    s.sees("Local time");
    s.click("More");
    s.click("Nickname and note…");
    s.field("Nickname", "Vicky");
    s.click("Save");
    s.until("the nickname", |_| uma.get::<Circle>("/v1/friends").unwrap().friends[0].nick == "Vicky");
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
    s.until("the block", |_| uma.get::<Circle>("/v1/friends").unwrap().blocked.len() == 1);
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

#[test]
#[ignore = "asks the servers that people use, with the key in MIMICLIP_TEST_BETA_KEY and a test profile"]
fn the_beta_that_testers_get_shows_up() {
    let key = std::env::var("MIMICLIP_TEST_BETA_KEY").unwrap();
    let mut s = Screen::open();
    s.app.view = View::Settings;
    s.app.settings_page = SettingsPage::Updates;
    s.click("Beta (early builds)");
    s.field("MIMI-XXXX-XXXX-XXXX-XXXX", &key);
    s.click("Use this key");
    s.sees("is available");
    s.sees("Download and install");
    s.run(60);
    let long =
        |s: &Screen| s.seen.iter().map(|(l, ..)| l.clone()).filter(|l| l.contains("beta") || l.contains("Downloads")).collect::<Vec<_>>();
    println!("{:#?}", long(&s));
}

#[test]
#[ignore = "needs the account server running at MIMICLIP_TEST_SERVER and a test profile"]
fn a_beta_key_brings_private_betas() {
    let folder = std::path::PathBuf::from(std::env::var("DATA").unwrap()).join("beta");
    let put_up = |version: &str| {
        std::fs::create_dir_all(&folder).unwrap();
        let name = crate::updater::windows_portable_asset(version);
        std::fs::write(folder.join(&name), "a zip").unwrap();
        let sum = crate::updater::sha256_file(&folder.join(&name)).unwrap();
        std::fs::write(folder.join("SHA256SUMS.txt"), format!("{sum}  {name}\n")).unwrap();
        std::fs::write(folder.join("notes.txt"), "- Something new\n").unwrap();
    };
    let keys = admin(&["beta-key", "2", "a tester"]);
    let (key, spare) = keys.trim().split_once('\n').unwrap();
    let (box_, used) = ("MIMI-XXXX-XXXX-XXXX-XXXX", |key: &str| format!("Beta key ending in {}", &key.trim()[20..]));

    let mut s = Screen::open();
    s.app.view = View::Settings;
    s.app.settings_page = SettingsPage::Updates;
    s.sees("Update settings");
    assert!(s.entry(box_).is_none(), "no field until it's needed");
    s.click("Beta (early builds)");
    s.field(box_, "MIMI-1234");
    s.click("Use this key");
    s.sees("That beta key doesn't work. Check it for typos, or ask for a new one.");
    assert!(s.app.cfg.beta_key.is_empty(), "a wrong key isn't kept");
    s.field(box_, &key.to_lowercase());
    s.enter();
    s.sees(&used(key));
    s.sees("You're up to date.");
    assert_eq!(Config::load().0.beta_key, key.trim(), "it's still there next time");

    put_up("9.9.9-beta.1");
    s.click("Check for updates");
    s.sees("MimiClip 9.9.9-beta.1 is available");
    s.sees("Something new");
    assert!(s.find("Open release page").is_none(), "a private beta has no page");
    s.click("Skip this version");
    s.sees("MimiClip 9.9.9-beta.1 is available (skipped)");
    s.click("Download and install");
    s.sees("MimiClip 9.9.9-beta.1 is downloaded. MimiClip will close, install it and open again.");

    put_up("9.9.9-beta.2");
    s.click("Check for updates");
    s.sees("MimiClip 9.9.9-beta.2 is available");
    admin(&["beta-delete", "1"]);
    s.click("Download and install");
    s.sees("The update didn't install: That beta key doesn't work.");
    s.click("Remove");
    s.gone("MimiClip 9.9.9-beta.2 is available");
    assert!(s.app.cfg.beta_key.is_empty());
    s.click("Stable");
    s.until("no field", |s| s.entry(box_).is_none());
    s.click("Beta (early builds)");
    s.field(box_, spare);
    s.click("Use this key");
    s.sees("MimiClip 9.9.9-beta.2 is available");

    s.click("Community");
    s.click("Create an account");
    s.field("Username", "wren");
    s.field("Password", "made up for this test 1");
    s.field("Same again", "made up for this test 1");
    s.click("Month");
    s.click("April");
    s.field("Year", "1999");
    s.click("I agree to the");
    s.until("the invite code field", |s| s.entry("Empty uses your beta key").is_some());
    s.field("Empty uses your beta key", "MIMI-1234");
    s.click("Create account");
    s.sees("You need an invite code to make an account right now.");
    s.field("Invite code", " ");
    s.click("Create account");
    s.until("being signed in", |s| s.app.client().is_some());
}

#[test]
#[ignore = "needs the account server running at MIMICLIP_TEST_SERVER and a test profile"]
fn joining_a_group_connects_right_away() {
    let open = Client::new(&std::env::var("MIMICLIP_TEST_SERVER").unwrap());
    let key = "ef".repeat(32);
    let anna = open.sign_up("anna", &key, "1999-04", "").unwrap().client();
    let session = open.sign_up("ben", &key, "1999-04", "").unwrap();
    session.store().unwrap();
    let ben = session.client();
    let [a, b] = [&anna, &ben].map(|c| c.get::<Me>("/v1/me").unwrap());
    ben.act("/v1/friends/ask", json!({ "key": a.key })).unwrap();
    anna.act("/v1/friends/accept", json!({ "key": b.key })).unwrap();
    anna.act("/v1/groups", json!({ "name": "Squad" })).unwrap();
    let g = anna.groups().unwrap().remove(0);
    let friend = Live::start(anna.clone(), format!("/v1/groups/{}/live", g.id), || {});
    let text = format!("Join my Clip Together group \"{}\" in MimiClip. This is the code: {}", g.name, g.code);
    anna.act("/v1/chat/send", json!({ "to": b.key, "text": text })).unwrap();
    let mut s = Screen::open();
    s.click("Community");
    s.tab("Friends");
    s.click_in("anna's profile", "Message");
    s.click("Join this Clip Together group");
    s.until("ben in the group", |_| anna.groups().unwrap()[0].members.len() == 2);
    s.sees("Connected. Here with you: anna");
    assert_eq!(anna.clip(std::slice::from_ref(&g.id), 20).unwrap(), 1, "ben isn't listening");
    s.until("ben to hear about the clip", |s| s.app.toasts.iter().any(|t| t.text.starts_with("anna saved a clip")));
    drop(friend);
}

fn heard_a_clip(from: &Live) -> bool {
    let end = Instant::now() + Duration::from_secs(2);
    while Instant::now() < end {
        if from.rx.try_iter().any(|h| matches!(h, Heard::Clip { .. })) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

#[test]
#[ignore = "needs the account server running at MIMICLIP_TEST_SERVER and a test profile"]
fn all_groups_count_unless_switched_off() {
    let open = Client::new(&std::env::var("MIMICLIP_TEST_SERVER").unwrap());
    let key = "ef".repeat(32);
    let session = open.sign_up("anna", &key, "1999-04", "").unwrap();
    session.store().unwrap();
    let anna = session.client();
    let friends: Vec<(Live, Client, String)> = ["ben", "cleo"]
        .into_iter()
        .map(|name| {
            let c = open.sign_up(name, &key, "1999-04", "").unwrap().client();
            c.act("/v1/groups", json!({ "name": format!("With {name}") })).unwrap();
            let g = c.groups().unwrap().remove(0);
            anna.act("/v1/groups/join", json!({ "code": g.code })).unwrap();
            (Live::start(c.clone(), format!("/v1/groups/live?in={}", g.id), || {}), c, g.id)
        })
        .collect();
    let mut old = config::Config::load().0;
    old.together.picked_before = friends[1].2.clone();
    old.save();
    let mut s = Screen::open();
    assert!(s.app.cfg.together.enabled && s.app.toasts.iter().any(|t| t.text == together::TURNED_ON), "being in a group is enough");
    s.app.view = View::Settings;
    s.app.settings_page = SettingsPage::Together;
    s.sees("Connected. Here with you: ben, cleo");
    s.app.tell_friends(30);
    s.until("both to be told", |s| s.app.toasts.iter().any(|t| t.text == "Told 2 friends to clip too"));
    assert!(friends.iter().all(|(live, ..)| heard_a_clip(live)));
    s.click("With cleo");
    s.gone("Connected. Here with you: ben, cleo");
    s.sees("Connected. Here with you: ben");
    std::thread::sleep(Duration::from_millis(3100));
    s.app.tell_friends(30);
    s.until("one to be told", |s| s.app.toasts.iter().any(|t| t.text == "Told 1 friend to clip too"));
    assert_eq!(friends.iter().map(|(live, ..)| heard_a_clip(live)).collect::<Vec<_>>(), [true, false]);
    let told = |i: usize| friends[i].1.clip(std::slice::from_ref(&friends[i].2), 20).unwrap();
    assert_eq!((told(0), told(1)), (1, 0), "switched off means off in both directions");
    s.click("With ben");
    s.sees("All of your groups are switched off.");
    s.click("Turn on Clip Together");
    s.sees("Off. Turn it on to clip with your friends.");
    s.click("With cleo");
    s.sees("Connected. Here with you: cleo");
    let anna_key = anna.get::<Me>("/v1/me").unwrap().key;
    friends[1].1.act("/v1/groups/remove", json!({ "id": friends[1].2, "key": anna_key })).unwrap();
    s.until("anna to hear she's out", |s| s.app.toasts.iter().any(|t| t.text == "You're not in the group With cleo any more"));
    s.gone("With cleo");
    s.click("With ben");
    s.sees("Connected. Here with you: ben");
    assert!(s.app.cfg.together.paused.is_empty());
}

#[test]
#[ignore = "needs the account server running at MIMICLIP_TEST_SERVER and a test profile"]
fn a_new_group_works_after_leaving_one() {
    let open = Client::new(&std::env::var("MIMICLIP_TEST_SERVER").unwrap());
    let key = "ef".repeat(32);
    let ben = open.sign_up("ben", &key, "1999-04", "").unwrap().client();
    let session = open.sign_up("anna", &key, "1999-04", "").unwrap();
    session.store().unwrap();
    let anna = session.client();
    let mut s = Screen::open();
    s.app.view = View::Settings;
    s.app.settings_page = SettingsPage::Together;
    s.click("Turn on Clip Together");
    let said = |s: &mut Screen, what: &str| s.until(what, |s| s.app.toasts.iter().any(|t| t.text.contains(what)));
    for name in ["First", "Second"] {
        s.field("Squad", name);
        s.click("Make");
        s.sees("Connected. None of your friends are here right now.");
        s.sees("It's only you in here so far.");
        s.app.toasts.clear();
        s.app.tell_friends(30);
        said(&mut s, "None of your Clip Together friends are connected");
        let g = anna.groups().unwrap().into_iter().find(|g| g.name == name).unwrap();
        ben.act("/v1/groups/join", json!({ "code": g.code })).unwrap();
        said(&mut s, "ben joined your Clip Together group");
        s.sees("2 people");
        let friend = Live::start(ben.clone(), format!("/v1/groups/{}/live", g.id), || {});
        s.sees("Connected. Here with you: ben");
        std::thread::sleep(Duration::from_millis(3100));
        s.app.tell_friends(30);
        let end = Instant::now() + Duration::from_secs(8);
        while !matches!(friend.rx.try_recv(), Ok(Heard::Clip { .. })) {
            assert!(Instant::now() < end, "{name}: ben never heard about the clip");
            s.run(1);
        }
        said(&mut s, "Told 1 friend to clip too");
        assert_eq!(ben.clip(std::slice::from_ref(&g.id), 20).unwrap(), 1, "{name}: anna isn't listening");
        said(&mut s, "ben saved a clip, but your replay buffer is off");
        ben.act("/v1/groups/leave", json!({ "id": g.id })).unwrap();
        said(&mut s, "ben left your Clip Together group");
        s.sees("just you");
        s.click("Leave group");
        s.sees("You're not in a group yet.");
        assert!(s.app.toasts.iter().all(|t| !t.text.contains("any more")), "leaving isn't news to whoever leaves");
        std::thread::sleep(Duration::from_millis(3100));
    }
}

#[test]
#[ignore = "one half of a pair: needs the account server at MIMICLIP_TEST_SERVER, a profile of its own and the other half"]
fn two_people_clip_together() {
    let open = Client::new(&std::env::var("MIMICLIP_TEST_SERVER").unwrap());
    let key = "ef".repeat(32);
    let host = std::env::var("MIMICLIP_TEST_ROLE").unwrap() == "host";
    let (me, them) = if host { ("anna", "ben") } else { ("ben", "anna") };
    let session = open.sign_up(me, &key, "1999-04", "").unwrap();
    session.store().unwrap();
    let mine = session.client();
    let friends = |c: &Client| c.get::<serde_json::Value>("/v1/friends").unwrap()["friends"].as_array().map_or(0, Vec::len);
    let end = Instant::now() + Duration::from_secs(30);
    let found = loop {
        let all: Vec<Person> = ["1", "2"].iter().filter_map(|n| mine.get(&social::address("/v1/person", &[("id", n)])).ok()).collect();
        if let Some(p) = all.into_iter().find(|p| p.card.name == them) {
            break p.card.key;
        }
        assert!(Instant::now() < end, "{them} never signed up");
        std::thread::sleep(Duration::from_millis(300));
    };
    if host {
        mine.act("/v1/friends/ask", json!({ "key": found })).unwrap();
    } else {
        while mine.act("/v1/friends/accept", json!({ "key": found })).is_err() {
            assert!(Instant::now() < end, "{them} never asked");
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    while friends(&mine) == 0 {
        std::thread::sleep(Duration::from_millis(100));
    }
    let mut s = Screen::open();
    assert!(!s.app.cfg.together.enabled, "everything starts with the usual settings");
    let said = |s: &mut Screen, what: &str| s.until(what, |s| s.app.toasts.iter().any(|t| t.text.contains(what)));
    if host {
        s.app.view = View::Settings;
        s.app.settings_page = SettingsPage::Together;
        s.field("Squad", "Duo");
        s.click("Make");
        said(&mut s, "Clip Together is on now");
        s.click("Send to a friend");
        s.click(them);
        said(&mut s, "Code sent to ben");
    } else {
        s.click("Community");
        s.tab("Friends");
        s.click_in(&format!("{them}'s profile"), "Message");
        s.click("Join this Clip Together group");
        said(&mut s, "You're in. Clip Together is on now");
    }
    s.sees(&format!("Connected. Here with you: {them}"));
    std::thread::sleep(Duration::from_millis(400));
    if host {
        s.app.tell_friends(30);
        said(&mut s, "Told 1 friend to clip too");
        said(&mut s, "ben saved a clip, but your replay buffer is off");
    } else {
        said(&mut s, "anna saved a clip, but your replay buffer is off");
        s.app.tell_friends(20);
        said(&mut s, "Told 1 friend to clip too");
        s.run(60);
    }
}

#[test]
#[ignore = "needs the account server running at MIMICLIP_TEST_SERVER and a test profile"]
fn group_chats_work_from_start_to_end() {
    let open = Client::new(&std::env::var("MIMICLIP_TEST_SERVER").unwrap());
    let key = "ef".repeat(32);
    let session = open.sign_up("anna", &key, "1999-04", "").unwrap();
    session.store().unwrap();
    let anna = session.client();
    let a = anna.get::<Me>("/v1/me").unwrap();
    let [ben, cleo] = ["ben", "cleo"].map(|n| open.sign_up(n, &key, "1999-04", "").unwrap().client());
    let (b, c) = (ben.get::<Me>("/v1/me").unwrap(), cleo.get::<Me>("/v1/me").unwrap());
    for who in [&ben, &cleo] {
        who.act("/v1/friends/ask", json!({ "key": a.key })).unwrap();
    }
    for who in [&b, &c] {
        anna.act("/v1/friends/accept", json!({ "key": who.key })).unwrap();
    }
    let asks = |who: &Client| who.get::<Chats>("/v1/chats").unwrap().asks;
    let read = |who: &Client, g: &str| who.get::<History>(&social::address("/v1/chat", &[("with", g)])).unwrap();
    let texts = |who: &Client, g: &str| -> Vec<String> { read(who, g).messages.iter().map(Message::preview).collect() };
    let said = |s: &mut Screen, what: &str| s.until(what, |s| s.app.toasts.iter().any(|t| t.text.contains(what)));

    let mut s = Screen::open();
    s.click("Community");
    s.tab("Messages");
    s.click("New group");
    s.field("What's it called?", "Squad");
    s.click("ben");
    s.click("cleo");
    s.click("Make the group");
    said(&mut s, "Asked 2 friends");
    s.until("the group's chat", |s| s.entry("Message Squad").is_some());
    s.sees("anna made this group");
    s.sees("Only you are in here");
    let ask = asks(&ben).remove(0);
    let g = ask.with.key.clone();
    assert_eq!((ask.with.name.as_str(), ask.by.name.as_str()), ("Squad", "anna"));
    ben.act("/v1/chat/group/answer", json!({ "key": g, "join": true })).unwrap();
    s.sees("ben joined");
    s.sees("2 people");
    s.field("Message Squad", "hi all");
    s.enter();
    s.until("ben reading it", |_| texts(&ben, &g).contains(&"hi all".to_string()));
    ben.act("/v1/chat/send", json!({ "to": g, "text": "something silly" })).unwrap();
    s.sees("something silly");
    let row = s.find("something silly").unwrap();
    s.press(row.center(), egui::PointerButton::Secondary);
    s.click("Delete");
    s.sees("It's gone for everyone in the group.");
    s.click("Delete");
    s.gone("something silly");
    assert!(!texts(&ben, &g).contains(&"something silly".to_string()), "whoever looks after a group can take things out");

    s.click("2 people");
    s.field("Squad", "Movie night");
    s.click("Save name");
    s.until("the new name", |_| read(&ben, &g).group.unwrap().name == "Movie night");
    s.click("New people can read what was written before they came");
    s.until("older messages for all", |_| read(&ben, &g).group.unwrap().older);
    s.click("Everyone can add friends and change the name and picture");
    s.until("only anna deciding", |_| !read(&ben, &g).group.unwrap().shared);
    s.click("Take back");
    s.until("cleo's invite to go", |_| asks(&cleo).is_empty());
    s.gone("Take back");
    s.click("Add friends");
    s.click("cleo");
    s.click("Add them");
    s.until("cleo's new invite", |_| asks(&cleo).len() == 1);
    cleo.act("/v1/chat/group/answer", json!({ "key": g, "join": true })).unwrap();
    s.until("cleo in the list", |s| s.find("Options for cleo").is_some());
    assert!(texts(&cleo, &g).contains(&"hi all".to_string()), "older messages are for new people too");
    s.click("Options for cleo");
    s.click("Remove from the group");
    s.sees("Remove cleo from the group?");
    s.click("Remove");
    s.gone("Options for cleo");
    assert_eq!(read(&ben, &g).group.unwrap().people.len(), 2);
    cleo.get::<History>(&social::address("/v1/chat", &[("with", &g)])).unwrap_err();
    s.click("Mute this group");
    s.until("the server to know it's muted", |_| anna.get::<Chats>("/v1/chats").unwrap().groups.unwrap()[0].muted);
    s.click("Options for ben");
    s.click("Make them the owner");
    s.click("Hand it over");
    s.until("ben as the owner", |_| read(&ben, &g).group.unwrap().owner == b.key);
    s.until("no more switches", |s| s.find("New people can read what was written before they came").is_none());
    s.click("Leave group");
    s.click("Also delete everything I sent here");
    s.click("Leave");
    said(&mut s, "You left Movie night");
    s.gone("Group Movie night");
    s.until("anna's messages to go", |_| !texts(&ben, &g).contains(&"hi all".to_string()));

    ben.act("/v1/chat/group/invite", json!({ "key": g, "people": [a.key] })).unwrap();
    s.sees("ben invited you");
    s.click("Join");
    s.until("the chat again", |s| s.entry("Message Movie night").is_some());
    s.sees("anna joined");
    ben.act("/v1/chat/group/remove", json!({ "key": g, "person": a.key })).unwrap();
    s.gone("Group Movie night");
    s.until("the chat closed", |s| s.entry("Message Movie night").is_none());

    s.tab("My profile");
    s.click("ID and privacy");
    s.choose("Ask me first", "Friends can, without asking");
    s.until("the server to know", |_| anna.get::<Person>("/v1/profile").unwrap().privacy.group_me == "friends");
    let made = cleo.act("/v1/chat/group", json!({ "name": "Surprise", "people": [a.key] })).unwrap();
    assert_eq!(made["added"], 1);
    said(&mut s, "cleo added you to Surprise");
    s.tab("Messages");
    s.click("Group Surprise");
    s.sees("cleo added anna");
}

#[test]
#[ignore = "needs the account server running at MIMICLIP_TEST_SERVER and a test profile"]
fn pictures_and_videos_from_the_pc_go_along() {
    let dir = crate::desktop::profile().unwrap().join("from my pc");
    std::fs::create_dir_all(&dir).unwrap();
    let film = |name: &str, args: &str| {
        let mut c = crate::process::command("ffmpeg");
        c.current_dir(&dir).args(["-hide_banner", "-loglevel", "error", "-y"]).args(args.split_whitespace()).arg(name);
        assert!(c.status().unwrap().success(), "{name}");
        dir.join(name)
    };
    let shown = "-f lavfi -i testsrc2=s=640x360:r=30";
    let both = format!("{shown} -f lavfi -i sine=f=440:r=48000 -t 3 -pix_fmt yuv420p");
    let h264 = "-c:v libx264 -preset ultrafast";
    std::fs::write(dir.join("words.srt"), "1\n00:00:00,000 --> 00:00:01,000\nhello\n").unwrap();
    let films = [
        film("plain.mp4", &format!("{both} {h264} -c:a aac")),
        film("sideways.mp4", "-display_rotation 90 -i plain.mp4 -c copy"),
        film("pieces.mp4", &format!("{both} {h264} -c:a aac -movflags +frag_keyframe+empty_moov")),
        film("browser.webm", &format!("{both} -c:v libvpx -deadline realtime -cpu-used 8 -b:v 1M -c:a libopus -live 1")),
        film("old.avi", &format!("{both} -c:v mpeg4 -q:v 5 -c:a libmp3lame")),
        film("surround.mkv", &format!("{both} {h264} -c:a ac3 -ac 6")),
        film("silent.mov", &format!("{shown} -t 3 -pix_fmt yuv420p {h264}")),
        film("extra.mp4", "-i plain.mp4 -i words.srt -c copy -c:s mov_text -metadata location=+51.5007-000.1246/"),
        film("uneven.webm", "-f lavfi -i testsrc2=s=641x361:r=30 -t 3 -c:v libvpx -deadline realtime -cpu-used 8 -b:v 1M"),
        film("huge.gif", "-f lavfi -i nullsrc=s=1281x721:r=15,geq=random(1)*255:128:128 -t 3"),
    ];
    let before: Vec<Vec<u8>> = films.iter().map(|f| std::fs::read(f).unwrap()).collect();

    let open = Client::new(&std::env::var("MIMICLIP_TEST_SERVER").unwrap());
    let key = "ef".repeat(32);
    let vic = open.sign_up("vic", &key, "1999-04", "").unwrap().client();
    let session = open.sign_up("uma", &key, "1999-04", "").unwrap();
    session.store().unwrap();
    let uma = session.client();
    let (u, v) = (uma.get::<Me>("/v1/me").unwrap(), vic.get::<Me>("/v1/me").unwrap());
    vic.act("/v1/friends/ask", json!({ "key": u.key })).unwrap();
    uma.act("/v1/friends/accept", json!({ "key": v.key })).unwrap();
    let chat = social::address("/v1/chat", &[("with", &u.key)]);
    let came = || -> Vec<Message> {
        let mut all = vic.get::<History>(&chat).unwrap().messages;
        all.sort_by_key(|m| m.n);
        all
    };
    let said = |s: &mut Screen, what: &str| s.until(what, |s| s.app.toasts.iter().any(|t| t.text.contains(what)));
    let picture = |w: usize, h: usize| egui::Event::PasteImage(Arc::new(egui::ColorImage::filled([w, h], Color32::from_rgb(90, 200, 120))));

    let mut s = Screen::open();
    s.click("Community");
    s.tab("Friends");
    s.click_in("vic's profile", "Message");
    s.until("the chat", |s| s.entry("Message vic").is_some());
    s.pass(vec![picture(320, 200)]);
    s.sees("Take Pasted picture off");
    s.field("Message vic", "look at this");
    s.enter();
    s.until("the picture to arrive", |_| came().len() == 1);
    let m = came().remove(0);
    let f = m.file.unwrap();
    assert_eq!((m.text.as_str(), f.width, f.height, f.is_video()), ("look at this", 320, 200, false));
    s.gone("Take Pasted picture off");
    s.until("the copy to be cleared", |_| share::copies_left() == 0);

    s.pass(vec![picture(64, 64)]);
    s.click("Take Pasted picture off");
    s.gone("Take Pasted picture off");
    s.until("the copy to be cleared", |_| share::copies_left() == 0);
    s.app.cfg.account.paste = false;
    s.pass(vec![picture(64, 64)]);
    s.run(10);
    assert!(s.find("Take Pasted picture off").is_none(), "off means off");
    s.app.cfg.account.paste = true;

    s.click("Open the picture");
    s.click("Copy picture");
    said(&mut s, "Picture copied");
    s.until("the picture on the clipboard", |s| s.copied == [[320, 200]]);
    s.click("Close");

    std::fs::write(dir.join("broken.mp4"), "not a video at all").unwrap();
    s.drops = vec![dir.join("broken.mp4"), dir.join("words.srt")];
    said(&mut s, "That video can't be read");
    said(&mut s, "Only pictures (PNG, JPEG, WebP, GIF) and videos can go along");
    s.run(4);
    assert!(s.app.community.outbox.along.is_empty(), "nothing is left to send");

    assert!(std::fs::metadata(&films[9]).unwrap().len() > s.app.picture_limit(), "too big to go as a picture");
    s.app.toasts.clear();
    s.drops = films.iter().chain(&films[..3]).cloned().collect();
    said(&mut s, "10 at a time is the most");
    assert_eq!((s.app.community.outbox.along[&v.key].len(), s.app.toasts.len()), (10, 1), "said once");
    s.sees("Not everyone could play it as it is");
    let read = |s: &Screen| s.app.community.outbox.along[&v.key].iter().all(|a| matches!(a, along::Attach::File(a) if a.is_outside()));
    let end = Instant::now() + Duration::from_secs(40);
    while !read(&s) {
        assert!(Instant::now() < end, "still reading them");
        s.run(5);
    }
    s.field("Message vic", "ten at once");
    s.enter();
    let end = Instant::now() + Duration::from_secs(80);
    while came().len() < 11 {
        assert!(Instant::now() < end, "only {} arrived: {:?}", came().len(), s.app.toasts.iter().map(|t| &t.text).collect::<Vec<_>>());
        s.run(20);
    }
    let all = came().split_off(1);
    assert_eq!((all[0].text.as_str(), all[1].text.as_str()), ("ten at once", ""), "the words go with the first one");
    for (m, from) in all.iter().zip(&films) {
        let (f, name) = (m.file.as_ref().unwrap(), from.file_name().unwrap().to_string_lossy());
        let size = match &*name {
            "sideways.mp4" => (360, 640),
            "huge.gif" => (1280, 720),
            _ => (640, 360),
        };
        assert_eq!((f.is_video(), f.width, f.height), (true, size.0, size.1), "{name}");
        assert!((f.secs - 3.0).abs() < 0.3 && m.cover.is_some(), "{name}: {}", f.secs);
        assert_eq!(f.size == std::fs::metadata(from).unwrap().len(), name == "plain.mp4", "{name}: only a plain one goes as it is");
    }
    let after: Vec<Vec<u8>> = films.iter().map(|f| std::fs::read(f).unwrap()).collect();
    assert!(before == after, "their own files are never touched");
    s.until("the copies to be cleared", |_| share::copies_left() == 0);
    s.click("Open the clip");
    s.until("the clip to load", |s| s.app.community.open.as_ref().is_some_and(watch::Open::ready));
}

#[test]
#[ignore = "needs the account server running at MIMICLIP_TEST_SERVER and a test profile"]
fn badges_and_clip_together_codes_reach_friends() {
    let open = Client::new(&std::env::var("MIMICLIP_TEST_SERVER").unwrap());
    let key = "ef".repeat(32);
    let session = open.sign_up("anna", &key, "1999-04", "").unwrap();
    session.store().unwrap();
    let anna = session.client();
    let a = anna.get::<Me>("/v1/me").unwrap();
    let [ben, eve] = ["ben", "eve"].map(|n| open.sign_up(n, &key, "1999-04", "").unwrap().client());
    let b = ben.get::<Me>("/v1/me").unwrap();
    ben.act("/v1/friends/ask", json!({ "key": a.key })).unwrap();
    anna.act("/v1/friends/accept", json!({ "key": b.key })).unwrap();
    let seen = |who: &Client| who.get::<Person>(&social::address("/v1/person", &[("key", &a.key)])).unwrap().card.chosen;

    let mut s = Screen::open();
    s.click("Community");
    s.tab("My profile");
    s.sees("The ones I pick are for");
    for badge in ["Trans", "Bisexual", "Furry", "Femboy", "Furry"] {
        let checkbox = |s: &Screen| s.nearest(|l, _, role| l == badge && role == Role::CheckBox);
        s.until(badge, |s| checkbox(s).is_some());
        s.scroll_to(checkbox);
        s.press(checkbox(&s).unwrap().center(), egui::PointerButton::Primary);
    }
    assert!(seen(&ben).is_empty(), "nothing is shared before it's saved");
    s.click("Save changes");
    s.gone("Save changes");
    assert_eq!(seen(&ben), ["trans", "bi", "femboy"]);
    assert!(seen(&eve).is_empty(), "only friends see them at first");
    s.choose("My friends", "Everyone");
    s.until("everyone to see them", |_| seen(&eve).len() == 3);
    s.reach("Show my badges");
    s.click("Save changes");
    s.gone("Save changes");
    assert!(seen(&ben).is_empty() && seen(&eve).is_empty(), "off means off");

    s.app.view = View::Settings;
    s.app.settings_page = SettingsPage::Together;
    s.click("Turn on Clip Together");
    s.field("Squad", "Duo");
    s.click("Make");
    s.sees("It's only you in here so far.");
    s.click("Send to a friend");
    s.click("ben");
    s.until("the code to be sent", |s| s.app.toasts.iter().any(|t| t.text == "Code sent to ben"));
    let chat = social::address("/v1/chat", &[("with", &a.key)]);
    let text = ben.get::<History>(&chat).unwrap().messages.pop().unwrap().text;
    let code = social::group_code(&text).expect("a code that ben's MimiClip finds");
    let mine = anna.groups().unwrap().remove(0);
    assert_eq!(code, mine.code);

    let theirs = ben.act("/v1/groups", json!({ "name": "Bens" })).unwrap();
    let id = theirs["id"].as_str().unwrap_or_default().to_string();
    let g = ben.groups().unwrap().remove(0);
    assert!(id.is_empty() || id == g.id);
    ben.act(
        "/v1/chat/send",
        json!({ "to": a.key, "text": format!("Join my Clip Together group \"{}\" in MimiClip. This is the code: {}", g.name, g.code) }),
    )
    .unwrap();
    s.click("Community");
    s.tab("Friends");
    s.click_in("ben's profile", "Message");
    s.click("Join this Clip Together group");
    s.until("anna in ben's group", |_| ben.groups().unwrap()[0].members.len() == 2);
}

#[test]
#[ignore = "changes the clipboard, so it only runs on a desktop of its own, with the account server and a test profile"]
fn files_copied_in_explorer_go_along() {
    use clipboard_win::{Clipboard, options::DoClear, raw};
    assert_eq!(raw::count_formats(), Some(0), "this looks like somebody's own clipboard");
    let dir = crate::desktop::profile().unwrap().join("from my pc");
    std::fs::create_dir_all(&dir).unwrap();
    let art = dir.join("my drawing.png");
    image::RgbImage::from_pixel(120, 80, image::Rgb([20, 120, 220])).save(&art).unwrap();
    let open = Client::new(&std::env::var("MIMICLIP_TEST_SERVER").unwrap());
    let key = "ef".repeat(32);
    let vic = open.sign_up("vic", &key, "1999-04", "").unwrap().client();
    let session = open.sign_up("uma", &key, "1999-04", "").unwrap();
    session.store().unwrap();
    let uma = session.client();
    let u = uma.get::<Me>("/v1/me").unwrap();
    vic.act("/v1/friends/ask", json!({ "key": u.key })).unwrap();
    uma.act("/v1/friends/accept", json!({ "key": vic.get::<Me>("/v1/me").unwrap().key })).unwrap();
    let mut s = Screen::open();
    s.click("Community");
    s.tab("Friends");
    s.click_in("vic's profile", "Message");
    s.until("the chat", |s| s.entry("Message vic").is_some());
    let let_go =
        || egui::Event::Key { key: egui::Key::V, physical_key: None, pressed: false, repeat: false, modifiers: egui::Modifiers::CTRL };
    s.pass(vec![let_go()]);
    s.run(4);
    assert!(s.app.community.outbox.along.is_empty(), "nothing was copied yet");
    {
        let _open = Clipboard::new_attempts(5).unwrap();
        raw::set_file_list_with(&[art.to_str().unwrap()], DoClear).unwrap();
    }
    s.pass(vec![let_go()]);
    s.sees("Take my drawing off");
    s.enter();
    let chat = social::address("/v1/chat", &[("with", &u.key)]);
    s.until("the picture to arrive", |_| vic.get::<History>(&chat).unwrap().messages.len() == 1);
    let f = vic.get::<History>(&chat).unwrap().messages.remove(0).file.unwrap();
    assert_eq!((f.width, f.height), (120, 80));
    s.gone("Take my drawing off");
    assert!(art.is_file(), "their own file stays");

    let (w, h) = (90_u32, 60_u32);
    let mut bmp = b"BM".to_vec();
    for n in [54 + w * h * 4, 0, 54, 40, w, h, 1 | 32 << 16, 0, w * h * 4, 0, 0, 0, 0] {
        bmp.extend(n.to_le_bytes());
    }
    bmp.extend([200, 110, 30, 0].repeat((w * h) as usize));
    {
        let _open = Clipboard::new_attempts(5).unwrap();
        raw::set_bitmap_with(&bmp, DoClear).unwrap();
    }
    s.pass(vec![let_go()]);
    s.run(10);
    assert!(s.app.community.outbox.along.is_empty(), "a picture isn't a list of files");
}

#[test]
#[ignore = "needs the account server running at MIMICLIP_TEST_SERVER and a test profile"]
fn a_new_person_signs_up_and_sends_clips() {
    let open = Client::new(&std::env::var("MIMICLIP_TEST_SERVER").unwrap());
    let vic = open.sign_up("vic", &"ef".repeat(32), "1999-04", "").unwrap().client();
    let v = vic.get::<Me>("/v1/me").unwrap();
    let words = ["made up for this test 1", "something else entirely 2"];

    let mut s = Screen::open();
    s.click("Sign in to Community");
    s.click("Create an account");
    s.field("Username", "wren");
    s.field("Password", words[0]);
    s.field("Same again", words[0]);
    s.click("Month");
    s.click("April");
    s.field("Year", "2020");
    s.click("I agree to the");
    s.click("Create account");
    s.sees("You need to be 13 or older to make an account.");
    s.field("Year", "1999");
    s.click("Create account");
    s.until("being signed in", |s| s.app.client().is_some());
    let wren = s.app.client().unwrap();
    let w = wren.get::<Me>("/v1/me").unwrap();
    assert_eq!((w.name.as_str(), w.id.as_str(), w.adult), ("wren", "2", true));
    vic.act("/v1/friends/ask", json!({ "key": w.key })).unwrap();
    s.tab("Friends");
    s.click("Accept");
    s.until("a friend", |s| s.app.community.circle.as_ref().is_some_and(|c| c.friends.len() == 1));

    s.until("both clips", |s| s.app.lib.clips.iter().filter(|c| c.meta.probe.is_some()).count() == 2);
    let clip = |s: &Screen, name: &str| s.app.lib.clips.iter().find(|c| c.title() == name).unwrap().clone();
    let (plain, two) = (clip(&s, "Plain"), clip(&s, "Two tracks"));
    s.app.share_clip(&plain);
    s.sees("It goes as it is");
    s.field("Description", "from the screen");
    s.click("Post");
    s.until("the post", |_| wren.get::<Page>("/v1/feed?from=me").unwrap().posts.len() == 1);
    let post = wren.get::<Page>("/v1/feed?from=me").unwrap().posts.remove(0);
    let f = post.file.clone().unwrap();
    assert_eq!((post.title.as_str(), post.text.as_str(), f.size), ("Plain", "from the screen", plain.size), "the very same file");
    assert!(post.cover.is_some() && (f.secs - 3.0).abs() < 0.3);
    s.tab("Posts");
    s.click("Mine");
    s.click("Post: Plain");
    s.until("the clip to load", |s| s.app.community.open.as_ref().is_some_and(watch::Open::ready));
    s.click("Close");

    let before = std::fs::read(&plain.path).unwrap();
    let cut_a_second = |s: &mut Screen| {
        s.key(egui::Key::ArrowRight, egui::Modifiers::NONE);
        s.click("Split  (S)");
        s.click("Remove section  (Del)");
    };
    s.click("Post");
    s.app.share_clip(&plain);
    s.field("Description", "only the good part");
    s.click("Edit first");
    s.sees("Use in your post");
    cut_a_second(&mut s);
    s.click("‹  Your post");
    s.sees("It goes as it is");
    s.click("Edit first");
    cut_a_second(&mut s);
    s.click("Use in your post");
    s.sees("Your edit goes");
    assert!(s.app.view == View::Community && s.app.editor.is_none());
    s.click("Edit again");
    assert!(s.app.editor.as_ref().is_some_and(Editor::changed), "the edit is still there");
    s.click("Use in your post");
    s.click("Post");
    s.until("the edited post", |_| wren.get::<Page>("/v1/feed?from=me").unwrap().posts.len() == 2);
    let post = wren.get::<Page>("/v1/feed?from=me").unwrap().posts.remove(0);
    let secs = post.file.unwrap().secs;
    assert!(post.text == "only the good part" && secs < 2.3, "{secs}");

    s.app.view = View::Library;
    s.app.share_clip(&plain);
    s.field("Description", "bad luck");
    let away = plain.path.with_extension("away");
    std::fs::rename(&plain.path, &away).unwrap();
    s.click("Post");
    s.until("the post to come back", |s| s.app.community.sharing.is_some());
    std::fs::rename(&away, &plain.path).unwrap();
    s.until("its description", |s| s.entry("bad luck").is_some());
    s.click("Cancel");
    s.app.view = View::Community;

    let ctx = s.ctx.clone();
    s.app.open_editor(&plain, &ctx);
    cut_a_second(&mut s);
    s.click("Save as a clip");
    s.until("the edit in the library", |s| s.app.lib.clips.iter().any(|c| c.title() == "Plain (edit)" && c.meta.probe.is_some()));
    let made = clip(&s, "Plain (edit)");
    assert!((made.duration() - secs).abs() < 0.2 && made.path.parent() == plain.path.parent() && !made.is_export);
    assert_eq!(std::fs::read(&plain.path).unwrap(), before, "the clip it came from is untouched");
    s.click("Post");
    s.sees("Your edit goes");
    s.click("Cancel");
    s.click("‹  Clips");
    assert!(s.app.editor.is_none() && s.app.view == View::Library);
    s.app.view = View::Community;

    let card = s.app.community.circle.as_ref().unwrap().friends[0].clone();
    s.app.open_chat(card);
    s.until("the chat", |s| s.entry("Message vic").is_some());
    s.app.attach_files(&v.key, vec![two.path.clone()]);
    s.sees("Take Two tracks off");
    s.field("Message vic", "watch this");
    s.enter();
    let chat = social::address("/v1/chat", &[("with", &w.key)]);
    s.until("the clip in the chat", |_| vic.get::<History>(&chat).unwrap().messages.iter().any(|m| m.file.is_some()));
    let m = vic.get::<History>(&chat).unwrap().messages.pop().unwrap();
    let f = m.file.unwrap();
    assert!(m.text == "watch this" && f.is_video() && m.cover.is_some() && f.size != two.size);
    s.click("Open the clip");
    s.until("the clip to load", |s| s.app.community.open.as_ref().is_some_and(watch::Open::ready));
    s.click("Close");
    s.until("the copy to be cleared", |_| share::copies_left() == 0);

    admin(&["suspend", &w.id, "3", "a test"]);
    wren.act("/v1/chat/send", json!({ "to": v.key, "text": "no" })).unwrap_err();
    s.field("Message vic", "still there?");
    s.enter();
    s.sees("Your account is on hold");
    s.sees("a test");
    s.field("Think it was wrong? Say why", "it was a test");
    s.click("Send appeal");
    s.until("the appeal", |s| s.app.community.appeal.is_empty());
    admin(&["unsuspend", &w.id]);
    s.app.accounts.loaded = None;
    s.gone("Your account is on hold");

    s.click("Settings");
    s.app.settings_page = SettingsPage::Account;
    let at = s.app.cfg.account.server.clone();
    s.reach("Use a different account server");
    s.field("https://…", "https://elsewhere.invalid");
    assert_eq!(s.app.accounts.address.as_deref(), Some("https://elsewhere.invalid"));
    assert!(s.app.cfg.account.server == at && s.app.client().is_some(), "nothing changes until it's pressed");
    s.reach("Use this one");
    assert!(s.app.cfg.account.server == "https://elsewhere.invalid" && s.app.client().is_none());
    s.field("https://…", &at);
    s.enter();
    s.until("the account from before", |s| s.app.client().is_some());
    s.click("Sign out");
    s.until("being signed out", |s| s.app.client().is_none());
    s.click("Community");
    s.field("Username", "wren");
    s.field("Password", words[1]);
    s.click("Sign in");
    s.until("being turned away", |s| s.app.accounts.trouble.is_some());
    assert!(s.app.client().is_none() && s.app.community.chats.is_none(), "nothing is left of the old account");
    s.field("Password", words[0]);
    s.click("Sign in");
    s.until("being signed in again", |s| s.app.client().is_some());
    s.tab("Messages");
    s.click("Chat with vic");
    s.sees("watch this");
}

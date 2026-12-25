use super::*;
use crate::account::{Client, Heard, Json, Live, Me, Second};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

fn hear(live: &Live, want: impl Fn(&Heard) -> bool) -> Heard {
    let until = Instant::now() + Duration::from_secs(15);
    loop {
        match live.rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
            Ok(h) if want(&h) => return h,
            Ok(_) => {}
            Err(e) => panic!("nothing heard: {e}"),
        }
    }
}

fn news(live: &Live, want: impl Fn(&News) -> bool) -> News {
    match hear(live, |h| matches!(h, Heard::News(n) if want(n))) {
        Heard::News(n) => *n,
        _ => unreachable!(),
    }
}

fn send(c: &Client, what: &str, path: &Path) -> String {
    let done = AtomicU64::new(0);
    let id = c.upload(what, path, &AtomicBool::new(false), &done).unwrap();
    assert_eq!(done.load(Ordering::Relaxed), std::fs::metadata(path).unwrap().len());
    id
}

fn refused(r: Result<Json, crate::account::Trouble>) -> String {
    r.err().map(|t| t.code).unwrap_or_default()
}

fn clip(dir: &Path) -> PathBuf {
    let to = dir.join("clip.mp4");
    let made = crate::process::command("ffmpeg")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=1280x720:r=30",
            "-f",
            "lavfi",
            "-i",
            "sine=440",
        ])
        .args(["-t", "4", "-c:v", "libx264", "-preset", "ultrafast", "-b:v", "20M", "-pix_fmt", "yuv420p", "-c:a", "aac"])
        .arg(&to)
        .status()
        .unwrap();
    assert!(made.success());
    to
}

#[test]
#[ignore = "needs the account server running at MIMICLIP_TEST_SERVER"]
fn people_messages_and_posts_work_against_the_real_server() {
    let at = std::env::var("MIMICLIP_TEST_SERVER").unwrap();
    let dir = std::env::temp_dir().join(format!("mimiclip-trial-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let open = Client::new(&at);
    let about: crate::account::About = open.get("/v1/about").unwrap();
    assert!(about.signups == "open" && about.reasons.contains_key("scam") && about.clip_bytes > 1 << 20);
    let key = "ab".repeat(32);
    let join = |name: &str, born: &str| open.sign_up(name, &key, born, "", &Second::default()).unwrap().saved.client();
    let (cleo, dan, kid) = (join("cleo", "1999-04"), join("dan", "2000-01"), join("kid", "2011-02"));
    let who = |c: &Client| c.get::<Me>("/v1/me").unwrap();
    let (c, d, k) = (who(&cleo), who(&dan), who(&kid));
    assert_eq!(d.id.parse::<u64>().unwrap(), c.id.parse::<u64>().unwrap() + 1);
    assert!(c.adult && !k.adult);

    let (cl, dl) = (Live::start(cleo.clone(), "/v1/live".into(), || {}), Live::start(dan.clone(), "/v1/live".into(), || {}));
    assert_eq!(hear(&cl, |h| matches!(h, Heard::Ready(_))), Heard::Ready(Waiting::default()));
    hear(&dl, |h| matches!(h, Heard::Ready(_)));

    let found: Found = dan.get(&address("/v1/people", &[("q", &c.id)])).unwrap();
    assert_eq!(found.people[0].key, c.key);
    assert_eq!(refused(dan.act("/v1/chat/send", json!({ "to": c.key, "text": "hi" }))), "wall");
    dan.act("/v1/friends/ask", json!({ "key": c.key })).unwrap();
    assert!(matches!(news(&cl, |n| matches!(n, News::Asking(_))), News::Asking(a) if a.key == d.key));
    assert_eq!(cleo.get::<Circle>("/v1/friends").unwrap().asking[0].name, "dan");
    cleo.act("/v1/friends/accept", json!({ "key": d.key })).unwrap();
    assert!(matches!(news(&dl, |n| matches!(n, News::Friend(_))), News::Friend(f) if f.key == c.key));
    assert_eq!(cleo.get::<Circle>("/v1/friends").unwrap().friends[0].presence(), Presence::Online);

    dan.act("/v1/status", json!({ "presence": "busy", "says": "in a match", "emoji": "🎮", "for": 3600 })).unwrap();
    let heard = news(&cl, |n| matches!(n, News::Presence { says, .. } if !says.is_empty()));
    assert!(matches!(heard, News::Presence { key, state, .. } if key == d.key && state == "busy"));

    let sent: Message = serde_json::from_value(
        dan.act("/v1/chat/send", json!({ "to": c.key, "text": "hello \"there\"\n<b>" })).unwrap()["message"].clone(),
    )
    .unwrap();
    assert_eq!((sent.with.as_str(), sent.from.as_str()), (c.key.as_str(), d.key.as_str()));
    let News::Message(got) = news(&cl, |n| matches!(n, News::Message(_))) else { unreachable!() };
    assert_eq!((got.with.as_str(), got.text.as_str(), got.n), (d.key.as_str(), "hello \"there\"\n<b>", sent.n));
    assert_eq!(cleo.get::<Chats>("/v1/chats").unwrap().chats[0].unread, 1);
    cleo.act("/v1/chat/read", json!({ "with": d.key, "upto": got.n })).unwrap();
    assert_eq!(news(&dl, |n| matches!(n, News::Seen { .. })), News::Seen { by: c.key.clone(), upto: got.n });
    dan.act("/v1/chat/edit", json!({ "n": sent.n, "text": "hello" })).unwrap();
    assert!(matches!(news(&cl, |n| matches!(n, News::Edited(_))), News::Edited(m) if m.text == "hello" && m.edited > 0));

    let shot = dir.join("shot.png");
    image::RgbaImage::from_fn(900, 600, |x, y| image::Rgba([x as u8, y as u8, 90, 255])).save(&shot).unwrap();
    let cover = dir.join("cover.jpg");
    pictures::preview(&shot, &cover).unwrap();
    let (file, small) = (send(&dan, "shot", &shot), send(&dan, "cover", &cover));
    dan.act("/v1/chat/send", json!({ "to": c.key, "text": "", "file": file, "cover": small })).unwrap();
    let News::Message(got) = news(&cl, |n| matches!(n, News::Message(m) if m.file.is_some())) else { unreachable!() };
    let (picture, small) = (got.file.clone().unwrap(), got.cover.clone().unwrap());
    assert_eq!((picture.width, picture.height, got.preview().as_str()), (900, 600, "Sent a picture"));
    let wanted = [(picture.url.clone(), dir.join("a.png")), (small.url, dir.join("b.jpg"))];
    assert_eq!(cleo.fetch(&wanted, 20 << 20), [true, true]);
    assert!(pictures::decode(&std::fs::read(dir.join("a.png")).unwrap(), 4096, false).is_some());
    let page: History = cleo.get(&address("/v1/chat", &[("with", &d.key)])).unwrap();
    assert_eq!((page.messages.len(), page.more, page.wall), (2, false, None));

    let video = clip(&dir);
    assert!(std::fs::metadata(&video).unwrap().len() > 4 << 20, "it goes in more than one piece");
    let (file, small) = (send(&dan, "clip", &video), send(&dan, "cover", &cover));
    let body =
        json!({ "kind": "clip", "title": "Ace", "text": "wow", "game": "Rocket League", "who": "friends", "file": file, "cover": small });
    let id = dan.act("/v1/posts", body).unwrap()["id"].as_str().unwrap().to_string();
    assert!(valid_post(&id));
    assert!(matches!(news(&cl, |n| matches!(n, News::Post { .. })), News::Post { title, by, .. } if title == "Ace" && by == d.key));
    let feed: Page = cleo.get(&address("/v1/feed", &[("from", "friends"), ("game", "Rocket League")])).unwrap();
    let post = &feed.posts[0];
    assert_eq!((post.id.as_str(), post.by.key.as_str(), feed.more), (id.as_str(), d.key.as_str(), false));
    let f = post.file.clone().unwrap();
    assert!(f.is_video() && (f.secs - 4.0).abs() < 0.3 && (f.width, f.height) == (1280, 720));
    let (saved, done) = (dir.join("back.mp4"), AtomicU64::new(0));
    cleo.download(&f.url, &saved, f.size + 1024, &AtomicBool::new(false), &done).unwrap();
    let probe = crate::media::probe(&saved).unwrap();
    assert_eq!((probe.width, probe.vcodec.as_str(), probe.audio_streams), (1280, "h264", 1));
    let nobody: Page = kid.get(&address("/v1/feed", &[("from", &d.key)])).unwrap();
    assert!(nobody.posts.is_empty(), "only friends see it");
    assert_eq!(kid.get::<Post>(&address("/v1/post", &[("id", &id)])).unwrap_err().code, "post");
    cleo.act("/v1/chat/send", json!({ "to": d.key, "text": "nice", "post": id })).unwrap();
    assert!(matches!(news(&dl, |n| matches!(n, News::Message(m) if m.post.is_some())), News::Message(m) if m.post.as_deref() == Some(&id)));

    let setup = crate::setup::export(&crate::config::Config::default(), "Mine", &vec![true; crate::setup::SECTIONS.len()], None).unwrap();
    let body = json!({ "kind": "config", "title": "My setup", "text": "", "game": "", "who": "public", "config_name": "Mine.mimiclip", "config": setup });
    let config = cleo.act("/v1/posts", body).unwrap()["id"].as_str().unwrap().to_string();
    let whole: Post = dan.get(&address("/v1/post", &[("id", &config)])).unwrap();
    assert_eq!((whole.config.as_str(), whole.config_name.as_str()), (setup.as_str(), "Mine.mimiclip"));
    assert!(crate::setup::read(&whole.config).is_ok());
    cleo.act("/v1/posts/edit", json!({ "id": config, "title": "Renamed", "text": "", "game": "", "who": "private" })).unwrap();
    cleo.act("/v1/posts/pin", json!({ "id": config, "pinned": true })).unwrap();
    let mine: Page = cleo.get(&address("/v1/feed", &[("from", "me")])).unwrap();
    assert!(mine.posts[0].pinned && mine.posts[0].title == "Renamed" && mine.posts[0].who == "private");
    assert_eq!(dan.get::<Post>(&address("/v1/post", &[("id", &config)])).unwrap_err().code, "post");
    cleo.act("/v1/posts/delete", json!({ "id": config })).unwrap();

    let ids: Ids = cleo.get("/v1/id").unwrap();
    assert_eq!((ids.free, ids.next_free, ids.free_months, ids.price, ids.mine.len()), (1, None, 4, 300, 1));
    let check = |id: &str| cleo.send::<IdCheck>("/v1/id/check", json!({ "id": id })).unwrap();
    assert!(!check("7").free && !check("a b").free && !check("ünï").free && check("Cleo99").free);
    cleo.act("/v1/id/pick", json!({ "id": "Cleo99" })).unwrap();
    assert_eq!(news(&cl, |n| matches!(n, News::Id(_))), News::Id("Cleo99".into()));
    assert_eq!(refused(cleo.act("/v1/id/pick", json!({ "id": "Another1" }))), "no_pick");
    let ids: Ids = cleo.get("/v1/id").unwrap();
    let wait = ids.next_free.unwrap() - jiff::Timestamp::now().as_second();
    assert!(ids.free == 0 && (119 * 86400..=123 * 86400).contains(&wait), "{wait}");
    assert_eq!(dan.get::<Found>(&address("/v1/people", &[("q", "cleo99")])).unwrap().people[0].key, c.key);

    let (face, wide) = (dir.join("face"), dir.join("wide"));
    let crop = |x, zoom| pictures::Crop { centre: (x, 0.5), zoom };
    let face = send(&cleo, "avatar", &pictures::cut(&shot, &face, &crop(0.4, 2.0), (512, 512), 4 << 20).unwrap());
    let wide = send(&cleo, "banner", &pictures::cut(&shot, &wide, &crop(0.5, 1.0), (1250, 400), 6 << 20).unwrap());
    let style = json!({ "main": "#ff66aa", "frame": "hearts", "effect": "snow", "plate": "fade", "font": "mono", "lettering": "rainbow", "theme": "glass", "badges": true });
    let body = json!({ "name": "Cleo ✨", "pronouns": "she/her", "about": "hi", "style": style, "games": ["Tetris"], "avatar": face, "banner": wide });
    let me: Person = cleo.send("/v1/profile", body).unwrap();
    assert_eq!((me.card.name.as_str(), me.card.style.frame.as_deref()), ("Cleo ✨", Some("hearts")));
    assert!(me.card.avatar.is_some() && me.banner.is_some());
    let links = json!([{ "kind": "twitch", "value": "cleo", "who": "everyone" }, { "kind": "website", "value": "https://a.example/me", "who": "friends" }]);
    cleo.act("/v1/links", json!({ "links": links })).unwrap();
    let seen: Person = dan.get(&address("/v1/person", &[("key", &c.key)])).unwrap();
    assert_eq!((seen.links.len(), seen.relation, seen.games.len()), (2, Relation::Friend, 1));
    assert!(seen.links.iter().all(|l| l.url.as_deref().is_some_and(safe_link)));
    let privacy: Privacy = cleo.send("/v1/privacy", json!({ "add_me": "nobody", "findable": true })).unwrap();
    assert!(privacy.add_me == "nobody" && privacy.findable);
    assert_eq!(refused(kid.act("/v1/privacy", json!({ "message_me": "everyone" }))), "young");
    dan.act("/v1/note", json!({ "key": c.key, "nick": "Clee", "text": "met in RL" })).unwrap();
    assert_eq!(dan.get::<Person>(&address("/v1/person", &[("key", &c.key)])).unwrap().card.shown(), "Clee");

    kid.act("/v1/report", json!({ "kind": "person", "target": d.key, "reason": "scam", "text": "test" })).unwrap();
    let space: Space = dan.get("/v1/space").unwrap();
    assert!(space.used > 4 << 20 && space.most > space.used);
    let copy = dir.join("me.json");
    let binds = "\"".repeat(64 * 1024);
    for i in 0..35 {
        let words = json!({ "kind": "config", "title": format!("Binds {i}"), "who": "private", "config_name": "a.cfg", "config": binds });
        dan.act("/v1/posts", words).unwrap();
    }
    dan.save("/v1/export", &copy).unwrap();
    let all = std::fs::read(&copy).unwrap();
    assert!(all.len() > 4 << 20 && serde_json::from_slice::<Json>(&all).unwrap()["posts"].to_string().contains("Ace"));
    assert_eq!(open.save("/v1/export", &copy).unwrap_err().code, "session");
    assert!(std::fs::read(&copy).unwrap() == all && !dir.join("me.json.part").exists(), "a refused copy changes nothing");
    dan.act("/v1/block", json!({ "key": c.key })).unwrap();
    assert!(matches!(news(&cl, |n| matches!(n, News::Unfriend(_))), News::Unfriend(by) if by == d.key));
    assert_eq!(cleo.get::<Page>(&address("/v1/feed", &[("from", &d.key)])).unwrap_err().code, "nobody");
    for person in [cleo, dan, kid] {
        person.act("/v1/delete", json!({ "key": key })).unwrap();
        assert_eq!(person.get::<Me>("/v1/me").unwrap_err().code, "session");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(windows)]
#[test]
#[ignore = "signs a separate test profile in, for looking at the pages"]
fn a_test_profile_signs_in() {
    let [at, name, key] = ["SERVER", "NAME", "KEY"].map(|v| std::env::var(format!("MIMICLIP_TEST_{v}")).unwrap());
    assert!(crate::desktop::profile().is_some(), "never the real one");
    Client::new(&at).sign_in(&name, &key, &Second::default()).unwrap().saved.store().unwrap();
}

#[cfg(windows)]
#[test]
#[ignore = "signs a separate test profile in to two accounts, for looking at the pages"]
fn leaves_two_accounts_for_a_look() {
    use crate::account::{Kept, Shelf};
    let at = std::env::var("MIMICLIP_TEST_SERVER").unwrap();
    assert!(crate::desktop::profile().is_some(), "never the real one");
    let (open, key) = (Client::new(&at), "ef".repeat(32));
    let mut shelf = Shelf { others: vec![open.join("robin", &key).unwrap()], kept: vec![] };
    let wren = open.join("wren", &key).unwrap();
    shelf.keep(Kept::new(&at, "wren", key));
    shelf.store().unwrap();
    wren.store().unwrap();
}

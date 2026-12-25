use super::*;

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
    let vic = open.join("vic", &key).unwrap().client();
    let session = open.join("uma", &key).unwrap();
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
    s.until_told("the picture to arrive", || came().len() == 1);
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
    let vic = open.join("vic", &key).unwrap().client();
    let session = open.join("uma", &key).unwrap();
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
    s.until_told("the picture to arrive", || vic.get::<History>(&chat).unwrap().messages.len() == 1);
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
fn likes_comments_tags_and_watch_links_work() {
    let open = Client::new(&std::env::var("MIMICLIP_TEST_SERVER").unwrap());
    let key = "ef".repeat(32);
    let session = open.join("uma", &key).unwrap();
    session.store().unwrap();
    let uma = session.client();
    let [vic, dan] = ["vic", "dan"].map(|n| open.join(n, &key).unwrap().client());
    befriend(&uma, &vic);
    let me = |c: &Client| c.get::<Me>("/v1/me").unwrap();
    let (u, v, d) = (me(&uma), me(&vic), me(&dan));
    let code = "ab".repeat(16);
    let said = |s: &mut Screen, what: &str| s.until(what, |s| s.app.toasts.iter().any(|t| t.text.contains(what)));
    let mine = || uma.get::<Page>("/v1/feed?from=me").unwrap().posts;
    let talk = |id: &str| -> Vec<String> {
        let all: social::Comments = vic.get(&social::address("/v1/posts/comments", &[("id", id)])).unwrap();
        all.list.into_iter().map(|c| c.text).collect()
    };

    let mut s = Screen::open();
    s.click("Community");
    let [plain, two] = clips_of(&mut s);
    s.app.lib.update_meta(&plain.path, |m| m.matched = vec![code.clone()]);
    s.until("friends", |s| !s.app.friends().is_empty());
    s.app.share_clip(&plain);
    s.sees("If nobody opens, likes or comments on this clip within 14 days, it's removed from Community. The file on your PC stays.");
    assert!(s.find("Let people from this match find it").is_none(), "only for clips that everyone can see");
    pick_beside(&mut s, "Who sees it", "Everyone on MimiClip");
    pick_beside(&mut s, "Who can comment", "Everyone who sees it");
    s.click("Let people from this match find it");
    s.click("Make a watch link");
    s.click("Tag a friend");
    s.click("vic");
    s.sees("vic  ✕");
    s.click("Post");
    s.until_told("the post", || mine().len() == 1);
    said(&mut s, "Its watch link is copied, ready to paste.");
    let post = mine().remove(0);
    let id = post.id.clone();
    assert_eq!((post.talk.as_str(), post.findable, post.waiting.len()), ("everyone", Some(true), 1));
    assert_eq!((s.texts.last(), post.waiting[0].card.key.as_str()), (post.watch.as_ref(), v.key.as_str()));
    assert!(post.leaves > 0 && s.app.cfg.account.post_talk == "everyone" && !s.app.cfg.account.post_watch);

    vic.act("/v1/posts/like", json!({ "id": id, "on": true })).unwrap();
    dan.act("/v1/posts/like", json!({ "id": id, "on": true })).unwrap();
    vic.act("/v1/posts/comment", json!({ "id": id, "text": "nice one" })).unwrap();
    vic.act("/v1/posts/people", json!({ "id": id, "yes": true })).unwrap();
    dan.act("/v1/posts/me", json!({ "id": id, "codes": [code] })).unwrap();
    s.until("one question and four pieces of news", |s| (s.app.community.waiting.clip_asks, s.app.community.waiting.buzz) == (1, 4));
    assert_eq!((s.app.community.count(), s.app.buzz_count()), (1, 5));
    s.click("Likes, comments and tags");
    s.sees("dan says they're in “Plain”. Show their name on it?");
    s.sees("dan and 1 more liked “Plain”");
    s.sees("vic commented on “Plain”");
    s.sees("vic is shown on “Plain” now");
    s.click("Show them");
    s.until_told("both names", || post_of(&uma, &id).people.len() == 2);
    s.gone("Show them");
    s.until("nothing waiting", |s| s.app.buzz_count() == 0);
    s.click("vic commented on “Plain”");
    s.sees("nice one");
    s.sees("Comments · 1");
    s.sees("With");
    s.click("See who liked it");
    s.click_a(Role::Button, "dan");
    s.until("dan's profile", |s| s.app.community.person.as_ref().and_then(|p| p.person.as_ref()).is_some_and(|p| p.card.key == d.key));
    s.key(egui::Key::Escape, egui::Modifiers::NONE);
    s.until("the post again", |s| s.app.community.person.is_none() && s.app.community.open.is_some());

    s.field("Write a comment", "thanks everyone");
    s.click("Send comment");
    s.until_told("the comment", || talk(&id) == ["thanks everyone", "nice one"]);
    s.sees("Comments · 2");
    s.click("Like it");
    s.until_told("the like", || post_of(&vic, &id).likes == 3);
    s.click("Take your like back");
    s.until_told("no like", || post_of(&vic, &id).likes == 2);
    s.click("More about uma's comment");
    s.click("Delete comment");
    s.sees("Delete this comment?");
    s.click("Delete");
    s.until_told("the comment to go", || talk(&id) == ["nice one"]);
    s.gone("Delete this comment?");
    dan.act("/v1/posts/comment", json!({ "id": id, "text": "you are the worst" })).unwrap();
    s.sees("you are the worst");
    s.click("More about dan's comment");
    s.click("Report comment…");
    s.sees("Report dan's comment");
    let hate = s.app.accounts.about.as_ref().map(|a| a.reasons["threat"].clone()).unwrap();
    s.click(&hate);
    s.click("Send report");
    s.gone("Send report");

    s.click("Copy watch link");
    said(&mut s, "Link copied");
    assert_eq!(s.texts.last(), post.watch.as_ref());
    s.click("Switch the link off");
    s.until_told("no link", || post_of(&uma, &id).watch.is_none());
    s.click("Make a watch link");
    s.until_told("a new link", || post_of(&uma, &id).watch.is_some_and(|w| Some(&w) != post.watch.as_ref()));
    s.sees("Copy watch link");
    s.click("Stop that");
    s.until_told("nobody finding it", || post_of(&uma, &id).findable == Some(false));
    s.click("Take dan off this post");
    s.until_told("dan off it", || post_of(&uma, &id).people.iter().map(|p| p.key.as_str()).eq([v.key.as_str()]));
    s.click("Edit");
    pick_beside(&mut s, "Who can comment", "Nobody");
    s.click("Save");
    s.until_told("no comments", || post_of(&uma, &id).talk == "nobody");
    s.gone("Comments · 2");
    s.until("no comments column", |s| s.entry("Write a comment").is_none() && s.find("Edit").is_some());
    let now = post_of(&uma, &id);
    assert!(now.edited == 0 && now.watch.is_some(), "who can comment isn't an edit");
    s.click("Close");

    s.app.share_clip(&two);
    s.sees("The file on your PC stays.");
    s.click("Post");
    s.until_told("the second post", || mine().len() == 2);
    let second = mine().remove(0);
    assert!(second.watch.is_none() && second.leaves > 0 && second.who == "public" && second.findable == Some(false));
    s.tab("Posts");
    s.click("Mine");
    s.click("Post: Two tracks");
    s.sees("Nobody has opened this yet. If that stays so, it leaves Community");
    s.click("Keep it");
    said(&mut s, "It stays for good");
    s.gone("Keep it");
    assert_eq!(post_of(&uma, &second.id).leaves, 0);
    s.click("Tag a friend");
    s.click("vic");
    s.sees("is tagged, and shows up here once they agree.");
    s.click("Take it back");
    s.until_told("no tag", || post_of(&uma, &second.id).waiting.is_empty());
    s.app.cfg.account.likes = false;
    s.app.cfg.account.comments = false;
    s.run(4);
    assert!(s.find("Like it").is_none() && s.entry("Write a comment").is_none(), "off means gone");
    (s.app.cfg.account.likes, s.app.cfg.account.comments) = (true, true);
    s.click("Close");

    let notice = social::Notice { id: 9999, text: "Nobody has opened it".into(), posts: vec![id.clone()] };
    s.app.community.waiting.notices.push(notice);
    s.sees("Your clips");
    assert!(s.find("Send appeal").is_none());
    s.click("Keep it");
    said(&mut s, "It stays for good");
    s.gone("Your clips");

    admin(&["role", &u.id, "owner"]);
    s.app.refresh_account(true);
    s.tab("Moderation");
    s.click("Comment by dan: you are the worst");
    s.sees("What was reported");
    s.sees("“Plain”");
    s.click("Remove comment");
    s.sees("Remove this comment?");
    s.click("Remove it");
    said(&mut s, "Removed");
    s.until_told("no comment", || !talk(&id).iter().any(|t| t.contains("worst")));
    s.sees("The comment is gone. These are its words from when it was reported.");
    s.click("Server");
    s.sees("Watch links");
    s.sees("in the last 30 days.");
}

#[test]
#[ignore = "needs the account server running at MIMICLIP_TEST_SERVER and a test profile"]
fn clips_from_my_matches_are_found() {
    use crate::moments::{Game, Match, News as Heard, matches};
    let open = Client::new(&std::env::var("MIMICLIP_TEST_SERVER").unwrap());
    let key = "ef".repeat(32);
    let session = open.join("uma", &key).unwrap();
    session.store().unwrap();
    let uma = session.client();
    let vic = open.join("vic", &key).unwrap().client();
    let u = uma.get::<Me>("/v1/me").unwrap();

    let mut s = Screen::open();
    s.click("Community");
    let [plain, _] = clips_of(&mut s);
    let code = matches::codes(Game::RocketLeague, "ab12", 0).remove(0);
    let post = |title: &str, codes: Json| -> String {
        let done = (AtomicBool::new(false), AtomicU64::new(0));
        let file = vic.upload("clip", &plain.path, &done.0, &done.1).unwrap();
        let body = json!({ "kind": "clip", "title": title, "who": "public", "file": file, "match": codes });
        vic.act("/v1/posts", body).unwrap()["id"].as_str().unwrap().to_string()
    };
    let playing = |id: Option<&str>| Heard {
        game: Game::RocketLeague,
        keys: vec![],
        at: Instant::now(),
        on: id.map(|id| Match { which: 1, id: Some(id.into()) }),
    };
    s.click("I'm in");
    s.sees("Find clips you're in");
    s.sees("You aren't shown on any clip yet.");
    s.app.hear_match(&playing(Some("ab12")));
    assert!(s.app.match_codes().is_empty(), "nothing is remembered while it's off");
    s.app.hear_match(&playing(None));
    s.click("Show me clips from my matches");
    s.gone("Find clips you're in");
    s.sees("Nothing yet. When someone posts a clip from one of your matches");
    s.app.hear_match(&playing(Some("ab12")));
    assert_eq!(s.app.match_codes(), std::slice::from_ref(&code));
    s.app.note_match(&plain.path, 30.0);
    assert_eq!(s.app.lib.clips.iter().find(|c| c.path == plain.path).unwrap().meta.matched, std::slice::from_ref(&code));

    s.tab("Friends");
    let id = post("Double tap", json!([code]));
    post("Another match", json!(["cd".repeat(16)]));
    s.app.look_again_for_matches();
    s.until("one clip found", |s| s.app.community.just_found == 1);
    s.tab("Posts");
    s.click("Post: Double tap");
    s.until("the other match not to show", |s| s.app.community.feed.posts.len() == 1);
    s.sees("You were in this match.");
    s.click("That's me");
    s.sees("You asked to be shown here. vic has to agree.");
    let asks: social::Activity = vic.get("/v1/buzz").unwrap();
    assert!(asks.asks.len() == 1 && asks.asks[0].by.key == u.key && asks.asks[0].how == "asked");
    vic.act("/v1/posts/people", json!({ "id": id, "who": u.key, "yes": true })).unwrap();
    s.until("the news", |s| s.app.buzz_count() == 1);
    s.click("Close");
    s.click("Likes, comments and tags");
    s.click("vic shows your name on “Double tap” now");
    s.click("Take you off this post");
    s.until_told("the name to go", || post_of(&vic, &id).people.is_empty());
    s.gone("Take you off this post");
    s.click("Close");

    s.click("Change this");
    s.sees("Clips from my matches");
    s.sees("Rocket League");
    s.reach("Show me clips from my matches");
    assert!(!s.app.cfg.account.find_me && s.app.match_codes().is_empty());
    assert!(!crate::config::data_dir().join("matches.json").exists(), "switching it off forgets everything");
}

#[test]
#[ignore = "needs the account server running at MIMICLIP_TEST_SERVER and a test profile"]
fn themes_are_built_saved_and_shared() {
    let open = Client::new(&std::env::var("MIMICLIP_TEST_SERVER").unwrap());
    let key = "ef".repeat(32);
    let vic = open.join("vic", &key).unwrap().client();
    let session = open.join("uma", &key).unwrap();
    session.store().unwrap();
    let uma = session.client();
    let look = || crate::themes::now();
    let built_in = |id: &str| &crate::themes::THEMES[crate::themes::find(id)];
    let accent = |c: &str| crate::themes::colour::read(c).unwrap();
    let folder = crate::themes::shelf::dir();

    let mut s = Screen::open();
    s.click("Settings");
    s.tab("Themes");
    s.click("Mine");
    s.click("Build a theme");
    s.field("My theme", "Neon Night");
    s.click("Start building");
    s.reach(built_in("sakura").name);
    s.until("the colours of the preset", |_| look().pal.bg0 == built_in("sakura").pal.bg0);
    s.click("Undo");
    s.until("the old colours", |_| look().pal.bg0 == built_in("trans").pal.bg0);
    s.click("Redo");
    s.until("the new colours", |_| look().pal.bg0 == built_in("sakura").pal.bg0);

    s.click("Colours");
    s.field("Code: Main colour", "blurple");
    s.run(4);
    assert_eq!(look().pal.accent, built_in("sakura").pal.accent, "a word that's no colour changes nothing");
    s.field("Code: Main colour", "hotpink");
    s.until("the typed colour", |_| look().pal.accent == accent("hotpink"));
    s.click_a(Role::ColorWell, "Main colour");
    s.field("Colour code", "#20c0ff");
    s.until("the colour from the picker", |_| look().pal.accent == accent("#20c0ff"));
    s.key(egui::Key::Escape, Default::default());
    s.field("Code: Background", "#f6f2ea");
    s.until("a light look", |_| look().light && crate::themes::colour::light(look().pal.bg2) > 0.5);
    s.click("Undo");
    s.until("the dark look", |_| !look().light);

    s.click("Post it…");
    s.sees("Post something");
    s.until("the name of the theme as the title", |s| s.app.community.sharing.as_ref().is_some_and(|d| d.theme.is_some()));
    s.choose("My friends", "Everyone on MimiClip");
    s.click("Post");
    let from_uma = || vic.get::<Page>("/v1/feed?from=everyone&kind=theme").unwrap().posts;
    s.until_told("the theme to arrive", || from_uma().iter().any(|p| p.title == "Neon Night"));
    let post = vic.get::<Post>(&social::address("/v1/post", &[("id", &from_uma()[0].id)])).unwrap();
    assert!(post.config.contains("@name Neon Night") && post.config.contains("--accent: #20c0ff"), "{}", post.config);
    assert!(folder.join("Neon Night/theme.css").is_file());

    let theirs = "/**\n * @name Deep Sea\n */\n:root {\n  --background: #021018;\n  --accent: #00ffd0;\n}\n";
    let body = json!({ "kind": "config", "title": "Deep Sea", "text": "", "game": "", "who": "public", "config_name": "Deep Sea.theme.css", "config": theirs });
    vic.act("/v1/posts", body).unwrap();
    s.click("Community");
    s.tab("Themes");
    s.click("Everyone");
    s.click("Look for new posts");
    s.click("Use Deep Sea");
    s.until("their theme", |_| look().pal.accent == accent("#00ffd0"));
    assert!(std::fs::read_to_string(folder.join("Deep Sea/theme.css")).unwrap().contains("@author vic"));
    s.click("Take Deep Sea off");
    s.until("no theme of my own", |_| look().pal.accent == built_in("trans").pal.accent);

    s.click("Settings");
    s.tab("Themes");
    s.click("Mine");
    s.click_a(Role::Switch, "Neon Night");
    s.until("my own theme again", |_| look().pal.accent == accent("#20c0ff"));
    s.click("Presets");
    s.field("Name of the preset", "Evening");
    s.click("Save");
    s.sees("In use");
    s.click("Mine");
    s.click_a(Role::Switch, "Neon Night");
    s.until("the built-in theme", |_| look().pal.accent == built_in("trans").pal.accent);
    s.click("Presets");
    s.click("Use Evening");
    s.until("the whole look from the preset", |_| look().pal.accent == accent("#20c0ff"));
    assert_eq!(uma.get::<Page>("/v1/feed?from=me").unwrap().posts.len(), 1);
}

#[test]
#[ignore = "needs the account server running at MIMICLIP_TEST_SERVER and a test profile"]
fn posts_wait_for_the_game_and_go_up_smaller() {
    let open = Client::new(&std::env::var("MIMICLIP_TEST_SERVER").unwrap());
    let session = open.join("uma", &"ef".repeat(32)).unwrap();
    session.store().unwrap();
    let uma = session.client();
    let said = |s: &mut Screen, what: &str| s.until(what, |s| s.app.toasts.iter().any(|t| t.text.contains(what)));
    let mine = || uma.get::<Page>("/v1/feed?from=me").unwrap().posts;
    let on_disk = crate::config::data_dir().join("waiting-posts.json");
    let clip = |s: &mut Screen, name: &str| {
        s.until("the clips", |s| s.app.lib.clips.iter().filter(|c| c.meta.probe.is_some()).count() == 3);
        s.app.lib.clips.iter().find(|c| c.title() == name).unwrap().clone()
    };

    let mut s = Screen::open();
    s.click("Community");
    let plain = clip(&mut s, "Plain");
    s.app.games.pretend(Some("Celeste"));
    s.app.share_clip(&plain);
    s.sees("Wait until Celeste is closed");
    s.sees("It goes as it is");
    s.field("Description", "while playing");
    s.click("Post");
    said(&mut s, "It goes up once Celeste is closed");
    s.sees("Plain · Goes up once Celeste is closed");
    assert!(mine().is_empty() && on_disk.is_file() && !s.app.community.is_posting());
    assert!(s.app.waits_to_be_posted(&plain.path), "clean-up has to leave it alone");
    s.click("Take it back");
    s.sees("Post something");
    s.until("the words again", |s| s.app.community.sharing.is_some() && s.find("while playing").is_some());
    assert!(!on_disk.is_file(), "nothing waits any more");
    s.click("Post");
    s.sees("Plain · Goes up once Celeste is closed");
    drop(s);

    let mut s = Screen::open();
    s.app.games.pretend(Some("Celeste"));
    s.click("Community");
    s.sees("Plain · Goes up once Celeste is closed");
    s.run(30);
    s.app.games.pretend(None);
    s.sees("Plain · Goes up in a moment");
    assert!(mine().is_empty());
    let patiently = |s: &mut Screen, posts: usize| {
        let since = Instant::now();
        while mine().len() < posts && since.elapsed() < Duration::from_secs(60) {
            s.run(20);
        }
        since.elapsed()
    };
    assert!(patiently(&mut s, 1) > Duration::from_secs(18), "the next game might be starting");
    assert_eq!((mine().len(), mine()[0].text.as_str()), (1, "while playing"));
    said(&mut s, "Posted: Plain");
    s.gone("Take it back");
    assert!(!on_disk.is_file() && s.texts.is_empty(), "the clipboard is left alone");

    let noisy = clip(&mut s, "Noisy");
    s.app.games.pretend(Some("Celeste"));
    s.app.share_clip(&noisy);
    s.sees("so a smaller copy of about");
    s.click("Post");
    s.sees("Noisy · Goes up once Celeste is closed");
    s.click("Post it now");
    patiently(&mut s, 2);
    let sent = mine().into_iter().find(|p| p.title == "Noisy").unwrap().file.unwrap();
    assert!(noisy.size > 8_000_000 && sent.size < noisy.size * 3 / 4, "{} became {}", noisy.size, sent.size);
    assert!((sent.secs - 4.0).abs() < 0.3 && (sent.width, sent.height) == (1280, 720));
    assert_eq!(std::fs::metadata(&noisy.path).unwrap().len(), noisy.size, "their own file stays as it is");
    s.app.share_clip(&plain);
    s.click("Wait until Celeste is closed");
    s.click("Post");
    s.until_told("the third post, right away", || mine().len() == 3);

    let url = format!("https://discord.com/api/webhooks/1234567890/{}", "a".repeat(68));
    s.app.cfg.post.channels = vec![crate::config::DiscordChannel { name: "clips".into(), url, ..Default::default() }];
    s.app.cfg.post.waits = true;
    s.app.view = View::Library;
    s.app.open_post(&plain);
    s.sees("Wait until Celeste is closed");
    s.click("Post");
    s.sees("1 clip goes to Discord once Celeste is closed");
    assert!(s.app.posts.waits(&plain.path) && crate::config::data_dir().join("waiting-discord.json").is_file());
    s.click("Don't post");
    s.gone("Don't post");
    assert!(!s.app.posts.has_kept());

    s.app.view = View::Settings;
    s.app.settings_page = SettingsPage::Account;
    s.reach("Smallest");
    s.sees("About 0.6 MB for each second");
    s.reach("As recorded");
    s.sees("The best picture, and the longest wait.");
    assert!(s.app.cfg.account.post_mbps == 0 && super::share::copy_reason(&noisy, s.app.fit()).is_none());
    s.reach("Wait until my game is closed before posts go up");
    s.app.share_clip(&plain);
    s.run(6);
    assert!(!s.app.cfg.account.post_waits && s.app.community.sharing.is_some());
    s.click("Post");
    s.until_told("a post while playing", || mine().len() == 4);
}

use super::*;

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
    s.reach("Create account");
    s.sees("That invite code doesn't work.");
    s.field("Invite code", " ");
    s.reach("Create account");
    s.until("being signed in", |s| s.app.client().is_some());
}

#[test]
#[ignore = "needs the account server running at MIMICLIP_TEST_SERVER and a test profile"]
fn a_new_person_signs_up_and_sends_clips() {
    let open = Client::new(&std::env::var("MIMICLIP_TEST_SERVER").unwrap());
    let vic = open.join("vic", &"ef".repeat(32)).unwrap().client();
    let v = vic.get::<Me>("/v1/me").unwrap();
    let words = ["made up for this test 1", "something else entirely 2"];

    let mut s = Screen::open();
    s.click("Sign in to Community");
    s.click("Create an account");
    s.sees("What happens to your password");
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
    s.run(10);
    if s.app.accounts.wants_page() {
        s.click("I've kept them");
    }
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
    s.until_told("the post", || wren.get::<Page>("/v1/feed?from=me").unwrap().posts.len() == 1);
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
    s.until_told("the edited post", || wren.get::<Page>("/v1/feed?from=me").unwrap().posts.len() == 2);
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
    let (was, now) = (plain.span().unwrap(), made.span().unwrap());
    assert!((now.0 - was.0).abs() < 0.01 && (now.1 - now.0 - secs).abs() < 0.2, "it still shows the same moment: {was:?} {now:?}");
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
    s.until_told("the clip in the chat", || vic.get::<History>(&chat).unwrap().messages.iter().any(|m| m.file.is_some()));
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

fn say_code(secret: &str) -> String {
    let code = std::path::PathBuf::from(std::env::var("MIMICLIP_TEST_ADMIN").unwrap()).with_file_name("src").join("crypto.js");
    let asked = format!(
        "const {{ totp }} = await import('file:///{}'); const abc = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567'; let bits = ''; \
         for (const c of '{secret}') bits += abc.indexOf(c).toString(2).padStart(5, '0'); \
         console.log(totp(bits.match(/.{{8}}/g).map((b) => parseInt(b, 2).toString(16).padStart(2, '0')).join(''), Math.floor(Date.now() / 30000)));",
        code.to_str().unwrap().replace('\\', "/")
    );
    let out = crate::process::command("node").args(["--input-type=module", "-e", &asked]).output().unwrap();
    let said = String::from_utf8_lossy(&out.stdout).trim().to_string();
    assert_eq!(said.len(), 6, "{}", String::from_utf8_lossy(&out.stderr));
    said
}

#[test]
#[ignore = "needs the account server running at MIMICLIP_TEST_SERVER with two accounts for each PC, and a test profile"]
fn accounts_are_switched_saved_and_found_again() {
    let words = ["made up for this test 1", "something else entirely 2"];
    let mut s = Screen::open();
    let join = |s: &mut Screen, name: &str| {
        s.click("Create an account");
        s.field("Username", name);
        s.field("Password", words[0]);
        s.field("Same again", words[0]);
        s.reach("Month");
        s.click("April");
        s.field("Year", "1999");
        s.reach("I agree to the");
        s.reach("Create account");
    };
    let codes = |s: &mut Screen| -> Vec<String> {
        s.sees("Keep these recovery codes somewhere safe");
        let shown = s.seen.iter().find(|(l, _, _)| l.lines().count() == 10 && l.len() == 199).expect("ten codes").0.clone();
        s.click("I've kept them");
        shown.lines().map(str::to_string).collect()
    };
    let is = |s: &mut Screen, name: &str| s.until(name, |s| s.app.account().is_some_and(|a| a.name == name) && !s.app.accounts.busy());
    let menu = |s: &mut Screen, name: &str, what: &str| {
        s.click(&format!("{name}'s picture"));
        s.click(what);
    };

    s.click("Sign in to Community");
    join(&mut s, "wren");
    is(&mut s, "wren");
    let first = codes(&mut s);
    menu(&mut s, "wren", "Sign out");
    s.until("being signed out", |s| s.app.account().is_none());

    s.click("Forgot your password?");
    s.field("Username", "wren");
    s.click("Use a recovery code");
    s.field("Recovery code", "AAAA-BBBB-CCCC-DDDD");
    s.field("New password", words[1]);
    s.field("Same again", words[1]);
    s.click("Set new password");
    s.sees("That recovery code isn't right, or it was already used.");
    s.field("Recovery code", &first[3].to_lowercase());
    s.click("Save my password on this computer");
    s.sees("Anyone who uses your");
    s.click("Set new password");
    is(&mut s, "wren");
    s.until("nine codes left", |s| s.app.accounts.me.as_ref().is_some_and(|m| m.recovery_left == 9 && m.pc == Some(true)));

    menu(&mut s, "wren", "Add another account");
    s.click("Cancel");
    menu(&mut s, "wren", "Add another account");
    join(&mut s, "robin");
    is(&mut s, "robin");
    codes(&mut s);
    menu(&mut s, "robin", "Add another account");
    assert!(!s.app.accounts.wants_page(), "two is all there's room for");
    menu(&mut s, "robin", "Switch to wren");
    is(&mut s, "wren");
    menu(&mut s, "wren", "Sign out");
    s.until("being signed out", |s| s.app.account().is_none());
    s.sees("On this computer");
    s.click("Sign in");
    is(&mut s, "wren");

    s.app.view = View::Settings;
    s.app.settings_page = SettingsPage::Account;
    s.sees("Your password is saved on this computer.");
    s.sees("also signed in");
    s.reach("Turn on");
    s.field("Password", words[1]);
    s.click("Next");
    s.sees("Scan this with your authenticator app");
    let is_secret = |l: &str| l.len() == 32 && l.bytes().all(|b| b.is_ascii_uppercase() || (b'2'..=b'7').contains(&b));
    let secret = s.seen.iter().find(|(l, _, _)| is_secret(l)).expect("the key").0.clone();
    s.field("Code", &say_code(&secret));
    s.reach("Turn on");
    s.until("two-step sign-in", |s| s.app.accounts.me.as_ref().is_some_and(|m| m.two_factor && m.recovery_left == 9));
    s.app.view = View::Community;
    menu(&mut s, "wren", "Sign out");
    s.until("being signed out", |s| s.app.account().is_none());
    s.click("Sign in");
    s.sees("Enter the code from your authenticator app.");
    s.field("Two-step code", &first[4]);
    s.click("Sign in");
    is(&mut s, "wren");

    menu(&mut s, "wren", "Sign out");
    s.until("being signed out", |s| s.app.account().is_none());
    s.click("Forget password");
    s.gone("Forget password");
    join(&mut s, "jay");
    s.sees("You can make 2 accounts on one PC, and this one already has that many.");
    s.click("Back to sign in");
    s.click("Continue");
    is(&mut s, "robin");
    s.sees("Posts");
    let left = Shelf::load();
    assert!(left.others.is_empty() && left.kept.is_empty(), "nothing is left of what was forgotten");
}

#[test]
#[ignore = "needs the account server running at MIMICLIP_TEST_SERVER with two accounts for each PC, and a test profile"]
fn accounts_from_the_website_work_here() {
    let word = "made up for this test 1";
    let server = std::env::var("MIMICLIP_TEST_SERVER").unwrap();
    let open = Client::new(&server);
    for name in ["wren", "robin", "jay"] {
        let body = json!({ "name": name, "key": account::password_key(name, word), "born": "1999-04" });
        let ask = open.at("POST", "/join", 30).header("Origin", server.clone()).json(body.to_string());
        assert_eq!(account::recovery(&open.hear(ask, None).unwrap()).len(), 10);
    }
    let mut s = Screen::open();
    let enter = |s: &mut Screen, name: &str| {
        s.field("Username", name);
        s.field("Password", word);
        s.click("Sign in");
    };
    let is = |s: &mut Screen, name: &str| s.until(name, |s| s.app.account().is_some_and(|a| a.name == name) && !s.app.accounts.busy());
    let menu = |s: &mut Screen, name: &str, what: &str| {
        s.click(&format!("{name}'s picture"));
        s.click(what);
    };
    s.click("Sign in to Community");
    enter(&mut s, "Wren");
    is(&mut s, "wren");
    s.until("this PC to count", |s| s.app.accounts.me.as_ref().is_some_and(|m| m.recovery_left == 10 && m.pc == Some(true)));
    menu(&mut s, "wren", "Add another account");
    enter(&mut s, "robin");
    is(&mut s, "robin");
    menu(&mut s, "robin", "Sign out");
    s.until("being signed out", |s| s.app.account().is_none());
    enter(&mut s, "jay");
    s.sees("You can make 2 accounts on one PC, and this one already has that many. Sign in to one of them instead.");
    assert!(s.app.account().is_none());
}

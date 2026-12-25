use super::*;

#[test]
#[ignore = "needs the account server running at MIMICLIP_TEST_SERVER and a test profile"]
fn the_team_handles_reports_and_people() {
    let open = Client::new(&std::env::var("MIMICLIP_TEST_SERVER").unwrap());
    let key = "ef".repeat(32);
    let word = "purple monkey dishwasher";
    let session = open.join("anna", &account::password_key("anna", word)).unwrap();
    session.store().unwrap();
    admin(&["role", "1", "owner"]);
    let [ben, cara, dan] = ["ben", "cara", "dan"].map(|n| open.join(n, &key).unwrap().client());
    let (b, c) = (ben.get::<Me>("/v1/me").unwrap(), cara.get::<Me>("/v1/me").unwrap());
    cara.act("/v1/friends/ask", json!({ "key": b.key })).unwrap();
    ben.act("/v1/friends/accept", json!({ "key": c.key })).unwrap();
    let dir = crate::desktop::profile().unwrap();
    let png = dir.join("rude.png");
    image::RgbaImage::from_pixel(640, 360, image::Rgba([200, 60, 90, 255])).save(&png).unwrap();
    let up = |what: &str| ben.upload(what, &png, &AtomicBool::new(false), &AtomicU64::new(0)).unwrap();
    let post = |body: Json| ben.act("/v1/posts", body).unwrap()["id"].as_str().unwrap().to_string();
    let bad =
        post(json!({ "kind": "shot", "title": "Free skins", "text": "at https://scam.example/x", "who": "public", "file": up("shot") }));
    let fine = post(json!({ "kind": "config", "title": "My config", "who": "public", "config_name": "a.cfg", "config": "sens 2" }));
    let send = |text: &str| ben.act("/v1/chat/send", json!({ "to": c.key, "text": text })).unwrap();
    send("hello");
    ben.act("/v1/chat/send", json!({ "to": c.key, "text": "I know where you live", "file": up("shot") })).unwrap();
    let chat = social::address("/v1/chat", &[("with", &b.key)]);
    let texts = || -> Vec<String> { cara.get::<History>(&chat).unwrap().messages.iter().map(|m| m.text.clone()).collect() };
    let n = cara.get::<History>(&chat).unwrap().messages.iter().map(|m| m.n).max().unwrap();
    let report = |who: &Client, kind: &str, target: &str, reason: &str| {
        who.act("/v1/report", json!({ "kind": kind, "target": target, "reason": reason, "text": "please look" })).unwrap();
    };
    report(&cara, "post", &bad, "scam");
    report(&dan, "post", &bad, "scam");
    report(&dan, "post", &fine, "other");
    let said = |s: &mut Screen, what: &str| s.until(what, |s| s.app.toasts.iter().any(|t| t.text.contains(what)));
    let told = |who: &Client| -> Vec<String> { who.get::<Waiting>("/v1/news").unwrap().notices.into_iter().map(|n| n.text).collect() };
    let hold = |who: &Client| who.get::<Me>("/v1/me").unwrap().on_hold().cloned();

    let mut s = Screen::open();
    s.click("Community");
    s.until("two reports waiting", |s| s.app.community_count() == 2);
    report(&cara, "message", &n.to_string(), "threat");
    said(&mut s, "New report about a message: threats or bullying");
    s.tab("Moderation");
    s.until("the serious one on top", |s| {
        s.find("Message from ben").is_some_and(|m| s.find("Post by ben: Free skins").is_some_and(|p| m.top() < p.top()))
    });
    s.click("Message from ben");
    s.sees("I know where you live");
    s.sees("From a private chat. You only see the reported message and up to five before it.");
    s.sees("please look");
    assert!(s.find("This picture isn't available any more.").is_none());
    s.reach("Show the picture");
    let looked = |s: &Screen| s.app.community.staff.looked_at();
    s.until("the picture on this computer", |s| looked(s).len() == 1 && looked(s)[0].is_file());
    let kept = looked(&s);
    s.tab("Friends");
    s.until("the picture to be put away", |s| looked(s).is_empty() && !kept[0].is_file());
    s.tab("Moderation");
    s.reach("Show the picture");
    s.until("the picture again", |s| looked(s).len() == 1);
    s.click("Remove message");
    s.sees("Remove this message?");
    s.sees("Threats, bullying and stalking aren't allowed here.");
    s.click("Remove it");
    said(&mut s, "Removed");
    assert_eq!(texts(), ["hello"]);
    assert!(
        told(&ben).iter().any(|t| t.contains("One of your messages was removed: Threats, bullying and stalking aren't allowed here. If"))
    );
    assert!(told(&cara).iter().any(|t| t.contains("We looked at it: It broke the rules, so we did something about it.")));
    s.until("two reports left", |s| s.app.community_count() == 2);
    s.sees("What was decided");
    s.sees("Not in the chat any more");
    assert!(s.find("Nothing wrong").is_none() && s.find("Remove message").is_none(), "it's done");

    s.click("Post by ben: Free skins");
    s.sees("2 reports");
    s.sees("Free skins");
    s.until("the first picture to be gone from this computer", |_| !kept[0].is_file());
    s.click("Take it down");
    s.sees("Take this post down?");
    s.sees("Scams, spam and cheats aren't allowed here.");
    s.click("Close the report too");
    s.click("Take it down");
    said(&mut s, "Taken down");
    s.sees("Taken down");
    assert!(open_posts(&dan, &b.key).iter().all(|p| p != &bad));
    s.click("Put it back up");
    s.sees("Put this post back up?");
    s.click("Close the report too");
    s.click("Put it back up");
    said(&mut s, "It's back up");
    assert!(open_posts(&dan, &b.key).contains(&bad));
    s.click("Warn");
    s.sees("Warn ben?");
    s.click("Close the report too");
    s.gone("The people who reported it read this:");
    s.click("Cancel");
    s.gone("Warn ben?");
    s.click("Suspend");
    s.sees("Suspend ben?");
    s.click("3 days");
    s.click("Suspend them");
    said(&mut s, "Suspended");
    let left = hold(&ben).unwrap().until - jiff::Timestamp::now().as_second();
    assert!((3 * 86400 - 60..=3 * 86400).contains(&left), "{left}");
    s.until("one report left", |s| s.app.community_count() == 1);
    s.click("Post by ben: My config");
    s.sees("a.cfg");
    s.sees("sens 2");
    s.click("Nothing wrong");
    s.sees("The report is closed and nothing changes.");
    s.click("Close the report");
    said(&mut s, "Report closed");
    s.until("nothing left", |s| s.app.community_count() == 0);
    s.sees("Nothing is waiting. New reports show up here.");
    s.click("Closed");
    s.sees("ben's");
    s.until("all three in the list", |s| s.app.community.staff.listed() == 3);

    ben.act("/v1/appeal", json!({ "text": "My brother did it" })).unwrap();
    said(&mut s, "Someone appealed a decision");
    s.click("Appeals");
    s.sees("My brother did it");
    s.sees("Suspended until");
    s.field("Your answer. They get to read it.", "Fine, but look after your account.");
    s.click("Answer and end the suspension");
    said(&mut s, "Answered");
    assert!(hold(&ben).is_none() && told(&ben).iter().any(|t| t.ends_with("Fine, but look after your account.")));
    s.sees("Nobody is waiting for an answer.");

    s.click("Server");
    s.sees("Accounts");
    s.click("People");
    s.click("ben's profile");
    s.sees("Account 2");
    s.sees("4 reports about them");
    s.sees("WHAT THE TEAM DID");
    s.sees("Suspended them for 3 days");
    s.click("More ways to act");
    s.click("Clear their profile…");
    s.sees("Clear ben's profile?");
    s.click("About me, status and pronouns");
    s.field("Say what was wrong", "It was rude.");
    s.click("Clear it");
    said(&mut s, "Cleared");
    s.sees("Cleared parts of their profile (text)");
    s.reach("Post: Free skins");
    s.sees("at ");
    s.click("Take it down");
    s.sees("Take this post down?");
    s.field("Say what was wrong", "A scam.");
    s.click("Take it down");
    said(&mut s, "Taken down");
    assert!(!open_posts(&dan, &b.key).contains(&bad));

    s.click("Team");
    s.sees("Protect your own account");
    s.field("Their user ID", "3");
    s.click("Add a moderator");
    s.sees("Make cara a moderator?");
    say_password(&mut s, "not this one");
    s.click("Make them a moderator");
    s.until("the wrong password", |s| s.app.toasts.iter().any(|t| t.text.to_lowercase().contains("password")));
    assert_eq!(cara.get::<Me>("/v1/me").unwrap().role, Rank::Member);
    say_password(&mut s, word);
    s.click("Make them a moderator");
    said(&mut s, "They're a moderator now");
    assert_eq!(cara.get::<Me>("/v1/me").unwrap().role, Rank::Moderator);
    s.sees("No two-step sign-in");
    s.reach("Answer appeals and end suspensions");
    s.reach("Moderators need two-step sign-in");
    s.reach("Save changes");
    said(&mut s, "Saved");
    s.gone("Save changes");
    let may = cara.get::<Overview>("/v1/staff").unwrap().may;
    assert!(may.appeals && may.posts && !may.team && may.days == 30);

    s.click("History");
    s.sees("Made them a moderator");
    s.sees("Everything the team decided, newest first.");
    s.reach("See the report");
    s.sees("What was reported");

    s.app.cfg.account.moderation = false;
    s.until("no Moderation page", |s| s.nearest(|l, _, role| l == "Moderation" && role == Role::Tab).is_none());
    assert_eq!(s.app.community.tab, FirstPage::Posts);
    s.app.cfg.account.moderation = true;
    s.tab("Moderation");
    admin(&["role", "1", "member"]);
    s.app.refresh_account(true);
    s.until("nothing for the team any more", |s| s.nearest(|l, _, role| l == "Moderation" && role == Role::Tab).is_none());
}

fn open_posts(who: &Client, by: &str) -> Vec<String> {
    who.get::<Page>(&social::address("/v1/feed", &[("from", by)])).unwrap().posts.into_iter().map(|p| p.id).collect()
}

#[test]
#[ignore = "needs the account server running at MIMICLIP_TEST_SERVER and a test profile"]
fn a_moderator_only_gets_what_the_owner_allows() {
    let open = Client::new(&std::env::var("MIMICLIP_TEST_SERVER").unwrap());
    let key = "ef".repeat(32);
    let [anna, ben, dan] = ["anna", "ben", "dan"].map(|n| open.join(n, &key).unwrap().client());
    let session = open.join("cara", &key).unwrap();
    session.store().unwrap();
    admin(&["role", "1", "owner"]);
    admin(&["role", "4", "moderator"]);
    let [a, b] = [&anna, &ben].map(|c| c.get::<Me>("/v1/me").unwrap());
    let cara = session.client().get::<Me>("/v1/me").unwrap();
    let body = json!({ "kind": "config", "title": "Aim pack", "who": "public", "config_name": "a.cfg", "config": "sens 2" });
    let post = ben.act("/v1/posts", body).unwrap()["id"].as_str().unwrap().to_string();
    let report = |who: &Client, kind: &str, target: &str, reason: &str| {
        who.act("/v1/report", json!({ "kind": kind, "target": target, "reason": reason, "text": "" })).unwrap();
    };
    report(&dan, "person", &a.key, "threat");
    report(&dan, "person", &b.key, "fake");
    let said = |s: &mut Screen, what: &str| s.until(what, |s| s.app.toasts.iter().any(|t| t.text.contains(what)));
    let choose = |body: Json| anna.act("/v1/staff/team", body).unwrap();

    let mut s = Screen::open();
    s.click("Community");
    s.tab("Moderation");
    s.sees("Turn on two-step sign-in first");
    assert_eq!(s.app.community_count(), 0);
    s.click("Open account settings");
    s.sees("Two-step sign-in");
    s.sees("Show the Moderation page");
    s.click("Community");
    s.sees("Turn on two-step sign-in first");
    choose(json!({ "two_step": 0, "days": 5 }));
    s.click("ben's profile");
    s.sees("Pretending to be someone");
    assert!(s.find("anna's profile").is_none() && s.app.community_count() == 1, "reports about the team aren't for moderators");
    for hidden in ["Appeals", "Team"] {
        assert!(s.find(hidden).is_none(), "{hidden}");
    }
    s.click("Suspend");
    s.sees("1 day");
    s.sees("3 days");
    assert!(s.find("7 days").is_none() && s.find("For good").is_none());
    s.click("Cancel");
    s.gone("Suspend ben?");
    s.click("More ways to act");
    s.sees("Clear their profile…");
    assert!(s.find("Delete their account…").is_none() && s.find("Make them a moderator…").is_none());
    s.key(egui::Key::Escape, egui::Modifiers::NONE);
    s.click("People");
    s.sees("Most reported");
    assert!(s.find("Newest").is_none());
    s.field("User ID or name", "1");
    s.enter();
    s.click("anna's profile");
    s.sees("They're on the team, so you can't decide anything about them.");
    assert!(s.find("Warn").is_none());
    s.click("‹  Everyone");
    s.field("User ID or name", "nobody at all");
    s.click("Find");
    s.sees("Nobody found.");

    s.tab("Posts");
    s.click("Everyone");
    s.click("Post: Aim pack");
    s.click("Moderate");
    s.click("Take this post down…");
    s.sees("Take this post down?");
    s.field("Say what was wrong", "It's a cheat.");
    s.click("Take it down");
    said(&mut s, "Taken down");
    s.until_told("the post to be gone", || dan.get::<Post>(&social::address("/v1/post", &[("id", &post)])).is_err());
    s.gone("Post: Aim pack");
    s.app.open_person(&b.key);
    s.click("More");
    s.click("Moderate…");
    s.sees("Account 2");
    s.sees("Took a post down");
    s.sees("By cara");

    choose(json!({ "posts": 0, "profiles": 0, "days": 0 }));
    s.click("Look again");
    s.gone("Suspend");
    s.sees("Warn");
    assert!(s.find("More ways to act").is_none());
    s.click("Warn");
    s.field("Say what was wrong", "Last warning.");
    s.click("Send the warning");
    said(&mut s, "Warned");
    s.sees("Last warning.");
    let usual = s.size;
    for wide in [640.0, 720.0, 800.0, 980.0, 1130.0, 1320.0] {
        s.size.x = wide;
        s.run(4);
        let [post, again] = ["Post", "Look again"].map(|b| s.find(b).unwrap());
        for name in ["Posts", "Friends", "Messages", "LFG", "My profile", "Moderation"] {
            let r = s.nearest(|l, _, role| l == name && role == Role::Tab).unwrap();
            assert!(!r.intersects(post) && r.right() <= wide, "the tab {name} in a window of {wide}");
        }
        for name in ["Reports", "People", "History"] {
            let r = s.find(name).unwrap();
            assert!(!r.intersects(again) && r.right() <= wide, "{name} in a window of {wide}");
        }
    }
    s.size = Vec2::new(700.0, 460.0);
    s.click("Reports");
    s.sees("What was reported");
    assert!(s.find("Closed").is_none(), "one thing at a time");
    s.click("‹  All reports");
    s.sees("Closed");
    s.gone("What was reported");
    s.click("ben's profile");
    s.sees("What was reported");
    s.size = usual;
    s.sees("Closed");
    anna.act("/v1/staff/role", json!({ "who": cara.key, "role": "member", "key": key, "code": "" })).unwrap();
    s.until("no Moderation page", |s| s.nearest(|l, _, role| l == "Moderation" && role == Role::Tab).is_none());
    s.sees("You're not a moderator any more.");
    s.app.open_person(&b.key);
    s.click("More");
    s.sees("Nickname and note…");
    assert!(s.find("Moderate…").is_none());
}

#[test]
#[ignore = "needs the account server running at MIMICLIP_TEST_SERVER and a test profile"]
fn feedback_reaches_the_owner_and_gets_an_answer() {
    let open = Client::new(&std::env::var("MIMICLIP_TEST_SERVER").unwrap());
    let key = "ef".repeat(32);
    let anna = open.join("anna", &key).unwrap();
    let ben = open.join("ben", &key).unwrap();
    admin(&["role", "1", "owner"]);
    let waiting = |who: &Saved| who.client().get::<Waiting>("/v1/news").unwrap();
    let said = |s: &mut Screen, what: &str| s.until(what, |s| s.app.toasts.iter().any(|t| t.text.contains(what)));

    let mut s = Screen::open();
    s.click("Feedback");
    s.sees("You're not signed in, so there won't be an answer.");
    s.click("An idea");
    s.field("What would you like MimiClip to do?", "A pony");
    s.sees("MimiClip 0.");
    s.click("Send");
    said(&mut s, "Your feedback is with the MimiClip team");
    s.gone("Send feedback");
    drop(s);

    ben.store().unwrap();
    let mut s = Screen::open();
    s.app.open_feedback();
    s.field("What happened, and what did you expect instead?", "It fell over");
    s.click("Add these details about MimiClip and this PC");
    s.click("Send");
    said(&mut s, "Your feedback is with the MimiClip team");
    drop(s);
    assert_eq!(waiting(&anna).staff.unwrap().feedback, 2);
    assert!(waiting(&ben).staff.is_none());

    anna.store().unwrap();
    let mut s = Screen::open();
    s.click("Community");
    s.tab("Moderation");
    s.sees("History");
    s.click("Feedback");
    for shown in ["A pony", "from someone without an account", "It fell over", "Recording"] {
        s.sees(shown);
    }
    s.field("Your answer, if you want to give one", "Fixed in the next version");
    s.click("Send answer");
    said(&mut s, "Answered");
    s.until("one left", |s| s.find("It fell over").is_none() && s.find("A pony").is_some());
    let notices = waiting(&ben).notices;
    assert_eq!(notices[0].text, "Thanks for your feedback. Here's our answer: Fixed in the next version");
    s.click("Done");
    s.sees("No new feedback.");
    s.click("Server");
    s.sees("always stay free for everything else on the server");
    s.sees("Accounts");
    s.app.cfg.feedback_button = false;
    s.app.view = View::Settings;
    s.app.settings_page = SettingsPage::About;
    s.sees("Show the Feedback button in the sidebar");
    assert!(s.find("Feedback").is_none_or(|r| r.left() > 250.0), "the button can be hidden");
}

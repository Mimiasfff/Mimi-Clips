use super::*;

#[test]
#[ignore = "needs the account server running at MIMICLIP_TEST_SERVER and a test profile"]
fn joining_a_group_connects_right_away() {
    let open = Client::new(&std::env::var("MIMICLIP_TEST_SERVER").unwrap());
    let key = "ef".repeat(32);
    let anna = open.join("anna", &key).unwrap().client();
    let session = open.join("ben", &key).unwrap();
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
    s.until_told("ben in the group", || anna.groups().unwrap()[0].members.len() == 2);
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
    let session = open.join("anna", &key).unwrap();
    session.store().unwrap();
    let anna = session.client();
    let friends: Vec<(Live, Client, String)> = ["ben", "cleo"]
        .into_iter()
        .map(|name| {
            let c = open.join(name, &key).unwrap().client();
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
    let ben = open.join("ben", &key).unwrap().client();
    let session = open.join("anna", &key).unwrap();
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
    let session = open.join(me, &key).unwrap();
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
    let session = open.join("anna", &key).unwrap();
    session.store().unwrap();
    let anna = session.client();
    let a = anna.get::<Me>("/v1/me").unwrap();
    let [ben, cleo] = ["ben", "cleo"].map(|n| open.join(n, &key).unwrap().client());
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
    s.until_told("ben reading it", || texts(&ben, &g).contains(&"hi all".to_string()));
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
    s.until_told("the new name", || read(&ben, &g).group.unwrap().name == "Movie night");
    s.click("New people can read what was written before they came");
    s.until_told("older messages for all", || read(&ben, &g).group.unwrap().older);
    s.click("Everyone can add friends and change the name and picture");
    s.until_told("only anna deciding", || !read(&ben, &g).group.unwrap().shared);
    s.click("Take back");
    s.until_told("cleo's invite to go", || asks(&cleo).is_empty());
    s.gone("Take back");
    s.click("Add friends");
    s.click("cleo");
    s.click("Add them");
    s.until_told("cleo's new invite", || asks(&cleo).len() == 1);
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
    s.until_told("the server to know it's muted", || anna.get::<Chats>("/v1/chats").unwrap().groups.unwrap()[0].muted);
    s.click("Options for ben");
    s.click("Make them the owner");
    s.click("Hand it over");
    s.until_told("ben as the owner", || read(&ben, &g).group.unwrap().owner == b.key);
    s.until("no more switches", |s| s.find("New people can read what was written before they came").is_none());
    s.click("Leave group");
    s.click("Also delete everything I sent here");
    s.click("Leave");
    said(&mut s, "You left Movie night");
    s.gone("Group Movie night");
    s.until_told("anna's messages to go", || !texts(&ben, &g).contains(&"hi all".to_string()));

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
    s.until_told("the server to know", || anna.get::<Person>("/v1/profile").unwrap().privacy.group_me == "friends");
    let made = cleo.act("/v1/chat/group", json!({ "name": "Surprise", "people": [a.key] })).unwrap();
    assert_eq!(made["added"], 1);
    said(&mut s, "cleo added you to Surprise");
    s.tab("Messages");
    s.click("Group Surprise");
    s.sees("cleo added anna");
}

#[test]
#[ignore = "needs the account server running at MIMICLIP_TEST_SERVER and a test profile"]
fn badges_and_clip_together_codes_reach_friends() {
    let open = Client::new(&std::env::var("MIMICLIP_TEST_SERVER").unwrap());
    let key = "ef".repeat(32);
    let session = open.join("anna", &key).unwrap();
    session.store().unwrap();
    let anna = session.client();
    let a = anna.get::<Me>("/v1/me").unwrap();
    let [ben, eve] = ["ben", "eve"].map(|n| open.join(n, &key).unwrap().client());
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
    s.until_told("everyone to see them", || seen(&eve).len() == 3);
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
    s.until_told("anna in ben's group", || ben.groups().unwrap()[0].members.len() == 2);
}

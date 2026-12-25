use super::*;
use crate::config::Hides;

const COVER: &str = "Hidden while you stream";
const SHOW: &str = "Show it anyway";

#[test]
#[ignore = "needs the account server running at MIMICLIP_TEST_SERVER and a test profile"]
fn nobody_is_named_while_i_stream() {
    let home = crate::desktop::profile().unwrap();
    clips::film(&home.join("MimiClip"), "Ace", "color=red:s=640x360:r=30", &[0.0; 80_000]);
    let open = Client::new(&std::env::var("MIMICLIP_TEST_SERVER").unwrap());
    let key = "ef".repeat(32);
    let session = open.join("quillwort", &key).unwrap();
    session.store().unwrap();
    let me = session.client();
    let [jay, kestrel] = ["nightjar", "kestrel9"].map(|n| open.join(n, &key).unwrap().client());
    befriend(&jay, &me);
    let [mine, theirs] = [&me, &jay].map(|c| c.get::<Me>("/v1/me").unwrap().key);
    let says = |text: &str| jay.act("/v1/chat/send", json!({ "to": mine, "text": text })).unwrap();
    says("the treasure is under the bridge");
    jay.act("/v1/chat/group", json!({ "name": "Owl Parliament", "people": [mine] })).unwrap();
    me.act("/v1/groups", json!({ "name": "Heron Squad" })).unwrap();
    let code = me.get::<serde_json::Value>("/v1/groups").unwrap()["groups"][0]["code"].as_str().expect("a code to join").to_string();
    jay.act("/v1/groups/join", json!({ "code": code })).unwrap();
    let login = dirs::home_dir().unwrap().file_name().unwrap().to_string_lossy().into_owned();

    let mut s = Screen::open();
    s.until("the clip", |s| s.app.lib.clips.iter().any(|c| c.meta.probe.is_some()));
    let clip = s.app.lib.clips[0].clone();
    s.app.lib.update_meta(&clip.path, |m| m.with = vec![theirs.clone()]);
    s.app.cfg.clips_dir = dirs::home_dir().unwrap().join("Videos");
    s.click("Community");
    s.tab("Messages");
    s.click("Chat with nightjar");
    s.sees("the treasure is under the bridge");
    let told = |s: &mut Screen, what: &str| s.until(what, |s| s.app.toasts.iter().any(|t| t.text.contains(what)));

    s.app.streamer.watch.pretend(Some("OBS"));
    s.run(1);
    told(&mut s, "OBS is open, so MimiClip hides names");
    s.app.toasts.clear();
    s.secrets = ["quillwort", "nightjar", "kestrel9", "treasure", "Owl Parliament", "Heron Squad", &code].map(String::from).into();
    s.secrets.push(format!(r"\{login}"));
    let tidy = |s: &Screen, place: &str| assert!(s.leaks.is_empty(), "{place} showed {:?}", s.leaks);
    s.sees(COVER);
    s.sees("OBS is open, and this page shows people");
    says("another secret treasure");
    s.until("the count to go up", |s| s.app.community_count() > 0);
    kestrel.act("/v1/friends/ask", json!({ "key": mine })).unwrap();
    s.until("the request", |s| s.app.community.waiting.asking == 1);
    s.run(6);
    assert!(s.app.toasts.is_empty(), "held back: {:?}", s.app.toasts.iter().map(|t| &t.text).collect::<Vec<_>>());
    tidy(&s, "the community");

    let secrets = std::mem::take(&mut s.secrets);
    s.click(SHOW);
    s.sees("another secret treasure");
    s.click("Clips");
    s.secrets = secrets.clone();
    s.click("Community");
    s.sees(COVER);
    s.click("Change streamer mode");
    s.sees("On right now, because OBS is open.");
    for page in settings::page_names() {
        s.tab(page);
        s.run(8);
        tidy(&s, page);
    }
    s.tab("Clip Together");
    s.sees("Your groups and their codes are hidden while you stream.");
    s.secrets.clear();
    s.click(SHOW);
    s.sees(&code);
    s.tab("Account");
    s.secrets = secrets.clone();
    s.sees("Your account is hidden while you stream.");
    s.sees("New messages in group chats");

    s.click("Clips");
    s.app.open_asking(&clip);
    s.sees("Your friends are hidden while you stream.");
    s.secrets.clear();
    s.click(SHOW);
    s.sees("nightjar");
    s.click("Cancel");
    s.run(3);
    s.secrets = secrets.clone();
    s.app.open_asking(&clip);
    s.sees("Your friends are hidden while you stream.");
    s.click("Cancel");
    s.app.share_file(Some(clip.path.clone()));
    s.sees("Tags are hidden while you stream.");
    s.click("Cancel");
    s.app.share_to_phone(&clip, std::net::Ipv4Addr::LOCALHOST);
    if s.app.phone.is_some() {
        s.secrets.push("http://".into());
        s.sees("The code and link are hidden while you stream.");
        s.click("Done");
        s.secrets.pop();
    }
    s.app.open_angles(std::slice::from_ref(&clip.path));
    s.click("From friends");
    s.sees("Clips from friends are hidden while you stream.");
    s.click("Cancel");
    s.sees("Names are hidden while you stream.");
    tidy(&s, "a window");
    s.click("Close");

    s.app.cfg.streamer.quiet = false;
    let answer = json!({ "key": kestrel.get::<Me>("/v1/me").unwrap().key });
    me.act("/v1/friends/accept", answer).unwrap();
    says("one more treasure");
    told(&mut s, "New message: Sent you a message");
    s.run(3);
    tidy(&s, "a message");
    s.secrets.clear();
    s.app.streamer.watch.pretend(None);
    told(&mut s, "Names, messages and codes are back");
    s.click("Community");
    s.sees("one more treasure");

    s.app.cfg.streamer.when = Hides::Always;
    s.sees(COVER);
    s.app.cfg.streamer.own = false;
    s.secrets = vec!["quillwort".into()];
    s.until("my own name in the sidebar", |s| !s.leaks.is_empty());
    s.app.streamer.watch.pretend(Some("OBS"));
    s.app.cfg.streamer.when = Hides::Never;
    s.sees("one more treasure");
}

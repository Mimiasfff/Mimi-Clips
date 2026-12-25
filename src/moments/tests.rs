use super::files::{rocket_off, rocket_on, valve_config, valve_folder};
use super::league::Lol;
use super::rocket::Car;
use super::valve::{Cs, Dota};
use super::*;
use serde_json::json;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{Receiver, channel};

const TOKEN: &str = "0123456789abcdef0123456789abcdef";

struct Folder(std::path::PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let dir = std::env::temp_dir().join(format!("mimiclip-moments-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Folder(dir)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn cs(phase: &str, round: &str, kills: [i64; 3], deaths: i64, weapon: (&str, &str)) -> Value {
    json!({
        "provider": { "name": "Counter-Strike: Global Offensive", "appid": 730, "steamid": "me" },
        "map": { "mode": "competitive", "name": "de_mirage", "phase": phase, "round": 3, "team_ct": { "score": 13 }, "team_t": { "score": 7 } },
        "round": { "phase": round, "win_team": if round == "over" { "CT" } else { "" } },
        "player": {
            "steamid": "me", "name": "x", "team": "CT", "activity": "playing",
            "state": { "health": 100, "round_kills": kills[1], "round_killhs": kills[2] },
            "weapons": { "weapon_0": { "name": weapon.0, "type": weapon.1, "state": "active" }, "weapon_1": { "name": "weapon_knife", "type": "Knife", "state": "holstered" } },
            "match_stats": { "kills": kills[0], "assists": 0, "deaths": deaths, "mvps": 0, "score": 0 }
        },
        "auth": { "token": TOKEN }
    })
}

const RIFLE: (&str, &str) = ("weapon_ak47", "Rifle");

#[test]
fn counter_strike_kills_add_up_to_an_ace_and_a_win() {
    let mut g = Cs::default();
    assert!(g.next(&cs("live", "live", [7, 2, 1], 3, RIFLE), false).is_empty(), "joining halfway isn't a moment");
    assert_eq!(g.next(&cs("live", "live", [8, 3, 1], 3, RIFLE), false), ["kill", "triple"]);
    assert!(g.next(&cs("live", "live", [8, 3, 1], 3, RIFLE), false).is_empty(), "the same news twice is one moment");
    assert_eq!(g.next(&cs("live", "live", [9, 4, 2], 3, ("weapon_knife_karambit", "Knife")), false), ["kill", "quad", "headshot", "knife"]);
    assert_eq!(g.next(&cs("live", "over", [10, 5, 2], 3, ("weapon_taser", "")), false), ["kill", "ace", "zeus", "round"]);
    assert!(g.next(&cs("live", "freezetime", [10, 0, 0], 3, RIFLE), false).is_empty());
    assert_eq!(g.next(&cs("live", "live", [10, 0, 0], 4, RIFLE), false), ["death"]);
    assert_eq!(g.next(&cs("gameover", "over", [10, 0, 0], 4, RIFLE), false), ["round", "match"]);
    assert!(g.next(&json!({ "provider": { "appid": 730, "steamid": "me" }, "player": { "steamid": "me" } }), false).is_empty());
}

#[test]
fn counter_strike_ignores_teammates_warm_up_and_deathmatch_streaks() {
    let mut g = Cs::default();
    g.next(&cs("live", "live", [1, 1, 0], 0, RIFLE), false);
    let mut friend = cs("live", "live", [20, 4, 4], 9, RIFLE);
    friend["player"]["steamid"] = json!("friend");
    assert!(g.next(&friend, false).is_empty(), "watching a teammate after dying");
    assert!(g.next(&cs("live", "live", [1, 1, 0], 0, RIFLE), false).is_empty());

    let mut g = Cs::default();
    g.next(&cs("warmup", "live", [0, 0, 0], 0, RIFLE), false);
    assert!(g.next(&cs("warmup", "live", [2, 2, 0], 0, RIFLE), false).is_empty());
    assert_eq!(g.next(&cs("warmup", "live", [3, 3, 0], 0, RIFLE), true), ["kill", "triple"]);

    let mut g = Cs::default();
    let deathmatch = |kills| {
        let mut v = cs("live", "live", [kills, kills, 0], 0, RIFLE);
        v["map"]["mode"] = json!("deathmatch");
        v
    };
    g.next(&deathmatch(4), false);
    assert_eq!(g.next(&deathmatch(5), false), ["kill"], "deathmatch has no rounds, so no aces");
}

fn dota(time: i64, kills: i64, deaths: i64, streak: i64, winner: &str, events: Value) -> Value {
    json!({
        "provider": { "name": "Dota 2", "appid": 570 },
        "map": { "name": "start", "matchid": "77", "game_time": time, "game_state": "DOTA_GAMERULES_STATE_GAME_IN_PROGRESS", "win_team": winner },
        "player": { "steamid": "1", "activity": "playing", "kills": kills, "deaths": deaths, "assists": 0, "kill_streak": streak, "team_name": "radiant" },
        "events": events
    })
}

#[test]
fn dota_kills_chain_only_when_they_are_quick() {
    let mut g = Dota::default();
    let old = json!([{ "game_time": 90, "event_type": "roshan_killed", "killed_by_team": "radiant" }]);
    assert!(g.next(&dota(100, 3, 0, 3, "none", old.clone())).is_empty());
    assert_eq!(g.next(&dota(110, 4, 0, 4, "none", old.clone())), ["kill"]);
    assert_eq!(g.next(&dota(125, 5, 0, 5, "none", old.clone())), ["kill", "double"]);
    assert_eq!(g.next(&dota(143, 6, 0, 6, "none", old.clone())), ["kill", "triple"]);
    assert_eq!(g.next(&dota(150, 7, 0, 7, "none", old.clone())), ["kill", "ultra"]);
    assert_eq!(g.next(&dota(151, 8, 0, 8, "none", old.clone())), ["kill", "rampage"]);
    assert_eq!(g.next(&dota(170, 9, 0, 9, "none", old)), ["kill", "godlike"], "19 seconds later starts again");
    let more = json!([
        { "game_time": 180, "event_type": "roshan_killed", "killed_by_team": "radiant" },
        { "game_time": 181, "event_type": "bounty_rune_pickup" }
    ]);
    assert_eq!(g.next(&dota(181, 9, 1, 0, "none", more.clone())), ["death", "roshan"]);
    assert!(g.next(&dota(182, 9, 1, 0, "none", more)).is_empty(), "the same event stays listed for a while");
    let theirs = json!([{ "game_time": 300, "event_type": "roshan_killed", "killed_by_team": "dire" }]);
    assert!(g.next(&dota(301, 9, 1, 0, "none", theirs)).is_empty());
    assert_eq!(g.next(&dota(400, 9, 1, 0, "radiant", json!([]))), ["match"]);
    assert!(g.next(&dota(401, 9, 1, 0, "radiant", json!([]))).is_empty());
    let watching =
        json!({ "provider": { "appid": 570 }, "map": { "matchid": "78" }, "player": { "team2": { "player0": { "kills": 4 } } } });
    assert!(g.next(&watching).is_empty(), "watching someone else's match");
}

fn lol() -> Lol {
    let mut g = Lol::default();
    let players = json!([
        { "riotId": "Riot Tuxedo#TXC1", "riotIdGameName": "Riot Tuxedo", "summonerName": "Riot Tuxedo#TXC1", "team": "ORDER" },
        { "riotId": "Friend#EUW", "riotIdGameName": "Friend", "summonerName": "Friend#EUW", "team": "ORDER" },
        { "riotId": "Riot Gene#1", "riotIdGameName": "Riot Gene", "summonerName": "Riot Gene#1", "team": "CHAOS" }
    ]);
    g.meet("Riot Tuxedo#TXC1", &players);
    g
}

#[test]
fn league_events_count_for_you_and_your_team() {
    let mut g = lol();
    let mut all = vec![json!({ "EventID": 0, "EventName": "GameStart" })];
    assert!(g.next(&json!(all)).is_empty());
    let mut step = |e: Value| {
        let mut e = e;
        e["EventID"] = json!(all.len());
        all.push(e);
        g.next(&json!(all))
    };
    let kill = json!({ "EventName": "ChampionKill", "KillerName": "Riot Tuxedo", "VictimName": "Riot Gene", "Assisters": [] });
    assert_eq!(step(kill), ["kill"]);
    assert_eq!(step(json!({ "EventName": "FirstBlood", "Recipient": "Riot Tuxedo" })), ["first"]);
    let helped = json!({ "EventName": "ChampionKill", "KillerName": "Friend", "VictimName": "Riot Gene", "Assisters": ["Riot Tuxedo"] });
    assert_eq!(step(helped), ["assist"]);
    assert_eq!(
        step(json!({ "EventName": "ChampionKill", "KillerName": "Riot Gene", "VictimName": "Riot Tuxedo", "Assisters": [] })),
        ["death"]
    );
    assert_eq!(step(json!({ "EventName": "Multikill", "KillerName": "Riot Tuxedo", "KillStreak": 5 })), ["penta"]);
    assert!(step(json!({ "EventName": "Multikill", "KillerName": "Riot Gene", "KillStreak": 5 })).is_empty());
    assert_eq!(step(json!({ "EventName": "Ace", "Acer": "Friend", "AcingTeam": "ORDER" })), ["ace"]);
    assert!(step(json!({ "EventName": "Ace", "Acer": "Riot Gene", "AcingTeam": "CHAOS" })).is_empty());
    assert_eq!(
        step(json!({ "EventName": "DragonKill", "DragonType": "Elder", "Stolen": "True", "KillerName": "Riot Tuxedo" })),
        ["elder", "steal"]
    );
    assert_eq!(step(json!({ "EventName": "BaronKill", "Stolen": "False", "KillerName": "Friend" })), ["baron"]);
    assert!(step(json!({ "EventName": "BaronKill", "Stolen": "True", "KillerName": "Riot Gene" })).is_empty());
    assert_eq!(step(json!({ "EventName": "GameEnd", "Result": "Win" })), ["match"]);
    assert!(g.next(&json!([{ "EventID": 0, "EventName": "GameStart" }])).is_empty(), "a new match starts counting again");
}

fn state(target: &str, replay: bool) -> Value {
    json!({ "Event": "UpdateState", "Data": {
        "Players": [{ "Name": "Me", "Shortcut": 1, "TeamNum": 0 }, { "Name": "Them", "Shortcut": 2, "TeamNum": 1 }],
        "Game": { "bReplay": replay, "bHasTarget": true, "Target": { "Name": target, "Shortcut": 1, "TeamNum": if target == "Me" { 0 } else { 1 } } }
    } })
}

fn goal(scorer: &str, team: i64) -> Value {
    json!({ "Event": "GoalScored", "Data": { "Scorer": { "Name": scorer, "TeamNum": team } } })
}

fn feat(who: &str, what: &str) -> Value {
    json!({ "Event": "StatfeedEvent", "Data": { "EventName": what, "Type": "?", "MainTarget": { "Name": who, "TeamNum": 0 } } })
}

#[test]
fn rocket_league_finds_you_and_your_goals() {
    let mut car = Car::new("");
    assert!(car.next(&goal("Me", 0)).is_empty(), "nobody is known yet");
    assert!(car.next(&state("Them", true)).is_empty());
    car.next(&state("Me", false));
    assert_eq!(car.next(&goal("Me", 0)), ["goal", "team"]);
    car.next(&json!({ "Event": "GoalReplayStart", "Data": {} }));
    car.next(&state("Them", false));
    car.next(&json!({ "Event": "GoalReplayEnd", "Data": {} }));
    assert!(car.next(&goal("Them", 1)).is_empty());
    assert_eq!(car.next(&goal("Mate", 0)), ["team"]);
    assert_eq!(car.next(&feat("Me", "EpicSave")), ["epic"]);
    assert_eq!(car.next(&feat("Me", "HatTrick")), ["hat"]);
    assert!(car.next(&feat("Them", "Demolish")).is_empty());
    let end = json!({ "Event": "MatchEnded", "Data": "{\"WinnerTeamNum\":0}" });
    assert_eq!(car.next(&end), ["match"], "the details can also come as text");
    assert!(car.next(&end).is_empty());

    let mut car = Car::new("me");
    assert_eq!(car.next(&goal("Me", 1)), ["goal", "team"], "a name typed in the settings is enough");
    car.next(&json!({ "Event": "ReplayCreated", "Data": {} }));
    assert!(car.next(&goal("Me", 1)).is_empty(), "old replays don't count");
}

#[test]
fn rocket_league_spectators_are_nobody() {
    let mut car = Car::new("");
    let mut v = state("Me", false);
    v["Data"]["Players"][1]["bHasCar"] = json!(true);
    car.next(&v);
    assert!(car.next(&goal("Me", 0)).is_empty());
}

#[test]
fn every_event_has_a_setting_and_the_best_one_wins() {
    for game in [Game::Cs2, Game::Dota2, Game::RocketLeague, Game::League] {
        let mut keys: Vec<_> = game.kinds().iter().map(|k| k.key).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), game.kinds().len(), "{game:?} has a key twice");
    }
    let mut rules = GameMoments::default();
    let best = |r: &GameMoments, keys: &[&str]| pick(r, Game::Cs2, keys).map(|(a, _, k)| (a, k.key));
    assert_eq!(best(&rules, &["kill", "ace", "knife"]), Some((Act::Clip, "ace")));
    assert_eq!(best(&rules, &["kill", "headshot"]), Some((Act::Mark, "kill")));
    assert_eq!(best(&rules, &["death"]), None);
    rules.acts.insert("ace".into(), Act::Off);
    rules.acts.insert("kill".into(), Act::Clip);
    assert_eq!(best(&rules, &["kill", "ace"]), Some((Act::Clip, "kill")));
}

fn heard(rx: &Receiver<News>) -> Vec<&'static str> {
    let mut all = Vec::new();
    while let Ok(n) = rx.recv_timeout(Duration::from_millis(400)) {
        all.extend(n.keys);
    }
    all
}

fn post(port: u16, head: &str, body: &str) -> String {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let _ = write!(s, "POST / HTTP/1.1\r\nHost: 127.0.0.1\r\n{head}Content-Length: {}\r\n\r\n{body}", body.len());
    let mut out = String::new();
    match s.read_to_string(&mut out) {
        Err(e) if out.is_empty() => format!("{:?}", e.kind()),
        _ => out,
    }
}

#[test]
fn the_listener_only_believes_games_with_the_right_token() {
    let (tx, rx) = channel();
    let l = Listener::start(0, TOKEN.into(), false, move |n| tx.send(n).unwrap_or(())).unwrap();
    let send = |v: &Value| post(l.port(), "", &v.to_string());
    assert!(send(&cs("live", "live", [0, 0, 0], 0, RIFLE)).starts_with("HTTP/1.1 200"));
    assert!(send(&cs("live", "live", [1, 1, 0], 0, RIFLE)).starts_with("HTTP/1.1 200"));
    assert_eq!(heard(&rx), ["kill"]);
    let mut fake = cs("live", "live", [5, 5, 0], 0, RIFLE);
    fake["auth"]["token"] = json!("guess");
    assert!(send(&fake).starts_with("HTTP/1.1 403"));
    let good = cs("live", "live", [5, 5, 0], 0, RIFLE).to_string();
    let website = post(l.port(), "Origin: https://example.com\r\n", &good);
    assert!(!website.contains("200"), "a website can't send events: {website:?}");
    assert!(heard(&rx).is_empty());
    assert!(post(l.port(), "", "not json").starts_with("HTTP/1.1 403"));
    let mut huge = TcpStream::connect(("127.0.0.1", l.port())).unwrap();
    write!(huge, "POST / HTTP/1.1\r\nContent-Length: 99999999999\r\n\r\n").unwrap();
    let mut said = String::new();
    let _ = huge.read_to_string(&mut said);
    assert!(said.starts_with("HTTP/1.1 403"));
    assert!(heard(&rx).is_empty());
    let port = l.port();
    let stuck = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let started = Instant::now();
    drop(l);
    assert!(started.elapsed() < Duration::from_secs(3), "stopping can't hang");
    drop(stuck);
    let free = |_| {
        std::thread::sleep(Duration::from_millis(100));
        TcpListener::bind(("127.0.0.1", port)).is_ok()
    };
    assert!((0..30).any(free), "the port is free again");
}

#[test]
fn rocket_league_messages_can_arrive_in_pieces() {
    let game = TcpListener::bind("127.0.0.1:0").unwrap();
    let (tx, rx) = channel();
    let _r = Rocket::start(game.local_addr().unwrap().port(), String::new(), move |n| tx.send(n).unwrap_or(())).unwrap();
    let (mut s, _) = game.accept().unwrap();
    let all = format!("{}{}\r\n{}", state("Me", false), goal("Me", 0), feat("Me", "Save"));
    let (a, b) = all.split_at(all.len() - 40);
    s.write_all(a.as_bytes()).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    s.write_all(b.as_bytes()).unwrap();
    assert_eq!(heard(&rx), ["goal", "team", "save"]);
    s.write_all(b"}} nonsense").unwrap();
    std::thread::sleep(Duration::from_millis(100));
    s.write_all(goal("Me", 0).to_string().as_bytes()).unwrap();
    assert_eq!(heard(&rx), ["goal", "team"], "one bad message doesn't end it");
}

#[test]
fn league_is_followed_with_one_connection() {
    let web = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = web.local_addr().unwrap().port();
    let (done, asked) = channel();
    let answer = move |mut s: TcpStream| {
        let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
        let mut buf = [0u8; 4096];
        let mut polls = 0;
        while let Ok(n) = s.read(&mut buf) {
            if n == 0 {
                break;
            }
            let head = String::from_utf8_lossy(&buf[..n]).to_string();
            let body = if head.contains("/activeplayername ") {
                json!("Riot Tuxedo#TXC1")
            } else if head.contains("/playerlist ") {
                json!([{ "riotId": "Riot Tuxedo#TXC1", "riotIdGameName": "Riot Tuxedo", "team": "ORDER" }])
            } else {
                polls += 1;
                let _ = done.send(());
                let mut e = vec![json!({ "EventID": 0, "EventName": "GameStart" })];
                if polls > 1 {
                    e.push(json!({ "EventID": 1, "EventName": "Multikill", "KillerName": "Riot Tuxedo", "KillStreak": 5 }));
                }
                json!({ "Events": e })
            };
            let body = body.to_string();
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}", body.len());
        }
    };
    std::thread::spawn(move || {
        for s in web.incoming().flatten() {
            std::thread::spawn({
                let answer = answer.clone();
                move || answer(s)
            });
        }
    });
    let (tx, rx) = channel();
    let l = League::at(format!("http://127.0.0.1:{port}"), port, move |n| tx.send(n).unwrap_or(())).unwrap();
    let mut got = Vec::new();
    let end = Instant::now() + Duration::from_secs(12);
    while got.is_empty() && Instant::now() < end {
        got.extend(rx.recv_timeout(Duration::from_millis(200)).map_or_default(|n| n.keys));
    }
    assert_eq!(got, ["penta"]);
    drop(l);
    std::thread::sleep(Duration::from_millis(300));
    while asked.try_recv().is_ok() {}
    std::thread::sleep(Duration::from_millis(1500));
    assert!(asked.try_recv().is_err(), "it stops asking once it's off");
}

#[test]
fn the_config_goes_only_where_the_game_is_really_installed() {
    let dir = Folder::new("steam");
    let game = dir.0.join("steamapps/common/Counter-Strike Global Offensive");
    let cfg = game.join("game/csgo/cfg");
    std::fs::create_dir_all(&cfg).unwrap();
    let steam = [dir.0.clone()];
    assert_eq!(valve_folder(Game::Cs2, None, &steam), None, "a folder left behind by an uninstall doesn't count");
    assert_eq!(valve_folder(Game::Cs2, Some(&game), &[]), Some(cfg.clone()));
    std::fs::write(dir.0.join("steamapps/appmanifest_730.acf"), "").unwrap();
    assert_eq!(valve_folder(Game::Cs2, None, &steam), Some(cfg));
    assert_eq!(valve_folder(Game::Dota2, None, &steam), None);
    let text = valve_config(Game::Cs2, 47730, TOKEN);
    assert!(text.contains("http://127.0.0.1:47730/") && text.contains(TOKEN) && text.matches('{').count() == text.matches('}').count());
    assert!(!text.contains("allplayers") && !text.contains("position"), "only what's needed");
}

#[test]
fn connecting_and_disconnecting_leaves_nothing_behind() {
    let dir = Folder::new("sync");
    let game = dir.0.join("cs");
    let cfg = game.join("game/csgo/cfg");
    std::fs::create_dir_all(&cfg).unwrap();
    std::fs::write(cfg.join("autoexec.cfg"), "mine").unwrap();
    let mut s = MomentSettings { enabled: true, token: TOKEN.into(), ..Default::default() };
    (s.cs2.on, s.cs2.folder) = (true, Some(game));
    let done = files::sync(&s);
    assert_eq!(done.games, [(Game::Cs2, files::Placed::Ready)]);
    assert!(done.files.len() == 1 && done.files[0].is_file());
    s.files = done.files.clone();
    s.enabled = false;
    let after = files::sync(&s);
    assert!(after.games.is_empty() && after.files.is_empty() && !done.files[0].exists());
    assert_eq!(std::fs::read_to_string(cfg.join("autoexec.cfg")).unwrap(), "mine");
    let dota = dir.0.join("dota");
    let cfg_dota = dota.join("game/dota/cfg");
    std::fs::create_dir_all(&cfg_dota).unwrap();
    (s.enabled, s.cs2.on, s.dota2.on, s.dota2.folder) = (true, false, true, Some(dota));
    s.files = files::sync(&s).files;
    assert!(s.files.len() == 1 && s.files[0].is_file());
    s.dota2.on = false;
    files::sync(&s);
    assert!(cfg_dota.is_dir() && !cfg_dota.join("gamestate_integration").exists());
    s.files = vec![cfg.join("autoexec.cfg")];
    files::sync(&s);
    assert!(cfg.join("autoexec.cfg").exists(), "it only ever deletes its own file");
}

#[test]
fn rocket_leagues_settings_keep_everything_else() {
    let dir = Folder::new("ini");
    let file = dir.0.join("TAStatsAPI.ini");
    let before = "[IniVersion]\r\n0=1.0\r\nPort=5\r\n\r\n[TAGame.MatchStatsExporter_TA]\r\nPort=50000\r\nPacketSendRate=0\r\n\r\n[Other]\r\nPacketSendRate=9\r\n";
    std::fs::write(&file, before).unwrap();
    assert_eq!(rocket_on(&file).unwrap(), (50000, true));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before.replace("PacketSendRate=0", "PacketSendRate=1"));
    assert_eq!(rocket_on(&file).unwrap(), (50000, false), "already on");
    rocket_off(&file).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
    std::fs::write(&file, "[TAGame.MatchStatsExporter_TA]\nPort=0\n").unwrap();
    assert_eq!(rocket_on(&file).unwrap(), (49123, true));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "[TAGame.MatchStatsExporter_TA]\nPacketSendRate=1\nPort=49123\n");
    std::fs::write(&file, "").unwrap();
    rocket_on(&file).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "[TAGame.MatchStatsExporter_TA]\nPacketSendRate=1\n");
}

#[test]
fn each_game_says_which_match_is_on() {
    let mut g = Cs::default();
    let rounds = |n: usize| -> Value {
        (1..=n).map(|i| (i.to_string(), json!(if i % 3 == 0 { "t_win_bomb" } else { "ct_win_elimination" }))).collect()
    };
    let at = |phase: &str, won: usize| {
        let mut v = cs(phase, "live", [1, 0, 0], 0, RIFLE);
        v["map"]["round_wins"] = rounds(won);
        v
    };
    assert!(g.on().is_none());
    g.next(&at("live", 7), false);
    let first = g.on().unwrap();
    assert!(first.id.is_none(), "too early to tell it apart from other matches");
    g.next(&at("live", 8), false);
    let known = g.on().unwrap();
    assert_eq!(known.which, first.which);
    assert_eq!(known.id.as_deref().unwrap().matches("_win_").count(), 8);
    g.next(&at("live", 12), false);
    assert_eq!(g.on(), Some(known.clone()), "later rounds don't change it");
    let mut late = Cs::default();
    late.next(&at("live", 12), false);
    assert_eq!(late.on().unwrap().id, known.id, "someone who joins late gets the same one");
    g.next(&at("gameover", 13), false);
    assert_eq!(g.on(), Some(known.clone()));
    g.next(&at("warmup", 0), false);
    let again = g.on().unwrap();
    assert!(again.which != known.which && again.id.is_none(), "the same map again is a new match");
    let mut watching = at("live", 12);
    watching["player"]["steamid"] = json!("friend");
    let mut other = Cs::default();
    other.next(&watching, false);
    assert!(other.on().is_none(), "watching isn't playing");
    g.next(&json!({ "provider": { "appid": 730 } }), false);
    assert!(g.on().is_none());

    let mut g = Dota::default();
    g.next(&dota(100, 3, 0, 3, "none", json!([])));
    let first = g.on().unwrap();
    assert_eq!(first.id.as_deref(), Some("77"));
    let mut next = dota(1, 0, 0, 0, "none", json!([]));
    next["map"]["matchid"] = json!("78");
    g.next(&next);
    assert!(g.on().is_some_and(|m| m.which != first.which && m.id.as_deref() == Some("78")));
    next["map"]["matchid"] = json!("0");
    g.next(&next);
    assert!(g.on().unwrap().id.is_none(), "bots and practice have no number");
}

#[test]
fn rocket_league_says_which_match_is_on() {
    let mut car = Car::new("Me");
    let look = |id: &str| {
        let players = json!([{ "Name": "Me", "TeamNum": 0, "bHasCar": true }, { "Name": "You", "TeamNum": 1 }]);
        json!({ "Event": "UpdateState", "Data": { "MatchGuid": id, "Players": players, "Game": { "bReplay": false } } })
    };
    car.next(&json!({ "Event": "MatchCreated", "Data": { "MatchGuid": "AB12" } }));
    assert!(car.on().is_none(), "not on a team yet");
    car.next(&look("AB12"));
    let first = car.on().unwrap();
    assert_eq!(first.id.as_deref(), Some("ab12"));
    car.next(&look("CD34"));
    assert!(car.on().is_some_and(|m| m.which != first.which && m.id.as_deref() == Some("cd34")));
    car.next(&json!({ "Event": "MatchDestroyed", "Data": { "MatchGuid": "CD34" } }));
    assert!(car.on().is_none());
    car.next(&look(""));
    assert!(car.on().unwrap().id.is_none(), "offline matches have no number");
    car.next(&json!({ "Event": "ReplayCreated", "Data": {} }));
    assert!(car.on().is_none(), "watching a replay isn't playing");
}

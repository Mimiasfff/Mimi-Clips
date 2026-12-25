use crate::captions::Line;
use crate::config::{CaptionSettings, TrackKind};
use crate::hold::Hold;
use crate::library::Clip;
use crate::net::Ask;
use eframe::egui;
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

pub const ANY: &str = "auto";
pub const FROM: &str = "huggingface.co";
pub const LONGEST: f64 = 3600.0;
pub const NO_WHISPER: &str = "The FFmpeg on this PC can't understand speech. Captions need FFmpeg 8 or newer with Whisper built in.";
const SHELF: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main";
const RATE: usize = 8000;
const STEP: usize = RATE / 20;
const PAUSE: f64 = 0.7;
const SILENT: f32 = -100.0;

pub const LANGUAGES: &[(&str, &str)] = &[
    (ANY, "Find out by itself"),
    ("en", "English"),
    ("ar", "العربية"),
    ("bg", "Български"),
    ("cs", "Čeština"),
    ("da", "Dansk"),
    ("de", "Deutsch"),
    ("el", "Ελληνικά"),
    ("es", "Español"),
    ("et", "Eesti"),
    ("fi", "Suomi"),
    ("fr", "Français"),
    ("he", "עברית"),
    ("hi", "हिन्दी"),
    ("hr", "Hrvatski"),
    ("hu", "Magyar"),
    ("id", "Bahasa Indonesia"),
    ("it", "Italiano"),
    ("ja", "日本語"),
    ("ko", "한국어"),
    ("lt", "Lietuvių"),
    ("lv", "Latviešu"),
    ("nl", "Nederlands"),
    ("no", "Norsk"),
    ("pl", "Polski"),
    ("pt", "Português"),
    ("ro", "Română"),
    ("ru", "Русский"),
    ("sk", "Slovenčina"),
    ("sl", "Slovenščina"),
    ("sr", "Српски"),
    ("sv", "Svenska"),
    ("th", "ไทย"),
    ("tl", "Tagalog"),
    ("tr", "Türkçe"),
    ("uk", "Українська"),
    ("vi", "Tiếng Việt"),
    ("zh", "中文"),
];

pub fn language(code: &str) -> &'static str {
    LANGUAGES.iter().find(|(c, _)| *c == code).map_or(LANGUAGES[0].1, |(_, name)| name)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Model {
    #[default]
    Quick,
    Better,
    Best,
}

impl Model {
    pub const ALL: [Model; 3] = [Model::Quick, Model::Better, Model::Best];

    pub fn label(self) -> &'static str {
        match self {
            Model::Quick => "Quick",
            Model::Better => "Better",
            Model::Best => "Best",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Model::Quick => "The smallest one. Good with clear speech.",
            Model::Better => "Understands more, but takes longer.",
            Model::Best => "Understands the most. Slow without a good graphics card.",
        }
    }

    fn file(self) -> (&'static str, u64, &'static str) {
        match self {
            Model::Quick => ("ggml-base-q5_1.bin", 59_707_625, "422f1ae452ade6f30a004d7e5c6a43195e4433bc370bf23fac9cc591f01a8898"),
            Model::Better => ("ggml-small-q5_1.bin", 190_085_487, "ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb"),
            Model::Best => {
                ("ggml-large-v3-turbo-q5_0.bin", 574_041_195, "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2")
            }
        }
    }

    pub fn bytes(self) -> u64 {
        self.file().1
    }

    pub fn path(self) -> PathBuf {
        folder().join(self.file().0)
    }

    pub fn is_here(self) -> bool {
        std::fs::metadata(self.path()).is_ok_and(|m| m.len() == self.bytes() || cfg!(test))
    }

    pub fn delete(self) -> std::io::Result<()> {
        std::fs::remove_file(self.path())
    }
}

fn folder() -> PathBuf {
    crate::config::data_dir().join("speech")
}

static LISTENS: OnceLock<bool> = OnceLock::new();

pub fn listens() -> Option<bool> {
    LISTENS.get().copied()
}

pub fn can_listen() -> bool {
    *LISTENS.get_or_init(|| {
        let asked = crate::process::command("ffmpeg").args(["-hide_banner", "-h", "filter=whisper"]).stdin(Stdio::null()).output();
        asked.is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("vad_model"))
    })
}

struct State<T> {
    says: String,
    part: f32,
    done: Option<Result<T, String>>,
}

pub struct Work<T> {
    state: Arc<Mutex<State<T>>>,
    stop: Arc<AtomicBool>,
}

type Tell<'a> = &'a dyn Fn(&str, f32);

impl<T: Send + 'static> Work<T> {
    pub fn start(ctx: &egui::Context, work: impl FnOnce(&AtomicBool, Tell) -> Result<T, String> + Send + 'static) -> Work<T> {
        let state = Arc::new(Mutex::new(State { says: String::new(), part: 0.0, done: None }));
        let stop = Arc::new(AtomicBool::new(false));
        let (seen, stopped, ctx) = (state.clone(), stop.clone(), ctx.clone());
        std::thread::spawn(move || {
            let done = work(&stopped, &|says, part| {
                let mut s = seen.hold();
                says.clone_into(&mut s.says);
                s.part = part;
                ctx.request_repaint();
            });
            seen.hold().done = Some(done);
            ctx.request_repaint();
        });
        Work { state, stop }
    }

    pub fn now(&self) -> (String, f32) {
        let s = self.state.hold();
        (s.says.clone(), s.part)
    }

    pub fn take(&self) -> Option<Result<T, String>> {
        self.state.hold().done.take()
    }
}

impl<T> Drop for Work<T> {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

static GETTING: Mutex<Option<(Model, Work<()>)>> = Mutex::new(None);
static TROUBLE: Mutex<Option<String>> = Mutex::new(None);

pub fn get(model: Model, ctx: &egui::Context) {
    *TROUBLE.hold() = None;
    *GETTING.hold() = Some((
        model,
        Work::start(ctx, move |stop, tell| {
            let (name, bytes, sum) = model.file();
            fetch(&format!("{}/{name}", shelf()), &model.path(), (bytes, sum), stop, |done| tell("", done as f32 / bytes as f32))
        }),
    ));
}

pub fn getting() -> Option<(Model, f32)> {
    let mut slot = GETTING.hold();
    let (model, work) = slot.as_ref()?;
    let Some(done) = work.take() else { return Some((*model, work.now().1)) };
    if let Err(e) = done
        && e != crate::net::STOPPED
    {
        crate::diagnostics::warn("Captions", "The speech model couldn't be downloaded");
        *TROUBLE.hold() = Some(e);
    }
    *slot = None;
    None
}

pub fn trouble() -> Option<String> {
    TROUBLE.hold().clone()
}

pub fn stop_getting() {
    *GETTING.hold() = None;
}

#[cfg(not(test))]
fn shelf() -> String {
    SHELF.into()
}

#[cfg(test)]
static TEST_SHELF: Mutex<Option<String>> = Mutex::new(None);

#[cfg(test)]
fn shelf() -> String {
    assert!(SHELF.starts_with("https://"));
    TEST_SHELF.hold().clone().expect("tests never download from the internet")
}

#[cfg(all(test, windows))]
pub fn pretend_shelf(at: &str) {
    *TEST_SHELF.hold() = Some(at.into());
}

fn fetch(url: &str, to: &Path, (bytes, sum): (u64, &str), stop: &AtomicBool, tick: impl FnMut(u64)) -> Result<(), String> {
    let part = to.with_extension("part");
    let unsaved = |e: std::io::Error| format!("The speech model couldn't be saved: {e}");
    std::fs::create_dir_all(to.parent().unwrap_or(to)).map_err(unsaved)?;
    let kept = match Ask::get(url, 6 * 3600).follow(5).save(FROM, &part, bytes, Some(stop), tick) {
        Ok((200, _)) if crate::updater::sha256_file(&part).is_ok_and(|s| s == sum) => std::fs::rename(&part, to).map_err(unsaved),
        Ok((200, _)) => Err("What arrived wasn't the right file, so it was thrown away. Try again".into()),
        Ok((code, _)) => Err(format!("{FROM} answered with an error ({code}). Try again later")),
        Err(e) => Err(e),
    };
    if kept.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    kept
}

#[derive(Clone, Debug, PartialEq)]
pub struct Voice {
    pub tracks: Vec<usize>,
    pub friend: bool,
}

pub fn voices(clip: &Clip, tracks: usize) -> Vec<Voice> {
    let known = [(TrackKind::Mic, false), (TrackKind::Chat, true)];
    let mut out: Vec<Voice> = known.iter().map(|(kind, friend)| Voice { tracks: clip.tracks_of(*kind), friend: *friend }).collect();
    out.retain(|v| !v.tracks.is_empty());
    if out.is_empty() && tracks > 0 {
        out.push(Voice { tracks: (0..tracks).collect(), friend: false });
    }
    out
}

#[derive(Clone, Debug, PartialEq)]
struct Word {
    start: f64,
    end: f64,
    text: String,
}

fn word(line: &str) -> Option<Word> {
    let said: serde_json::Value = serde_json::from_str(line.trim()).ok()?;
    let at = |name: &str| said[name].as_f64().map(|ms| ms / 1000.0);
    let text = said["text"].as_str()?.trim().to_string();
    Some(Word { start: at("start")?, end: at("end")?, text }).filter(|w| !w.text.is_empty())
}

fn spoken(words: impl Iterator<Item = Word>) -> Vec<Word> {
    let mut until: Option<(char, u8)> = None;
    let mut out = Vec::new();
    for w in words {
        if let Some((close, left)) = until {
            until = (!w.text.contains(close) && left > 0).then(|| (close, left - 1));
            continue;
        }
        let first = w.text.chars().next().unwrap_or(' ');
        if let Some(close) = [('[', ']'), ('(', ')'), ('{', '}'), ('*', '*'), ('♪', '♪'), ('（', '）'), ('【', '】')]
            .iter()
            .find_map(|(open, close)| (*open == first).then_some(*close))
        {
            until = (!w.text.chars().skip(1).any(|c| c == close)).then_some((close, 5));
        } else if w.text.chars().any(char::is_alphanumeric) {
            out.push(w);
        }
    }
    out
}

fn joined(c: char) -> bool {
    matches!(c as u32, 0x2E80..=0x9FFF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF | 0x20000..=0x3FFFF)
}

fn breadth(text: &str) -> usize {
    text.chars().map(|c| 1 + usize::from(joined(c) || matches!(c as u32, 0xAC00..=0xD7FF))).sum()
}

fn ends(text: &str) -> bool {
    text.trim_end_matches(['"', '\'', '”', '’', ')']).ends_with(['.', '?', '!', '…', '。', '？', '！'])
}

fn cut_long(w: Word, most: usize) -> Vec<Word> {
    if breadth(&w.text) <= most || !w.text.chars().any(joined) {
        return vec![w];
    }
    let mut parts = vec![String::new()];
    for c in w.text.chars() {
        let last = parts.last_mut().unwrap();
        last.push(c);
        let wide = breadth(last);
        if wide >= most || ends(last) || (matches!(c, '、' | '，' | ',') && wide * 2 >= most) {
            parts.push(String::new());
        }
    }
    parts.retain(|p| p.chars().any(char::is_alphanumeric));
    let whole = parts.iter().map(|p| breadth(p)).sum::<usize>().max(1) as f64;
    let mut at = w.start;
    let length = w.end - w.start;
    let mut timed = |text: String| {
        let start = at;
        at += length * breadth(&text) as f64 / whole;
        Word { start, end: at, text }
    };
    parts.into_iter().map(&mut timed).collect()
}

fn lines(words: Vec<Word>, friend: bool, short: bool) -> Vec<Line> {
    let (most, longest) = if short { (16, 2.0) } else { (44, 6.0) };
    let mut out: Vec<Line> = Vec::new();
    for w in words.into_iter().flat_map(|w| cut_long(w, most)) {
        let fits = |l: &&mut Line| {
            w.start - l.end < PAUSE && w.end - l.start < longest && !ends(&l.text) && breadth(&l.text) + 1 + breadth(&w.text) <= most
        };
        match out.last_mut().filter(fits) {
            Some(l) => {
                if !(l.text.ends_with(joined) && w.text.starts_with(joined)) {
                    l.text.push(' ');
                }
                l.text += &w.text;
                l.end = l.end.max(w.end);
            }
            None => out.push(Line { start: w.start, end: w.end, text: w.text, friend }),
        }
    }
    for i in 0..out.len() {
        let next = out.get(i + 1).map_or(f64::INFINITY, |l| l.start);
        let l = &mut out[i];
        l.end = (l.end + 0.35).max(l.start + 0.7).min(next).max(l.start + 0.05);
    }
    out
}

struct Sound {
    levels: Vec<f32>,
    least: f32,
}

impl Sound {
    fn new(samples: &[u8]) -> Sound {
        let level = |part: &[[u8; 2]]| {
            let power = part.iter().map(|s| (f64::from(i16::from_le_bytes(*s)) / 32768.0).powi(2)).sum::<f64>() / part.len().max(1) as f64;
            if power > 0.0 { (10.0 * power.log10()) as f32 } else { SILENT }
        };
        let levels: Vec<f32> = samples.as_chunks::<2>().0.chunks(STEP).map(level).collect();
        let mut sorted = levels.clone();
        sorted.sort_by(f32::total_cmp);
        let floor = sorted.get(sorted.len() * 15 / 100).copied().unwrap_or(SILENT);
        Sound { levels, least: (floor + 8.0).clamp(-55.0, -35.0) }
    }

    fn talk(&self) -> Option<(f64, f64)> {
        let second = |i: usize| (i * STEP) as f64 / RATE as f64;
        let loud = |l: &f32| *l > self.least;
        Some((second(self.levels.iter().position(loud)?), second(self.levels.iter().rposition(loud)? + 1)))
    }

    fn heard(&self, from: f64, to: f64) -> bool {
        let at = |t: f64| ((t.max(0.0) * RATE as f64) as usize / STEP).min(self.levels.len());
        self.levels[at(from - 0.1)..at(to + 0.1)].iter().any(|l| *l > self.least)
    }
}

fn ffmpeg(set: impl FnOnce(&mut std::process::Command), stop: &AtomicBool) -> Result<Vec<u8>, String> {
    let failed = |e: std::io::Error| format!("FFmpeg couldn't be started: {e}");
    let mut cmd = crate::process::in_background("ffmpeg");
    set(&mut cmd);
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(failed)?;
    let read = |from: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut all = Vec::new();
            _ = from.map(|mut f| f.read_to_end(&mut all));
            all
        })
    };
    let out = read(child.stdout.take().map(|o| Box::new(o) as _));
    let err = read(child.stderr.take().map(|e| Box::new(e) as _));
    let ended = loop {
        if stop.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(crate::net::STOPPED.into());
        }
        match child.try_wait().map_err(failed)? {
            Some(ended) => break ended,
            None => std::thread::sleep(Duration::from_millis(40)),
        }
    };
    let (out, err) = (out.join().unwrap_or_default(), err.join().unwrap_or_default());
    if ended.success() {
        Ok(out)
    } else {
        Err(String::from_utf8_lossy(&err).lines().last().unwrap_or("it stopped without a word").to_string())
    }
}

fn mixed(tracks: &[usize]) -> String {
    let all: String = tracks.iter().map(|t| format!("[0:a:{t}]")).collect();
    if tracks.len() > 1 { format!("{all}amix=inputs={}:normalize=0,", tracks.len()) } else { all }
}

struct Listener<'a> {
    models: PathBuf,
    clip: PathBuf,
    how: &'a CaptionSettings,
    stop: &'a AtomicBool,
}

impl Listener<'_> {
    fn part(&self, cmd: &mut std::process::Command, from: f64, to: f64) {
        cmd.args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-nostdin",
            "-ss",
            &format!("{from:.3}"),
            "-t",
            &format!("{:.3}", to - from),
            "-vn",
        ]);
        cmd.arg("-i").arg(&self.clip);
    }

    fn sound(&self, tracks: &[usize], from: f64, to: f64) -> Result<Sound, String> {
        let graph = format!("{}aresample={RATE}:async=1:first_pts=0,aformat=sample_fmts=s16:channel_layouts=mono[out]", mixed(tracks));
        let samples = ffmpeg(
            |cmd| {
                self.part(cmd, from, to);
                cmd.args(["-filter_complex", &graph, "-map", "[out]", "-f", "s16le", "-"]);
            },
            self.stop,
        )?;
        Ok(Sound::new(&samples))
    }

    fn words(&self, tracks: &[usize], from: f64, to: f64, graphics: bool) -> Result<String, String> {
        let known = LANGUAGES.iter().map(|l| l.0).find(|l| *l == self.how.language).unwrap_or(ANY);
        let graph = format!(
            "{}aresample=async=1:first_pts=0,apad=pad_dur=1.2,whisper=model={}:language={known}:queue=900:use_gpu={}:max_len=1:format=json:destination=-[out]",
            mixed(tracks),
            self.how.model.file().0,
            u8::from(graphics),
        );
        let threads = std::thread::available_parallelism().map_or(2, |n| n.get() / 2).clamp(1, 8).to_string();
        let said = ffmpeg(
            |cmd| {
                cmd.current_dir(&self.models).args(["-filter_complex_threads", &threads]);
                self.part(cmd, from, to);
                cmd.args(["-filter_complex", &graph, "-map", "[out]", "-f", "null", "-"]);
            },
            self.stop,
        )?;
        Ok(String::from_utf8_lossy(&said).into_owned())
    }

    fn hear(&self, voice: &Voice, from: f64, to: f64) -> Result<Vec<Line>, String> {
        let sound = self.sound(&voice.tracks, from, to)?;
        let Some((first, last)) = sound.talk() else { return Ok(vec![]) };
        let (start, end) = ((from + first - 0.4).max(from), (from + last + 0.4).min(to));
        let mut said = if self.how.graphics { self.words(&voice.tracks, start, end, true) } else { Err(String::new()) };
        if said.is_err() && !self.stop.load(Ordering::Relaxed) {
            said = self.words(&voice.tracks, start, end, false);
        }
        let words = said?;
        let words = words.lines().filter_map(word).map(|w| Word { start: w.start + start, end: (w.end + start).min(to), ..w });
        let heard = spoken(words).into_iter().filter(|w| sound.heard(w.start - from, w.end - from)).collect();
        Ok(lines(heard, voice.friend, self.how.short))
    }
}

pub fn listen(ctx: &egui::Context, clip: &Path, voices: Vec<Voice>, (from, to): (f64, f64), how: &CaptionSettings) -> Work<Vec<Line>> {
    let (clip, how) = (std::path::absolute(clip).unwrap_or(clip.to_path_buf()), how.clone());
    Work::start(ctx, move |stop, tell| {
        if !can_listen() {
            return Err(NO_WHISPER.into());
        }
        if voices.is_empty() {
            return Err("This clip has no sound.".into());
        }
        if to - from > LONGEST {
            return Err("That's over an hour. Cut out the part you want first, then try again.".into());
        }
        let listener = Listener { models: folder(), clip, how: &how, stop };
        let mut all = Vec::new();
        for (i, voice) in voices.iter().enumerate() {
            let says = match (voice.friend, voices.len()) {
                (true, _) => "Listening to your friends…",
                (false, 1) => "Listening…",
                _ => "Listening to you…",
            };
            tell(says, i as f32 / voices.len() as f32);
            all.extend(listener.hear(voice, from, to).map_err(|e| {
                crate::diagnostics::warn("Captions", crate::diagnostics::failure(&e));
                if e == crate::net::STOPPED {
                    return e;
                }
                "The speech model didn't work. Delete it under Settings › Export › Captions and get it again.".into()
            })?);
        }
        all.sort_by(|a, b| a.start.total_cmp(&b.start));
        if all.is_empty() { Err("Nobody could be heard talking in this clip.".into()) } else { Ok(all) }
    })
}

#[cfg(test)]
pub fn stand_in(to: &Path) {
    const WIDE: usize = 64;
    let words = ["!", " ", " -", " '", " Hello", " there", ",", " how", " are", " you", "?", " That", " was", " cra", "zy"];
    let id = |w: &str| words.iter().position(|x| *x == w).unwrap() as i32;
    let at = |secs: f64| 50364 + (secs * 50.0) as i32;
    let first = [50259, -1, at(0.0), id(" Hello"), id(" there"), id(","), id(" how"), id(" are"), id(" you"), id("?"), at(2.4)];
    let second = [at(3.0), id(" That"), id(" was"), id(" cra"), id("zy"), id("!"), at(4.6), 50257];
    let says: Vec<i32> = first.into_iter().chain(second).collect();
    let mut out: Vec<u8> = Vec::new();
    let put = |out: &mut Vec<u8>, all: &[i32]| all.iter().for_each(|v| out.extend(v.to_le_bytes()));
    put(&mut out, &[0x6767_6d6c, 51865, 1500, 64, 1, 1, 448, 64, 1, 1, 80, 1, 80, 201]);
    out.extend(vec![0; 80 * 201 * 4]);
    put(&mut out, &[50257]);
    for i in 0..50257 {
        let w = words.get(i).map_or_else(|| format!(" w{i}"), |w| w.to_string());
        put(&mut out, &[w.len() as i32]);
        out.extend(w.as_bytes());
    }
    let mut tensor = |name: &str, shape: &[usize], half: bool, set: &[(usize, f32)]| {
        put(&mut out, &[shape.len() as i32, name.len() as i32, i32::from(half)]);
        shape.iter().for_each(|n| put(&mut out, &[*n as i32]));
        out.extend(name.as_bytes());
        let (from, size) = (out.len(), if half { 2 } else { 4 });
        out.resize(from + shape.iter().product::<usize>() * size, 0);
        for (i, v) in set {
            let place = from + i * size;
            if half {
                out[place..place + 2].copy_from_slice(&0x4200u16.to_le_bytes());
            } else {
                out[place..place + 4].copy_from_slice(&v.to_le_bytes());
            }
        }
    };
    let w = WIDE;
    tensor("encoder.positional_embedding", &[w, 1500], false, &[]);
    for (name, shape, half) in [
        ("conv1.weight", &[3, 80, w][..], true),
        ("conv1.bias", &[1, w], false),
        ("conv2.weight", &[3, w, w], true),
        ("conv2.bias", &[1, w], false),
        ("ln_post.weight", &[w], false),
        ("ln_post.bias", &[w], false),
    ] {
        tensor(&format!("encoder.{name}"), shape, half, &[]);
    }
    let places: Vec<(usize, f32)> = (0..448).map(|p| (p * w + p.min(says.len() - 1), 1000.0)).collect();
    tensor("decoder.positional_embedding", &[w, 448], false, &places);
    let meant: Vec<(usize, f32)> = says.iter().enumerate().filter(|(_, t)| **t >= 0).map(|(p, t)| (*t as usize * w + p, 3.0)).collect();
    tensor("decoder.token_embedding.weight", &[w, 51865], true, &meant);
    tensor("decoder.ln.weight", &[w], false, &(0..w).map(|i| (i, 1.0)).collect::<Vec<_>>());
    tensor("decoder.ln.bias", &[w], false, &[]);
    for of in ["encoder.blocks.0", "decoder.blocks.0"] {
        for (name, shape, half) in [
            ("mlp_ln.weight", &[w][..], false),
            ("mlp_ln.bias", &[w], false),
            ("mlp.0.weight", &[w, 4 * w], true),
            ("mlp.0.bias", &[4 * w], false),
            ("mlp.2.weight", &[4 * w, w], true),
            ("mlp.2.bias", &[w], false),
        ] {
            tensor(&format!("{of}.{name}"), shape, half, &[]);
        }
        for part in ["attn", "cross_attn"].iter().take(if of.starts_with("encoder") { 1 } else { 2 }) {
            tensor(&format!("{of}.{part}_ln.weight"), &[w], false, &[]);
            tensor(&format!("{of}.{part}_ln.bias"), &[w], false, &[]);
            for of_it in ["query", "key", "value", "out"] {
                tensor(&format!("{of}.{part}.{of_it}.weight"), &[w, w], true, &[]);
                if of_it != "key" {
                    tensor(&format!("{of}.{part}.{of_it}.bias"), &[w], false, &[]);
                }
            }
        }
    }
    std::fs::create_dir_all(to.parent().unwrap()).unwrap();
    std::fs::write(to, out).unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(list: &[(f64, f64, &str)]) -> Vec<Word> {
        list.iter().map(|(start, end, text)| Word { start: *start, end: *end, text: text.to_string() }).collect()
    }

    fn texts(lines: &[Line]) -> Vec<&str> {
        lines.iter().map(|l| l.text.as_str()).collect()
    }

    #[test]
    fn timed_words_become_captions() {
        assert_eq!(word(r#"{"start":100,"end":490,"text":"Hello","language":"en"}"#), said(&[(0.1, 0.49, "Hello")]).pop());
        assert_eq!(word(r#"{"start":100,"end":490,"text":" "}"#), None);
        assert_eq!(word("not json"), None);
        let words = [
            (0.0, 0.3, "Behind"),
            (0.3, 0.6, "you!"),
            (0.7, 0.9, "No"),
            (0.9, 1.1, "way,"),
            (1.1, 1.4, "I"),
            (1.4, 1.7, "got"),
            (1.7, 1.9, "him"),
            (3.5, 3.8, "Nice"),
        ];
        let made = lines(said(&words), true, false);
        assert_eq!(texts(&made), ["Behind you!", "No way, I got him", "Nice"]);
        assert!(made.iter().all(|l| l.friend) && made.is_sorted_by(|a, b| a.end <= b.start));
        assert!((made[1].end - 2.25).abs() < 1e-6 && (made[2].end - 4.2).abs() < 1e-6, "they stay long enough to read: {made:?}");
        assert_eq!(texts(&lines(said(&words), false, true)), ["Behind you!", "No way, I got", "him", "Nice"]);
        let long: Vec<(f64, f64, &str)> = (0..40).map(|i| (f64::from(i) * 0.2, f64::from(i) * 0.2 + 0.2, "word")).collect();
        assert!(lines(said(&long), false, false).iter().all(|l| l.text.len() <= 44));
    }

    #[test]
    fn languages_without_spaces_are_cut_too() {
        let whole = "今のは本当にすごかったね。もう一回やってみようよ、絶対に勝てると思うから。";
        let made = lines(said(&[(0.0, 6.0, whole)]), false, false);
        assert_eq!(texts(&made).concat(), whole);
        assert!(made.len() >= 2 && made.iter().all(|l| breadth(&l.text) <= 46), "{made:?}");
        assert!(made.is_sorted_by(|a, b| a.end <= b.start + 1e-9));
        assert_eq!(texts(&lines(said(&[(0.0, 1.0, "すごい"), (1.0, 2.0, "ですね")]), false, false)), ["すごいですね"]);
    }

    #[test]
    fn noises_in_brackets_are_left_out() {
        let words = [
            (0.0, 1.0, "[Music]"),
            (1.0, 2.0, "Hello"),
            (2.0, 3.0, "(upbeat"),
            (3.0, 4.0, "music)"),
            (4.0, 5.0, "there"),
            (5.0, 6.0, "♪"),
            (6.0, 7.0, "la"),
            (7.0, 8.0, "la♪"),
            (8.0, 9.0, "..."),
            (9.0, 10.0, "again"),
        ];
        let left: Vec<String> = spoken(said(&words).into_iter()).into_iter().map(|w| w.text).collect();
        assert_eq!(left, ["Hello", "there", "again"]);
        let open: Vec<(f64, f64, &str)> = std::iter::once((0.0, 1.0, "(never")).chain((1..20).map(|_| (1.0, 2.0, "word"))).collect();
        assert!(spoken(said(&open).into_iter()).len() > 10, "a bracket that never closes doesn't swallow everything");
    }

    #[test]
    fn quiet_parts_are_never_captioned() {
        let tone = |secs: f64, loud: f64| (0..(secs * RATE as f64) as usize).map(move |i| ((i as f64 * 0.4).sin() * loud * 32767.0) as i16);
        let sound = |parts: &[(f64, f64)]| {
            Sound::new(&parts.iter().flat_map(|(s, l)| tone(*s, *l)).flat_map(i16::to_le_bytes).collect::<Vec<u8>>())
        };
        let s = sound(&[(2.0, 0.001), (1.0, 0.2), (3.0, 0.001), (1.0, 0.1), (1.0, 0.001)]);
        let (from, to) = s.talk().unwrap();
        assert!((from - 2.0).abs() < 0.06 && (to - 7.0).abs() < 0.06, "{from} {to}");
        assert!(s.heard(2.2, 2.6) && s.heard(6.2, 6.4) && !s.heard(4.0, 4.5) && !s.heard(0.5, 1.0));
        assert!(sound(&[(3.0, 0.0)]).talk().is_none() && sound(&[(3.0, 0.0008)]).talk().is_none(), "silence isn't listened to");
        assert!(sound(&[(3.0, 0.3)]).heard(1.0, 1.5), "a game that's always loud doesn't hide the voices in it");
        assert!(sound(&[]).talk().is_none());
    }

    #[test]
    fn only_the_right_model_is_kept() {
        use sha2::Digest;
        let dir = std::env::temp_dir().join(format!("mimiclip-model-{}", std::process::id()));
        let (to, good) = (dir.join("speech/model.bin"), "a very small model");
        let (home, _) = crate::net::tests::pretend(move |asked, stream| match asked.split(' ').nth(1) {
            Some("/good") => crate::net::tests::reply(stream, "200 OK", good),
            Some("/other") => crate::net::tests::reply(stream, "200 OK", "a very smart model"),
            _ => crate::net::tests::reply(stream, "404 Not Found", "nothing here"),
        });
        let sum: String = sha2::Sha256::digest(good).iter().map(|b| format!("{b:02x}")).collect();
        let get = |path: &str, most: u64| fetch(&format!("{home}{path}"), &to, (most, &sum), &AtomicBool::new(false), |_| {});
        assert!(get("/other", 18).unwrap_err().contains("thrown away"));
        assert!(get("/gone", 18).unwrap_err().contains("404"));
        assert!(get("/good", 5).is_err(), "never more than it should be");
        assert!(!to.exists() && std::fs::read_dir(dir.join("speech")).unwrap().next().is_none(), "nothing half-done stays");
        get("/good", 18).unwrap();
        assert_eq!(std::fs::read_to_string(&to).unwrap(), good);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn ffmpeg_turns_talking_into_captions() {
        if !can_listen() {
            println!("this FFmpeg has no speech filter");
            return;
        }
        let dir = std::env::temp_dir().join(format!("mimiclip-listen-{}", std::process::id()));
        let how = CaptionSettings { language: "en".into(), ..Default::default() };
        stand_in(&dir.join(how.model.file().0));
        let clip = dir.join("it's a clip, [1].mkv");
        let voice = "aevalsrc='if(between(t,1,8)+between(t,31,33),0.2*sin(1400*t),0)':s=48000:d=40";
        let made = crate::process::command("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", voice, "-f", "lavfi", "-i", "anullsrc=d=40"])
            .args(["-map", "0:a", "-map", "1:a", "-c:a", "aac"])
            .arg(&clip)
            .status()
            .unwrap();
        assert!(made.success());
        let stop = AtomicBool::new(false);
        let listener = Listener { models: dir.clone(), clip: clip.clone(), how: &how, stop: &stop };
        for graphics in [false, true] {
            let raw = listener.words(&[0], 0.0, 12.0, graphics).unwrap();
            let words: Vec<Word> = raw.lines().filter_map(word).collect();
            assert_eq!(words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "), "Hello there, how are you? That was crazy!");
            assert!((words[4].end - 2.4).abs() < 0.05 && (words[5].start - 3.0).abs() < 0.15, "{words:?}");
        }
        let hear = |tracks: &[usize], friend, from, to| listener.hear(&Voice { tracks: tracks.to_vec(), friend }, from, to);
        let heard = hear(&[0], false, 0.0, 40.0).unwrap();
        assert_eq!(
            texts(&heard),
            ["Hello there, how are you?", "That was crazy!", "Hello there, how are you?"],
            "the last sentence is made up"
        );
        for (line, start) in heard.iter().zip([0.99, 3.6, 30.99]) {
            assert!((line.start - start).abs() < 0.12, "{line:?} should start at {start}");
        }
        let part = hear(&[0], true, 5.0, 9.0).unwrap();
        assert!((4.99..5.5).contains(&part[0].start) && part[0].friend, "a part of a clip keeps the clip's own time: {part:?}");
        assert_eq!(hear(&[1], true, 0.0, 40.0).unwrap(), [], "nobody talks here");
        assert_eq!(texts(&hear(&[0, 1], false, 0.0, 40.0).unwrap()), texts(&heard));
        std::fs::remove_file(dir.join(how.model.file().0)).unwrap();
        assert!(hear(&[0], false, 0.0, 12.0).is_err());
        stop.store(true, Ordering::Relaxed);
        assert_eq!(hear(&[0], false, 0.0, 12.0).unwrap_err(), crate::net::STOPPED);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

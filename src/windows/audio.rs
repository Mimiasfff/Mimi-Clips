//! WASAPI sources are mixed into one interleaved pipe. Each enabled track owns
//! one stereo pair. Silence keeps the timeline running between sessions.
//!
//! A track records apps, each app's own sound through process loopback, or a
//! device picked in Settings: everything that plays on an output, or an input.
//! Audio apps such as SteelSeries Sonar can take an app's sound before Windows
//! hands it to other recorders. The app then reads as loud on Windows' meter
//! while its recording stays silent. When that lasts, Game records everything
//! from the output where the sound is heard instead, and the user is told why.
use crate::config::{AudioTrack, TrackKind};
use crate::diagnostics as diag;
use crate::encoders::AudioDevice;
use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    io::{Read, Write},
    thread,
    time::{Duration, Instant},
};
use wasapi::*;
use windows::{
    Win32::{
        Media::Audio::{
            AudioSessionStateActive, Endpoints::IAudioMeterInformation, IAudioSessionControl2, IAudioSessionManager2, ISimpleAudioVolume,
        },
        System::Com::CLSCTX_ALL,
    },
    core::Interface,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
const FRAMES: usize = 480;
const BLOCK: Duration = Duration::from_millis(10);
const REFRESH: Duration = Duration::from_millis(750);
/// Meters are read every few blocks, so short sounds count too.
const METER_BLOCKS: u32 = 5;
/// The audio engine. Its sessions carry what audio apps such as SteelSeries
/// Sonar mix, which process loopback can't record.
const ENGINE: &str = "audiodg";
/// Windows' meter below this (about −34 dB) gives nothing to compare.
const LOUD: f32 = 0.02;
/// A recording this much quieter than the meter (30 dB) is missing the sound.
const MISSING: f32 = 0.03;
/// Checks in a row, about 3 s, before acting on missing sound.
const STRIKES: u8 = 4;
/// An output quieter than this (−50 dB) isn't where the sound is heard.
const QUIET: f32 = 0.003;

fn format() -> WaveFormat {
    WaveFormat::new(32, 32, SampleType::Float, 48000, 2, None)
}
fn mode() -> StreamMode {
    StreamMode::PollingShared { autoconvert: true, buffer_duration_hns: 600_000 }
}

/// Every output, then every input.
pub fn devices() -> Vec<AudioDevice> {
    if initialize_mta().is_err() {
        return vec![];
    }
    let Ok(enumerator) = DeviceEnumerator::new() else { return vec![] };
    let mut all = vec![];
    for (direction, output) in [(Direction::Render, true), (Direction::Capture, false)] {
        let Ok(list) = enumerator.get_device_collection(direction) else { continue };
        for d in (&list).into_iter().flatten() {
            if let (Ok(id), Ok(name)) = (d.get_id(), d.get_friendlyname()) {
                all.push(AudioDevice { id, name, output });
            }
        }
    }
    all
}

/// An app playing sound on an output.
struct Session {
    pid: u32,
    /// The executable's name without `.exe`, lowercased.
    name: String,
    meter: Option<IAudioMeterInformation>,
    volume: Option<ISimpleAudioVolume>,
    /// The loudest level since the last check.
    level: f32,
}

impl Session {
    /// How loud the app plays now. Windows' meter reads before the app's own
    /// volume and mute, and its recording comes after them.
    fn heard(&self) -> Option<f32> {
        let peak = unsafe { self.meter.as_ref()?.GetPeakValue() }.ok()?;
        let Some(volume) = &self.volume else { return Some(peak) };
        if unsafe { volume.GetMute() }.is_ok_and(|m| m.as_bool()) {
            return Some(0.0);
        }
        // Windows tapers the volume: half on the slider is about −12 dB.
        Some(peak * unsafe { volume.GetMasterVolume() }.map_or(1.0, |v| v * v))
    }
}

/// An output, its own meter and the apps playing on it.
struct Output {
    id: String,
    name: String,
    /// The sound card. Virtual outputs from one audio app share it, such as
    /// "SteelSeries Sonar Virtual Audio Device".
    card: String,
    meter: Option<AudioMeterInformation>,
    level: f32,
    apps: Vec<Session>,
}

impl Output {
    /// Some outputs give every app the output's own meter reading, so a
    /// silent app reads as loud as the one making the sound.
    fn shared_meter(&self) -> bool {
        let loud: Vec<f32> = self.apps.iter().map(|s| s.level).filter(|l| *l >= LOUD).collect();
        loud.len() >= 2 && loud.iter().all(|l| (l - loud[0]).abs() <= loud[0] * 0.001)
    }
}

/// The apps playing on an output.
fn playing(device: &Device) -> Vec<Session> {
    let list = (|| -> windows::core::Result<Vec<Session>> {
        let manager: IAudioSessionManager2 = unsafe { device.as_immdevice().Activate(CLSCTX_ALL, None)? };
        let sessions = unsafe { manager.GetSessionEnumerator()? };
        let mut apps = vec![];
        for i in 0..unsafe { sessions.GetCount()? } {
            let Ok(control) = (unsafe { sessions.GetSession(i) }) else { continue };
            if unsafe { control.GetState() }.ok() != Some(AudioSessionStateActive) {
                continue;
            }
            let Ok(pid) = control.cast::<IAudioSessionControl2>().and_then(|c| unsafe { c.GetProcessId() }) else { continue };
            if pid == 0 || pid == std::process::id() {
                continue;
            }
            let Some(name) = crate::desktop::process_path(pid).and_then(|p| Some(p.file_stem()?.to_string_lossy().to_lowercase())) else {
                continue;
            };
            apps.push(Session { pid, name, meter: control.cast().ok(), volume: control.cast().ok(), level: 0.0 });
        }
        Ok(apps)
    })();
    list.unwrap_or_default()
}

fn outputs(devs: &DeviceEnumerator) -> Result<Vec<Output>> {
    let mut found = vec![];
    for device in (&devs.get_device_collection(Direction::Render)?).into_iter().flatten() {
        let Ok(id) = device.get_id() else { continue };
        let name = device.get_friendlyname().unwrap_or_else(|_| id.clone());
        let card = device.get_interface_friendlyname().unwrap_or_default();
        found.push(Output { apps: playing(&device), meter: device.get_audiometerinformation().ok(), level: 0.0, id, name, card });
    }
    Ok(found)
}

pub fn apps() -> Vec<String> {
    thread::spawn(|| -> Result<Vec<String>> {
        initialize_mta().ok()?;
        let mut v: Vec<_> =
            outputs(&DeviceEnumerator::new()?)?.into_iter().flat_map(|o| o.apps).map(|s| s.name).filter(|n| n != ENGINE).collect();
        v.sort();
        v.dedup();
        Ok(v)
    })
    .join()
    .ok()
    .and_then(|r| r.ok())
    .unwrap_or_default()
}

struct Source {
    _client: AudioClient,
    input: AudioCaptureClient,
    pair: usize,
    samples: VecDeque<u8>,
    /// The loudest sample since the last check.
    peak: f32,
}
impl Source {
    fn new(mut client: AudioClient, pair: usize) -> Result<Self> {
        client.initialize_client(&format(), Direction::Capture, mode(), None)?;
        let input = client.get_audiocaptureclient()?;
        client.start_stream()?;
        Ok(Self { _client: client, input, pair, samples: VecDeque::new(), peak: 0.0 })
    }
    fn mix(&mut self, out: &mut [f32], stride: usize) -> Result<()> {
        while self.input.get_next_packet_size()?.unwrap_or(0) > 0 {
            self.input.read_from_device_to_deque(&mut self.samples)?;
        }
        // Bound latency even after a slow device refresh or an encoder stall.
        let excess = self.samples.len().saturating_sub(6 * FRAMES * 8);
        self.samples.drain(..excess);
        let n = (self.samples.len() / 8).min(FRAMES);
        for (dst, src) in out.chunks_exact_mut(stride).zip(self.samples.make_contiguous().as_chunks::<8>().0) {
            for ch in 0..2 {
                let v = f32::from_le_bytes(src[ch * 4..ch * 4 + 4].try_into().unwrap());
                self.peak = self.peak.max(v.abs());
                dst[2 * self.pair + ch] += v;
            }
        }
        self.samples.drain(..n * 8);
        Ok(())
    }
}

/// The track an app's sound goes to: the first Chat or Music track that lists
/// it, else Game. A track recording a picked device takes no apps.
fn route(tracks: &[AudioTrack], name: &str) -> Option<usize> {
    tracks
        .iter()
        .position(|t| {
            matches!(t.kind, TrackKind::Chat | TrackKind::Music)
                && t.records_apps()
                && t.apps.iter().any(|s| s.to_lowercase().trim_end_matches(".exe") == name)
        })
        .or_else(|| tracks.iter().position(|t| t.kind == TrackKind::Game && t.records_apps()))
}

fn microphone(devs: &DeviceEnumerator, t: &AudioTrack, pair: usize) -> Result<Source> {
    let device = if t.device.is_empty() || t.device == "default_input" {
        devs.get_default_device(Direction::Capture)?
    } else {
        devs.get_device(&t.device)?
    };
    Source::new(device.get_iaudioclient()?, pair)
}

/// Notices sound that reads as loud on Windows' meter while its recording
/// stays silent.
#[derive(Default)]
struct Watch {
    checked: bool,
    strikes: u8,
}

impl Watch {
    /// One check per refresh, with the loudest meter reading and recorded
    /// sample since the last. True once the sound has been missing long enough.
    fn missing(&mut self, meter: f32, recorded: f32) -> bool {
        // The first period partly comes before the recording started.
        if !self.checked {
            self.checked = true;
            return false;
        }
        if meter >= LOUD {
            self.strikes = if recorded < meter * MISSING { self.strikes.saturating_add(1) } else { 0 };
        }
        self.strikes >= STRIKES
    }
}

/// Where sound that went missing on one output is heard: the loudest output
/// lately on another sound card. Every virtual output of the audio app that
/// took the sound shares its card, so they're skipped too.
fn heard_on<'a>(outputs: impl IntoIterator<Item = (&'a str, &'a str, f32)>, on: &str, card: &str) -> Option<&'a str> {
    outputs
        .into_iter()
        .filter(|(id, c, level)| *level >= QUIET && *id != on && (card.is_empty() || *c != card))
        .max_by(|a, b| a.2.total_cmp(&b.2))
        .map(|(id, _, _)| id)
}

/// Sound that went missing, for telling the user.
struct Lost<'a> {
    /// The app, when it's one app's sound.
    app: Option<&'a str>,
    /// The output it plays on.
    on: &'a str,
    /// The track that should have it.
    track: &'a str,
    /// The output where sound is heard, if one was found.
    heard: Option<&'a str>,
    /// Game now records everything from `heard`.
    fell_back: bool,
    /// Tracks that recorded apps and now stay empty.
    emptied: &'a [&'a str],
}

/// A notice's title and text.
fn message(l: &Lost) -> (String, String) {
    let taken = "an audio app such as SteelSeries Sonar takes it before MimiClip can record it";
    let emptied = if l.emptied.is_empty() { String::new() } else { format!(", so {} stay empty", l.emptied.join(" and ")) };
    match (l.app, l.heard, l.fell_back) {
        (Some(app), Some(heard), true) => (
            format!("{app} can't be recorded on its own"),
            format!(
                "{app} plays through {on}, which takes its sound before MimiClip can record it. Game now records everything you hear on {heard}{emptied}. To record {app} on its own again, set its output to {heard} in Windows' Volume mixer.",
                on = l.on
            ),
        ),
        (Some(app), heard, _) => (
            format!("{app} can't be recorded on its own"),
            format!(
                "{app} plays through {on}, which takes its sound before MimiClip can record it, so {track} doesn't get it. To record it, set {app}'s output to {where_} in Windows' Volume mixer.",
                on = l.on,
                track = l.track,
                where_ = heard.unwrap_or("the device you hear it on")
            ),
        ),
        (None, Some(heard), true) => (
            format!("Game now records {heard}"),
            format!("Sound plays on {on}, but {taken}. Game now records everything you hear on {heard} instead.", on = l.on),
        ),
        (None, heard, _) => (
            format!("{} is recording silence", l.track),
            format!(
                "Sound plays on {on}, but {taken}. Pick {where_} for {track} in Settings › Audio.",
                on = l.on,
                track = l.track,
                where_ = heard.map_or("the device you hear sound on".to_string(), |h| format!("{h}, where you hear it,"))
            ),
        ),
    }
}

/// "spotify" reads as "Spotify".
fn app_label(name: &str) -> String {
    let mut chars = name.chars();
    chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Key {
    Mic,
    /// The device picked for this track.
    Device(usize),
    /// Everything on one output, for Game.
    Desktop,
    App(u32),
}

struct Capture<'a> {
    devs: DeviceEnumerator,
    tracks: &'a [AudioTrack],
    log: &'a dyn Fn(String),
    notice: &'a dyn Fn(String, String),
    sources: BTreeMap<Key, Source>,
    watches: HashMap<Key, Watch>,
    /// Sources whose missing sound was already handled.
    reported: HashSet<Key>,
    /// Apps and outputs the user was already told about.
    told: HashSet<String>,
    unavailable: HashSet<Key>,
    /// Record apps one by one, so Chat and Music stay apart from Game.
    split: bool,
    /// Game, when it records apps.
    game: Option<usize>,
    /// The output Game records everything from when apps aren't split: the
    /// default one, or where sound is heard after it went missing.
    desktop: Option<String>,
    desktop_id: Option<String>,
    fell_back: bool,
    outputs: Vec<Output>,
    /// How loud each output sounded lately, by its own meter.
    loudness: HashMap<String, f32>,
}

impl Capture<'_> {
    /// Reads every meter. Runs every few blocks.
    fn sample(&mut self) {
        for o in &mut self.outputs {
            if let Some(m) = &o.meter
                && let Ok(p) = m.get_peak_value()
            {
                o.level = o.level.max(p);
            }
            for s in &mut o.apps {
                if let Some(level) = s.heard() {
                    s.level = s.level.max(level);
                }
            }
        }
    }

    fn refresh(&mut self) {
        self.check();
        match outputs(&self.devs) {
            Ok(found) => self.outputs = found,
            Err(e) => diag::detail("Audio", format!("Cannot list outputs | {e}")),
        }
        self.open();
    }

    /// Compares what each source recorded with Windows' meters since the last check.
    fn check(&mut self) {
        for o in &self.outputs {
            let l = self.loudness.entry(o.id.clone()).or_default();
            *l = o.level.max(*l * 0.5);
        }
        let recorded = |k: &Key| self.sources.get(k).map_or(0.0, |s| s.peak);
        // The loudest recording of anything playing on each output. On an
        // output with a shared meter, it explains every app's reading there.
        let made: HashMap<&str, f32> = self
            .outputs
            .iter()
            .map(|o| {
                let mut best = o.apps.iter().map(|s| recorded(&Key::App(s.pid))).fold(0f32, f32::max);
                if self.desktop_id.as_deref() == Some(o.id.as_str()) {
                    best = best.max(recorded(&Key::Desktop));
                }
                for (i, t) in self.tracks.iter().enumerate() {
                    if t.device == o.id {
                        best = best.max(recorded(&Key::Device(i)));
                    }
                }
                (o.id.as_str(), best)
            })
            .collect();
        let on = |id: &str| self.outputs.iter().find(|o| o.id == id).map(|o| o.apps.iter().fold(0f32, |m, s| m.max(s.level)));
        let checks: Vec<(Key, f32, f32)> = self
            .sources
            .keys()
            .filter(|k| !self.reported.contains(k))
            .filter_map(|k| {
                let (meter, heard) = match k {
                    Key::App(pid) => {
                        let sessions: Vec<(&Output, &Session)> =
                            self.outputs.iter().flat_map(|o| o.apps.iter().map(move |s| (o, s))).filter(|(_, s)| s.pid == *pid).collect();
                        let meter = sessions.iter().fold(0f32, |m, (_, s)| m.max(s.level));
                        let there =
                            sessions.iter().filter(|(_, s)| s.level >= meter * 0.5).fold(0f32, |m, (o, _)| m.max(made[o.id.as_str()]));
                        (meter, recorded(k).max(there))
                    }
                    Key::Device(i) => (on(&self.tracks[*i].device)?, recorded(k)),
                    Key::Desktop => (self.desktop_id.as_deref().and_then(on)?, recorded(k)),
                    Key::Mic => return None,
                };
                Some((*k, meter, heard))
            })
            .collect();
        let mut missing: Vec<(Key, f32, f32)> =
            checks.into_iter().filter(|(key, meter, heard)| self.watches.entry(*key).or_default().missing(*meter, *heard)).collect();
        // The loudest first: handling it can end the others, as when Game
        // starts recording everything.
        missing.sort_by(|a, b| b.1.total_cmp(&a.1));
        for (key, meter, heard) in missing {
            if self.sources.contains_key(&key) {
                self.missing(key, meter, heard);
            }
        }
        for s in self.sources.values_mut() {
            s.peak = 0.0;
        }
        for o in &mut self.outputs {
            o.level = 0.0;
            for s in &mut o.apps {
                s.level = 0.0;
            }
        }
    }

    /// Tells the user, and when Game records apps, records everything from
    /// where the sound is heard instead.
    fn missing(&mut self, key: Key, meter: f32, recorded: f32) {
        self.reported.insert(key);
        let name = |id: &str| self.outputs.iter().find(|o| o.id == id).map_or_else(|| "an output".to_string(), |o| o.name.clone());
        let (app, on, track) = match key {
            Key::App(pid) => {
                let Some((o, s)) = self
                    .outputs
                    .iter()
                    .flat_map(|o| o.apps.iter().map(move |s| (o, s)))
                    .filter(|(_, s)| s.pid == pid)
                    .max_by(|a, b| a.1.level.total_cmp(&b.1.level))
                else {
                    return;
                };
                // With a shared meter, which app makes the sound is unknown.
                let app = (!o.shared_meter()).then(|| s.name.clone());
                (app, o.id.clone(), route(self.tracks, &s.name))
            }
            Key::Device(i) => (None, self.tracks[i].device.clone(), Some(i)),
            Key::Desktop => (None, self.desktop_id.clone().unwrap_or_default(), self.game),
            Key::Mic => return,
        };
        let card = self.outputs.iter().find(|o| o.id == on).map_or("", |o| o.card.as_str());
        let lately = |o: &Output| self.loudness.get(&o.id).copied().unwrap_or(0.0);
        let heard = heard_on(self.outputs.iter().map(|o| (o.id.as_str(), o.card.as_str(), lately(o))), &on, card).map(str::to_string);
        // A track the user pointed at the output where the sound is heard,
        // such as Music on their headphones, records it already.
        let kept = match key {
            Key::Device(_) => None,
            _ => heard.as_ref().and_then(|h| self.tracks.iter().position(|t| !t.records_apps() && t.device == *h)),
        };
        let fall_back = !matches!(key, Key::Device(_)) && self.game.is_some() && !self.fell_back && heard.is_some() && kept.is_none();
        let db = |v: f32| if v > 0.0 { format!("{:.0} dB", 20.0 * v.log10()) } else { "silence".into() };
        let heard_name = heard.as_deref().map(name).unwrap_or_default();
        (self.log)(format!(
            "Sound missing: {} on {} reads {} but records {}{}",
            app.as_deref().unwrap_or("sound"),
            name(&on),
            db(meter),
            db(recorded),
            match kept {
                Some(i) => format!(". {} records it on {heard_name}.", self.tracks[i].kind.label()),
                None if fall_back => format!(". Game records {heard_name} instead."),
                None => String::new(),
            }
        ));
        if kept.is_some() {
            return;
        }
        let emptied: Vec<&str> = if fall_back && matches!(key, Key::App(_)) {
            self.tracks
                .iter()
                .filter(|t| matches!(t.kind, TrackKind::Chat | TrackKind::Music) && t.records_apps())
                .map(|t| t.kind.label())
                .collect()
        } else {
            vec![]
        };
        let label = app.as_deref().map(app_label);
        let on_name = name(&on);
        let track = track.map_or("Game", |i| self.tracks[i].kind.label());
        let (title, body) = message(&Lost {
            app: label.as_deref(),
            on: &on_name,
            track,
            heard: heard.is_some().then_some(heard_name.as_str()),
            fell_back: fall_back,
            emptied: &emptied,
        });
        if fall_back {
            self.fell_back = true;
            self.split = false;
            self.sources.retain(|k, _| !matches!(k, Key::App(_) | Key::Desktop));
            self.watches.retain(|k, _| !matches!(k, Key::App(_) | Key::Desktop));
            self.desktop = heard;
        }
        if self.told.insert(app.unwrap_or(on)) {
            (self.notice)(title, body);
        }
    }

    /// Starts every source that should run and isn't running.
    fn open(&mut self) {
        let tracks = self.tracks;
        if let Some(i) = tracks.iter().position(|t| t.kind == TrackKind::Mic)
            && !self.sources.contains_key(&Key::Mic)
        {
            let started = microphone(&self.devs, &tracks[i], i);
            self.start(Key::Mic, started, "Microphone capture started", "Mic unavailable");
        }
        for (i, t) in tracks.iter().enumerate() {
            if t.records_apps() || t.kind == TrackKind::Mic || self.sources.contains_key(&Key::Device(i)) {
                continue;
            }
            let started = (|| Source::new(self.devs.get_device(&t.device)?.get_iaudioclient()?, i))();
            self.start(
                Key::Device(i),
                started,
                &format!("{} records a picked device", t.kind.label()),
                &format!("{} device unavailable", t.kind.label()),
            );
        }
        if self.split {
            self.open_apps();
        }
        if !self.split
            && let Some(g) = self.game
            && !self.sources.contains_key(&Key::Desktop)
        {
            let started = (|| {
                let device = match &self.desktop {
                    Some(id) => self.devs.get_device(id)?,
                    None => self.devs.get_default_device(Direction::Render)?,
                };
                Ok((device.get_id()?, Source::new(device.get_iaudioclient()?, g)?))
            })();
            let started = started.map(|(id, source)| {
                self.desktop_id = Some(id);
                source
            });
            self.start(Key::Desktop, started, "Desktop loopback started", "Desktop audio unavailable");
        }
    }

    /// Records each app on its own, except apps on a picked output, which is
    /// recorded already.
    fn open_apps(&mut self) {
        let picked: HashSet<&str> =
            self.tracks.iter().filter(|t| t.kind != TrackKind::Mic && !t.records_apps()).map(|t| t.device.as_str()).collect();
        let playing: Vec<(u32, String)> = self
            .outputs
            .iter()
            .filter(|o| !picked.contains(o.id.as_str()))
            .flat_map(|o| &o.apps)
            .filter(|s| s.name != ENGINE)
            .map(|s| (s.pid, s.name.clone()))
            .collect();
        let active: HashSet<u32> = playing.iter().map(|(pid, _)| *pid).collect();
        self.sources.retain(|k, _| !matches!(k, Key::App(pid) if !active.contains(pid)));
        self.watches.retain(|k, _| !matches!(k, Key::App(pid) if !active.contains(pid)));
        for (pid, name) in playing {
            if self.sources.contains_key(&Key::App(pid)) {
                continue;
            }
            let Some(pair) = route(self.tracks, &name) else { continue };
            match AudioClient::new_application_loopback_client(pid, true).map_err(Into::into).and_then(|c| Source::new(c, pair)) {
                Ok(s) => {
                    diag::detail("Audio", format!("New session routed to {:?}", self.tracks[pair].kind));
                    self.sources.insert(Key::App(pid), s);
                }
                Err(e) => {
                    (self.log)(format!("Cannot isolate {name} ({e}). Using full desktop audio for Game."));
                    self.split = false;
                    self.sources.retain(|k, _| !matches!(k, Key::App(_)));
                    self.watches.retain(|k, _| !matches!(k, Key::App(_)));
                    return;
                }
            }
        }
    }

    fn start(&mut self, key: Key, started: Result<Source>, ok: &str, failed: &str) {
        match started {
            Ok(source) => {
                diag::info("Audio", ok);
                self.sources.insert(key, source);
                self.watches.remove(&key);
                self.unavailable.remove(&key);
            }
            // Say so once, not on every retry.
            Err(e) => {
                if self.unavailable.insert(key) {
                    (self.log)(format!("{failed}: {e}"));
                }
            }
        }
    }

    fn mix(&mut self, pcm: &mut [f32], stride: usize) {
        let mut lost = vec![];
        for (key, source) in &mut self.sources {
            if let Err(e) = source.mix(pcm, stride) {
                (self.log)(format!("Audio device lost: {e}"));
                lost.push(*key);
            }
        }
        for key in lost {
            self.sources.remove(&key);
            self.watches.remove(&key);
        }
    }
}

/// Records the tracks into `pipe` until it closes. `log` gets technical
/// lines, `notice` a title and text for the user.
pub fn capture(mut pipe: impl Write, tracks: Vec<AudioTrack>, log: impl Fn(String), notice: impl Fn(String, String)) -> Result<()> {
    initialize_mta().ok()?;
    let mut cap = Capture {
        devs: DeviceEnumerator::new()?,
        tracks: &tracks,
        log: &log,
        notice: &notice,
        sources: BTreeMap::new(),
        watches: HashMap::new(),
        reported: HashSet::new(),
        told: HashSet::new(),
        unavailable: HashSet::new(),
        split: tracks.iter().any(|t| matches!(t.kind, TrackKind::Chat | TrackKind::Music)),
        game: tracks.iter().position(|t| t.kind == TrackKind::Game && t.records_apps()),
        desktop: None,
        desktop_id: None,
        fell_back: false,
        outputs: vec![],
        loudness: HashMap::new(),
    };
    let stride = tracks.len() * 2;
    let mut pcm = vec![0f32; FRAMES * stride];
    let mut bytes = Vec::with_capacity(pcm.len() * 4);
    let mut next = Instant::now();
    let mut refresh = next;
    let mut last_sources = None;
    let mut block = 0u32;
    diag::info("Audio", format!("WASAPI | 48 kHz stereo | split={} | {} pairs", cap.split, tracks.len()));
    loop {
        if Instant::now() >= refresh {
            refresh = Instant::now() + REFRESH;
            cap.refresh();
            if last_sources != Some(cap.sources.len()) {
                last_sources = Some(cap.sources.len());
                diag::detail("Audio", format!("{} active sources", cap.sources.len()));
            }
        } else if block.is_multiple_of(METER_BLOCKS) {
            cap.sample();
        }
        block = block.wrapping_add(1);
        pcm.fill(0.0);
        cap.mix(&mut pcm, stride);
        bytes.clear();
        for value in &pcm {
            bytes.extend_from_slice(&value.clamp(-1., 1.).to_le_bytes());
        }
        if pipe.write_all(&bytes).is_err() {
            return Ok(());
        }
        next += BLOCK;
        thread::sleep(next.saturating_duration_since(Instant::now()));
    }
}

fn render(pcm: &mut impl Read) -> Result<()> {
    initialize_mta().ok()?;
    let mut client = DeviceEnumerator::new()?.get_default_device(Direction::Render)?.get_iaudioclient()?;
    client.initialize_client(&format(), Direction::Render, mode(), None)?;
    let render = client.get_audiorenderclient()?;
    client.start_stream()?;
    let mut block = [0u8; FRAMES * 8];
    while pcm.read_exact(&mut block).is_ok() {
        while client.get_available_space_in_frames()? < FRAMES as u32 {
            thread::sleep(Duration::from_millis(3));
        }
        render.write_to_device(&block, None)?;
    }
    Ok(())
}

pub fn play(mut pcm: impl Read) {
    if let Err(e) = render(&mut pcm) {
        diag::warn("Audio", "Editor preview unavailable");
        eprintln!("Audio preview unavailable: {e}");
        // Keep draining so a missing speaker cannot block video decoding.
        let _ = std::io::copy(&mut pcm, &mut std::io::sink());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn routing_uses_enabled_pairs() {
        let mut tracks = AudioTrack::defaults();
        assert_eq!(route(&tracks, "discord"), Some(1));
        assert_eq!(route(&tracks, "spotify"), Some(3));
        assert_eq!(route(&tracks, "game"), Some(0));
        tracks.remove(0);
        assert_eq!(route(&tracks, "game"), None);
    }

    #[test]
    fn tracks_with_a_picked_device_take_no_apps() {
        let mut tracks = AudioTrack::defaults();
        tracks[3].device = "{0.0.0.00000000}.{music}".into();
        assert_eq!(route(&tracks, "spotify"), Some(0), "Spotify falls back to Game");
        tracks[0].device = "{0.0.0.00000000}.{game}".into();
        assert_eq!(route(&tracks, "spotify"), None);
        assert_eq!(route(&tracks, "discord"), Some(1));
    }

    #[test]
    fn missing_sound_needs_seconds_of_loud_meter_and_a_silent_recording() {
        // What Spotify read through SteelSeries Sonar: −1 dB on the meter, −58 dB recorded.
        let mut w = Watch::default();
        let taken: Vec<_> = (0..6).map(|_| w.missing(0.89, 0.0013)).collect();
        assert_eq!(taken, [false, false, false, false, true, true]);
        // A normal app records about what the meter reads.
        let mut w = Watch::default();
        assert!((0..20).all(|_| !w.missing(0.5, 0.45)));
        // Quiet stretches neither count nor reset, a good check resets.
        let mut w = Watch::default();
        w.missing(0.0, 0.0);
        for _ in 0..3 {
            assert!(!w.missing(0.5, 0.001));
        }
        assert!(!w.missing(0.001, 0.0));
        assert!(!w.missing(0.5, 0.4));
        assert!(!w.missing(0.5, 0.001));
        // Too quiet to judge: an app at −40 dB.
        let mut w = Watch::default();
        assert!((0..20).all(|_| !w.missing(0.01, 0.0)));
    }

    #[test]
    fn sound_is_heard_on_the_loudest_output_of_another_card() {
        let sonar = "SteelSeries Sonar Virtual Audio Device";
        // Measured while VALORANT played through Sonar's Gaming output.
        let outputs = [
            ("sonar-media", sonar, 0.006),
            ("sonar-gaming", sonar, 0.43),
            ("headphones", "MOMENTUM 4", 0.39),
            ("monitor", "AMD High Definition Audio Device", 0.0001),
        ];
        assert_eq!(heard_on(outputs, "sonar-media", sonar), Some("headphones"));
        assert_eq!(heard_on(outputs, "headphones", "MOMENTUM 4"), Some("sonar-gaming"));
        assert_eq!(heard_on(outputs, "sonar-media", ""), Some("sonar-gaming"), "an unknown card skips only the output itself");
        assert_eq!(heard_on([("a", "A", 0.001)], "b", "B"), None, "too quiet to be where sound is heard");
    }

    #[test]
    fn a_shared_meter_reads_the_same_for_every_app() {
        let app = |level| Session { pid: 1, name: String::new(), meter: None, volume: None, level };
        let output = |levels: &[f32]| Output {
            id: String::new(),
            name: String::new(),
            card: String::new(),
            meter: None,
            level: 0.0,
            apps: levels.iter().map(|l| app(*l)).collect(),
        };
        // Sonar's Gaming output while VALORANT played: Discord, MimiClip,
        // VALORANT and SteelSeries' capture service all at −7.2 dB.
        assert!(output(&[0.437, 0.437, 0.437, 0.437]).shared_meter());
        // Sonar's Media output: Spotify at −1 dB, MimiClip at −50 dB.
        assert!(!output(&[0.89, 0.003]).shared_meter());
        assert!(!output(&[0.89]).shared_meter(), "one app can't tell");
        assert!(!output(&[0.0, 0.0]).shared_meter(), "silence can't tell");
    }

    #[test]
    fn notices_name_the_app_and_where_it_is_heard() {
        let (title, body) = message(&Lost {
            app: Some("Spotify"),
            on: "SteelSeries Sonar - Media",
            track: "Music",
            heard: Some("Headphones (MOMENTUM 4)"),
            fell_back: true,
            emptied: &["Chat", "Music"],
        });
        assert_eq!(title, "Spotify can't be recorded on its own");
        assert!(body.starts_with("Spotify plays through SteelSeries Sonar - Media, which takes its sound"), "{body}");
        assert!(body.contains("Game now records everything you hear on Headphones (MOMENTUM 4), so Chat and Music stay empty."), "{body}");
        assert!(body.ends_with("set its output to Headphones (MOMENTUM 4) in Windows' Volume mixer."), "{body}");
        let (title, body) =
            message(&Lost { app: Some("Spotify"), on: "Sonar - Media", track: "Music", heard: None, fell_back: false, emptied: &[] });
        assert_eq!(title, "Spotify can't be recorded on its own");
        assert!(body.contains("so Music doesn't get it"), "{body}");
        assert!(body.contains("the device you hear it on"), "{body}");
        let (title, body) =
            message(&Lost { app: None, on: "Sonar - Media", track: "Music", heard: Some("Headphones"), fell_back: false, emptied: &[] });
        assert_eq!(title, "Music is recording silence");
        assert!(body.ends_with("Pick Headphones, where you hear it, for Music in Settings › Audio."), "{body}");
        let (title, _) =
            message(&Lost { app: None, on: "Sonar - Gaming", track: "Game", heard: Some("Headphones"), fell_back: true, emptied: &[] });
        assert_eq!(title, "Game now records Headphones");
        assert_eq!(app_label("spotify"), "Spotify");
        assert_eq!(app_label(""), "");
    }

    /// Records the default tracks for a while, printing each track's level
    /// every second and any notice.
    /// `cargo test --bin mimiclip live_levels -- --ignored --nocapture`
    /// `MIMICLIP_PROBE_DEVICE=Music=MOMENTUM` records the first device whose
    /// name has "MOMENTUM" in it for Music. `MIMICLIP_PROBE_SECS` sets how long.
    #[test]
    #[ignore = "diagnostic: needs apps playing audio"]
    fn live_levels() {
        struct Sink {
            pcm: Vec<f32>,
            blocks: usize,
        }
        impl Write for Sink {
            fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
                if self.blocks == 0 {
                    return Err(std::io::ErrorKind::BrokenPipe.into());
                }
                self.blocks -= 1;
                self.pcm.extend(b.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)));
                Ok(b.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let secs: usize = std::env::var("MIMICLIP_PROBE_SECS").ok().and_then(|s| s.parse().ok()).unwrap_or(12);
        let mut tracks = AudioTrack::defaults();
        if let Ok(pick) = std::env::var("MIMICLIP_PROBE_DEVICE")
            && let Some((kind, name)) = pick.split_once('=')
        {
            let d = devices().into_iter().find(|d| d.name.contains(name)).expect("no such device");
            let t = tracks.iter_mut().find(|t| t.kind.label() == kind).expect("no such track");
            println!("{kind} records {}", d.name);
            t.device = d.id;
        }
        let mut sink = Sink { pcm: vec![], blocks: secs * 100 };
        let start = Instant::now();
        let stamp = move || format!("{:>5.1}s", start.elapsed().as_secs_f32());
        capture(&mut sink, tracks.clone(), |s| println!("{} log: {s}", stamp()), |t, b| println!("{} NOTICE: {t}\n        {b}", stamp()))
            .unwrap();
        let stride = tracks.len() * 2;
        let db = |v: f32| if v > 0.0 { 20.0 * v.log10() } else { -999.0 };
        println!("  sec {}", tracks.iter().map(|t| format!("{:>10}", t.kind.label())).collect::<String>());
        for (n, second) in sink.pcm.chunks(48000 * stride).enumerate() {
            let peaks: Vec<f32> = (0..tracks.len())
                .map(|t| second.chunks_exact(stride).fold(0f32, |m, f| m.max(f[2 * t].abs()).max(f[2 * t + 1].abs())))
                .collect();
            println!("{n:>5} {}", peaks.iter().map(|p| format!("{:>7.1} dB", db(*p))).collect::<String>());
        }
    }

    /// Windows' meter reads an app before its own mute and volume, and its
    /// recording comes after them. `Session::heard` must follow the recording.
    /// Plays a −66 dB tone muted, then at half volume.
    #[test]
    #[ignore = "requires Windows audio service"]
    fn muted_apps_read_as_silent() {
        use windows::Win32::Media::Audio::IAudioSessionControl;
        initialize_mta().ok().unwrap();
        let mut client = DeviceEnumerator::new().unwrap().get_default_device(Direction::Render).unwrap().get_iaudioclient().unwrap();
        client.initialize_client(&format(), Direction::Render, mode(), None).unwrap();
        let render = client.get_audiorenderclient().unwrap();
        let control: IAudioSessionControl = unsafe { client.as_iaudioclient().GetService() }.unwrap();
        let session = Session { pid: 0, name: String::new(), meter: control.cast().ok(), volume: control.cast().ok(), level: 0.0 };
        let volume = session.volume.clone().unwrap();
        unsafe { volume.SetMute(true, std::ptr::null()) }.unwrap();
        client.start_stream().unwrap();
        let tone: Vec<u8> = (0..FRAMES * 2).flat_map(|i| ((((i / 2) as f32) * 0.06).sin() * 0.0005).to_le_bytes()).collect();
        let play = || {
            let (mut meter, mut heard) = (0f32, 0f32);
            for _ in 0..120 {
                while client.get_available_space_in_frames().unwrap() >= FRAMES as u32 {
                    render.write_to_device(&tone, None).unwrap();
                }
                meter = meter.max(unsafe { session.meter.as_ref().unwrap().GetPeakValue() }.unwrap());
                heard = heard.max(session.heard().unwrap());
                thread::sleep(BLOCK);
            }
            (meter, heard)
        };
        let (meter, heard) = play();
        assert!(meter > 0.0003, "Windows' meter reads the muted tone: {meter}");
        assert_eq!(heard, 0.0);
        unsafe {
            volume.SetMute(false, std::ptr::null()).unwrap();
            volume.SetMasterVolume(0.5, std::ptr::null()).unwrap();
        }
        let (meter, heard) = play();
        unsafe { volume.SetMute(true, std::ptr::null()) }.unwrap();
        assert!(heard > 0.0 && heard < meter * 0.3, "half volume reads about −12 dB: {meter} → {heard}");
    }

    #[test]
    #[ignore = "requires Windows audio service"]
    fn process_loopback_opens() {
        initialize_mta().ok().unwrap();
        let client = AudioClient::new_application_loopback_client(std::process::id(), true).unwrap();
        let mut src = Source::new(client, 0).unwrap();
        // Render a near-silent test signal into our own session and verify
        // we receive actual samples through the per-process capture client.
        let tone: Vec<_> = (0..48000).flat_map(|i| ((i as f32 * 0.06).sin() * 0.00001).to_le_bytes()).collect();
        let playback = thread::spawn(move || render(&mut tone.as_slice()).unwrap());
        let mut heard = false;
        for _ in 0..70 {
            let mut samples = [0.; 960];
            src.mix(&mut samples, 2).unwrap();
            heard |= samples.iter().any(|s| s.abs() > 1e-8);
            thread::sleep(BLOCK);
        }
        playback.join().unwrap();
        assert!(heard, "No loopback audio samples received");
    }
}

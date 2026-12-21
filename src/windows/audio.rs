//! WASAPI sessions are mixed into one interleaved pipe. Each enabled channel
//! owns one stereo pair. Silence keeps the timeline running between sessions.
use crate::config::{AudioTrack, TrackKind};
use crate::diagnostics as diag;
use std::{
    collections::{BTreeMap, VecDeque},
    io::{Read, Write},
    thread,
    time::{Duration, Instant},
};
use wasapi::*;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
const FRAMES: usize = 480;
const BLOCK: Duration = Duration::from_millis(10);

fn format() -> WaveFormat {
    WaveFormat::new(32, 32, SampleType::Float, 48000, 2, None)
}
fn mode() -> StreamMode {
    StreamMode::PollingShared { autoconvert: true, buffer_duration_hns: 600_000 }
}

pub fn microphones() -> Vec<(String, String)> {
    if initialize_mta().is_err() {
        return vec![];
    }
    let Ok(devs) = DeviceEnumerator::new().and_then(|e| e.get_device_collection(Direction::Capture)) else { return vec![] };
    (&devs).into_iter().flatten().filter_map(|d| Some((d.get_id().ok()?, d.get_friendlyname().ok()?))).collect()
}

fn sessions(devs: &DeviceEnumerator) -> Result<BTreeMap<u32, String>> {
    let mut names = BTreeMap::new();
    for device in (&devs.get_device_collection(Direction::Render)?).into_iter().flatten() {
        let Ok(list) = device.get_iaudiosessionmanager().and_then(|m| m.get_audiosessionenumerator()) else { continue };
        for session in (&list).into_iter().flatten() {
            if !matches!(session.get_state(), Ok(SessionState::Active)) {
                continue;
            }
            let Ok(pid) = session.get_process_id() else { continue };
            if pid == 0 || pid == std::process::id() {
                continue;
            }
            if let Some(p) = crate::desktop::process_path(pid)
                && let Some(name) = p.file_stem()
            {
                names.insert(pid, name.to_string_lossy().to_lowercase());
            }
        }
    }
    Ok(names)
}

pub fn apps() -> Vec<String> {
    thread::spawn(|| -> Result<Vec<String>> {
        initialize_mta().ok()?;
        let mut v: Vec<_> = sessions(&DeviceEnumerator::new()?)?.into_values().collect();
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
}
impl Source {
    fn new(mut client: AudioClient, pair: usize) -> Result<Self> {
        client.initialize_client(&format(), Direction::Capture, mode(), None)?;
        let input = client.get_audiocaptureclient()?;
        client.start_stream()?;
        Ok(Self { _client: client, input, pair, samples: VecDeque::new() })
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
                dst[2 * self.pair + ch] += f32::from_le_bytes(src[ch * 4..ch * 4 + 4].try_into().unwrap());
            }
        }
        self.samples.drain(..n * 8);
        Ok(())
    }
}

fn route(tracks: &[AudioTrack], name: &str) -> Option<usize> {
    tracks
        .iter()
        .position(|t| {
            matches!(t.kind, TrackKind::Chat | TrackKind::Music) && t.apps.iter().any(|s| s.to_lowercase().trim_end_matches(".exe") == name)
        })
        .or_else(|| tracks.iter().position(|t| t.kind == TrackKind::Game))
}

fn microphone(devs: &DeviceEnumerator, t: &AudioTrack, pair: usize) -> Result<Source> {
    let device = if t.device.is_empty() || t.device == "default_input" {
        devs.get_default_device(Direction::Capture)?
    } else {
        devs.get_device(&t.device)?
    };
    Source::new(device.get_iaudioclient()?, pair)
}
fn desktop(devs: &DeviceEnumerator, pair: usize) -> Result<Source> {
    Source::new(devs.get_default_device(Direction::Render)?.get_iaudioclient()?, pair)
}

pub fn capture(mut pipe: impl Write, tracks: Vec<AudioTrack>, log: impl Fn(String)) -> Result<()> {
    initialize_mta().ok()?;
    let devs = DeviceEnumerator::new()?;
    let mut sources = BTreeMap::new();
    let mut split = tracks.iter().any(|t| matches!(t.kind, TrackKind::Chat | TrackKind::Music));
    let game = tracks.iter().position(|t| t.kind == TrackKind::Game);
    let stride = tracks.len() * 2;
    let mut pcm = vec![0f32; FRAMES * stride];
    let mut bytes = Vec::with_capacity(pcm.len() * 4);
    let mut next = Instant::now();
    let mut refresh = next;
    let mut last_sources = None;
    diag::info("Audio", format!("WASAPI | 48 kHz stereo | split={split} | {} pairs", tracks.len()));
    loop {
        if Instant::now() >= refresh {
            refresh = Instant::now() + Duration::from_millis(750);
            if let Some(i) = tracks.iter().position(|t| t.kind == TrackKind::Mic)
                && !sources.contains_key(&0)
            {
                match microphone(&devs, &tracks[i], i) {
                    Ok(s) => {
                        diag::info("Audio", "Microphone capture started");
                        sources.insert(0, s);
                    }
                    Err(e) => log(format!("Mic unavailable: {e}")),
                }
            }
            if split && let Ok(active) = sessions(&devs) {
                sources.retain(|pid, _| *pid == 0 || active.contains_key(pid));
                for (pid, name) in active {
                    if sources.contains_key(&pid) {
                        continue;
                    }
                    let Some(pair) = route(&tracks, &name) else { continue };
                    let source =
                        AudioClient::new_application_loopback_client(pid, true).map_err(Into::into).and_then(|c| Source::new(c, pair));
                    match source {
                        Ok(s) => {
                            diag::detail("Audio", format!("New session routed to {:?}", tracks[pair].kind));
                            sources.insert(pid, s);
                        }
                        Err(e) => {
                            log(format!("Cannot isolate {name} ({e}). Using full desktop audio for Game."));
                            split = false;
                            sources.retain(|pid, _| *pid == 0);
                            break;
                        }
                    }
                }
            }
            if !split
                && let Some(i) = game
                && !sources.contains_key(&u32::MAX)
            {
                match desktop(&devs, i) {
                    Ok(s) => {
                        diag::info("Audio", "Desktop loopback started");
                        sources.insert(u32::MAX, s);
                    }
                    Err(e) => log(format!("Desktop audio unavailable: {e}")),
                }
            }
            if last_sources != Some(sources.len()) {
                last_sources = Some(sources.len());
                diag::detail("Audio", format!("{} active sources", sources.len()));
            }
        }
        pcm.fill(0.0);
        sources.retain(|_, source| match source.mix(&mut pcm, stride) {
            Ok(()) => true,
            Err(e) => {
                log(format!("Audio device lost: {e}"));
                false
            }
        });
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

use super::{Film, Quality, Shape, fitted, frame_size, quiet, seconds};
use crate::encoders::Encoder;
use crate::export::{self, Job, Scratch, Work, output_size, scratch_file};
use eframe::egui;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const SHORTEST: f64 = 0.5;
const FADE: f64 = 0.3;
const LAST_FADE: f64 = 2.0;

#[derive(Clone, Debug)]
pub struct Piece {
    pub film: Film,
    pub name: String,
    pub from: f64,
    pub to: f64,
    pub volume: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Join {
    #[default]
    Cut,
    Fade,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Song {
    pub path: PathBuf,
    pub secs: f64,
    pub from: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MontageLook {
    pub shape: Shape,
    pub fills: bool,
    pub join: Join,
    pub song_volume: f32,
    pub clips_volume: f32,
}

impl Default for MontageLook {
    fn default() -> Self {
        MontageLook { shape: Shape::Wide, fills: true, join: Join::Cut, song_volume: 0.6, clips_volume: 1.0 }
    }
}

#[derive(Clone, Debug)]
pub struct Montage {
    pub pieces: Vec<Piece>,
    pub song: Option<Song>,
    pub look: MontageLook,
}

impl Piece {
    pub fn secs(&self) -> f64 {
        (self.to - self.from).max(SHORTEST.min(self.film.secs()))
    }

    fn frames(&self, fps: f64) -> u64 {
        (self.secs() * fps).round().max(1.0) as u64
    }

    pub fn trim(&mut self, from: f64, to: f64) {
        let whole = self.film.secs();
        let least = SHORTEST.min(whole);
        let from = from.clamp(0.0, whole - least);
        (self.from, self.to) = (from, to.clamp(from + least, whole));
    }

    pub fn keep_around(&mut self, moment: f64, secs: f64) {
        let whole = self.film.secs();
        let from = (moment - secs * 0.65).clamp(0.0, (whole - secs).max(0.0));
        self.trim(from, from + secs);
    }
}

pub fn song_fade(secs: f64) -> f64 {
    LAST_FADE.min(secs / 3.0)
}

pub fn loudest(peaks: &[f32], secs: f64) -> Option<f64> {
    let wide = ((3.0 / secs.max(0.1) * peaks.len() as f64) as usize).clamp(1, peaks.len().max(1));
    let power: Vec<f32> = peaks.windows(wide).map(|w| w.iter().map(|p| p * p).sum()).collect();
    let (at, most) = power.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1))?;
    (*most > 1e-4).then_some((at as f64 + wide as f64 / 2.0) / peaks.len() as f64 * secs)
}

pub fn sound_secs(path: &Path) -> Option<f64> {
    let out = crate::process::command("ffprobe")
        .args(["-v", "error", "-select_streams", "a:0", "-show_entries", "stream=codec_type:format=duration", "-of", "json"])
        .arg(path)
        .stdin(Stdio::null())
        .output()
        .ok()?;
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    v["streams"][0]["codec_type"].as_str()?;
    v["format"]["duration"].as_str()?.parse().ok().filter(|s| *s > 0.1)
}

struct Parts {
    video: Scratch,
    sound: Scratch,
    secs: f64,
}

fn listed(parts: &[Parts], which: impl Fn(&Parts) -> &Path) -> Result<Scratch, String> {
    let list = Scratch(scratch_file("montage").with_extension("txt"));
    let mut text = String::from("ffconcat version 1.0\n");
    for p in parts {
        let file = which(p).to_string_lossy().replace('\'', "'\\''");
        text.push_str(&format!("file '{file}'\nduration {:.6}\n", p.secs));
    }
    std::fs::write(&list.0, text).map_err(|e| format!("The list of clips couldn't be saved: {e}"))?;
    Ok(list)
}

impl Montage {
    pub fn secs(&self) -> f64 {
        self.pieces.iter().map(Piece::secs).sum()
    }

    pub fn size(&self) -> (u32, u32) {
        frame_size(self.look.shape, &self.pieces.iter().map(|p| &p.film).collect::<Vec<_>>())
    }

    pub fn at(&self, t: f64) -> Option<(usize, f64)> {
        let mut begins = 0.0;
        for (i, p) in self.pieces.iter().enumerate() {
            if t < begins + p.secs() - 0.001 {
                return Some((i, p.from + (t - begins).max(0.0)));
            }
            begins += p.secs();
        }
        None
    }

    pub fn begins(&self, i: usize) -> f64 {
        self.pieces[..i.min(self.pieces.len())].iter().map(Piece::secs).sum()
    }

    fn fades(&self, i: usize, secs: f64) -> (f64, f64) {
        let fade = FADE.min(secs / 3.0);
        match self.look.join {
            Join::Cut => (0.0, 0.0),
            Join::Fade => (if i == 0 { 0.0 } else { fade }, if i + 1 == self.pieces.len() { (secs / 3.0).min(1.0) } else { fade }),
        }
    }

    pub fn dark(&self, t: f64) -> f32 {
        let Some((i, at)) = self.at(t) else { return 0.0 };
        let (secs, at) = (self.pieces[i].secs(), at - self.pieces[i].from);
        let (begin, end) = self.fades(i, secs);
        let left = |gone: f64, fade: f64| if fade > 0.0 { (1.0 - gone / fade).clamp(0.0, 1.0) } else { 0.0 };
        left(at, begin).max(left(secs - at, end)) as f32
    }

    fn part(&self, q: &Quality, enc: &Encoder, i: usize, to: &Parts) -> Command {
        let (p, args) = (&self.pieces[i], q.args(enc));
        let (frames, (w, h)) = (p.frames(q.fps), q.size);
        let secs = frames as f64 / q.fps;
        let mut cmd = quiet(enc.command(), &args);
        seconds(&mut cmd, p.from, secs + 0.1);
        cmd.arg("-i").arg(&p.film.path);
        let (begin, end) = self.fades(i, secs);
        let fades = |filter: &str| -> String {
            let begins = if begin > 0.0 { format!(",{filter}=t=in:st=0:d={begin:.3}") } else { String::new() };
            let ends = if end > 0.0 { format!(",{filter}=t=out:st={:.3}:d={end:.3}", secs - end) } else { String::new() };
            begins + &ends
        };
        let tone = crate::hdr::to_normal(p.film.probe.hdr);
        let picture = format!(
            "[0:v:0]{},{tone}setsar=1,fps={:.3},tpad=stop_mode=clone:stop=-1{},{}[vout]",
            fitted(w, h, self.look.fills),
            q.fps,
            fades("fade"),
            args.filter_tail
        );
        let volume = p.volume * self.look.clips_volume;
        let sound = match p.film.sound(0, "") {
            Some(s) if volume > 0.001 => format!("{s},volume={volume:.3},apad{},atrim=duration={secs:.6}[aout]", fades("afade")),
            _ => format!("anullsrc=r=48000:cl=stereo,atrim=duration={secs:.6}[aout]"),
        };
        cmd.args(["-filter_complex", &format!("{picture};{sound}"), "-map", "[vout]"]).args(&args.codec);
        cmd.args(["-frames:v", &frames.to_string(), "-an"]).arg(&to.video.0);
        cmd.args(["-map", "[aout]", "-c:a", "pcm_s16le"]).arg(&to.sound.0);
        cmd
    }

    fn join(&self, on: &Work, q: &Quality, parts: &[Parts], out: &Path) -> Result<(), String> {
        let (video, sound) = (listed(parts, |p| &p.video.0)?, listed(parts, |p| &p.sound.0)?);
        let secs: f64 = parts.iter().map(|p| p.secs).sum();
        let mut cmd = crate::process::command("ffmpeg");
        cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y"]);
        for list in [&video, &sound] {
            cmd.args(["-f", "concat", "-safe", "0", "-i"]).arg(&list.0);
        }
        let song = self.song.as_ref().filter(|_| self.look.song_volume > 0.001);
        let mix = match song {
            None => "[1:a]anull[aout]".to_string(),
            Some(s) => {
                cmd.args(["-stream_loop", "-1", "-ss", &format!("{:.3}", s.from), "-i"]).arg(&s.path);
                let fade = song_fade(secs);
                format!(
                    "[2:a:0]aresample=48000,aformat=channel_layouts=stereo,volume={:.3},afade=t=out:st={:.3}:d={fade:.3}[song];\
                     [1:a][song]amix=inputs=2:normalize=0:duration=first,alimiter=limit=0.97:level=disabled[aout]",
                    self.look.song_volume,
                    secs - fade
                )
            }
        };
        cmd.args(["-filter_complex", &mix, "-map", "0:v:0", "-c:v", "copy", "-map", "[aout]"]);
        cmd.args(["-c:a", "aac", "-b:a", &format!("{}k", q.audio_kbps.max(160)), "-ac", "2"]);
        cmd.args(["-map_metadata", "-1", "-t", &format!("{secs:.4}"), "-movflags", "+faststart"]).arg(out);
        on.set("Putting it together…", 0.93);
        on.ffmpeg(cmd, secs, 0.93, 1.0)
    }

    fn make(&self, on: &Work, q: &Quality, out: &Path) -> Result<u64, String> {
        if let Some(gone) = self.pieces.iter().find(|p| !p.film.path.is_file()) {
            return Err(format!("“{}” isn't there any more.", gone.name));
        }
        if self.song.as_ref().is_some_and(|s| !s.path.is_file()) {
            return Err("The song isn't there any more. Pick it again.".into());
        }
        let whole = self.secs().max(0.1);
        q.with_encoder(on, |enc| {
            let mut parts: Vec<Parts> = vec![];
            for (i, p) in self.pieces.iter().enumerate() {
                let (name, secs) = (scratch_file("montage"), p.frames(q.fps) as f64 / q.fps);
                let part = Parts { video: Scratch(name.with_extension("mp4")), sound: Scratch(name.with_extension("wav")), secs };
                let along = |t: f64| (t / whole * 0.93) as f32;
                let (lo, hi) = (along(self.begins(i)), along(self.begins(i) + p.secs()));
                on.set(format!("Clip {} of {}…", i + 1, self.pieces.len()), lo);
                on.ffmpeg(self.part(q, enc, i, &part), secs, lo, hi)?;
                parts.push(part);
            }
            self.join(on, q, &parts, out)
        })?;
        output_size(out)
    }
}

pub fn start(montage: Montage, q: Quality, out: PathBuf, ctx: egui::Context) -> Job {
    crate::diagnostics::info("Export", format!("Montage of {} clips | {:.1} s", montage.pieces.len(), montage.secs()));
    export::launch(out, ctx, move |on, part| montage.make(on, &q, part))
}

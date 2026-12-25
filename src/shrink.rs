use crate::encoders::{self, Codec, Encoder, RateControl};
use crate::export::{self, Job, Scratch, Work};
use crate::library::{Clip, to_trash, unique_path};
use crate::media::{self, Probe};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const MOST_FPS: f64 = 60.0;
const AUDIO_KBPS: u32 = 160;
const WORTH_IT: f64 = 0.7;
const STILL_WORTH_IT: f64 = 0.85;
const SAVES_AT_LEAST: u64 = 3_000_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Goal {
    pub size: (u32, u32),
    pub fps: f64,
    pub codec: Codec,
    pub kbps: u32,
    pub bytes: u64,
}

pub struct Order {
    clip: PathBuf,
    probe: Probe,
    goal: Goal,
    encoder: Encoder,
    fallback: Option<Encoder>,
    bin: fn(&Path) -> Result<(), String>,
}

fn codec_for(probe: &Probe, list: Option<&[Encoder]>) -> Option<Codec> {
    let own = match probe.vcodec.as_str() {
        "hevc" => Codec::Hevc,
        "av1" => Codec::Av1,
        _ => Codec::H264,
    };
    let there = |codec| list.is_none_or(|l| l.iter().any(|e| e.codec == codec));
    [own, Codec::H264].into_iter().find(|c| there(*c) && (probe.hdr.is_none() || *c != Codec::H264))
}

fn kind(clip: &Path) -> Option<String> {
    let ext = clip.extension()?.to_str()?.to_ascii_lowercase();
    matches!(ext.as_str(), "mp4" | "mkv" | "mov").then_some(ext)
}

pub fn goal(clip: &Clip, mbps: u32, list: Option<&[Encoder]>) -> Option<Goal> {
    let p = clip.meta.probe.as_ref().filter(|p| p.duration >= 1.0)?;
    kind(&clip.path)?;
    if clip.meta.shrunk.is_some_and(|before| before <= mbps) {
        return None;
    }
    let codec = codec_for(p, list)?;
    let (kbps, fps) = (mbps * 1000, p.fps.clamp(1.0, MOST_FPS));
    let bytes = (f64::from(kbps + AUDIO_KBPS * p.audio_streams as u32) * 125.0 * p.duration) as u64;
    if bytes as f64 > clip.size as f64 * WORTH_IT || clip.size - bytes < SAVES_AT_LEAST {
        return None;
    }
    Some(Goal { size: export::fitting(p, f64::from(kbps), fps, codec.efficiency()), fps, codec, kbps, bytes })
}

fn look(file: &Path) -> Result<(u64, SystemTime), String> {
    std::fs::metadata(file).and_then(|m| Ok((m.len(), m.modified()?))).map_err(|e| format!("The clip can't be read: {e}"))
}

impl Order {
    pub fn new(clip: &Clip, goal: Goal, list: &[Encoder], key: &str) -> Option<Order> {
        let (encoder, fallback) = encoders::for_export(list, key, goal.codec);
        let fits = |e: &Encoder| e.codec == goal.codec;
        Some(Order {
            clip: clip.path.clone(),
            probe: clip.meta.probe.clone()?,
            encoder: encoder.filter(fits)?,
            fallback: fallback.filter(fits),
            goal,
            bin: to_trash,
        })
    }

    fn convert(&self, on: &Work, enc: &Encoder, out: &Path) -> Result<(), String> {
        let (goal, probe) = (&self.goal, &self.probe);
        let mut args = encoders::encoder_args(enc, RateControl::Bitrate { kbps: goal.kbps, two_pass_ok: false }, goal.fps.round() as u32);
        let light = if probe.hdr.is_some() {
            encoders::keep_hdr(enc, &mut args);
            crate::hdr::to_hdr10()
        } else {
            ""
        };
        let size = format!("scale={}:{}:flags=lanczos,{light}setsar=1", goal.size.0, goal.size.1);
        let rate = format!("fps={:.3}", goal.fps);
        let steps = if probe.fps > goal.fps + 1.0 { [rate, size] } else { [size, rate] };
        let mut cmd = enc.command();
        crate::process::step_back(&mut cmd);
        cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y"]).args(&args.global).arg("-i").arg(&self.clip);
        cmd.args(["-filter_complex", &format!("[0:v:0]{},{}[v]", steps.join(","), args.filter_tail), "-map", "[v]"]).args(&args.codec);
        cmd.args(["-map", "0:a?", "-c:a", "copy"]);
        export::keep_names(&mut cmd, &probe.audio_titles);
        if probe.only_changes {
            cmd.args(["-metadata", "description="]);
        }
        if kind(out).is_some_and(|ext| ext != "mkv") {
            cmd.args(["-movflags", "+faststart"]);
        }
        cmd.arg(out);
        on.ffmpeg(cmd, probe.duration, 0.0, 0.98)
    }

    fn is_whole(&self, now: &Probe) -> bool {
        let was = &self.probe;
        (now.width, now.height) == self.goal.size
            && (now.audio_streams, now.hdr) == (was.audio_streams, was.hdr)
            && (now.duration - was.duration).abs() <= 0.5 + was.duration * 0.002
    }

    fn swap(&self, small: &Path, made: SystemTime) -> Result<(), String> {
        let kept = std::fs::File::options().write(true).open(small).and_then(|f| f.sync_all().and_then(|()| f.set_modified(made)));
        kept.map_err(|e| format!("The smaller copy can't keep the clip's date: {e}"))?;
        let part = |p: Option<&std::ffi::OsStr>| p.unwrap_or_default().to_string_lossy().into_owned();
        let (name, ext) = (part(self.clip.file_stem()), part(self.clip.extension()));
        let original = unique_path(self.clip.parent().unwrap_or(Path::new(".")), &format!("{name} (original)"), &ext);
        std::fs::rename(&self.clip, &original).map_err(|e| format!("The clip is being used right now: {e}"))?;
        if let Err(e) = std::fs::rename(small, &self.clip) {
            let _ = std::fs::rename(&original, &self.clip);
            return Err(format!("The smaller copy couldn't take the clip's place: {e}"));
        }
        match (self.bin)(&original) {
            Err(e) if original.exists() => {
                let _ = std::fs::rename(&self.clip, small);
                let _ = std::fs::rename(&original, &self.clip);
                Err(format!("The original couldn't go to the trash: {e}"))
            }
            _ => Ok(()),
        }
    }

    fn make(&self, on: &Work) -> Result<(PathBuf, u64), String> {
        let before = look(&self.clip)?;
        let small = Scratch(export::partial_path(&self.clip));
        on.set("Making it smaller…", 0.0);
        on.with_encoder(&self.encoder, self.fallback.as_ref(), |enc| self.convert(on, enc, &small.0))?;
        let bytes = export::output_size(&small.0)?;
        if !media::probe(&small.0).is_some_and(|now| self.is_whole(&now)) {
            return Err("The smaller copy isn't complete.".into());
        }
        if bytes as f64 > before.0 as f64 * STILL_WORTH_IT {
            return Ok((self.clip.clone(), before.0));
        }
        if look(&self.clip)? != before || on.cancelled() {
            return Err("The clip changed in the meantime.".into());
        }
        self.swap(&small.0, before.1)?;
        Ok((self.clip.clone(), bytes))
    }
}

pub fn start(order: Order, ctx: eframe::egui::Context) -> Job {
    let Goal { size: (w, h), fps, kbps, .. } = order.goal;
    crate::diagnostics::info(
        "Export",
        format!("Making an old clip smaller | {w} x {h} | {fps:.0} FPS | {kbps} kbps | {}", order.encoder.label()),
    );
    export::run(ctx, move |on| order.make(on))
}

#[cfg(test)]
mod tests;

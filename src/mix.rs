use crate::encoders::{self, Codec, Encoder, EncoderArgs, RateControl};
use crate::export::{Work, even};
use crate::media::Probe;
use eframe::egui::{Pos2, Rect, Vec2};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::process::Command;

pub mod angles;
pub mod hear;
pub mod montage;
pub mod preview;
pub mod reel;

const BITS: f64 = 0.14;
const TALL: (u32, u32) = (1080, 1920);
const WIDE: (u32, u32) = (1920, 1080);

#[derive(Clone, Debug, PartialEq)]
pub struct Film {
    pub path: PathBuf,
    pub probe: Probe,
}

impl Film {
    pub fn secs(&self) -> f64 {
        self.probe.duration.max(0.05)
    }

    fn sound(&self, input: usize, out: &str) -> Option<String> {
        let n = self.probe.audio_streams;
        let all: String = (0..n).map(|k| format!("[{input}:a:{k}]")).collect();
        match n {
            0 => None,
            1 => Some(format!("{all}aresample=48000,aformat=channel_layouts=stereo{out}")),
            _ => Some(format!("{all}amix=inputs={n}:normalize=0:duration=longest,aresample=48000,aformat=channel_layouts=stereo{out}")),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Shape {
    #[default]
    Wide,
    Tall,
}

#[derive(Clone, Debug)]
pub struct Quality {
    pub size: (u32, u32),
    pub fps: f64,
    pub codec: Codec,
    pub encoder: Option<Encoder>,
    pub fallback: Option<Encoder>,
    pub audio_kbps: u32,
}

impl Quality {
    pub fn new(size: (u32, u32), films: &[&Film], list: &[Encoder], key: &str, codec: Codec, audio_kbps: u32) -> Quality {
        let (encoder, fallback) = encoders::for_export(list, key, codec);
        let fps = films.iter().map(|f| f.probe.fps).fold(0.0, f64::max).clamp(24.0, 60.0);
        Quality { size, fps, codec, encoder: encoder.or_else(|| fallback.clone()), fallback, audio_kbps }
    }

    fn kbps(&self) -> u32 {
        let pixels = f64::from(self.size.0) * f64::from(self.size.1);
        (pixels * self.fps * BITS * self.codec.efficiency() / 1000.0).max(1500.0) as u32
    }

    pub fn bytes(&self, secs: f64) -> u64 {
        (f64::from(self.kbps() + self.audio_kbps * 2) * 125.0 * secs) as u64
    }

    fn args(&self, enc: &Encoder) -> EncoderArgs {
        encoders::encoder_args(enc, RateControl::Bitrate { kbps: self.kbps(), two_pass_ok: false }, self.fps.round() as u32)
    }

    fn with_encoder(&self, on: &Work, make: impl Fn(&Encoder) -> Result<(), String>) -> Result<(), String> {
        on.with_encoder(self.encoder.as_ref().ok_or("No video encoder was found.")?, self.fallback.as_ref(), make)
    }
}

pub fn frame_size(shape: Shape, films: &[&Film]) -> (u32, u32) {
    let most =
        films.iter().map(|f| (f.probe.width, f.probe.height)).filter(|(w, h)| w > h).max_by_key(|(w, h)| u64::from(*w) * u64::from(*h));
    match (shape, most) {
        (Shape::Tall, _) => TALL,
        (Shape::Wide, None) => WIDE,
        (Shape::Wide, Some((w, h))) => {
            let scale = (2160.0 / f64::from(h)).min(1.0);
            (even(f64::from(w) * scale), even(f64::from(h) * scale))
        }
    }
}

pub fn fitted(w: u32, h: u32, fills: bool) -> String {
    if fills {
        format!("scale={w}:{h}:force_original_aspect_ratio=increase:flags=bicubic,crop={w}:{h}")
    } else {
        format!("scale={w}:{h}:force_original_aspect_ratio=decrease:flags=bicubic,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2")
    }
}

pub fn shown_part(at: Rect, picture: Vec2, fills: bool) -> (Rect, Rect) {
    let (whole, ours, theirs) = (Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), at.aspect_ratio(), picture.x / picture.y.max(1.0));
    let ratio = (ours / theirs).min(theirs / ours);
    let cut = if (ours > theirs) == fills { Vec2::new(1.0, ratio) } else { Vec2::new(ratio, 1.0) };
    if fills { (at, Rect::from_center_size(whole.center(), cut)) } else { (Rect::from_center_size(at.center(), at.size() * cut), whole) }
}

fn seconds(cmd: &mut Command, skip: f64, take: f64) {
    cmd.args(["-ss", &format!("{:.4}", skip.max(0.0)), "-t", &format!("{take:.4}")]);
}

fn quiet(mut cmd: Command, args: &EncoderArgs) -> Command {
    cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y"]).args(&args.global);
    cmd
}

#[cfg(test)]
mod tests;

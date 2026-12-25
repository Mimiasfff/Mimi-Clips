use super::angles::{Angles, Window, window};
use super::{
    Film,
    montage::{Song, song_fade},
};
use crate::media::{Picture, Player, Reel, RgbaFrame, frame_at, player_input, sound_command, to_speakers};
use eframe::egui::{Context, Pos2, Rect, Vec2};
use std::process::{Command, Stdio};

const TILE: [u32; 3] = [1280, 960, 720];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sheet {
    pub across: usize,
    pub down: usize,
    pub tile: (usize, usize),
}

fn all_of(angles: &Angles, from: f64, len: f64) -> Vec<(Film, Window)> {
    angles.all.iter().map(|a| (a.film.clone(), window(a.ahead, a.film.secs(), from, len))).collect()
}

fn inside(film: &Film, (w, h): (usize, usize)) -> (usize, usize) {
    let (fw, fh) = (film.probe.width.max(1) as f64, film.probe.height.max(1) as f64);
    let scale = (w as f64 / fw).min(h as f64 / fh);
    let fit = |x: f64, most: usize| if x + 2.0 >= most as f64 { most } else { (x.round() as usize & !1).max(2) };
    (fit(fw * scale, w), fit(fh * scale, h))
}

impl Sheet {
    pub fn of(angles: &Angles) -> Sheet {
        let n = angles.all.len();
        let main = &angles.all[0].film.probe;
        let tile = crate::media::scaled(TILE[(n - 1).min(2)], main.width, main.height);
        Sheet { across: n.min(2), down: n.div_ceil(2), tile }
    }

    fn corner(&self, i: usize) -> (usize, usize) {
        ((i % self.across) * self.tile.0, (i / self.across) * self.tile.1)
    }

    pub fn size(&self) -> (usize, usize) {
        (self.across * self.tile.0, self.down * self.tile.1)
    }

    pub fn picture(&self, film: &Film, i: usize) -> Rect {
        let ((x, y), (w, h), (sw, sh)) = (self.corner(i), inside(film, self.tile), self.size());
        let at = Pos2::new((x + (self.tile.0 - w) / 2) as f32 / sw as f32, (y + (self.tile.1 - h) / 2) as f32 / sh as f32);
        Rect::from_min_size(at, Vec2::new(w as f32 / sw as f32, h as f32 / sh as f32))
    }

    pub fn still(&self, angles: &Angles, t: f64) -> Picture {
        let (sheet, all) = (*self, all_of(angles, t, 0.1));
        Box::new(move || {
            let pictures: Vec<Option<RgbaFrame>> = std::thread::scope(|s| {
                let work: Vec<_> = all
                    .iter()
                    .map(|(film, win)| s.spawn(move || frame_at(&film.path, win.skip, inside(film, sheet.tile).0 as u32, &film.probe)))
                    .collect();
                work.into_iter().map(|w| w.join().ok().flatten()).collect()
            });
            pictures.iter().any(Option::is_some).then(|| sheet.filled(&pictures))
        })
    }

    fn filled(&self, pictures: &[Option<RgbaFrame>]) -> RgbaFrame {
        let (w, h) = self.size();
        let mut all = RgbaFrame::black(w, h);
        for (i, p) in pictures.iter().enumerate() {
            let Some(p) = p else { continue };
            let (x, y) = self.corner(i);
            let (wide, high) = (p.w.min(self.tile.0), p.h.min(self.tile.1));
            let (x, y) = (x + (self.tile.0 - wide) / 2, y + (self.tile.1 - high) / 2);
            for row in 0..high {
                let (to, from) = (((y + row) * w + x) * 4, row * p.w * 4);
                all.data_mut()[to..to + wide * 4].copy_from_slice(&p.data()[from..from + wide * 4]);
            }
        }
        all
    }
}

#[derive(PartialEq)]
pub struct Cue {
    sheet: Sheet,
    films: Vec<(Film, Window)>,
    from: f64,
    secs: f64,
    fps: f64,
    gains: Vec<f32>,
}

impl Cue {
    pub fn of(angles: &Angles, from: f64) -> Cue {
        let secs = (angles.secs() - from).max(0.05);
        let fastest = angles.all[0].film.probe.fps.clamp(1.0, 60.0);
        let fps = if angles.all.len() > 2 { fastest.min(30.0) } else { fastest };
        Cue { sheet: Sheet::of(angles), films: all_of(angles, from, secs), from, secs, fps, gains: angles.gains(from) }
    }

    pub fn start(&self, wake: &Context) -> Player {
        let frames = ((self.secs * self.fps) - 1e-6).ceil().max(1.0) as u64;
        let (sheet, films, fps) = (self.sheet, self.films.clone(), self.fps);
        let video = move |_: Option<&std::path::Path>, _: u64| {
            let mut cmd = crate::process::command("ffmpeg");
            cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin"]);
            let (mut graph, (w, h)) = (String::new(), sheet.tile);
            for (i, (film, win)) in films.iter().enumerate() {
                cmd.args(["-readrate", "1"]);
                player_input(&mut cmd, &film.path, win.skip, win.take);
                let ((iw, ih), tone) = (inside(film, sheet.tile), crate::hdr::to_normal(film.probe.hdr));
                graph.push_str(&format!(
                    "[{i}:v:0]scale={iw}:{ih}:flags=bilinear,{tone}setsar=1,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2,fps={fps:.3},\
                     tpad=start_mode=clone:start_duration={:.4}:stop_mode=clone:stop=-1[s{i}];",
                    win.wait
                ));
            }
            let n = films.len();
            let spots: Vec<String> = (0..n).map(|i| sheet.corner(i)).map(|(x, y)| format!("{x}_{y}")).collect();
            let inputs: String = (0..n).map(|i| format!("[s{i}]")).collect();
            graph.push_str(&if n == 1 {
                "[s0]format=rgba[out]".to_string()
            } else {
                format!("{inputs}xstack=inputs={n}:layout={}:fill=black,format=rgba[out]", spots.join("|"))
            });
            cmd.args(["-filter_complex", &graph, "-map", "[out]", "-frames:v", &frames.to_string()]);
            cmd.args(["-f", "rawvideo", "-pix_fmt", "rgba", "pipe:1"]);
            cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
            cmd
        };
        let reel = Reel {
            size: self.sheet.size(),
            start: self.from,
            speed: 1.0,
            fps,
            frames,
            hardware: false,
            video: Box::new(video),
            audio: self.sound(),
            volumes: self.gains.clone(),
        };
        Player::run(reel, wake)
    }

    fn sound(&self) -> Option<Command> {
        let (mut cmd, mut graph, mut heard) = (sound_command(), String::new(), vec![]);
        for (i, (film, win)) in self.films.iter().enumerate() {
            player_input(&mut cmd, &film.path, win.skip, win.take);
            let late = (win.wait * 1000.0).round();
            let late = if late > 0.0 { format!(",adelay={late}:all=1") } else { String::new() };
            if let Some(sound) = film.sound(i, "").filter(|_| !win.over) {
                graph.push_str(&format!("{sound}{late},volume@t{i}=volume={:.3}[a{i}];", self.gains[i]));
                heard.push(i);
            }
        }
        let all: String = heard.iter().map(|i| format!("[a{i}]")).collect();
        graph.push_str(&format!("{all}amix=inputs={}:normalize=0:duration=longest", heard.len()));
        (!heard.is_empty()).then(|| to_speakers(cmd, graph))
    }
}

pub fn play_song(song: &Song, from: f64, whole: f64, volume: f32, wake: &Context) -> Player {
    let (mut cmd, len, fade) = (sound_command(), (whole - from).max(0.05), song_fade(whole));
    let begin = if song.secs > 0.1 { (song.from + from) % song.secs } else { 0.0 };
    cmd.args(["-stream_loop", "-1"]);
    player_input(&mut cmd, &song.path, begin, len);
    let graph = format!("[0:a:0]aresample=48000,afade=t=out:st={:.3}:d={fade:.3},volume@t0=volume={volume:.3}", (len - fade).max(0.0));
    let reel = Reel {
        size: (2, 2),
        start: 0.0,
        speed: 1.0,
        fps: 30.0,
        frames: 0,
        hardware: false,
        video: Box::new(|_, _| crate::process::command("ffmpeg")),
        audio: Some(to_speakers(cmd, graph)),
        volumes: vec![volume],
    };
    Player::run(reel, wake)
}

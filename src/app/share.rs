//! Sharing from the library: copy clips to the clipboard, and make a
//! Discord-sized copy in one click.

use super::*;
use crate::export::{self, ExportSettings, Fps, Preset, Res};

/// A "Discord copy" being encoded in the background.
pub struct DiscordJob {
    pub title: String,
    pub job: export::Job,
}

impl App {
    /// Put clips (or screenshots) on the clipboard for Ctrl+V.
    pub(super) fn copy_files(&mut self, files: Vec<PathBuf>) {
        if files.is_empty() {
            return;
        }
        let res = match self.dnd.as_mut() {
            Some(d) => d.copy(&files),
            None => Err("The clipboard isn't available.".into()),
        };
        let what = match files.len() {
            1 if crate::library::is_image(&files[0]) => "Screenshot".to_string(),
            1 => "Clip".to_string(),
            n => format!("{n} files"),
        };
        match res {
            Ok(()) => self.toast(format!("{what} copied · paste it into Discord, a chat or a folder with Ctrl+V"), GREEN()),
            Err(e) => self.toast(format!("Couldn't copy: {e}"), RED()),
        }
    }

    /// Encode a clip to fit Discord's upload limit (Settings › Export),
    /// then copy it to the clipboard.
    pub(super) fn start_discord_copy(&mut self, clip: &Clip) {
        let Some(probe) = clip.meta.probe.clone() else {
            self.toast("Still reading this clip – try again in a second", PINK());
            return;
        };
        if self.discord_jobs.iter().any(|j| j.title == clip.title()) {
            return;
        }
        let mb = self.cfg.discord_mb;
        let s = ExportSettings {
            preset: Preset::Target(mb),
            res: Res::Source,
            crop: None,
            fps: Fps::Source,
            codec: self.cfg.export_codec,
            encoder_key: self.cfg.export_encoder.clone(),
            audio_kbps: self.cfg.export_audio_kbps,
            name: format!("{} (Discord)", clip.title()),
        };
        let segments = vec![(0.0, probe.duration, crate::media::Speed::Normal)];
        let volumes = vec![1.0; probe.audio_streams];
        let plan = export::plan(&s, &probe, clip.size, &segments, &volumes, s.codec.efficiency());
        let encoder = crate::recorder::pick_encoder(&self.encoders, &s.encoder_key, s.codec)
            .filter(|e| e.codec == s.codec)
            .or_else(|| crate::encoders::best_for(&self.encoders, s.codec).cloned());
        let fallback = self.encoders.iter().find(|e| e.name == "libx264").cloned();
        if encoder.is_none() && fallback.is_none() {
            self.toast("No video encoder found – see Settings › Encoders", RED());
            return;
        }
        if !self.has_room_for(plan.est_bytes, "the Discord copy") {
            return;
        }
        let out = export::output_path(&self.cfg.clips_dir, &s.name);
        let job =
            export::start(export::JobInput { src: clip.path.clone(), out, plan, segments, volumes, encoder, fallback }, self.ctx.clone());
        self.toast(format!("Making a {mb:.0} MB copy for Discord…"), BLUE());
        self.discord_jobs.push(DiscordJob { title: clip.title(), job });
    }

    /// Collect finished Discord copies (call every frame).
    pub(super) fn poll_discord(&mut self) {
        let mut done = vec![];
        self.discord_jobs.retain(|j| {
            let r = j.job.status.lock().unwrap().done.clone();
            match r {
                Some(r) => {
                    done.push((j.title.clone(), r));
                    false
                }
                None => true,
            }
        });
        for (title, r) in done {
            match r {
                Ok((path, bytes)) => {
                    self.lib.rescan();
                    if self.window_focused {
                        self.copy_files(vec![path]);
                        self.toast(format!("Discord copy of \u{201c}{title}\u{201d} is ready ({}) and copied", human_size(bytes)), GREEN());
                    } else {
                        self.toast(format!("Discord copy of \u{201c}{title}\u{201d} is ready ({})", human_size(bytes)), GREEN());
                        self.announce("Discord copy ready", &format!("{title} · {} · in Exports", human_size(bytes)), false);
                    }
                }
                Err(e) => self.toast(format!("Discord copy failed: {e}"), RED()),
            }
        }
        if !self.discord_jobs.is_empty() {
            self.ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
    }

    /// "Discord copy 42 %" chips above the library while copies encode.
    pub(super) fn discord_progress(&self, ui: &mut egui::Ui) {
        if self.discord_jobs.is_empty() {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            for j in &self.discord_jobs {
                let p = j.job.status.lock().unwrap().progress;
                theme::pill(ui, &format!("Discord copy · {} · {:.0} %", j.title, p * 100.0), BG0(), BLUE());
            }
        });
        ui.add_space(10.0);
    }
}

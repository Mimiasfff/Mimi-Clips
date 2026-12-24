use super::*;
use crate::export::{self, Edit, ExportSettings, Fps, Look, Preset, Res};
use crate::library::ClipMeta;

pub struct CopyJob {
    clip: PathBuf,
    out: PathBuf,
    title: String,
    keep: Option<(PathBuf, ClipMeta)>,
    job: export::Job,
}

fn edited_name(title: &str) -> String {
    if title.ends_with("(edit)") { title.to_string() } else { format!("{title} (edit)") }
}

impl App {
    pub(super) fn copy_files(&mut self, files: &[PathBuf]) {
        if files.is_empty() {
            return;
        }
        let res = self.copy_selection(files);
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

    fn copy_selection(&mut self, files: &[PathBuf]) -> Result<(), String> {
        self.dnd.as_mut().ok_or_else(|| "The clipboard isn't available.".to_string())?.copy(files)
    }

    pub(super) fn clip_look(&self, clip: &Clip) -> Look {
        let (mic, duck) = (&self.cfg.mic_cleanup, &self.cfg.ducking);
        Look {
            denoise: if mic.enabled { export::Denoise::new(mic.level, clip.tracks_of(TrackKind::Mic)) } else { None },
            duck: if duck.enabled { export::Duck::new(duck, clip) } else { None },
            webcam: self.cam_layer(clip),
            presses: self.press_layer(clip),
            ..Default::default()
        }
    }

    pub(super) fn copy_settings(&self, clip: &Clip, preset: Preset, codec: Codec) -> ExportSettings {
        ExportSettings {
            look: self.clip_look(clip),
            gif: None,
            keep_hdr: false,
            gentle: false,
            exact: false,
            preset,
            res: Res::Source,
            fps: Fps::Source,
            codec,
            encoder_key: "auto".into(),
            audio_kbps: self.cfg.export_audio_kbps,
            name: clip.title(),
        }
    }

    pub(super) fn start_copy(&mut self, clip: &Clip, s: &ExportSettings, out: PathBuf, what: &str) -> Option<export::Job> {
        let probe = self.probe_of(clip)?;
        self.start_edit(clip, Edit::whole(&probe, s.clone()), out, what)
    }

    pub(super) fn probe_of(&mut self, clip: &Clip) -> Option<media::Probe> {
        if clip.meta.probe.is_none() {
            self.toast("Still reading this clip – try again in a second", PINK());
        }
        clip.meta.probe.clone()
    }

    pub(super) fn start_edit(&mut self, clip: &Clip, edit: Edit, out: PathBuf, what: &str) -> Option<export::Job> {
        let probe = self.probe_of(clip)?;
        let Edit { segments, volumes, settings: s } = edit;
        let plan = export::plan(&s, &probe, clip.size, &segments, &volumes, s.codec.efficiency());
        let (encoder, fallback) = encoders::for_export(&self.encoders, &s.encoder_key, s.codec);
        let encoder = encoder.or_else(|| fallback.clone());
        if encoder.is_none() && plan.gif.is_none() && !plan.copy {
            self.toast("No video encoder found – see Settings › Encoders", RED());
            return None;
        }
        if !self.has_room_for(plan.est_bytes, what) {
            return None;
        }
        Some(export::start(export::JobInput { src: clip.path.clone(), out, plan, segments, volumes, encoder, fallback }, self.ctx.clone()))
    }

    pub(super) fn start_discord_copy(&mut self, clip: &Clip) {
        if self.copies.iter().any(|j| j.keep.is_none() && j.clip == clip.path) {
            return;
        }
        let mb = self.cfg.discord_mb;
        let s = ExportSettings {
            encoder_key: self.cfg.export_encoder.clone(),
            name: format!("{} (Discord)", clip.title()),
            ..self.copy_settings(clip, Preset::Target(mb), self.cfg.export_codec)
        };
        let mut out = export::output_path(&self.cfg.clips_dir, &s.name, "mp4");
        let mut n = 2;
        while self.copies.iter().any(|j| j.out == out) {
            out = export::output_path(&self.cfg.clips_dir, &format!("{} {n}", s.name), "mp4");
            n += 1;
        }
        let Some(job) = self.start_copy(clip, &s, out.clone(), "the Discord copy") else { return };
        self.toast(format!("Making a {mb:.0} MB copy for Discord…"), BLUE());
        self.copies.push(CopyJob { clip: clip.path.clone(), out, title: clip.title(), keep: None, job });
    }

    pub(super) fn save_edit(&mut self) {
        let Some((clip, edit)) = self.editor.as_ref().map(|e| (e.clip.clone(), e.edit())) else { return };
        let title = edited_name(&clip.title());
        let out = crate::editor::render_folder(&self.cfg.clips_dir, &(&clip.path, std::time::SystemTime::now())).join("edit.mp4");
        let settings =
            ExportSettings { preset: Preset::Original, res: Res::Source, fps: Fps::Source, gif: None, exact: true, ..edit.settings };
        let Some(job) = self.start_edit(&clip, Edit { settings, ..edit }, out.clone(), "your edit") else { return };
        let folder = clip.path.parent().filter(|_| !clip.is_export).unwrap_or(&self.cfg.clips_dir).to_path_buf();
        let named = if crate::game::sanitize(&title) == title { String::new() } else { title.clone() };
        let meta = ClipMeta { title: named, game: clip.meta.game.clone(), folders: clip.meta.folders.clone(), ..Default::default() };
        self.copies.push(CopyJob { clip: clip.path, out, title, keep: Some((folder, meta)), job });
    }

    fn keep_edit(&mut self, made: &Path, title: &str, (folder, meta): (PathBuf, ClipMeta)) {
        let to = crate::library::unique_path(&folder, &crate::game::sanitize(title), "mp4");
        let moved = std::fs::create_dir_all(&folder).and_then(|()| std::fs::rename(made, &to));
        let _ = made.parent().map(std::fs::remove_dir);
        match moved {
            Ok(()) => {
                log::info("Editor", "Saved an edit as a clip");
                self.lib.add_new(&to, meta);
                self.toast(format!("Saved “{title}” with your clips"), GREEN());
            }
            Err(e) => self.toast(format!("Couldn't save your edit: {e}"), RED()),
        }
    }

    pub(super) fn saving_edit(&self, clip: &Path) -> Option<f32> {
        let job = self.copies.iter().find(|j| j.keep.is_some() && j.clip == clip)?;
        Some(job.job.status.lock().unwrap().progress)
    }

    pub(super) fn poll_copies(&mut self) {
        let done: Vec<_> = self.copies.extract_if(.., |j| j.job.status.lock().unwrap().done.is_some()).collect();
        for CopyJob { title, keep, job, .. } in done {
            let Some(r) = job.status.lock().unwrap().done.take() else { continue };
            match r {
                Ok((path, _)) if keep.is_some() => self.keep_edit(&path, &title, keep.unwrap_or_default()),
                Err(e) if keep.is_some() => self.toast(format!("Couldn't save your edit: {e}"), RED()),
                Ok((path, bytes)) => {
                    self.lib.show_file(&path);
                    if self.window_focused {
                        match self.copy_selection(&[path]) {
                            Ok(()) => self.toast(format!("Discord copy of “{title}” copied · {}", human_size(bytes)), GREEN()),
                            Err(e) => self.toast(format!("Saved “{title}” in Exports. Couldn’t copy to clipboard: {e}"), PINK()),
                        }
                    } else {
                        self.toast(format!("Discord copy of \u{201c}{title}\u{201d} is ready ({})", human_size(bytes)), GREEN());
                        self.announce("Discord copy ready", &format!("{title} · {} · in Exports", human_size(bytes)), false);
                    }
                }
                Err(e) => self.toast(format!("Discord copy failed: {e}"), RED()),
            }
        }
        if !self.copies.is_empty() {
            self.ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
    }

    pub(super) fn copy_progress(&self, ui: &mut egui::Ui) {
        if self.copies.is_empty() {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            for j in &self.copies {
                let p = j.job.status.lock().unwrap().progress;
                let what = if j.keep.is_some() { "Saving" } else { "Discord copy" };
                theme::pill(ui, &format!("{what} · {} · {:.0} %", j.title, p * 100.0), BG0(), BLUE());
            }
        });
        ui.add_space(10.0);
    }
}

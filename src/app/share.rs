use super::*;
use crate::export::{self, Edit, ExportSettings, Fps, Look, Preset, Res};
use crate::library::ClipMeta;
use crate::media::Speed;

enum Goes {
    Discord,
    Clips { folder: PathBuf, meta: Box<ClipMeta>, mixed: bool },
}

pub struct CopyJob {
    clip: PathBuf,
    out: PathBuf,
    title: String,
    goes: Goes,
    job: export::Job,
}

impl CopyJob {
    fn is_for(&self, clip: &Path) -> bool {
        self.clip == clip && !matches!(self.goes, Goes::Discord)
    }
}

pub(super) fn named(title: &str) -> ClipMeta {
    let title = if crate::game::sanitize(title) == title { String::new() } else { title.to_string() };
    ClipMeta { title, ..Default::default() }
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

    fn clip_look(&self, clip: &Clip) -> Look {
        let (mic, duck) = (&self.cfg.mic_cleanup, &self.cfg.ducking);
        Look {
            denoise: if mic.enabled { export::Denoise::new(mic.level, clip.tracks_of(TrackKind::Mic)) } else { None },
            duck: if duck.enabled { export::Duck::new(duck, clip) } else { None },
            webcam: super::cam::cam_layer(clip),
            presses: super::buttons::press_layer(clip),
            captions: if clip.meta.captions { crate::captions::Captions::read(&clip.path) } else { None },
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
            self.no_encoder();
            return None;
        }
        if !self.has_room_for(plan.est_bytes, what) {
            return None;
        }
        Some(export::start(export::JobInput { src: clip.path.clone(), out, plan, segments, volumes, encoder, fallback }, self.ctx.clone()))
    }

    pub(super) fn start_discord_copy(&mut self, clip: &Clip) {
        if self.copies.iter().any(|j| matches!(j.goes, Goes::Discord) && j.clip == clip.path) {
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
        self.copies.push(CopyJob { clip: clip.path.clone(), out, title: clip.title(), goes: Goes::Discord, job });
    }

    pub(super) fn no_encoder(&mut self) {
        if self.enc_rx.is_some() {
            self.toast("MimiClip is still checking your graphics card. Try again in a second.", PINK());
        } else {
            self.toast("No video encoder found – see Settings › Advanced", RED());
        }
    }

    pub(super) fn folder_for(&self, clip: &Clip) -> PathBuf {
        clip.path.parent().filter(|_| !clip.is_export).unwrap_or(&self.cfg.clips_dir).to_path_buf()
    }

    pub(super) fn meta_like(clip: &Clip, title: &str) -> ClipMeta {
        let (game, folders, matched) = (clip.meta.game.clone(), clip.meta.folders.clone(), clip.meta.matched.clone());
        ClipMeta { game, folders, matched, ..named(title) }
    }

    pub(super) fn save_edit(&mut self) {
        let Some((clip, edit)) = self.editor.as_ref().map(|e| (e.clip.clone(), e.edit())) else { return };
        let title = edited_name(&clip.title());
        let out = crate::editor::render_folder(&self.cfg.clips_dir, &(&clip.path, std::time::SystemTime::now())).join("edit.mp4");
        let settings =
            ExportSettings { preset: Preset::Original, res: Res::Source, fps: Fps::Source, gif: None, exact: true, ..edit.settings };
        let mut meta = Self::meta_like(&clip, &title);
        meta.shows = match (edit.segments.as_slice(), clip.span()) {
            ([(from, to, Speed::Normal)], Some((start, _))) => Some((start + from, start + to)),
            _ => None,
        };
        meta.mixed = meta.shows.is_none();
        let Some(job) = self.start_edit(&clip, Edit { settings, ..edit }, out.clone(), "your edit") else { return };
        let goes = Goes::Clips { folder: self.folder_for(&clip), meta: Box::new(meta), mixed: false };
        self.copies.push(CopyJob { clip: clip.path, out, title, goes, job });
    }

    pub(super) fn start_mix(
        &mut self,
        title: &str,
        (folder, meta): (PathBuf, ClipMeta),
        needs: u64,
        make: impl FnOnce(PathBuf, egui::Context) -> export::Job,
    ) -> Option<PathBuf> {
        if !self.has_room_for(needs, "your video") {
            return None;
        }
        let out = crate::editor::render_folder(&self.cfg.clips_dir, &(title, std::time::SystemTime::now())).join("mix.mp4");
        let job = make(out.clone(), self.ctx.clone());
        let goes = Goes::Clips { folder, meta: Box::new(ClipMeta { mixed: true, ..meta }), mixed: true };
        self.copies.push(CopyJob { clip: out.clone(), out: out.clone(), title: title.to_string(), goes, job });
        Some(out)
    }

    pub(super) fn mix_status(&self, out: &Path) -> Option<(String, f32)> {
        let job = self.copies.iter().find(|j| j.is_for(out))?;
        let s = job.job.status.hold();
        Some((s.stage.clone(), s.progress))
    }

    pub(super) fn stop_mix(&mut self, out: &Path) {
        self.copies.extract_if(.., |j| j.is_for(out)).for_each(|j| j.job.cancel());
    }

    fn keep_edit(&mut self, made: &Path, title: &str, folder: &Path, meta: ClipMeta) -> Option<PathBuf> {
        let to = crate::library::unique_path(folder, &crate::game::sanitize(title), "mp4");
        let moved = std::fs::create_dir_all(folder).and_then(|()| std::fs::rename(made, &to));
        let _ = made.parent().map(std::fs::remove_dir);
        match moved {
            Ok(()) => {
                log::info("Editor", "Saved a video as a clip");
                self.lib.add_new(&to, meta);
                self.toast(format!("Saved “{title}” with your clips"), GREEN());
                Some(to)
            }
            Err(e) => {
                self.toast(format!("Couldn't save “{title}”: {e}"), RED());
                None
            }
        }
    }

    pub(super) fn saving_edit(&self, clip: &Path) -> Option<f32> {
        self.mix_status(clip).map(|s| s.1)
    }

    pub(super) fn poll_copies(&mut self) {
        let done: Vec<_> = self.copies.extract_if(.., |j| j.job.status.hold().done.is_some()).collect();
        for CopyJob { title, goes, job, out, .. } in done {
            let Some(r) = job.status.hold().done.take() else { continue };
            if let Goes::Clips { folder, meta, mixed } = goes {
                let kept = match r {
                    Ok((path, _)) => self.keep_edit(&path, &title, &folder, *meta),
                    Err(e) => {
                        self.toast(format!("Couldn't make “{title}”: {e}"), RED());
                        None
                    }
                };
                if mixed {
                    self.mix_ended(&out, kept);
                }
                continue;
            }
            match r {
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
        let shrinking = self.shrink_pill();
        if self.copies.is_empty() && shrinking.is_none() {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            for j in &self.copies {
                let p = j.job.progress();
                let what = if matches!(j.goes, Goes::Discord) { "Discord copy" } else { "Saving" };
                theme::pill(ui, &format!("{what} · {} · {:.0} %", j.title, p * 100.0), BG0(), BLUE());
            }
            if let Some(text) = shrinking {
                theme::pill(ui, &text, TEXT(), BG3());
            }
        });
        ui.add_space(10.0);
    }
}

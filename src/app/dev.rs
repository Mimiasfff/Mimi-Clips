use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(windows)]
mod pace;

const PAGES: [(&str, SettingsPage); 18] = [
    ("general", SettingsPage::General),
    ("themes", SettingsPage::Themes),
    ("appearance", SettingsPage::Appearance),
    ("recording", SettingsPage::Recording),
    ("games", SettingsPage::Games),
    ("moments", SettingsPage::Moments),
    ("audio", SettingsPage::Audio),
    ("hotkeys", SettingsPage::Hotkeys),
    ("storage", SettingsPage::Storage),
    ("import", SettingsPage::Import),
    ("export", SettingsPage::Export),
    ("sharing", SettingsPage::Sharing),
    ("together", SettingsPage::Together),
    ("account", SettingsPage::Account),
    ("updates", SettingsPage::Updates),
    ("advanced", SettingsPage::Advanced),
    ("uninstall", SettingsPage::Uninstall),
    ("about", SettingsPage::About),
];

pub(super) struct Dev {
    pub view: Option<String>,
    shot: Option<PathBuf>,
    shot_at: f64,
    asked: bool,
    taken: Arc<AtomicBool>,
    full_at: Option<f64>,
    #[cfg(windows)]
    pub pace: Option<pace::Pace>,
}

impl Dev {
    pub fn new(cfg: &mut Config) -> Dev {
        if let Ok(theme) = std::env::var("MIMICLIP_THEME") {
            cfg.theme = theme;
        }
        Dev {
            view: std::env::var("MIMICLIP_VIEW").ok(),
            shot: std::env::var_os("MIMICLIP_SCREENSHOT").map(PathBuf::from),
            shot_at: std::env::var("MIMICLIP_SCREENSHOT_AT").ok().and_then(|v| v.parse().ok()).unwrap_or(7.0),
            asked: false,
            taken: Arc::default(),
            full_at: None,
            #[cfg(windows)]
            pace: pace::Pace::wanted(),
        }
    }
}

impl App {
    pub(super) fn dev_full(&mut self, ctx: &egui::Context) {
        if self.dev.view.is_none() && self.dev.full_at.take_if(|at| ctx.input(|i| i.time) > *at).is_some() {
            let (key, modifiers) = (egui::Key::F11, egui::Modifiers::NONE);
            ctx.input_mut(|i| i.events.push(egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }));
        }
    }

    pub(super) fn dev_hooks(&mut self, ctx: &egui::Context) {
        let t = ctx.input(|i| i.time);
        if let Some(view) = self.dev.view.take() {
            if t > 2.0 {
                self.dev.view = self.dev_open(ctx, &view, t);
            } else {
                self.dev.view = Some(view);
            }
            ctx.request_repaint();
        }
        let Some(path) = &self.dev.shot else { return };
        if self.dev.taken.load(Ordering::Relaxed) {
            self.quitting = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if !self.dev.asked && t > self.dev.shot_at {
            self.dev.asked = true;
            let (path, taken, ctx2) = (path.clone(), self.dev.taken.clone(), ctx.clone());
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
                let [w, h] = img.resolution();
                let raw: Vec<u8> = img.pixels().iter().flat_map(Color32::to_array).collect();
                if let Some(buf) = image::RgbaImage::from_raw(w as u32, h as u32, raw) {
                    let _ = buf.save(&path);
                }
                taken.store(true, Ordering::Relaxed);
                ctx2.request_repaint();
            })));
        }
        ctx.request_repaint();
    }

    fn dev_open(&mut self, ctx: &egui::Context, view: &str, t: f64) -> Option<String> {
        let (what, rest) = view.split_once(':').unwrap_or((view, ""));
        let words: Vec<&str> = rest.split(':').collect();
        let number = |or: usize| words[0].parse().unwrap_or(or);
        let film = self.lib.clips.iter().find(|c| c.meta.probe.is_some()).cloned();
        let done = match what {
            "editor" => film.is_some_and(|c| {
                self.open_editor(&c, ctx);
                if let Some(ed) = self.editor.as_mut().filter(|_| rest != "plain") {
                    ed.dev_demo(rest == "export");
                }
                true
            }),
            "post" => film.is_some_and(|c| {
                self.open_post(&c);
                true
            }),
            "phone" => film.is_some_and(|c| {
                self.share_to_phone(&c, std::net::Ipv4Addr::LOCALHOST);
                true
            }),
            "community" => self.dev_community(words[0], words.get(1).copied().unwrap_or_default()),
            "sort" => self.dev_sort(number(0)),
            "mix" => self.dev_mix(&words),
            #[cfg(windows)]
            "teach" => self.dev_teach(&words),
            "looks" => return self.dev_looks(ctx, rest),
            "full" => {
                self.dev.full_at = Some(t + 1.0);
                return Some(rest.into());
            }
            _ => {
                self.dev_show(ctx, what, rest, number(if what == "select" { 2 } else { 1 }), t);
                true
            }
        };
        (!done).then(|| view.into())
    }

    fn dev_show(&mut self, ctx: &egui::Context, what: &str, rest: &str, n: usize, t: f64) {
        let some = |list: &[Clip]| list.iter().take(n).map(|c| c.path.clone()).collect::<Vec<_>>();
        match what {
            "shots" => {
                self.view = View::Screenshots;
                let list: Vec<PathBuf> = self.lib.clips.iter().filter(|c| c.is_shot).map(|c| c.path.clone()).collect();
                if rest == "view"
                    && let Some(p) = list.get(1).or(list.first()).cloned()
                {
                    self.open_viewer(p, list);
                }
            }
            "logs" => self.open_terminal(ctx),
            "feedback" => self.open_feedback(),
            "loud" => self.dev_loud(ctx, rest.is_empty()),
            "words" => self.dev_words(ctx, rest),
            "shrink" => self.dev_shrink(ctx, rest),
            "undo" => self.trash_clips(&some(&self.lib.clips)),
            "uninstall-now" => self.dev_uninstall(ctx, rest == "clips"),
            "select" => {
                self.view = View::Library;
                self.selected = some(&self.lib.clips).into_iter().collect();
            }
            "welcome" => {
                self.open_welcome(ctx);
                if let Some(w) = &mut self.welcome {
                    w.go(rest.parse().unwrap_or(0), t);
                }
            }
            "settings" => {
                let (page, how) = rest.split_once(':').unwrap_or((rest, ""));
                self.view = View::Settings;
                self.settings_page = PAGES.iter().find(|p| p.0 == page).map_or(SettingsPage::Recording, |p| p.1);
                self.settings_ui.find = if page == "find" { how.into() } else { String::new() };
                if page == "open"
                    && let Some(e) = find::search(how).into_iter().next()
                {
                    self.open_setting(ctx, e.page, e.card);
                }
                self.settings_ui.dev_scroll = how.parse().ok();
            }
            _ => {}
        }
    }
}

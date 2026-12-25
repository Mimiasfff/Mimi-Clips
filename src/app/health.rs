use super::*;
use std::path::Path;

pub const LOW_SPACE: u64 = 5_000_000_000;
const SAVE_MARGIN: u64 = 300_000_000;
const MAX_RESTARTS: usize = 3;
const CRASH_WINDOW: Duration = Duration::from_secs(600);

#[derive(Default)]
pub struct Health {
    #[cfg(windows)]
    screen_checked: Option<Instant>,
    #[cfg(windows)]
    pub(super) screen_white: Option<u32>,
    pub disk: Option<(u64, u64)>,
    checked: Option<Instant>,
    warned: bool,
    pub banner_hidden: bool,
    crashes: Vec<Instant>,
    pub restart_at: Option<Instant>,
}

#[cfg(windows)]
pub fn disk_space(path: &Path) -> Option<(u64, u64)> {
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let mut p = path;
    while !p.is_dir() {
        p = p.parent()?;
    }
    let (mut free, mut total) = (0, 0);
    let ok = unsafe { GetDiskFreeSpaceExW(crate::desktop::wide(p).as_ptr(), &mut free, &mut total, std::ptr::null_mut()) };
    (ok != 0).then_some((free, total))
}

#[cfg(unix)]
pub fn disk_space(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::ffi::OsStrExt;
    let mut p = path;
    while !p.exists() {
        p = p.parent()?;
    }
    let c = std::ffi::CString::new(p.as_os_str().as_bytes()).ok()?;
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c.as_ptr(), &mut st) } != 0 {
        return None;
    }
    let frsize = st.f_frsize as u64;
    Some((st.f_bavail as u64 * frsize, st.f_blocks as u64 * frsize))
}

pub fn restart_delay(n: usize) -> Duration {
    Duration::from_secs(match n {
        0 | 1 => 2,
        2 => 5,
        _ => 10,
    })
}

impl App {
    pub(super) fn save_estimate(&self, secs: u32) -> u64 {
        let recent: Vec<u64> = self
            .lib
            .clips
            .iter()
            .filter(|c| !c.is_export && !c.is_shot)
            .filter_map(|c| c.meta.probe.as_ref().map(|p| p.bitrate))
            .filter(|b| *b > 0)
            .take(5)
            .collect();
        let bps = recent.iter().copied().max().unwrap_or(25_000_000);
        bps / 8 * secs as u64
    }

    pub(super) fn refresh_disk(&mut self, now: bool) {
        if !now && self.health.checked.is_some_and(|t| t.elapsed() < Duration::from_secs(20)) {
            return;
        }
        self.health.checked = Some(Instant::now());
        self.health.disk = disk_space(&self.cfg.clips_dir);
        let Some((free, _)) = self.health.disk else { return };
        if free < LOW_SPACE && !self.health.warned {
            self.health.warned = true;
            if self.cfg.notifications {
                hotkeys::notify(
                    "Clips drive almost full",
                    &format!("Only {} free. Saving clips will stop when it runs out.", human_size(free)),
                    Some(&self.icon_path),
                );
            }
        } else if free > LOW_SPACE + 1_000_000_000 {
            self.health.warned = false;
        }
        #[cfg(windows)]
        let buffer_free = if self.cfg.replay_in_ram { free } else { disk_space(&crate::config::cache_dir()).map_or(free, |(n, _)| n) };
        #[cfg(unix)]
        let buffer_free = free;
        if !self.cfg.replay_in_ram && buffer_free < 1_000_000_000 && self.rec.is_running() {
            self.rec.stop();
            self.toast("Replay buffer stopped: the drive is full", RED());
            if self.cfg.notifications {
                hotkeys::notify(
                    "Replay buffer stopped",
                    &format!("Only {} left on the buffer drive.", human_size(buffer_free)),
                    Some(&self.icon_path),
                );
            }
        }
    }

    #[cfg(windows)]
    pub(super) fn follow_hdr(&mut self) {
        if self.health.screen_checked.is_some_and(|t| t.elapsed() < Duration::from_secs(10)) {
            return;
        }
        self.health.screen_checked = Some(Instant::now());
        self.health.screen_white = crate::recorder::hdr_white(&self.cfg);
        if self.rec.hdr_changed(&self.cfg) && !self.in_session() && !self.rec.save_pending() {
            self.rec.stop();
            self.start_buffer();
            let what = if self.health.screen_white.is_some() { "on" } else { "off" };
            self.toast(format!("HDR was switched {what}, so the replay buffer started again"), BLUE());
        }
    }

    pub(super) fn has_room_for(&mut self, bytes: u64, what: &str) -> bool {
        self.refresh_disk(true);
        let Some((free, _)) = self.health.disk else { return true };
        if free >= bytes + SAVE_MARGIN {
            return true;
        }
        let msg = format!("Not enough space to save {what}: {} free, it needs about {}.", human_size(free), human_size(bytes));
        self.toast(msg.clone(), RED());
        if self.cfg.notifications {
            hotkeys::notify("Drive full", &msg, Some(&self.icon_path));
        }
        false
    }

    pub(super) fn recorder_crashed(&mut self, ctx: &egui::Context, why: &str) {
        let now = Instant::now();
        self.health.crashes.retain(|t| now.duration_since(*t) < CRASH_WINDOW);
        self.health.crashes.push(now);
        let n = self.health.crashes.len();
        if n > MAX_RESTARTS {
            self.health.restart_at = None;
            self.toast(format!("Recorder stopped: {why}"), RED());
            if self.cfg.notifications {
                hotkeys::notify(
                    "Replay buffer is off",
                    "The recorder keeps crashing, so MimiClip stopped restarting it. See Settings › Recording.",
                    Some(&self.icon_path),
                );
            }
            return;
        }
        let wait = restart_delay(n);
        self.health.restart_at = Some(now + wait);
        self.toast(format!("Recorder stopped, restarting in {} s…", wait.as_secs()), PINK());
        ctx.request_repaint_after(wait);
    }

    pub(super) fn poll_restart(&mut self, ctx: &egui::Context) {
        let Some(at) = self.health.restart_at else { return };
        if self.rec.is_running() {
            self.health.restart_at = None;
            return;
        }
        let left = at.saturating_duration_since(Instant::now());
        if !left.is_zero() {
            ctx.request_repaint_after(left);
            return;
        }
        self.health.restart_at = None;
        self.start_buffer();
        if self.rec.is_running() {
            self.toast("Replay buffer restarted", GREEN());
            self.announce("Replay buffer restarted", "The recorder crashed and MimiClip started it again.", false);
        }
    }

    pub(super) fn announce(&self, title: &str, body: &str, brief: bool) {
        let (title, body) = (&*hide::text(title), &*hide::text(body));
        if self.cfg.ingame_popup && !self.window_focused && crate::overlay::show(title, body) {
            return;
        }
        if !self.cfg.notifications {
            return;
        }
        if brief {
            hotkeys::notify_brief(title, body, Some(&self.icon_path));
        } else {
            hotkeys::notify(title, body, Some(&self.icon_path));
        }
    }

    pub(super) fn reset_crashes(&mut self) {
        self.health.crashes.clear();
        self.health.restart_at = None;
    }

    pub(super) fn low_space_banner(&mut self, ui: &mut egui::Ui) {
        let Some((free, _)) = self.health.disk else { return };
        if free >= LOW_SPACE || self.health.banner_hidden {
            return;
        }
        let full = free < self.save_estimate(self.replay_secs()) + SAVE_MARGIN;
        let col = if full { RED() } else { PINK() };
        egui::Frame::new()
            .fill(col.gamma_multiply(0.14))
            .stroke(Stroke::new(1.0, col.gamma_multiply(0.6)))
            .corner_radius(theme::corner(R_MD))
            .inner_margin(egui::Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let text = if full {
                        format!("Your clips drive is full ({} free): new clips can't be saved.", human_size(free))
                    } else {
                        format!("Your clips drive is almost full: {} free.", human_size(free))
                    };
                    ui.label(RichText::new(text).font(font_semi(13.0)).color(col));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if theme::ghost_button(ui, "Hide").clicked() {
                            self.health.banner_hidden = true;
                        }
                        if theme::ghost_button(ui, "Storage settings").clicked() {
                            self.view = View::Settings;
                            self.settings_page = SettingsPage::Storage;
                        }
                    });
                });
            });
        ui.add_space(12.0);
    }

    pub(super) fn disk_line(&mut self, ui: &mut egui::Ui) {
        self.refresh_disk(false);
        let Some((free, total)) = self.health.disk else { return };
        let used = 1.0 - free as f32 / total.max(1) as f32;
        let col = if free < LOW_SPACE {
            RED()
        } else if used > 0.85 {
            PINK()
        } else {
            BLUE()
        };
        ui.add_space(8.0);
        let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width().min(420.0), 8.0), Sense::hover());
        ui.painter().rect_filled(r, theme::corner(4), BG3());
        ui.painter().rect_filled(Rect::from_min_size(r.min, Vec2::new(r.width() * used, r.height())), theme::corner(4), col);
        ui.add_space(4.0);
        ui.label(RichText::new(format!("{} free of {} on this drive", human_size(free), human_size(total))).color(if free < LOW_SPACE {
            col
        } else {
            DIM()
        }));
        if free < LOW_SPACE {
            super::settings::hint(ui, "Clips moved to the trash still take up space until you empty the trash.");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disk_space_of_a_missing_folder_is_its_parents() {
        let (free, total) = disk_space(&std::env::temp_dir().join("mimiclip-does-not-exist/a/b")).unwrap();
        assert!(total > 0 && free <= total);
    }

    #[test]
    fn restarts_back_off() {
        assert_eq!(restart_delay(1), Duration::from_secs(2));
        assert_eq!(restart_delay(2), Duration::from_secs(5));
        assert_eq!(restart_delay(3), Duration::from_secs(10));
    }
}

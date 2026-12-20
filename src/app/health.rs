//! Keeping recording healthy: free disk space checks and restarting the
//! recorder when it crashes.

use super::*;
use std::path::Path;

/// Below this much free space the library shows a warning and a
/// notification goes out once.
pub const LOW_SPACE: u64 = 5_000_000_000;
/// Extra room left free on top of what a save needs.
const SAVE_MARGIN: u64 = 300_000_000;
/// The recorder is restarted after a crash at most this many times in
/// `CRASH_WINDOW`; after that it stays off until started by hand.
const MAX_RESTARTS: usize = 3;
const CRASH_WINDOW: Duration = Duration::from_secs(600);

#[derive(Default)]
pub struct Health {
    /// (free, total) bytes on the clips drive, refreshed every 20 s.
    pub disk: Option<(u64, u64)>,
    checked: Option<Instant>,
    /// The low-space notification went out (reset once space is back).
    warned: bool,
    /// The library banner was dismissed this session.
    pub banner_hidden: bool,
    /// Recent recorder crashes, for the restart limit.
    crashes: Vec<Instant>,
    /// When to restart the recorder after a crash.
    restart_at: Option<Instant>,
}

/// Free and total bytes on the drive holding `path` (or its nearest
/// existing parent).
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

/// How long to wait before restart number `n` (1-based): 2 s, 5 s, 10 s.
pub fn restart_delay(n: usize) -> Duration {
    Duration::from_secs(match n {
        0 | 1 => 2,
        2 => 5,
        _ => 10,
    })
}

impl App {
    /// Bytes a replay save will roughly take: the buffer length at the
    /// bitrate of recent clips (or 25 Mbps before there are any).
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

    /// Re-check free space now (after saves and exports) or every 20 s.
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
        // A buffer kept on disk would fill the drive to the brim.
        if !self.cfg.replay_in_ram && free < 1_000_000_000 && self.rec.is_running() {
            self.rec.stop();
            self.toast("Replay buffer stopped: the drive is full", RED());
            if self.cfg.notifications {
                hotkeys::notify(
                    "Replay buffer stopped",
                    &format!("Only {} left on the clips drive.", human_size(free)),
                    Some(&self.icon_path),
                );
            }
        }
    }

    /// Room for a file of about `bytes`? If not, says so (toast and, while
    /// MimiClip is in the background, a notification) and returns false.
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

    /// The recorder stopped on its own: restart it after a short wait,
    /// unless it keeps crashing.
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

    /// Restart a crashed recorder when its time comes (call every frame).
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

    /// Tell the user something happened while they may be in a game: the
    /// in-game popup if it's on and the window isn't in front, else a
    /// desktop notification (if those are on). `brief` notifications expire
    /// quickly and replace each other.
    pub(super) fn announce(&self, title: &str, body: &str, brief: bool) {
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

    /// The user started or stopped the buffer themselves: forget crashes.
    pub(super) fn reset_crashes(&mut self) {
        self.health.crashes.clear();
        self.health.restart_at = None;
    }

    /// "Drive almost full" strip above the library.
    pub(super) fn low_space_banner(&mut self, ui: &mut egui::Ui) {
        let Some((free, _)) = self.health.disk else { return };
        if free >= LOW_SPACE || self.health.banner_hidden {
            return;
        }
        let full = free < self.save_estimate(self.cfg.replay_seconds) + SAVE_MARGIN;
        let col = if full { RED() } else { PINK() };
        egui::Frame::new()
            .fill(col.gamma_multiply(0.14))
            .stroke(Stroke::new(1.0, col.gamma_multiply(0.6)))
            .corner_radius(CornerRadius::same(R_MD))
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

    /// Free-space line for Settings › Clips & storage.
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
        ui.painter().rect_filled(r, CornerRadius::same(4), BG3());
        ui.painter().rect_filled(Rect::from_min_size(r.min, Vec2::new(r.width() * used, r.height())), CornerRadius::same(4), col);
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
        let (free, total) = disk_space(Path::new("/tmp/mimiclip-does-not-exist/a/b")).unwrap();
        assert!(total > 0 && free <= total);
    }

    #[test]
    fn restarts_back_off() {
        assert_eq!(restart_delay(1), Duration::from_secs(2));
        assert_eq!(restart_delay(2), Duration::from_secs(5));
        assert_eq!(restart_delay(3), Duration::from_secs(10));
    }
}

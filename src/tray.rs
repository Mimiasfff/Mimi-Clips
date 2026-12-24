use crate::hotkeys::Command;
use image::{Pixel, Rgba, RgbaImage, imageops};

#[cfg_attr(windows, path = "windows/tray.rs")]
#[cfg_attr(unix, path = "tray/linux.rs")]
mod system;
pub use system::Tray;

type Entry = (&'static str, bool, Command);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Off,
    Waiting,
    On,
}

impl State {
    fn tip(self) -> &'static str {
        match self {
            State::Off => "MimiClip · Replay buffer off",
            State::Waiting => "MimiClip · Waiting for a game",
            State::On => "MimiClip · Replay buffer on",
        }
    }

    fn menu(self) -> [Option<Entry>; 6] {
        let on = self == State::On;
        [
            Some(("Open MimiClip", true, Command::Show(None))),
            None,
            Some(("Save clip", on, Command::Save)),
            Some((if on { "Stop the replay buffer" } else { "Start the replay buffer" }, true, Command::Toggle)),
            None,
            Some(("Quit", true, Command::Quit)),
        ]
    }

    fn picked(self, id: usize) -> Option<Command> {
        let (_, on, command) = self.menu().into_iter().nth(id.checked_sub(1)?)??;
        on.then_some(command)
    }
}

pub fn hides_windows() -> bool {
    cfg!(windows) || !crate::config::is_wayland()
}

fn face(size: u32, on: bool) -> RgbaImage {
    let kitty = image::load_from_memory(crate::app::KITTY_PNG).map_or_else(|_| RgbaImage::new(1, 1), |i| i.to_rgba8());
    let mut out = imageops::resize(&kitty, size, size, imageops::FilterType::Lanczos3);
    if on {
        let whole = size as f32;
        let (r, edge) = (whole * 0.23, whole * 0.08);
        let c = whole - r - edge * 0.5;
        for (x, y, px) in out.enumerate_pixels_mut() {
            let far = (x as f32 + 0.5 - c).hypot(y as f32 + 0.5 - c);
            let mut paint = |r: f32, [red, green, blue]: [u8; 3]| {
                let there = (r + 0.5 - far).clamp(0.0, 1.0);
                px.blend(&Rgba([red, green, blue, (there * 255.0) as u8]));
            };
            paint(r + edge, [18, 14, 26]);
            paint(r, [255, 62, 92]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_fits_what_the_recorder_does() {
        let words = |s: State| s.menu().into_iter().flatten().filter(|e| e.1).map(|e| e.0).collect::<Vec<_>>();
        assert_eq!(words(State::Off), ["Open MimiClip", "Start the replay buffer", "Quit"]);
        assert_eq!(words(State::Waiting), words(State::Off));
        assert_eq!(words(State::On), ["Open MimiClip", "Save clip", "Stop the replay buffer", "Quit"]);
        assert!(matches!(State::On.picked(3), Some(Command::Save)) && matches!(State::On.picked(6), Some(Command::Quit)));
        assert!(State::Off.picked(3).is_none(), "nothing to save");
        assert!([0, 2, 5, 7].iter().all(|id| State::On.picked(*id).is_none()), "lines and unknown entries do nothing");
    }

    #[test]
    fn a_red_dot_shows_while_clipping() {
        for size in [16, 24, 48] {
            let red = |on: bool| face(size, on).pixels().filter(|p| p[0] > 200 && p[1] < 110 && p[2] < 130).count();
            assert_eq!(face(size, true).dimensions(), (size, size));
            assert!(red(true) as f32 > red(false) as f32 + (size * size) as f32 * 0.08, "{size}: {} {}", red(true), red(false));
        }
    }
}

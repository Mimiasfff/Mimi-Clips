use crate::config::Hotkeys;
use crate::controller::Action;
use eframe::egui::{Key, Modifiers};

impl Hotkeys {
    pub fn get(&self, a: Action) -> &String {
        match a {
            Action::Save => &self.save,
            Action::SaveShort => &self.save_short,
            Action::Mark => &self.mark,
            Action::Screenshot => &self.screenshot,
            Action::Toggle => &self.toggle,
            Action::Session => &self.session,
        }
    }

    fn get_mut(&mut self, a: Action) -> &mut String {
        match a {
            Action::Save => &mut self.save,
            Action::SaveShort => &mut self.save_short,
            Action::Mark => &mut self.mark,
            Action::Screenshot => &mut self.screenshot,
            Action::Toggle => &mut self.toggle,
            Action::Session => &mut self.session,
        }
    }

    pub fn set(&mut self, action: Action, keys: String) {
        for other in Action::ALL {
            if !keys.is_empty() && self.get(other).eq_ignore_ascii_case(&keys) {
                self.get_mut(other).clear();
            }
        }
        *self.get_mut(action) = keys;
    }
}

fn is_function_key(name: &str) -> bool {
    name.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()).is_some_and(|n| (1..=24).contains(&n))
}

pub fn from_press(key: Key, m: Modifiers) -> Result<String, &'static str> {
    let name = key.name();
    if virtual_key(name).is_none() {
        return Err("That key can't be used for a shortcut.");
    }
    let alone = is_function_key(name) || matches!(name, "Insert" | "Home" | "End" | "PageUp" | "PageDown");
    if !(m.ctrl || m.alt || alone) {
        return Err("Add Ctrl or Alt, so it doesn't go off while you type.");
    }
    if m.alt && name == "F4" || m.ctrl && !m.alt && !m.shift && matches!(name, "A" | "C" | "V" | "X" | "Z" | "S") {
        return Err("Windows and most apps already use that one.");
    }
    let mut out = String::new();
    for (on, label) in [(m.ctrl, "Ctrl+"), (m.alt, "Alt+"), (m.shift, "Shift+")] {
        if on {
            out += label;
        }
    }
    Ok(out + name)
}

fn virtual_key(name: &str) -> Option<u32> {
    let mut chars = name.chars();
    if let (Some(c), None) = (chars.next(), chars.next())
        && c.is_ascii_alphanumeric()
    {
        return Some(u32::from(c.to_ascii_uppercase()));
    }
    if is_function_key(name) {
        return name[1..].parse::<u32>().ok().map(|n| 0x6F + n);
    }
    Some(match name {
        "PageUp" => 0x21,
        "PageDown" => 0x22,
        "End" => 0x23,
        "Home" => 0x24,
        "Insert" => 0x2D,
        "Delete" => 0x2E,
        "Backtick" => 0xC0,
        _ => return None,
    })
}

#[cfg_attr(unix, allow(dead_code))]
pub fn windows_key(keys: &str) -> Option<(u32, u32)> {
    let mut parts: Vec<&str> = keys.split('+').map(str::trim).collect();
    let vk = virtual_key(parts.pop()?)?;
    let mut mods = 0;
    for p in parts {
        mods |= match p {
            "Alt" => 1,
            "Ctrl" => 2,
            "Shift" => 4,
            _ => return None,
        };
    }
    Some((mods, vk))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_are_read_and_written() {
        let alt = Modifiers { alt: true, ..Default::default() };
        let all = Modifiers { alt: true, ctrl: true, shift: true, ..Default::default() };
        assert_eq!(from_press(Key::F10, alt).unwrap(), "Alt+F10");
        assert_eq!(from_press(Key::K, all).unwrap(), "Ctrl+Alt+Shift+K");
        assert!(from_press(Key::K, Modifiers::default()).is_err(), "typing K doesn't save a clip");
        assert!(from_press(Key::F4, alt).is_err() && from_press(Key::Space, alt).is_err());
        assert_eq!(windows_key("Alt+Shift+F10"), Some((5, 0x79)));
        assert_eq!(windows_key("F7"), Some((0, 0x76)));
        assert_eq!(windows_key("Ctrl+K"), Some((2, 0x4B)));
        assert_eq!(windows_key("Hyper+K"), None);
        for a in Action::ALL {
            assert!(windows_key(Hotkeys::default().get(a)).is_some(), "{a:?}");
        }
    }

    #[test]
    fn a_shortcut_does_one_thing() {
        let mut keys = Hotkeys::default();
        keys.set(Action::Mark, "Alt+F10".into());
        assert_eq!((keys.mark.as_str(), keys.save.as_str()), ("Alt+F10", ""));
        keys.set(Action::Mark, String::new());
        assert_eq!(keys.toggle, "Alt+Shift+F10");
    }
}

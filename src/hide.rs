use std::borrow::Cow;
use std::cell::Cell;
use std::path::Path;
use std::sync::LazyLock;

pub const SOMEONE: &str = "Someone";
const DOTS: &str = "•••";

thread_local! {
    static ON: Cell<bool> = const { Cell::new(false) };
    static LIFTED: Cell<bool> = const { Cell::new(false) };
}

static LOGIN: LazyLock<String> =
    LazyLock::new(|| dirs::home_dir().and_then(|h| Some(h.file_name()?.to_string_lossy().into_owned())).unwrap_or_default());

pub struct Lifted(bool);

impl Drop for Lifted {
    fn drop(&mut self) {
        LIFTED.set(self.0);
    }
}

pub fn set(on: bool) {
    ON.set(on);
}

pub fn lift() -> Lifted {
    Lifted(LIFTED.replace(true))
}

pub fn on() -> bool {
    ON.get() && !LIFTED.get()
}

pub fn name(name: &str) -> &str {
    if on() { SOMEONE } else { name }
}

pub fn them(name: &str) -> &str {
    if on() { "someone" } else { name }
}

pub fn dots(text: &str) -> &str {
    if on() && !text.is_empty() { DOTS } else { text }
}

pub fn path(path: &Path) -> String {
    text(&path.display().to_string()).into_owned()
}

pub fn text(text: &str) -> Cow<'_, str> {
    if on() { without(text, &LOGIN) } else { Cow::Borrowed(text) }
}

fn without<'a>(text: &'a str, login: &str) -> Cow<'a, str> {
    let is_login = |part: &str| {
        let head = part.get(..login.len()).is_some_and(|h| h.eq_ignore_ascii_case(login));
        head && !part[login.len()..].starts_with(|c: char| c.is_alphanumeric())
    };
    let mut parts = text.split_inclusive(['/', '\\']);
    let first = parts.next().unwrap_or_default();
    if login.is_empty() || !parts.clone().any(is_login) {
        return Cow::Borrowed(text);
    }
    let rest = parts.map(|p| if is_login(p) { Cow::Owned(format!("{DOTS}{}", &p[login.len()..])) } else { Cow::Borrowed(p) });
    Cow::Owned(std::iter::once(Cow::Borrowed(first)).chain(rest).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_login_name_disappears_from_folders() {
        for (text, clean) in [
            (r"C:\Users\sam\Videos\MimiClip", r"C:\Users\•••\Videos\MimiClip"),
            (r"C:\Users\Sam", r"C:\Users\•••"),
            ("/home/sam/Videos/sam.mp4", "/home/•••/Videos/•••.mp4"),
            (r"Can't open C:\Users\sam: not found", r"Can't open C:\Users\•••: not found"),
            (r"D:\Clips\samurai\a.mp4", r"D:\Clips\samurai\a.mp4"),
            ("sam/clip saved", "sam/clip saved"),
            ("Clip saved", "Clip saved"),
        ] {
            assert_eq!(without(text, "sam"), clean);
        }
        assert_eq!(without("/home/x", ""), "/home/x");
        assert_eq!(without("/ünï/über", "ünï"), "/•••/über");
    }

    #[test]
    fn names_come_back_while_the_curtain_is_lifted() {
        assert_eq!((name("Luna"), them("Luna"), dots("Luna")), ("Luna", "Luna", "Luna"));
        set(true);
        assert_eq!((name("Luna"), them("Luna"), dots("Luna"), dots("")), (SOMEONE, "someone", DOTS, ""));
        {
            let _outer = lift();
            assert_eq!(name("Luna"), "Luna");
            drop(lift());
            assert_eq!(name("Luna"), "Luna");
        }
        assert_eq!(name("Luna"), SOMEONE);
        set(false);
        assert_eq!(name("Luna"), "Luna");
    }
}

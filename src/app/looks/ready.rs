use super::*;
use std::sync::LazyLock;

pub(super) struct Ready {
    pub file: &'static str,
    pub text: &'static str,
    pub sheet: Arc<sheet::Sheet>,
}

macro_rules! ready {
    ($($file:literal),* $(,)?) => {
        [$(($file, include_str!(concat!("../../../assets/themes/", $file, ".css")))),*]
    };
}

pub(super) static READY: LazyLock<Vec<Ready>> = LazyLock::new(|| {
    let all = ready!["frosted", "paper", "terminal", "sunset", "candy", "blueprint", "oled", "contrast"];
    all.into_iter().map(|(file, text)| Ready { file, text, sheet: Arc::new(sheet::read(text)) }).collect()
});

#[cfg(test)]
mod tests {
    use super::*;
    use crate::themes::colour::contrast;

    #[test]
    fn ready_made_themes_have_no_mistakes_and_are_readable() {
        let ctx = egui::Context::default();
        for r in READY.iter() {
            let a = &r.sheet.about;
            assert!(!a.name.is_empty() && !a.text.is_empty() && !a.author.is_empty(), "{}", r.file);
            let worn = [Worn { sheet: r.sheet.clone(), home: Home::Nowhere }];
            let may = May { shapes: true, fonts: false, pictures: true, extras: true, readable: true };
            for base in THEMES {
                let s = Skin::make(base, &worn, may, [None, None], &mut Store::new(&ctx));
                assert_eq!(s.notes, vec![vec![]], "{}", r.file);
                assert!(contrast(s.pal.text, s.pal.bg0) >= 7.0 && contrast(s.pal.dim, s.pal.bg1) >= 4.0, "{}", r.file);
            }
        }
    }
}

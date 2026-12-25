use super::share::{self, Dialog};
use super::watch::fetched;
use super::*;
use crate::app::looks::{Trial, glance};
use crate::themes::Skin;
use crate::themes::sheet::{self, Sheet, with_about};
use crate::themes::shelf::{self, Found};
use crate::themes::skin::{FONTS, Home, PICTURES, beside, inside};

pub(super) const PICTURE_BYTES: u64 = 4 << 20;
const NOT_YET: &str = "The account server doesn't have themes yet. They come with its next update.";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Then {
    Use,
    Try,
    Renew,
}

#[derive(Default)]
pub(super) struct Along {
    pub picture: Option<(String, PathBuf)>,
    pub stays: Vec<String>,
}

pub(super) fn along(found: &Found) -> Along {
    let (home, first) = (found.home(), shelf::first_picture(&found.text));
    let mut all = Along::default();
    for want in shelf::wanted(&found.text) {
        let named = |ends| inside(&want, ends).ok().zip(beside(&home, &want, ends).ok());
        match named(&PICTURES).or_else(|| named(&FONTS)) {
            Some((name, file)) if all.picture.is_none() && first.as_ref() == Some(&name) => all.picture = Some((name, file)),
            Some((name, _)) if all.picture.as_ref().is_none_or(|(n, _)| *n != name) && !all.stays.contains(&name) => all.stays.push(name),
            _ => {}
        }
    }
    all
}

fn own_copy(post: &Post) -> String {
    let mut text = with_about(&post.config, "name", share::title(post));
    if sheet::read(&text).about.author.is_empty() {
        text = with_about(&text, "author", post.by.shown());
    }
    with_about(&text, "post", &post.id)
}

fn touches(sheet: &Sheet) -> Vec<&'static str> {
    let sets = || sheet.rules.iter().flat_map(|r| &r.sets);
    let named = |ends: &[&str]| sets().any(|s| ends.iter().any(|e| s.name.starts_with(e)));
    let pictures = sets().any(|s| s.value.to_ascii_lowercase().contains("url("));
    let colours = sets().any(|s| crate::themes::skin::COLOURS.iter().any(|c| c.name == s.name)) || named(&["color", "background"]);
    let all = [
        (colours, "colours"),
        (named(&["--roundness", "border", "box-shadow"]), "corners and borders"),
        (named(&["font", "--font"]), "fonts"),
        (pictures, "pictures"),
        (named(&["--decorations", "--ribbon", "--ears"]), "decorations"),
    ];
    all.into_iter().filter(|a| a.0).map(|a| a.1).collect()
}

fn listed(words: &[&str]) -> String {
    match words {
        [] => "nothing yet".into(),
        [one] => (*one).into(),
        [most @ .., last] => format!("{} and {last}", most.join(", ")),
    }
}

impl App {
    fn themes_ready(&self) -> bool {
        self.accounts.about.as_ref().is_some_and(|a| a.themes)
    }

    pub(in crate::app) fn cant_post_themes(&self) -> Option<&'static str> {
        if !self.cfg.account.enabled {
            return Some("Accounts are switched off in Settings › Account.");
        }
        if self.account().is_none() {
            return Some("Sign in on the Community page first.");
        }
        match &self.accounts.about {
            None => Some("The account server hasn't answered yet."),
            Some(a) => (!a.themes).then_some(NOT_YET),
        }
    }

    pub(super) fn themes_tab(&mut self, ui: &mut egui::Ui) {
        if !self.themes_ready() {
            note(ui, if self.accounts.about.is_some() { NOT_YET } else { "Loading…" });
            return;
        }
        self.posts_tab(ui, feed::Wall::Themes);
    }

    pub(super) fn theme_look(&mut self, ctx: &egui::Context, post: &Post, pictures: bool) -> Option<Arc<Skin>> {
        self.looks.of_post(ctx, post, &mut self.community.pics, pictures, &self.cfg)
    }

    pub(super) fn use_button(&mut self, ui: &mut egui::Ui, post: &Post, card: Rect) -> bool {
        let art = Rect::from_min_size(card.min, Vec2::new(card.width(), card.width() * 9.0 / 16.0));
        let on = self.looks.copy_of(&post.id).is_some_and(|c| self.is_worn(&c.id));
        let text = if on { "In use" } else { "Use" };
        let at = Rect::from_min_max(art.right_bottom() - Vec2::new(90.0, 40.0), art.right_bottom() - Vec2::splat(8.0));
        let mut side = ui.new_child(egui::UiBuilder::new().max_rect(at).layout(Layout::right_to_left(Align::Max)));
        let r = theme::mini_main(&mut side, text, if on { BLUE() } else { GREEN() });
        let name = share::title(post);
        theme::named(&r, &if on { format!("Take {name} off") } else { format!("Use {name}") });
        let waits = self.community.busy.contains_key(&("theme", post.id.clone()));
        if waits {
            side.spinner();
        }
        r.on_hover_text(if on { "Click to take it off" } else { "Wear this theme. You can take it off again any time" }).clicked() && !waits
    }

    pub(super) fn take_theme(&mut self, post: &Post, then: Then) {
        let ctx = self.ctx.clone();
        if let Some(mine) = self.looks.copy_of(&post.id).filter(|_| then != Then::Renew).cloned() {
            let trial = Trial {
                name: mine.name(),
                text: mine.text.clone(),
                sheet: mine.sheet.clone(),
                home: mine.home(),
                mine: Some(mine.id.clone()),
            };
            match then {
                Then::Try => self.try_post(&ctx, trial),
                _ if self.is_worn(&mine.id) => self.wear_theme(&ctx, &mine.id, false),
                _ => self.wear_trial(&ctx, &trial),
            }
            return;
        }
        let (post, path) = (post.clone(), social::address("/v1/post", &[("id", &post.id)]));
        self.ask(
            "theme",
            &post.id.clone(),
            move |c| {
                let post = if post.config.is_empty() { c.get::<Post>(&path)? } else { post };
                let picture = post.file.as_ref().map(|f| fetched(c, &f.url));
                Ok((post, picture))
            },
            move |app, (post, picture)| {
                let missing = matches!(picture, Some(Err(_)));
                let text = own_copy(&post);
                let home = match picture.and_then(Result::ok).zip(shelf::first_picture(&text)) {
                    Some((file, name)) => Home::Given(HashMap::from([(name, file)])),
                    None => Home::Nowhere,
                };
                let sheet = Arc::new(sheet::read(&text));
                let trial = Trial { name: sheet.about.name.clone(), text: text.into(), sheet, home, mine: None };
                if then == Then::Try {
                    app.try_post(&ctx, trial)
                } else {
                    app.wear_trial(&ctx, &trial)
                }
                if missing {
                    app.toast("Its picture couldn't be loaded, so it's missing for now", PINK());
                }
            },
        );
    }

    fn try_post(&mut self, ctx: &egui::Context, trial: Trial) {
        self.community.open = None;
        self.try_theme(ctx, trial);
    }

    pub(super) fn theme_inside(&mut self, ui: &mut egui::Ui, post: &Post, width: f32) {
        let skin = self.theme_look(ui.ctx(), post, true);
        let Some(sheet) = self.looks.sheet_of(post) else { return };
        let beside = width >= 620.0;
        let w = if beside { width * 0.58 } else { width };
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 20.0;
            let (rect, _) = ui.allocate_exact_size(Vec2::new(w, w * 9.0 / 16.0), Sense::hover());
            if let Some(skin) = &skin {
                glance::view(ui, rect, skin, theme::corner(R_MD));
                theme::stroke_rect(ui.painter(), rect, R_MD, Stroke::new(1.0, LINE()));
            }
            if beside {
                ui.vertical(|ui| theme_words(ui, post, &sheet));
            }
        });
        if !beside {
            theme_words(ui, post, &sheet);
        }
        egui::CollapsingHeader::new("See the code").id_salt("theme-code").show(ui, |ui| {
            egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                ui.add(egui::Label::new(RichText::new(&post.config).font(mono(11.5)).color(DIM())).wrap().selectable(true));
            });
        });
    }

    pub(super) fn theme_buttons(&mut self, ui: &mut egui::Ui, post: &Post) -> Option<Then> {
        let mine = self.looks.copy_of(&post.id).cloned();
        let on = mine.as_ref().is_some_and(|m| self.is_worn(&m.id));
        let mut then = None;
        let main = if on { "Take it off" } else { "Use this theme" };
        if theme::primary_button(ui, main, if on { BLUE() } else { GREEN() }, true).clicked() {
            then = Some(Then::Use);
        }
        if !on
            && theme::ghost_button(ui, "Try it")
                .on_hover_text("See all of MimiClip in it first. Nothing is kept until you say so")
                .clicked()
        {
            then = Some(Then::Try);
        }
        let differs = mine.is_some_and(|m| self.looks.own_text(post, || own_copy(post)).is_some_and(|t| t != m.text));
        if differs
            && theme::ghost_button(ui, "Get it again")
                .on_hover_text("Your copy is different from this post. This adds a fresh one")
                .clicked()
        {
            then = Some(Then::Renew);
        }
        then
    }

    pub(in crate::app) fn share_theme(&mut self, id: &str) {
        self.view = View::Community;
        self.community.seen = true;
        if self.cfg.account.themes {
            self.community.tab = FirstPage::Themes;
        }
        self.post_a_theme(Some(id));
    }

    pub(super) fn choose_theme(&mut self, d: &mut Dialog, id: Option<&str>) {
        self.looks.look();
        let all = self.looks.themes();
        let only = (all.len() == 1).then(|| all[0].id.clone());
        let id = id.map(str::to_string).or(only);
        let Some(found) = id.and_then(|id| all.iter().find(|f| f.id == id)) else { return };
        d.take_words(&found.name(), &found.sheet.about.text);
        d.theme = Some(found.id.clone());
    }

    pub(super) fn pick_theme(&mut self, ui: &mut egui::Ui, d: &mut Dialog) {
        let all = self.looks.themes().to_vec();
        if all.is_empty() {
            note(ui, "You don't have a theme of your own yet. Build one, then post it right from the builder.");
            if theme::ghost_button(ui, "Build a theme").clicked() {
                self.build_a_theme();
                d.done = true;
            }
            return;
        }
        let mut picked = None;
        egui::ScrollArea::horizontal().id_salt("share-themes").show(ui, |ui| {
            ui.horizontal(|ui| {
                for f in &all {
                    let (name, on) = (f.name(), d.theme.as_ref() == Some(&f.id));
                    let skin = self.looks.glance_of(ui.ctx(), f, &self.cfg);
                    if (glance::Small { name: &name, skin: &skin, on }).show(ui, 132.0).clicked() {
                        picked = Some(f.id.clone());
                    }
                }
            });
        });
        if let Some(id) = picked {
            self.choose_theme(d, Some(&id));
        }
        let Some(found) = d.theme.as_ref().and_then(|id| all.iter().find(|f| f.id == *id)) else {
            return note(ui, "Pick one of your themes.");
        };
        let Along { picture, stays } = along(found);
        if found.text.len() > share::CONFIG_BYTES {
            ui.label(RichText::new(share::LONG_THEME).color(PINK()));
        }
        if let Some((name, _)) = picture {
            note(ui, &format!("Its picture {name} goes along."));
        }
        if !stays.is_empty() {
            let words: Vec<&str> = stays.iter().map(String::as_str).take(4).collect();
            let rest = if stays.len() > 4 { " and more" } else { "" };
            let text = format!("Only one picture can go along, and no font files. These stay here: {}{rest}.", words.join(", "));
            note(ui, &text);
        }
        if !found.sheet.about.post.is_empty() {
            ui.label(RichText::new("You got this one from someone else's post. Ask them before you post it again.").color(PINK()));
        }
        hint(ui, "Everything in the file goes, also notes you wrote in it.");
    }
}

fn theme_words(ui: &mut egui::Ui, post: &Post, sheet: &Sheet) {
    let about = if post.text.is_empty() { &sheet.about.text } else { &post.text };
    if !about.is_empty() {
        people::wrapped(ui, about, 13.5, TEXT());
        ui.add_space(4.0);
    }
    ui.label(RichText::new(format!("Changes {}.", listed(&touches(sheet)))).color(DIM()));
    let other = &sheet.about.author;
    if !other.is_empty() && !other.eq_ignore_ascii_case(post.by.shown()) && !other.eq_ignore_ascii_case(&post.by.name) {
        ui.label(RichText::new(format!("Made by {other}, it says in the file.")).color(DIM()));
    }
    hint(ui, "A theme only changes how MimiClip looks. It can't run anything or read your files.");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn post(css: &str) -> Post {
        let by = Card { name: "mimi".into(), ..Default::default() };
        Post {
            id: "abcdefgh234567ab".into(),
            kind: "config".into(),
            config_name: "theme.css".into(),
            title: "Night sky".into(),
            config: css.into(),
            by,
            ..Default::default()
        }
    }

    #[test]
    fn a_copy_says_where_it_came_from() {
        let about = |css: &str| sheet::read(&own_copy(&post(css))).about;
        let a = about(":root { --accent: red; }");
        assert_eq!((a.name.as_str(), a.author.as_str(), a.post.as_str()), ("Night sky", "mimi", "abcdefgh234567ab"));
        let b = about("/**\n * @name Old\n * @author Sam\n * @post zzzzzzzz234567ab\n */\n:root { --accent: red; }");
        assert_eq!((b.name.as_str(), b.author.as_str(), b.post.as_str()), ("Night sky", "Sam", "abcdefgh234567ab"));
        let odd = Post { title: "*/ body { color: red } /*".into(), ..post("a { color: blue }") };
        assert_eq!(sheet::read(&own_copy(&odd)).rules.len(), 1, "a title can't add anything to a theme");
    }

    #[test]
    fn what_a_theme_touches_is_said_in_words() {
        let said = |css: &str| listed(&touches(&sheet::read(css)));
        assert_eq!(said(""), "nothing yet");
        assert_eq!(said(":root { --accent: red; }"), "colours");
        assert_eq!(
            said("body { background: url(a.png); font-family: Georgia } .card { border-radius: 2px }"),
            "colours, corners and borders, fonts and pictures"
        );
        assert_eq!(said(":root { --decorations: stars; }"), "decorations");
    }
}

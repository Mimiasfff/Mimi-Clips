use super::*;
use crate::social::pictures::{Crop, cut, decode};
use crate::social::{IdCheck, Link, NETWORKS, Privacy, Style, TopGame, files};

const AVATAR: (u32, u32, u64) = (512, 512, 4 << 20);
const BANNER: (u32, u32, u64) = (1250, 400, 6 << 20);
const MOST_LINKS: usize = 20;
const MOST_GAMES: usize = 20;
const TIME_HINT: &str = "Your profile shows what time it is for you. MimiClip works it out from this PC's clock and only sends how far you are from UTC, never where you are.";
const PARTS: [(Part, &str); 3] = [(Part::About, "About you"), (Part::Look, "Look"), (Part::Reach, "ID and privacy")];
const LASTS: [(u64, &str); 5] = [(0, "Until I change it"), (1800, "30 minutes"), (3600, "1 hour"), (4 * 3600, "4 hours"), (86400, "1 day")];
const FACES: [&str; 40] = [
    "🎮", "🎧", "🎬", "🎵", "🏆", "🔥", "✨", "⭐", "💜", "💖", "💤", "☕", "🍕", "🌙", "🌈", "🐱", "🐶", "🦊", "🐸", "🦄", "👑", "💀",
    "👻", "🤖", "👾", "🎯", "⚡", "❄", "🌸", "🍀", "📚", "💻", "🎨", "🚀", "🏠", "🎂", "😎", "😴", "🥳", "🤔",
];

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Part {
    #[default]
    About,
    Look,
    Reach,
}

#[derive(Clone, PartialEq)]
pub(super) struct Draft {
    name: String,
    pronouns: String,
    about: String,
    pub(super) style: Style,
    pub(super) top: Vec<TopGame>,
    games: Vec<String>,
    links: Vec<Link>,
    pub(super) chosen: Vec<String>,
}

impl Draft {
    fn of(p: &Person) -> Draft {
        let links = p.links.iter().map(|l| match (&l.kind[..], &l.url) {
            ("website", Some(url)) => Link { value: url.clone(), ..l.clone() },
            _ => l.clone(),
        });
        Draft {
            name: p.card.name.clone(),
            pronouns: p.pronouns.clone(),
            about: p.about.clone(),
            style: p.card.style.clone(),
            top: p.top.clone(),
            games: p.games.clone(),
            links: links.collect(),
            chosen: p.card.chosen.clone(),
        }
    }
}

#[derive(Clone, PartialEq)]
pub(super) enum Whose {
    Mine,
    Banner,
    Group(String),
}

struct CropBox {
    whose: Whose,
    file: PathBuf,
    picture: Option<(TextureHandle, u32, u32)>,
    loading: Option<Receiver<Option<image::RgbaImage>>>,
    crop: Crop,
}

#[derive(Default)]
pub(super) struct Edit {
    pub(super) draft: Option<Draft>,
    saved: Option<Draft>,
    game: String,
    says: String,
    emoji: String,
    lasts: u64,
    part: Part,
    crop: Option<CropBox>,
    pub(super) finding: top::Finding,
}

#[derive(Default)]
pub(super) struct Picking {
    text: String,
    asked: String,
    check: Option<IdCheck>,
    typed: Option<Instant>,
    agree: bool,
}

impl Edit {
    pub(super) fn cropping(&self) -> bool {
        self.crop.is_some()
    }
}

fn styled(style: &Style) -> Json {
    json!({
        "main": style.main, "accent": style.accent, "back": style.back, "ink": style.ink, "ink2": style.ink2,
        "frame": style.frame, "effect": style.effect, "plate": style.plate, "font": style.font,
        "lettering": style.lettering, "theme": style.theme, "badges": style.badges.unwrap_or(true),
    })
}

fn colour_row(ui: &mut egui::Ui, label: &str, value: &mut Option<String>, usual: [u8; 3]) {
    ui.label(label);
    ui.horizontal(|ui| {
        let mut c = social::rgb(value.as_ref()).unwrap_or(usual);
        if ui.color_edit_button_srgb(&mut c).changed() {
            *value = Some(social::hex(c));
        }
        if value.is_some() && theme::mini_button(ui, "Reset").on_hover_text("Go back to the usual colour").clicked() {
            *value = None;
        }
    });
    ui.end_row();
}

fn word_row(ui: &mut egui::Ui, label: &str, choices: &[social::Choice], value: &mut Option<String>) {
    ui.label(label);
    if let Some(w) = pick(ui, label, 200.0, choices, value.as_deref().unwrap_or("")) {
        *value = (!w.is_empty()).then(|| w.to_string());
    }
    ui.end_row();
}

pub(super) fn cut_and_send(c: &Client, what: &str, file: &Path, crop: &Crop, (w, h, most): (u32, u32, u64)) -> Result<String, Trouble> {
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let to = files::folder().join(format!("{what}-{stamp}.png"));
    let _ = std::fs::create_dir_all(files::folder());
    let made = cut(file, &to, crop, (w, h), most).map_err(Trouble::from)?;
    let id = c.upload(what, &made, &Default::default(), &Default::default());
    let _ = std::fs::remove_file(&made);
    id
}

impl App {
    pub(super) fn load_profile(&mut self) {
        self.ask("profile", "", |c| c.get::<Person>("/v1/profile"), |app, p| app.set_profile(p));
    }

    fn set_profile(&mut self, p: Person) {
        let e = &mut self.community.edit;
        let new = Draft::of(&p);
        if e.draft == e.saved || e.draft.is_none() {
            e.draft = Some(new.clone());
        }
        e.saved = Some(new);
        if e.says.is_empty() && e.emoji.is_empty() {
            e.says.clone_from(&p.card.says);
            e.emoji.clone_from(&p.card.emoji);
        }
        self.community.mine = Some(p);
    }

    pub(super) fn me_tab(&mut self, ui: &mut egui::Ui) {
        if self.community.stale("profile", 120) {
            self.load_profile();
        }
        if self.community.stale("ids", 120) {
            self.load_ids();
        }
        if !self.list_line(ui, "profile", self.community.mine.is_none()) {
            return;
        }
        let Some(saved) = self.community.mine.clone() else { return };
        let look = self.look();
        let shown = self.shown_profile(&saved);
        let wide = ui.available_width() > 860.0;
        let mut act = None;
        let page = |app: &mut App, ui: &mut egui::Ui, act: &mut Option<people::Act>| {
            theme::segments(ui, |ui| {
                for (part, label) in PARTS {
                    ui.selectable_value(&mut app.community.edit.part, part, label);
                }
            });
            ui.add_space(4.0);
            let foot = if app.community.edit.draft == app.community.edit.saved { 0.0 } else { 62.0 };
            let part = app.community.edit.part;
            let high = (ui.available_height() - foot).max(120.0);
            let area = egui::ScrollArea::vertical().id_salt(("me", part as u8)).max_height(high);
            #[cfg(debug_assertions)]
            let area = match ui.data_mut(|d| d.remove_temp::<f32>(egui::Id::unique("dev-me"))) {
                Some(y) => area.vertical_scroll_offset(y),
                None => area,
            };
            theme::page(ui, area, |ui| {
                ui.set_max_width(640.0_f32.min(ui.available_width()));
                if !wide {
                    theme::section_title(ui, "How others see you");
                    *act = people::profile_card(ui, &mut app.community.pics, &shown, &look, ui.available_width().min(380.0)).or(act.take());
                }
                match part {
                    Part::About => app.edit_about(ui),
                    Part::Look => app.edit_look(ui, &saved),
                    Part::Reach => {
                        app.ids_card(ui);
                        app.privacy_card(ui, &saved.privacy);
                        let more = theme::ghost_button(ui, "More options");
                        if more.on_hover_text("Notifications, pictures, posting and your account").clicked() {
                            app.view = View::Settings;
                            app.settings_page = SettingsPage::Account;
                        }
                    }
                }
                ui.add_space(24.0);
            });
            app.save_bar(ui);
        };
        if wide {
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(Vec2::new(370.0, ui.available_height()), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(370.0);
                    theme::section_title(ui, "How others see you");
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical().id_salt("me-card").show(ui, |ui| {
                        act = people::profile_card(ui, &mut self.community.pics, &shown, &look, 366.0);
                    });
                });
                ui.add_space(theme::GAP - ui.spacing().item_spacing.x);
                ui.vertical(|ui| page(self, ui, &mut act));
            });
        } else {
            page(self, ui, &mut act);
        }
        if let Some(act) = act {
            self.do_act(act);
        }
    }

    #[cfg(debug_assertions)]
    pub(super) fn dev_me(&mut self, which: &str) -> bool {
        let (part, down) = which.split_once(' ').unwrap_or(("", which));
        self.community.edit.part = match part {
            "look" => Part::Look,
            "reach" => Part::Reach,
            _ => Part::About,
        };
        self.ctx.data_mut(|d| d.insert_temp(egui::Id::unique("dev-me"), down.parse::<f32>().unwrap_or(0.0)));
        self.community.edit.draft.is_some()
    }

    fn shown_profile(&self, saved: &Person) -> Person {
        let mut p = saved.clone();
        if let Some(d) = &self.community.edit.draft {
            p.card.name.clone_from(&d.name);
            p.card.style = d.style.clone();
            p.card.chosen.clone_from(&d.chosen);
            p.pronouns.clone_from(&d.pronouns);
            p.about.clone_from(&d.about);
            p.top.clone_from(&d.top);
            p.games.clone_from(&d.games);
            p.links = d.links.iter().filter(|l| !l.value.trim().is_empty()).cloned().collect();
            for l in &mut p.links {
                let host = l.value.trim_start_matches("https://").split('/').next().unwrap_or_default().to_string();
                if l.kind == "website" && !host.is_empty() {
                    l.value = host;
                }
            }
        }
        p
    }

    fn edit_look(&mut self, ui: &mut egui::Ui, saved: &Person) {
        let sending = self.community.working("picture");
        box_of(ui, "Pictures", |ui| {
            egui::Grid::new("my-pictures").num_columns(2).spacing(theme::GRID).show(ui, |ui| {
                for (whose, label, has) in
                    [(Whose::Mine, "Profile picture", saved.card.avatar.is_some()), (Whose::Banner, "Banner", saved.banner.is_some())]
                {
                    ui.label(label);
                    ui.horizontal(|ui| {
                        if theme::ghost_button(ui, if has { "Change…" } else { "Add…" }).clicked() && !sending {
                            self.choose_picture(whose.clone());
                        }
                        if has && theme::ghost_button(ui, "Remove").clicked() && !sending {
                            self.send_picture(whose, None);
                        }
                    });
                    ui.end_row();
                }
            });
            if sending {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new("Sending…").color(DIM()));
                });
            }
            hint(ui, "PNG, JPEG, WebP or GIF. Moving GIFs stay moving. You choose which part shows.");
        });
        let Some(d) = &mut self.community.edit.draft else { return };
        box_of(ui, "Colours", |ui| {
            egui::Grid::new("my-colours").num_columns(2).spacing(theme::GRID).show(ui, |ui| {
                colour_row(ui, "Main", &mut d.style.main, [180, 130, 230]);
                colour_row(ui, "Second", &mut d.style.accent, [240, 150, 190]);
                colour_row(ui, "Card", &mut d.style.back, [40, 34, 56]);
                colour_row(ui, "Name", &mut d.style.ink, [255, 255, 255]);
                colour_row(ui, "Name, second colour", &mut d.style.ink2, [240, 150, 190]);
            });
            note(ui, "Names always stay readable: MimiClip lightens or darkens a colour that's hard to see.");
        });
        box_of(ui, "Extras", |ui| {
            egui::Grid::new("my-extras").num_columns(2).spacing(theme::GRID).show(ui, |ui| {
                word_row(ui, "Around your picture", &social::FRAMES, &mut d.style.frame);
                word_row(ui, "Behind your name in lists", &social::PLATES, &mut d.style.plate);
                word_row(ui, "Card look", &social::CARDS, &mut d.style.theme);
                word_row(ui, "Card effect", &social::EFFECTS, &mut d.style.effect);
                word_row(ui, "Name letters", &social::FONTS, &mut d.style.font);
                word_row(ui, "Name colour style", &social::LETTERINGS, &mut d.style.lettering);
            });
            note(ui, "All of these are free. People who don't like them can turn them off on their side.");
        });
    }

    fn edit_about(&mut self, ui: &mut egui::Ui) {
        self.status_card(ui);
        let Some(d) = &mut self.community.edit.draft else { return };
        box_of(ui, "About you", |ui| {
            egui::Grid::new("about-me").num_columns(2).spacing(theme::GRID).show(ui, |ui| {
                theme::field_row(ui, "Display name", egui::TextEdit::singleline(&mut d.name).char_limit(32).desired_width(280.0));
                let field = egui::TextEdit::singleline(&mut d.pronouns).char_limit(40).desired_width(280.0).hint_text("Optional");
                theme::field_row(ui, "Pronouns", field);
                let field = egui::TextEdit::multiline(&mut d.about).char_limit(500).desired_rows(4).hint_text("Optional");
                theme::field_row(ui, "About me", field.desired_width(f32::INFINITY));
            });
        });
        self.badges_box(ui);
        self.top_box(ui);
        let e = &mut self.community.edit;
        let Some(d) = &mut e.draft else { return };
        box_of(ui, "Games you play", |ui| {
            let mut gone = None;
            ui.horizontal_wrapped(|ui| {
                for (i, g) in d.games.iter().enumerate() {
                    if theme::ghost_button(ui, &format!("{g}  ×")).on_hover_text("Remove").clicked() {
                        gone = Some(i);
                    }
                }
            });
            if let Some(i) = gone {
                d.games.remove(i);
            }
            if d.games.len() < MOST_GAMES {
                ui.horizontal(|ui| {
                    let r = ui.add(egui::TextEdit::singleline(&mut e.game).hint_text("Add a game").char_limit(60).desired_width(240.0));
                    let go = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if (theme::ghost_button(ui, "Add").clicked() || go) && !e.game.trim().is_empty() {
                        let g = e.game.trim().to_string();
                        if !d.games.iter().any(|x| x.eq_ignore_ascii_case(&g)) {
                            d.games.push(g);
                        }
                        e.game.clear();
                    }
                });
            }
        });
        box_of(ui, "Links to your other places", |ui| links_editor(ui, &mut d.links));
    }

    fn badges_box(&mut self, ui: &mut egui::Ui) {
        let Some(now) = self.community.mine.as_ref().map(|m| m.privacy.clone()) else { return };
        let adult = self.accounts.me.as_ref().is_none_or(|m| m.adult);
        let given = self.community.mine.as_ref().is_some_and(|m| !m.card.badges.is_empty());
        let Some(d) = &mut self.community.edit.draft else { return };
        if now.see_badges.is_empty() && !given {
            return;
        }
        let mut new = now.clone();
        box_of(ui, "Badges", |ui| {
            let mut on = d.style.badges.unwrap_or(true);
            if theme::switch(ui, &mut on, "Show my badges").changed() {
                d.style.badges = Some(on);
            }
            if now.see_badges.is_empty() {
                return;
            }
            super::super::settings::when(ui, on, |ui| {
                note(ui, &format!("Pick up to {}. They show in the order you pick them.", badges::MOST));
                badges::picker(ui, &mut d.chosen);
                ui.horizontal(|ui| {
                    ui.label("The ones I pick are for");
                    if let Some(w) = pick(ui, "see-badges", 160.0, badge_viewers(adult), &new.see_badges) {
                        new.see_badges = w.into();
                    }
                });
                hint(ui, "Some badges say something personal, so only pick what you're happy to share. You can take them off any time.");
            });
        });
        self.set_privacy(&now, new);
    }

    pub(in crate::app) fn open_my_profile(&mut self) {
        self.view = View::Community;
        self.community.seen = true;
        self.community.tab = FirstPage::Me;
    }

    fn save_bar(&mut self, ui: &mut egui::Ui) {
        let e = &self.community.edit;
        if e.draft == e.saved {
            return;
        }
        let busy = self.community.working("save-profile");
        let mut save = false;
        let mut undo = false;
        ui.add_space(8.0);
        theme::button_row(ui, |ui| {
            save = theme::primary_button(ui, "Save changes", GREEN(), !busy).clicked();
            undo = theme::ghost_button(ui, "Undo changes").clicked();
            if busy {
                ui.spinner();
            }
        });
        if undo {
            self.community.edit.draft = self.community.edit.saved.clone();
        }
        let Some(d) = self.community.edit.draft.clone().filter(|_| save && !busy) else { return };
        let old = self.community.edit.saved.clone();
        let (links_changed, top_changed) = old.map_or((true, true), |o| (o.links != d.links, o.top != d.top));
        let sent = d.clone();
        self.ask(
            "save-profile",
            "",
            move |c| {
                let links: Vec<&Link> = d.links.iter().filter(|l| !l.value.trim().is_empty()).collect();
                if links_changed {
                    let all: Vec<Json> = links.iter().map(|l| json!({ "kind": l.kind, "value": l.value.trim(), "who": l.who })).collect();
                    c.act("/v1/links", json!({ "links": all }))?;
                }
                if top_changed {
                    top::send(c, &d.top)?;
                }
                let body = json!({ "name": d.name.trim(), "pronouns": d.pronouns.trim(), "about": d.about.trim(), "style": styled(&d.style), "games": d.games, "chosen": d.chosen });
                c.send::<Person>("/v1/profile", body)
            },
            move |app, p| {
                app.community.edit.draft.take_if(|now| *now == sent);
                app.set_profile(p);
                app.toast("Your profile is saved", GREEN());
            },
        );
    }

    fn status_card(&mut self, ui: &mut egui::Ui) {
        box_of(ui, "Status", |ui| {
            let now = self.community.mine.as_ref().map(|m| m.presence.clone()).unwrap_or_default();
            egui::Grid::new("my-status").num_columns(2).spacing(theme::GRID).show(ui, |ui| {
                ui.label("I'm");
                if let Some(word) = pick(ui, "my-presence", 200.0, &social::PRESENCES, &now) {
                    self.set_presence(word);
                }
                ui.end_row();
                ui.label("Status");
                let e = &mut self.community.edit;
                ui.horizontal(|ui| {
                    let face = if e.emoji.is_empty() { "🙂" } else { &e.emoji };
                    let button = theme::face_button(ui, face).on_hover_text("Pick an emoji");
                    egui::Popup::menu(&button).show(|ui| {
                        egui::Grid::new("faces").spacing([2.0, 2.0]).show(ui, |ui| {
                            for (i, f) in FACES.iter().enumerate() {
                                if theme::quiet_button(ui, RichText::new(*f).size(18.0)).clicked() {
                                    e.emoji = (*f).to_string();
                                }
                                if i % 8 == 7 {
                                    ui.end_row();
                                }
                            }
                        });
                        if ui.button("No emoji").clicked() {
                            e.emoji.clear();
                        }
                    });
                    let field = egui::TextEdit::singleline(&mut e.says).hint_text("What are you up to?").char_limit(128);
                    ui.add(field.desired_width(f32::INFINITY));
                });
                ui.end_row();
                ui.label("Clear it after");
                let shown = LASTS.iter().find(|(s, _)| *s == e.lasts).map_or(LASTS[0].1, |l| l.1);
                egui::ComboBox::from_id_salt("status-lasts").width(200.0).selected_text(shown).show_ui(ui, |ui| {
                    for (secs, label) in LASTS {
                        ui.selectable_value(&mut e.lasts, secs, label);
                    }
                });
                ui.end_row();
            });
            let e = &self.community.edit;
            let (says, emoji, lasts) = (e.says.trim().to_string(), e.emoji.clone(), e.lasts);
            let has = self.community.mine.as_ref().is_some_and(|m| !m.card.status().is_empty());
            ui.horizontal(|ui| {
                let set = theme::ghost_button(ui, "Set status").clicked();
                let clear = has && theme::ghost_button(ui, "Clear").clicked();
                if set || clear {
                    let (says, emoji) = if clear { (String::new(), String::new()) } else { (says, emoji) };
                    let body = json!({ "says": says, "emoji": emoji, "for": if clear { 0 } else { lasts } });
                    self.tell_server("/v1/status", "", body, move |app| {
                        if clear {
                            app.community.edit.says.clear();
                            app.community.edit.emoji.clear();
                        }
                        if let Some(m) = &mut app.community.mine {
                            m.card.says = says;
                            m.card.emoji = emoji;
                        }
                        app.toast(if clear { "Status cleared" } else { "Status set" }, GREEN());
                    });
                }
            });
        });
    }

    pub(super) fn choose_picture(&mut self, whose: Whose) {
        let title = if whose == Whose::Banner { "Pick a banner" } else { "Pick a picture" };
        let file = rfd::FileDialog::new().set_title(title).add_filter("Pictures", &["png", "jpg", "jpeg", "webp", "gif"]).pick_file();
        if let Some(file) = file {
            self.start_crop(whose, file);
        }
    }

    pub(super) fn start_crop(&mut self, whose: Whose, file: PathBuf) {
        let (tx, rx) = channel();
        let (path, ctx) = (file.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let picture = std::fs::read(&path).ok().and_then(|b| decode(&b, 1600, false)).map(|mut f| f.remove(0).0);
            let _ = tx.send(picture);
            ctx.request_repaint();
        });
        self.community.edit.crop =
            Some(CropBox { whose, file, picture: None, loading: Some(rx), crop: Crop { centre: (0.5, 0.5), zoom: 1.0 } });
    }

    pub(super) fn picture_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut c) = self.community.edit.crop.take() else { return };
        if let Some(r) = c.loading.as_ref().and_then(|rx| rx.try_recv().ok()) {
            c.loading = None;
            match r {
                Some(p) => {
                    let (w, h) = p.dimensions();
                    let tex = ctx.load_texture("crop", media::pixels(&p), egui::TextureOptions::LINEAR);
                    c.picture = Some((tex, w, h));
                }
                None => return self.toast("That picture can't be read. Use a PNG, JPEG, WebP or GIF.", PINK()),
            }
        }
        let banner = c.whose == Whose::Banner;
        let (w, h, _) = if banner { BANNER } else { AVATAR };
        let aspect = w as f32 / h as f32;
        let (mut keep, mut done) = (true, false);
        let shown = theme::dialog(ctx, "community-crop", 520.0, |ui| {
            ui.label(
                RichText::new(if banner { "Which part of the banner?" } else { "Which part of the picture?" })
                    .font(font_bold(17.0))
                    .color(WHITE()),
            );
            note(ui, "Drag it to move, and use the slider or scroll to zoom.");
            ui.add_space(6.0);
            let size = if banner { Vec2::new(520.0, 520.0 / aspect) } else { Vec2::splat(320.0) };
            ui.vertical_centered(|ui| {
                let (rect, resp) = ui.allocate_exact_size(size, Sense::drag());
                theme::named(&resp, "Drag the picture to move it");
                ui.painter().rect_filled(rect, CornerRadius::same(R_MD), BG3());
                let Some((tex, pw, ph)) = &c.picture else {
                    ui.put(rect, egui::Spinner::new());
                    return;
                };
                let (x, y, cw, ch) = c.crop.area(*pw, *ph, aspect);
                let (fw, fh) = (*pw as f32, *ph as f32);
                let uv = Rect::from_min_max(Pos2::new(x as f32 / fw, y as f32 / fh), Pos2::new((x + cw) as f32 / fw, (y + ch) as f32 / fh));
                let round = if banner { R_MD } else { 0 };
                egui::Image::new(tex).uv(uv).corner_radius(CornerRadius::same(round)).paint_at(ui, rect);
                if !banner {
                    let p = ui.painter_at(rect);
                    theme::around_circle(&p, rect, Color32::from_black_alpha(150));
                    p.circle_stroke(rect.center(), rect.width() / 2.0 - 1.0, Stroke::new(1.5, WHITE()));
                }
                let scroll = if resp.contains_pointer() { ui.input(|i| i.smooth_scroll_delta.y) } else { 0.0 };
                c.crop.zoom = (c.crop.zoom * (1.0 + scroll / 400.0)).clamp(1.0, 8.0);
                let d = resp.on_hover_cursor(egui::CursorIcon::Grab).drag_delta();
                let (cx, cy) = c.crop.centre;
                c.crop.centre = (
                    (cx - d.x / rect.width() * (cw as f32 / fw)).clamp(cw as f32 / fw / 2.0, 1.0 - cw as f32 / fw / 2.0),
                    (cy - d.y / rect.height() * (ch as f32 / fh)).clamp(ch as f32 / fh / 2.0, 1.0 - ch as f32 / fh / 2.0),
                );
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label("Zoom");
                ui.spacing_mut().slider_width = 300.0;
                ui.add(egui::Slider::new(&mut c.crop.zoom, 1.0..=8.0).show_value(false).logarithmic(true));
            });
            ui.add_space(8.0);
            theme::button_row(ui, |ui| {
                done = theme::primary_button(ui, "Use it", GREEN(), c.picture.is_some()).clicked();
                if theme::ghost_button(ui, "Cancel").clicked() {
                    keep = false;
                }
            });
        });
        if done {
            return self.send_picture(c.whose, Some((c.file, c.crop)));
        }
        if keep && !shown.should_close() {
            self.community.edit.crop = Some(c);
        }
    }

    pub(super) fn send_picture(&mut self, whose: Whose, new: Option<(PathBuf, Crop)>) {
        if let Whose::Group(key) = whose {
            let which = key.clone();
            return self.ask(
                "picture",
                "",
                move |c| {
                    let id = new.map(|(file, crop)| cut_and_send(c, "avatar", &file, &crop, AVATAR)).transpose()?;
                    c.act("/v1/chat/group/edit", json!({ "key": which, "picture": id }))
                },
                move |app, _| app.chat_group_changed(&key),
            );
        }
        let banner = whose == Whose::Banner;
        let what = if banner { "banner" } else { "avatar" };
        let size = if banner { BANNER } else { AVATAR };
        self.ask(
            "picture",
            "",
            move |c| {
                let id = new.map(|(file, crop)| cut_and_send(c, what, &file, &crop, size)).transpose()?;
                let mut body = json!({});
                body[what] = id.map_or(Json::Null, Json::String);
                c.send::<Person>("/v1/profile", body)
            },
            move |app, p| {
                app.set_profile(p);
                app.toast(if banner { "Your banner is changed" } else { "Your picture is changed" }, GREEN());
            },
        );
    }

    fn load_ids(&mut self) {
        self.ask("ids", "", |c| c.get::<Ids>("/v1/id"), |app, i| app.community.ids = Some(i));
    }

    fn check_id(&mut self) {
        let p = &mut self.community.picking;
        let text = p.text.trim().to_string();
        p.asked.clone_from(&text);
        p.check = None;
        p.typed = None;
        if text.is_empty() || !text.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return;
        }
        self.ask(
            "id-check",
            &text.clone(),
            move |c| c.send::<IdCheck>("/v1/id/check", json!({ "id": text })),
            |app, r| {
                if app.community.picking.asked.eq_ignore_ascii_case(&r.id) {
                    app.community.picking.check = Some(r);
                }
            },
        );
    }

    fn id_changed(&mut self, v: &Json, said: &str) {
        let id = v["id"].as_str().unwrap_or_default().to_string();
        self.community.picking = Picking::default();
        self.toast(format!("{said} {id}"), GREEN());
        self.load_ids();
        self.load_profile();
        self.refresh_account(true);
    }

    fn ids_card(&mut self, ui: &mut egui::Ui) {
        box_of(ui, "Your user ID", |ui| {
            if !self.list_line(ui, "ids", self.community.ids.is_none()) {
                return;
            }
            let Some(ids) = self.community.ids.clone() else { return };
            ui.horizontal(|ui| {
                ui.label(RichText::new(&ids.id).font(font_bold(20.0)).color(WHITE()));
                if theme::ghost_button(ui, "Copy").clicked() {
                    ui.ctx().copy_text(ids.id.clone());
                    self.toast("Copied", GREEN());
                }
                note(ui, "Friends find you with it.");
            });
            if ids.mine.len() > 1 {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("You also have").color(DIM()));
                    for i in ids.mine.iter().filter(|i| i.id != ids.id) {
                        let id = i.id.clone();
                        if theme::ghost_button(ui, &format!("Use {id}")).clicked() {
                            self.ask(
                                "/v1/id/use",
                                "",
                                move |c| c.act("/v1/id/use", json!({ "id": id })),
                                |app, v| {
                                    app.id_changed(&v, "Your user ID is now");
                                },
                            );
                        }
                    }
                });
            }
            ui.add_space(4.0);
            if let Some(p) = &ids.paying {
                ui.label(format!("Waiting for the payment for {}.", p.id));
                theme::button_row(ui, |ui| {
                    if theme::primary_button(ui, "Open the payment page", BLUE(), true).clicked() && social::safe_link(&p.url) {
                        open_external(&p.url);
                    }
                    if theme::ghost_button(ui, "Check again").clicked() {
                        self.load_ids();
                    }
                });
                note(ui, "It arrives by itself once the payment is done. The page closes after about half an hour.");
                return;
            }
            let free = ids.free > 0 || ids.picks > 0;
            let price = social::price(ids.price, &ids.currency);
            let title = match (ids.free, ids.picks, ids.next_free) {
                (1.., ..) if ids.mine.len() > 1 => "You can change it for free. Pick a new one.".to_string(),
                (1.., ..) => "Pick your own. The first one is free.".into(),
                (_, 1.., _) => "You've paid for an ID. Pick it now.".into(),
                (.., Some(at)) if ids.can_buy => {
                    format!("Your next free change comes {}. You can also get another one now for {price}.", social::on_day(at))
                }
                (.., Some(at)) => format!("Your next free change comes {}.", social::on_day(at)),
                _ if ids.can_buy => format!("Get another one for {price}."),
                _ => "Buying more IDs isn't open yet.".into(),
            };
            ui.label(RichText::new(title).font(font_semi(14.0)));
            match ids.free_months {
                1 if ids.free > 0 => note(ui, "You get another free change every month."),
                2.. if ids.free > 0 => note(ui, &format!("You get another free change every {} months.", ids.free_months)),
                _ => {}
            }
            if !free && !ids.can_buy {
                return;
            }
            self.picking_row(ui, free, &price);
        });
    }

    fn picking_row(&mut self, ui: &mut egui::Ui, free: bool, price: &str) {
        let mut check = false;
        ui.horizontal(|ui| {
            let p = &mut self.community.picking;
            let r = ui.add(egui::TextEdit::singleline(&mut p.text).hint_text("Letters and numbers").char_limit(20).desired_width(200.0));
            if r.changed() {
                p.text.retain(|c| c.is_ascii_alphanumeric());
                p.check = None;
                p.typed = Some(Instant::now());
                p.agree = false;
            }
            check = theme::ghost_button(ui, "Check").clicked() || (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
            if self.community.working("id-check") {
                ui.spinner();
            }
        });
        if let Some(t) = self.community.picking.typed {
            if t.elapsed() > Duration::from_millis(700) {
                check = true;
            } else {
                ui.ctx().request_repaint_after(Duration::from_millis(720).saturating_sub(t.elapsed()));
            }
        }
        if check {
            self.check_id();
        }
        note(
            ui,
            "The letters A to Z and numbers, nothing else. The numbers 1 to 100 can't be picked. Old IDs stay yours, so nobody else gets them.",
        );
        let p = &self.community.picking;
        let Some(c) = &p.check else { return };
        if !c.free {
            ui.label(RichText::new(if c.why.is_empty() { "That one can't be picked." } else { &c.why }).color(PINK()));
            return;
        }
        ui.label(RichText::new(format!("{} is free to take.", c.id)).color(GREEN()));
        let want = c.id.clone();
        if free {
            if theme::primary_button(ui, &format!("Use {want}"), GREEN(), !self.community.working("/v1/id/pick")).clicked() {
                self.ask(
                    "/v1/id/pick",
                    "",
                    move |c| c.act("/v1/id/pick", json!({ "id": want })),
                    |app, v| {
                        app.id_changed(&v, "Your user ID is now");
                    },
                );
            }
            return;
        }
        ui.checkbox(
            &mut self.community.picking.agree,
            "I want it straight away, and I know I can't cancel and get my money back once I have it.",
        );
        let ready = self.community.picking.agree && !self.community.working("/v1/id/buy");
        if theme::primary_button(ui, &format!("Buy {want} for {price}"), GREEN(), ready)
            .on_hover_text("Opens the payment page in your browser")
            .clicked()
        {
            self.ask(
                "/v1/id/buy",
                "",
                move |c| c.act("/v1/id/buy", json!({ "id": want, "agree": true })),
                |app, v| {
                    let url = v["url"].as_str().unwrap_or_default().to_string();
                    app.community.picking = Picking::default();
                    app.load_ids();
                    if social::safe_link(&url) {
                        open_external(&url);
                        app.toast("The payment page is open in your browser", GREEN());
                    } else {
                        app.toast("The payment page's address looks odd, so it wasn't opened. Nothing was charged.", RED());
                    }
                },
            );
        }
    }

    fn privacy_card(&mut self, ui: &mut egui::Ui, now: &Privacy) {
        let mut new = now.clone();
        let adult = self.accounts.me.as_ref().is_none_or(|m| m.adult);
        box_of(ui, "Who can reach you", |ui| {
            egui::Grid::new("my-privacy").num_columns(2).spacing(theme::GRID).show(ui, |ui| {
                ui.label("Friend requests from");
                let choices = [("everyone", "Everyone"), ("mutual", "Friends of my friends"), ("nobody", "Nobody")];
                if let Some(w) = pick(ui, "add-me", 200.0, &choices, &new.add_me) {
                    new.add_me = w.into();
                }
                ui.end_row();
                ui.label("Messages from");
                let all = [("friends", "My friends"), ("nobody", "Nobody"), ("everyone", "Everyone")];
                let choices = if adult { &all[..] } else { &all[..2] };
                if let Some(w) = pick(ui, "message-me", 200.0, choices, &new.message_me) {
                    new.message_me = w.into();
                }
                ui.end_row();
                if !new.group_me.is_empty() {
                    ui.label("Putting me in a group chat");
                    let all = [("ask", "Ask me first"), ("nobody", "Nobody can"), ("friends", "Friends can, without asking")];
                    if let Some(w) = pick(ui, "group-me", 200.0, if adult { &all[..] } else { &all[..2] }, &new.group_me) {
                        new.group_me = w.into();
                    }
                    ui.end_row();
                }
                ui.label("My full profile is for");
                let choices = [("friends", "My friends"), ("everyone", "Everyone")];
                if let Some(w) = pick(ui, "see-me", 200.0, &choices, &new.see_me) {
                    new.see_me = w.into();
                }
                ui.end_row();
                if !new.see_badges.is_empty() {
                    ui.label("The badges I pick are for");
                    if let Some(w) = pick(ui, "see-my-badges", 200.0, badge_viewers(adult), &new.see_badges) {
                        new.see_badges = w.into();
                    }
                    ui.end_row();
                }
                if !new.show_time.is_empty() {
                    ui.label("My local time is for").on_hover_text(TIME_HINT);
                    let all = [("nobody", "Nobody"), ("friends", "My friends"), ("everyone", "Everyone")];
                    if let Some(w) = pick(ui, "show-time", 200.0, if adult { &all[..] } else { &all[..2] }, &new.show_time) {
                        new.show_time = w.into();
                    }
                    ui.end_row();
                }
            });
            if !["", "nobody"].contains(&new.show_time.as_str()) {
                note(ui, TIME_HINT);
            }
            theme::switch(ui, &mut new.findable, "People can find me by my name, not only my ID");
            theme::switch(ui, &mut new.show_online, "Friends can see when I'm online");
            theme::switch(ui, &mut new.show_read, "Friends can see when I've read their messages (you see theirs too)");
            if !adult {
                note(
                    ui,
                    "Under 18, only friends can message you, see your local time or see the badges you pick, and you're always asked before you're in a group.",
                );
            }
        });
        self.set_privacy(now, new);
    }

    fn set_privacy(&mut self, now: &Privacy, new: Privacy) {
        if new == *now {
            return;
        }
        let utc = social::utc_minutes();
        if let Some(m) = &mut self.community.mine {
            m.privacy = new.clone();
            m.utc = (!["", "nobody"].contains(&new.show_time.as_str())).then_some(utc);
            self.community.waiting.utc = m.utc;
        }
        let mut body = json!({
            "add_me": new.add_me, "message_me": new.message_me, "see_me": new.see_me,
            "findable": new.findable, "show_online": new.show_online, "show_read": new.show_read,
        });
        if new.group_me != now.group_me {
            body["group_me"] = new.group_me.into();
        }
        if new.see_badges != now.see_badges {
            body["see_badges"] = new.see_badges.into();
        }
        if new.show_time != now.show_time {
            body["show_time"] = new.show_time.into();
            body["utc"] = utc.into();
        }
        self.ask(
            "/v1/privacy",
            &body.to_string(),
            move |c| c.send::<Privacy>("/v1/privacy", body),
            |app, p| {
                if let Some(m) = &mut app.community.mine {
                    m.privacy = p;
                }
            },
        );
    }
}

fn badge_viewers(adult: bool) -> &'static [social::Choice] {
    const ALL: [social::Choice; 2] = [("friends", "My friends"), ("everyone", "Everyone")];
    if adult { &ALL } else { &ALL[..1] }
}

fn links_editor(ui: &mut egui::Ui, links: &mut Vec<Link>) {
    let mut gone = None;
    let mut up = None;
    for (i, l) in links.iter_mut().enumerate() {
        ui.push_id(("link", i), |ui| {
            ui.horizontal(|ui| {
                let net = social::network_of(&l.kind);
                egui::ComboBox::from_id_salt("network").width(120.0).selected_text(net.map_or("Pick one", |n| n.name)).show_ui(ui, |ui| {
                    for n in &NETWORKS {
                        if ui.selectable_label(l.kind == n.kind, n.name).clicked() {
                            l.kind = n.kind.into();
                        }
                    }
                });
                let hint = net.map_or("", |n| n.hint);
                ui.add(egui::TextEdit::singleline(&mut l.value).hint_text(hint).char_limit(300).desired_width(220.0));
                if let Some(w) = pick(ui, "link-who", 110.0, &[("everyone", "Everyone"), ("friends", "My friends")], &l.who) {
                    l.who = w.into();
                }
                if i > 0 && theme::mini_button(ui, "↑").on_hover_text("Move up").clicked() {
                    up = Some(i);
                }
                if theme::mini_button(ui, "×").on_hover_text("Remove").clicked() {
                    gone = Some(i);
                }
            });
        });
    }
    if let Some(i) = up {
        links.swap(i, i - 1);
    }
    if let Some(i) = gone {
        links.remove(i);
    }
    if links.len() < MOST_LINKS && theme::ghost_button(ui, "Add a link").clicked() {
        links.push(Link { kind: "steam".into(), who: "everyone".into(), ..Default::default() });
    }
    hint(ui, "Steam, Discord, Twitch, YouTube and more. Pick who sees each one. MimiClip doesn't check that an account is yours.");
}

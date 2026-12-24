use super::*;
use crate::played::Played;
use crate::social::TopGame;
use crate::social::pictures::{Crop, Size};
use look::Paper;

const MOST: usize = 5;
const MOST_FOUND: usize = 30;
const MOST_HOURS: u32 = 100_000;
const SIDE: u32 = 256;
const LARGEST: u64 = 1 << 20;
const TILE: f32 = 38.0;

#[derive(Default)]
pub(super) struct Finding {
    text: String,
    games: Vec<Played>,
    coming: Option<Receiver<Vec<Played>>>,
}

enum Change {
    Up(usize),
    Down(usize),
    Remove(usize),
    Picture(usize, Option<PathBuf>),
    Choose(usize),
}

fn same(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

pub(super) fn hours(n: u32) -> String {
    let digits = n.to_string();
    let parts: Vec<&str> = digits.as_bytes().rchunks(3).rev().filter_map(|c| std::str::from_utf8(c).ok()).collect();
    format!("{} {}", parts.join(","), if n == 1 { "hour" } else { "hours" })
}

fn tile(ui: &egui::Ui, pics: &mut Pictures, game: &TopGame, rect: Rect, col: Color32, look: &Look) {
    let round = CornerRadius::same((rect.width() * 0.22) as u8);
    let picture = match &game.file {
        Some(file) => pics.local(file, Size::Face),
        None => pics.get(game.picture.as_ref().filter(|_| look.pictures), Size::Face),
    };
    if let Some(picture) = picture {
        return look::paint_picture(ui, picture, look, rect, round);
    }
    ui.painter().rect_filled(rect, round, col);
    let first = game.name.chars().next().map_or("?".into(), |c| c.to_uppercase().to_string());
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, first, font_bold(rect.width() * 0.5), look::on(col));
}

pub(super) fn line(ui: &mut egui::Ui, pics: &mut Pictures, (at, game): (usize, &TopGame), card: &Card, paper: &Paper, look: &Look) {
    let col = look::tones(card, look).0;
    let played = if game.hours > 0 { hours(game.hours) } else { String::new() };
    let under: Vec<&str> = [played.as_str(), &game.says].into_iter().filter(|t| !t.is_empty()).collect();
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let (place, _) = ui.allocate_exact_size(Vec2::new(12.0, TILE), Sense::hover());
        let ink = look::legible(col, paper.middle);
        ui.painter().text(place.center(), egui::Align2::CENTER_CENTER, at + 1, font_bold(15.0), ink);
        let (art, _) = ui.allocate_exact_size(Vec2::splat(TILE), Sense::hover());
        tile(ui, pics, game, art, col, look);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.add_space(if under.is_empty() { 9.0 } else { 1.0 });
            ui.add(egui::Label::new(RichText::new(&game.name).font(font_semi(13.5)).color(paper.text)).truncate());
            if !under.is_empty() {
                ui.add(egui::Label::new(RichText::new(under.join("  ·  ")).font(font(12.0)).color(paper.dim)).wrap());
            }
        });
    });
}

pub(super) fn send(c: &Client, top: &[TopGame]) -> Result<(), Trouble> {
    let mut games = Vec::with_capacity(top.len());
    for g in top {
        let picture = match &g.file {
            Some(file) => Some(me::cut_and_send(c, "game", file, &Crop { centre: (0.5, 0.5), zoom: 1.0 }, (SIDE, SIDE, LARGEST))?),
            None => g.sent().and_then(|name| name.split('.').next()).map(str::to_string),
        };
        games.push(json!({ "name": g.name, "says": g.says.trim(), "hours": g.hours, "picture": picture }));
    }
    c.act("/v1/top", json!({ "games": games })).map(|_| ())
}

impl App {
    fn look_for_games(&mut self) {
        let mut times: HashMap<&str, usize> = HashMap::new();
        for c in &self.lib.clips {
            let game = c.meta.game.trim();
            if !matches!(game, "" | crate::game::DESKTOP | "Unsorted") {
                *times.entry(game).or_default() += 1;
            }
        }
        let mut clipped: Vec<(&str, usize)> = times.into_iter().collect();
        clipped.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        let clipped: Vec<String> = clipped.into_iter().map(|c| c.0.to_string()).collect();
        let (tx, rx) = channel();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(crate::played::on_this_computer(clipped));
            ctx.request_repaint();
        });
        self.community.edit.finding.coming = Some(rx);
    }

    #[cfg(debug_assertions)]
    pub(super) fn dev_top(&mut self, adding: bool) -> bool {
        let e = &mut self.community.edit;
        if e.finding.games.is_empty() || e.draft.is_none() {
            if e.finding.coming.is_none() {
                self.look_for_games();
            }
            return false;
        }
        let says = ["still can't air dribble", "", "one more day"];
        let some = e.finding.games.iter().zip(says);
        let top = some.map(|(g, s)| TopGame { name: g.name.clone(), hours: g.hours, says: s.into(), file: g.icon.clone(), picture: None });
        let top = top.collect();
        if let Some(d) = &mut e.draft {
            d.top = top;
        }
        self.ctx.data_mut(|d| d.insert_temp(egui::Id::unique("dev-top"), true));
        if adding {
            egui::Popup::open_id(&self.ctx, egui::Id::unique("add-top-game"));
        }
        true
    }

    pub(super) fn top_box(&mut self, ui: &mut egui::Ui) {
        #[cfg(debug_assertions)]
        if ui.data(|d| d.get_temp::<bool>(egui::Id::unique("dev-top"))).is_some() {
            ui.scroll_to_cursor(Some(Align::Min));
        }
        let look = self.look();
        let Some(d) = &mut self.community.edit.draft else { return };
        let col = look::colour(d.style.main.as_ref()).unwrap_or(BG3());
        let mut top = std::mem::take(&mut d.top);
        let mut change = None;
        box_of(ui, "Top 5 most played games", |ui| {
            let last = top.len().saturating_sub(1);
            for (i, g) in top.iter_mut().enumerate() {
                ui.push_id(("top", i), |ui| change = self.top_row(ui, (i, i == last), g, col, &look).or(change.take()));
            }
            if top.len() < MOST {
                self.add_top(ui, &mut top, col, &look);
            }
            hint(ui, "Shown on your profile in this order. An empty list isn't shown, and hours at 0 are left out.");
        });
        match change {
            Some(Change::Up(i)) => top.swap(i, i - 1),
            Some(Change::Down(i)) => top.swap(i, i + 1),
            Some(Change::Remove(i)) => _ = top.remove(i),
            Some(Change::Picture(i, file)) => (top[i].picture, top[i].file) = (None, file),
            Some(Change::Choose(i)) => {
                let pick = rfd::FileDialog::new().set_title(format!("Pick a picture for {}", top[i].name));
                if let Some(file) = pick.add_filter("Pictures", &["png", "jpg", "jpeg", "webp", "gif"]).pick_file() {
                    (top[i].picture, top[i].file) = (None, Some(file));
                }
            }
            None => {}
        }
        if let Some(d) = &mut self.community.edit.draft {
            d.top = top;
        }
    }

    fn top_row(&mut self, ui: &mut egui::Ui, (i, last): (usize, bool), g: &mut TopGame, col: Color32, look: &Look) -> Option<Change> {
        let mut change = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let (place, _) = ui.allocate_exact_size(Vec2::new(14.0, 50.0), Sense::hover());
            ui.painter().text(place.center(), egui::Align2::CENTER_CENTER, i + 1, font_bold(16.0), DIM());
            let (art, r) = ui.allocate_exact_size(Vec2::splat(46.0), Sense::click());
            tile(ui, &mut self.community.pics, g, art, col, look);
            if r.hovered() || r.has_focus() {
                theme::stroke_rect(ui.painter(), art, (art.width() * 0.22) as u8, Stroke::new(2.0, WHITE()));
            }
            theme::named(&r, &format!("Picture of {}", g.name));
            egui::Popup::menu(&r.on_hover_text("Change this picture").on_hover_cursor(egui::CursorIcon::PointingHand)).show(|ui| {
                if ui.button("Choose a picture…").clicked() {
                    change = Some(Change::Choose(i));
                }
                let known = self.community.edit.finding.games.iter().find(|p| same(&p.name, &g.name)).and_then(|p| p.icon.clone());
                let icon = known.or_else(|| crate::played::own_icon(&g.name)).filter(|f| g.file.as_ref() != Some(f));
                if icon.is_some() && ui.button("Use its icon from this computer").clicked() {
                    change = Some(Change::Picture(i, icon));
                }
                if (g.file.is_some() || g.picture.is_some()) && ui.button("No picture").clicked() {
                    change = Some(Change::Picture(i, None));
                }
            });
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), 22.0), Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let mut small = |text: &str, about: &str, on: bool, then: Change| {
                        let r = theme::mini_button_if(ui, on, text).on_hover_text(about);
                        theme::named(&r, &format!("{about}: {}", g.name));
                        if r.clicked() {
                            change = Some(then);
                        }
                    };
                    small("×", "Remove", true, Change::Remove(i));
                    small("↓", "Move down", !last, Change::Down(i));
                    small("↑", "Move up", i > 0, Change::Up(i));
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(egui::Label::new(RichText::new(&g.name).font(font_semi(14.0))).truncate());
                    });
                });
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let number = egui::DragValue::new(&mut g.hours).range(0..=MOST_HOURS);
                    let r =
                        ui.add_sized([62.0, ui.spacing().interact_size.y], number).on_hover_text("How long you've played it. 0 hides it.");
                    let name = ui.label(RichText::new(if g.hours == 1 { "hour" } else { "hours" }).font(font(12.5)).color(DIM())).id;
                    r.labelled_by(name);
                    ui.add_space(6.0);
                    let says = egui::TextEdit::singleline(&mut g.says).hint_text("Say something about it (optional)").char_limit(80);
                    let r = ui.add(says.desired_width(ui.available_width()));
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, format!("About {}", g.name)));
                });
            });
        });
        change
    }

    fn add_top(&mut self, ui: &mut egui::Ui, top: &mut Vec<TopGame>, col: Color32, look: &Look) {
        let button = theme::ghost_button(ui, "Add a game");
        theme::named(&button, "Add one of your top games");
        if button.clicked() {
            self.look_for_games();
        }
        if let Some(games) = self.community.edit.finding.coming.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.community.edit.finding.games = games;
            self.community.edit.finding.coming = None;
        }
        let menu = egui::Popup::menu(&button).id(egui::Id::unique("add-top-game"));
        let menu = menu
            .style(egui::style::StyleModifier::default())
            .layout(Layout::top_down(Align::Min))
            .frame(egui::Frame::popup(ui.style()).inner_margin(egui::Margin::same(10)));
        menu.close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            ui.set_width(330.0);
            ui.spacing_mut().item_spacing.y = 6.0;
            let (pics, f) = (&mut self.community.pics, &mut self.community.edit.finding);
            let field = ui
                .add(egui::TextEdit::singleline(&mut f.text).hint_text("Type or pick a game").char_limit(60).desired_width(f32::INFINITY));
            if button.clicked() {
                field.request_focus();
            }
            let typed = f.text.trim().to_string();
            let free = |name: &str| !top.iter().any(|t| same(&t.name, name));
            let small = typed.to_lowercase();
            let fits = f.games.iter().filter(|g| free(&g.name) && g.name.to_lowercase().contains(&small));
            let found: Vec<Played> = fits.take(MOST_FOUND).cloned().collect();
            let exact = found.iter().find(|g| same(&g.name, &typed)).cloned();
            let mut add = None;
            if !typed.is_empty() && exact.is_none() {
                if !free(&typed) {
                    note(ui, "That one is already in your list.");
                } else if ui.button(format!("Add “{typed}”")).clicked() {
                    add = Some(Played { name: typed.clone(), hours: 0, icon: crate::played::own_icon(&typed) });
                }
            }
            egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                for g in &found {
                    let (rect, r) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), Sense::click());
                    theme::named(&r, &format!("Add {}", g.name));
                    if ui.is_rect_visible(rect) {
                        if r.hovered() || r.has_focus() {
                            ui.painter().rect_filled(rect, CornerRadius::same(R_SM), BG3());
                        }
                        let art = Rect::from_center_size(Pos2::new(rect.left() + 18.0, rect.center().y), Vec2::splat(24.0));
                        let shown = TopGame { name: g.name.clone(), file: g.icon.clone(), ..Default::default() };
                        tile(ui, pics, &shown, art, col, look);
                        let mut right = rect.right() - 8.0;
                        if g.hours > 0 {
                            let at = Pos2::new(right, rect.center().y);
                            right = ui.painter().text(at, egui::Align2::RIGHT_CENTER, hours(g.hours), font(11.5), DIM()).left() - 10.0;
                        }
                        let from = Pos2::new(art.right() + 10.0, rect.center().y);
                        theme::one_line(ui.painter(), from, &g.name, font(13.0), TEXT(), right - from.x);
                    }
                    if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        add = Some(g.clone());
                    }
                }
            });
            if f.coming.is_some() && f.games.is_empty() {
                ui.spinner();
            }
            hint(ui, "The list comes from Steam and your clips on this computer. Only the games you add are sent.");
            if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !typed.is_empty() && free(&typed) {
                add = exact.or(Some(Played { name: typed.clone(), hours: 0, icon: crate::played::own_icon(&typed) }));
            }
            if let Some(g) = add {
                let name: String = g.name.chars().take(60).collect();
                top.push(TopGame { name: name.trim().to_string(), hours: g.hours.min(MOST_HOURS), file: g.icon, ..Default::default() });
                f.text.clear();
                field.request_focus();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn hours_read_well() {
        for (n, text) in [
            (1, "1 hour"),
            (12, "12 hours"),
            (999, "999 hours"),
            (1000, "1,000 hours"),
            (12345, "12,345 hours"),
            (100_000, "100,000 hours"),
        ] {
            assert_eq!(super::hours(n), text);
        }
    }
}

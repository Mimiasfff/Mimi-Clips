use super::look::Look;
use super::*;
use crate::themes::{self, Deco};
use std::f32::consts::PI;

#[derive(Clone, Copy)]
enum Art {
    Bands(&'static [u32]),
    Corner(&'static [u32], u32),
    Ring(u32, u32),
    Heart(&'static [u32]),
    Paw,
    Israel,
}

pub(super) struct Badge {
    pub word: &'static str,
    pub name: &'static str,
    art: Art,
}

const fn bands(word: &'static str, name: &'static str, colours: &'static [u32]) -> Badge {
    Badge { word, name, art: Art::Bands(colours) }
}

pub(super) const MOST: usize = 6;
const BESIDE: usize = 3;
const RAINBOW: [u32; 6] = [0xE40303, 0xFF8C00, 0xFFED00, 0x008026, 0x24408E, 0x732982];

const PRIDE: [Badge; 13] = [
    bands("pride", "Pride", &RAINBOW),
    bands("gay", "Gay", &[0x078D70, 0x26CEAA, 0x98E8C1, 0xFFFFFF, 0x7BADE2, 0x5049CC, 0x3D1A78]),
    bands("lesbian", "Lesbian", &[0xD52D00, 0xFF9A56, 0xFFFFFF, 0xD362A4, 0xA30262]),
    bands("bi", "Bisexual", &[0xD60270, 0xD60270, 0x9B4F96, 0x0038A8, 0x0038A8]),
    bands("pan", "Pansexual", &[0xFF218C, 0xFFD800, 0x21B1FF]),
    bands("omni", "Omnisexual", &[0xFE9ACE, 0xFF53BF, 0x200044, 0x6760FE, 0x8EA6FF]),
    bands("poly", "Polysexual", &[0xF61CB9, 0x07D569, 0x1C92F6]),
    bands("ace", "Asexual", &[0x000000, 0xA3A3A3, 0xFFFFFF, 0x800080]),
    Badge { word: "demi", name: "Demisexual", art: Art::Corner(&[0xFFFFFF, 0xFFFFFF, 0x6E0070, 0xD2D2D2, 0xD2D2D2], 0x000000) },
    bands("aro", "Aromantic", &[0x3DA542, 0xA7D379, 0xFFFFFF, 0xA9A9A9, 0x000000]),
    bands("aroace", "Aroace", &[0xE28C00, 0xECCD00, 0xFFFFFF, 0x62AEDC, 0x203856]),
    bands("queer", "Queer", &[0xB57EDC, 0xFFFFFF, 0x4A8123]),
    Badge { word: "ally", name: "Ally", art: Art::Heart(&RAINBOW) },
];

const GENDER: [Badge; 11] = [
    bands("trans", "Trans", &[0x5BCEFA, 0xF5A9B8, 0xFFFFFF, 0xF5A9B8, 0x5BCEFA]),
    bands("transfem", "Transfeminine", &[0x73DEFF, 0xFFE1ED, 0xFFB5D6, 0xFE8CBF, 0xFFB5D6, 0xFFE1ED, 0x73DEFF]),
    bands("transmasc", "Transmasculine", &[0xFF8ABD, 0xCDF5FE, 0x9AEBFF, 0x74DFFF, 0x9AEBFF, 0xCDF5FE, 0xFF8ABD]),
    bands("nonbinary", "Non-binary", &[0xFCF434, 0xFFFFFF, 0x9C59D1, 0x2C2C2C]),
    bands("genderfluid", "Genderfluid", &[0xFF76A4, 0xFFFFFF, 0xC011D7, 0x000000, 0x2F3CBE]),
    bands("agender", "Agender", &[0x000000, 0xBCC4C7, 0xFFFFFF, 0xB7F684, 0xFFFFFF, 0xBCC4C7, 0x000000]),
    bands("bigender", "Bigender", &[0xC479A2, 0xEDA5CD, 0xD6C7E8, 0xFFFFFF, 0xD6C7E8, 0x9AC7E8, 0x6D82D1]),
    bands("demigirl", "Demigirl", &[0x7F7F7F, 0xC4C4C4, 0xFDADC8, 0xFFFFFF, 0xFDADC8, 0xC4C4C4, 0x7F7F7F]),
    bands("demiboy", "Demiboy", &[0x7F7F7F, 0xC4C4C4, 0x9DD7EA, 0xFFFFFF, 0x9DD7EA, 0xC4C4C4, 0x7F7F7F]),
    Badge { word: "intersex", name: "Intersex", art: Art::Ring(0xFFD800, 0x7902AA) },
    bands("femboy", "Femboy", &[0xD260A5, 0xE4AFCD, 0xFEFEFE, 0x57CEF8, 0xFEFEFE, 0xE4AFCD, 0xD260A5]),
];

const MORE: [Badge; 2] =
    [Badge { word: "furry", name: "Furry", art: Art::Paw }, Badge { word: "israel", name: "Israel", art: Art::Israel }];

const GROUPS: [(&str, &[Badge]); 3] = [("Pride", &PRIDE), ("Gender", &GENDER), ("More", &MORE)];

pub(super) fn find(word: &str) -> Option<&'static Badge> {
    GROUPS.iter().flat_map(|(_, all)| all.iter()).find(|b| b.word == word)
}

pub(super) fn chosen(card: &Card) -> impl Iterator<Item = &'static Badge> {
    card.chosen.iter().filter(|_| card.style.badges != Some(false)).filter_map(|w| find(w)).take(MOST)
}

pub(super) fn names(all: &[&Badge]) -> String {
    all.iter().map(|b| b.name).collect::<Vec<_>>().join(", ")
}

fn hex(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

fn slice(c: Pos2, r: f32, from: f32, to: f32) -> Vec<Pos2> {
    let (a, b) = (from.clamp(-1.0, 1.0).asin(), to.clamp(-1.0, 1.0).asin());
    let at = |i: i32| a + (b - a) * i as f32 / 12.0;
    let right = (0..=12).map(|i| c + Vec2::angled(at(i)) * r);
    let left = (0..=12).rev().map(|i| c + Vec2::angled(PI - at(i)) * r);
    let mut all: Vec<Pos2> = right.chain(left).collect();
    all.dedup_by(|x, y| x.distance(*y) < 0.01);
    if all.len() > 1 && all[0].distance(all[all.len() - 1]) < 0.01 {
        all.pop();
    }
    all
}

fn stripes(p: &egui::Painter, c: Pos2, r: f32, colours: &[u32]) {
    let Some((last, rest)) = colours.split_last() else { return };
    p.circle_filled(c, r, hex(*last));
    for (i, col) in rest.iter().enumerate().rev() {
        let to = (i + 1) as f32 / colours.len() as f32 * 2.0 - 1.0;
        p.add(egui::Shape::convex_polygon(slice(c, r, -1.0, to), hex(*col), Stroke::NONE));
    }
}

pub(super) fn pin(p: &egui::Painter, c: Pos2, r: f32, badge: &Badge) {
    match badge.art {
        Art::Bands(colours) => stripes(p, c, r, colours),
        Art::Corner(colours, corner) => {
            stripes(p, c, r, colours);
            let mut points: Vec<Pos2> = (0..=10).map(|i| c + Vec2::angled(PI * (0.72 + 0.56 * i as f32 / 10.0)) * r).collect();
            points.push(c + Vec2::new(r * 0.05, 0.0));
            p.add(egui::Shape::convex_polygon(points, hex(corner), Stroke::NONE));
        }
        Art::Ring(back, ring) => {
            p.circle_filled(c, r, hex(back));
            p.circle_stroke(c, r * 0.47, Stroke::new(r * 0.2, hex(ring)));
        }
        Art::Heart(colours) => {
            stripes(p, c, r, colours);
            themes::draw(p, Deco::Hearts, c, r * 0.95, 0.0, WHITE(), BG0());
        }
        Art::Paw => {
            p.circle_filled(c, r, hex(0x7B4BD1));
            themes::draw(p, Deco::Paws, c + Vec2::new(0.0, r * 0.06), r * 0.78, 0.0, hex(0xFFE3C2), BG0());
        }
        Art::Israel => {
            p.circle_filled(c, r, Color32::WHITE);
            let blue = hex(0x0038B8);
            for (from, to) in [(-0.82, -0.58), (0.58, 0.82)] {
                p.add(egui::Shape::convex_polygon(slice(c, r, from, to), blue, Stroke::NONE));
            }
            for up in [-1.0, 1.0] {
                let corner = |i: i32| c + Vec2::angled(up * PI / 2.0 + i as f32 * PI * 2.0 / 3.0) * r * 0.42;
                p.add(egui::Shape::closed_line((0..3).map(corner).collect(), Stroke::new((r * 0.09).max(0.9), blue)));
            }
        }
    }
    p.circle_stroke(c, r, Stroke::new(1.0, Color32::from_rgba_unmultiplied(128, 128, 128, 150)));
}

pub(super) fn beside(card: &Card, look: &Look) -> Vec<&'static Badge> {
    if look.badges { chosen(card).take(BESIDE).collect() } else { Vec::new() }
}

pub(super) fn room_for(all: &[&Badge], size: f32) -> f32 {
    if all.is_empty() { 0.0 } else { 5.0 + all.len() as f32 * (size + 2.0) }
}

pub(super) fn row_of(p: &egui::Painter, left: Pos2, all: &[&Badge], size: f32) {
    for (i, b) in all.iter().enumerate() {
        pin(p, left + Vec2::new(5.0 + size / 2.0 + i as f32 * (size + 2.0), 0.0), size / 2.0, b);
    }
}

fn chip(ui: &mut egui::Ui, badge: &Badge, on: bool, free: bool) -> bool {
    let col = if on || free { TEXT() } else { FAINT() };
    let g = ui.painter().layout_no_wrap(badge.name.into(), font_semi(12.5), col);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(g.size().x + 44.0, 32.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, on || free, on, badge.name));
    let p = ui.painter();
    let back = if on || (free && resp.hovered()) { BG3() } else { BG2() };
    p.rect_filled(rect, CornerRadius::same(16), back);
    if on || resp.has_focus() {
        theme::stroke_rect(p, rect, 16, Stroke::new(1.6, PINK()));
    }
    pin(p, Pos2::new(rect.left() + 17.0, rect.center().y), 10.5, badge);
    p.galley(Pos2::new(rect.left() + 34.0, rect.center().y - g.size().y / 2.0), g, col);
    let resp = if on || free { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp };
    resp.clicked() && (on || free)
}

pub(super) fn picker(ui: &mut egui::Ui, picked: &mut Vec<String>) {
    let free = picked.len() < MOST;
    for (title, all) in GROUPS {
        ui.label(RichText::new(title).font(font_bold(11.5)).color(DIM()));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(6.0);
            for b in all {
                let on = picked.iter().any(|w| w == b.word);
                if chip(ui, b, on, free) {
                    if on {
                        picked.retain(|w| w != b.word);
                    } else {
                        picked.push(b.word.into());
                    }
                }
            }
        });
        ui.add_space(4.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_badge_has_its_own_word_that_the_server_takes() {
        let all: Vec<&Badge> = GROUPS.iter().flat_map(|(_, all)| all.iter()).collect();
        let mut words: Vec<&str> = all.iter().map(|b| b.word).collect();
        for w in &words {
            assert!(w.len() <= 24 && w.bytes().all(|b| b.is_ascii_lowercase()), "{w}");
        }
        words.sort_unstable();
        words.dedup();
        assert_eq!(words.len(), all.len());
        for wanted in ["trans", "gay", "bi", "furry", "femboy", "israel"] {
            assert!(find(wanted).is_some(), "{wanted}");
        }
        for given in ["owner", "admin", "moderator", "mod", "staff", "first"] {
            assert!(find(given).is_none(), "nobody can pick {given} for themselves");
        }
    }

    #[test]
    fn only_known_badges_show_and_only_when_they_are_on() {
        let mut card = Card { chosen: ["trans", "owner", "made-up", "bi"].map(String::from).to_vec(), ..Default::default() };
        let words = |card: &Card| chosen(card).map(|b| b.word).collect::<Vec<_>>();
        assert_eq!(words(&card), ["trans", "bi"]);
        card.style.badges = Some(false);
        assert!(words(&card).is_empty());
    }

    #[test]
    fn slices_of_a_pin_stay_inside_it() {
        for (from, to) in [(-1.0, -0.6), (-1.0, 1.0), (-0.2, 0.2), (0.6, 1.0)] {
            let points = slice(Pos2::ZERO, 10.0, from, to);
            assert!(points.len() >= 12, "{from} {to}");
            for q in &points {
                assert!((q.to_vec2().length() - 10.0).abs() < 0.01 && q.y >= from * 10.0 - 0.01 && q.y <= to * 10.0 + 0.01);
            }
        }
    }
}

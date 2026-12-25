use eframe::egui::{Color32, CornerRadius, Painter, Pos2, Rect, Shape, Stroke, Vec2};
use std::f32::consts::TAU;

#[derive(Clone, Copy)]
pub enum Icon {
    Grid,
    Scissors,
    Gear,
    Terminal,
    Play,
    Pause,
    Speaker,
    Muted,
    Refresh,
    Share,
    Picture,
    Gamepad,
    Monitor,
    Record,
    People,
    Send,
    Pin,
    File,
    Plus,
    Heart,
    Liked,
    Talk,
    Bell,
    Split,
    Film,
    Hidden,
    Full,
    Small,
}

pub fn paint(p: &Painter, icon: Icon, c: Pos2, size: f32, col: Color32) {
    let s = size / 2.0;
    let w = (size / 9.0).max(1.4);
    let st = Stroke::new(w, col);
    match icon {
        Icon::Grid => {
            let g = s * 0.18;
            let q = s - g;
            for (dx, dy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let center = c + Vec2::new(dx * (q / 2.0 + g), dy * (q / 2.0 + g));
                p.rect_filled(Rect::from_center_size(center, Vec2::splat(q)), CornerRadius::same(2), col);
            }
        }
        Icon::Scissors => {
            let r = s * 0.32;
            let a = c + Vec2::new(-s * 0.55, -s * 0.45);
            let b = c + Vec2::new(-s * 0.55, s * 0.45);
            p.circle_stroke(a, r, st);
            p.circle_stroke(b, r, st);
            p.line_segment([a + Vec2::new(r * 0.8, r * 0.5), c + Vec2::new(s, s * 0.75)], st);
            p.line_segment([b + Vec2::new(r * 0.8, -r * 0.5), c + Vec2::new(s, -s * 0.75)], st);
        }
        Icon::Terminal => {
            p.rect_stroke(
                Rect::from_center_size(c, Vec2::new(size, size * 0.8)),
                CornerRadius::same(3),
                st,
                eframe::egui::StrokeKind::Inside,
            );
            let at = |x: f32, y: f32| c + Vec2::new(x * s, y * s);
            p.line_segment([at(-0.5, -0.25), at(-0.2, 0.)], st);
            p.line_segment([at(-0.2, 0.), at(-0.5, 0.25)], st);
            p.line_segment([at(0., 0.25), at(0.5, 0.25)], st);
        }
        Icon::Gear => {
            p.circle_stroke(c, s * 0.55, st);
            p.circle_filled(c, s * 0.2, col);
            for i in 0..8 {
                let ang = i as f32 / 8.0 * TAU;
                let d = Vec2::angled(ang);
                p.line_segment([c + d * s * 0.62, c + d * s * 0.95], Stroke::new(w * 1.4, col));
            }
        }
        Icon::Play => {
            let pts = vec![c + Vec2::new(-s * 0.55, -s * 0.8), c + Vec2::new(s * 0.85, 0.0), c + Vec2::new(-s * 0.55, s * 0.8)];
            p.add(Shape::convex_polygon(pts, col, Stroke::NONE));
        }
        Icon::Pause => {
            for dx in [-0.42, 0.42] {
                p.rect_filled(Rect::from_center_size(c + Vec2::new(dx * s, 0.0), Vec2::new(s * 0.42, s * 1.5)), CornerRadius::same(2), col);
            }
        }
        Icon::Speaker | Icon::Muted => {
            let body = vec![
                c + Vec2::new(-s * 0.9, -s * 0.3),
                c + Vec2::new(-s * 0.45, -s * 0.3),
                c + Vec2::new(s * 0.05, -s * 0.8),
                c + Vec2::new(s * 0.05, s * 0.8),
                c + Vec2::new(-s * 0.45, s * 0.3),
                c + Vec2::new(-s * 0.9, s * 0.3),
            ];
            p.add(Shape::convex_polygon(body, col, Stroke::NONE));
            if matches!(icon, Icon::Muted) {
                let o = c + Vec2::new(s * 0.6, 0.0);
                let d = s * 0.32;
                p.line_segment([o + Vec2::new(-d, -d), o + Vec2::new(d, d)], st);
                p.line_segment([o + Vec2::new(-d, d), o + Vec2::new(d, -d)], st);
            } else {
                for (r, a) in [(s * 0.45, 0.7), (s * 0.8, 0.8)] {
                    let pts: Vec<Pos2> = (0..=10)
                        .map(|i| {
                            let t = -a + 2.0 * a * i as f32 / 10.0;
                            c + Vec2::new(s * 0.1, 0.0) + Vec2::angled(t) * r
                        })
                        .collect();
                    p.add(Shape::line(pts, st));
                }
            }
        }
        Icon::Share => {
            let b = s * 0.78;
            let top = -s * 0.05;
            p.line_segment([c + Vec2::new(-b, top), c + Vec2::new(-b, b)], st);
            p.line_segment([c + Vec2::new(-b, b), c + Vec2::new(b, b)], st);
            p.line_segment([c + Vec2::new(b, b), c + Vec2::new(b, top)], st);
            let tip = c + Vec2::new(0.0, -s * 0.95);
            p.line_segment([c + Vec2::new(0.0, s * 0.4), tip], st);
            p.line_segment([tip + Vec2::new(-s * 0.42, s * 0.42), tip], st);
            p.line_segment([tip + Vec2::new(s * 0.42, s * 0.42), tip], st);
        }
        Icon::Picture => {
            let r = Rect::from_center_size(c, Vec2::new(s * 1.9, s * 1.5));
            p.rect_stroke(r, CornerRadius::same(2), st, eframe::egui::StrokeKind::Middle);
            p.circle_filled(r.left_top() + Vec2::new(s * 0.55, s * 0.5), s * 0.2, col);
            let base = r.bottom() - w * 0.5;
            p.line_segment([Pos2::new(r.left() + w, base - s * 0.1), Pos2::new(r.left() + s * 0.65, r.center().y - s * 0.05)], st);
            p.line_segment([Pos2::new(r.left() + s * 0.65, r.center().y - s * 0.05), Pos2::new(r.left() + s * 1.05, base - s * 0.35)], st);
            p.line_segment([Pos2::new(r.left() + s * 0.95, base - s * 0.25), Pos2::new(r.left() + s * 1.35, r.center().y - s * 0.25)], st);
            p.line_segment([Pos2::new(r.left() + s * 1.35, r.center().y - s * 0.25), Pos2::new(r.right() - w, base - s * 0.15)], st);
        }
        Icon::Split => {
            let r = Rect::from_center_size(c, Vec2::new(s * 1.9, s * 1.5));
            p.rect_stroke(r, CornerRadius::same(2), st, eframe::egui::StrokeKind::Middle);
            p.line_segment([r.center_top(), r.center_bottom()], st);
            p.line_segment([r.center(), r.right_center()], st);
        }
        Icon::Film => {
            let r = Rect::from_center_size(c, Vec2::new(s * 1.9, s * 1.5));
            p.rect_stroke(r, CornerRadius::same(2), st, eframe::egui::StrokeKind::Middle);
            for x in [r.left() + s * 0.45, r.right() - s * 0.45] {
                p.line_segment([Pos2::new(x, r.top()), Pos2::new(x, r.bottom())], st);
            }
            for x in [r.left(), r.right() - s * 0.45] {
                p.line_segment([Pos2::new(x, r.center().y), Pos2::new(x + s * 0.45, r.center().y)], st);
            }
        }
        Icon::Gamepad => {
            let body = Rect::from_center_size(c, Vec2::new(s * 2.0, s * 1.3));
            p.rect_stroke(body, CornerRadius::same((s * 0.6) as u8), st, eframe::egui::StrokeKind::Middle);
            let pad = c + Vec2::new(-s * 0.45, 0.0);
            p.line_segment([pad + Vec2::new(-s * 0.26, 0.0), pad + Vec2::new(s * 0.26, 0.0)], st);
            p.line_segment([pad + Vec2::new(0.0, -s * 0.26), pad + Vec2::new(0.0, s * 0.26)], st);
            p.circle_filled(c + Vec2::new(s * 0.32, s * 0.18), s * 0.14, col);
            p.circle_filled(c + Vec2::new(s * 0.62, -s * 0.14), s * 0.14, col);
        }
        Icon::Monitor => {
            let screen = Rect::from_center_size(c - Vec2::new(0.0, s * 0.2), Vec2::new(s * 2.0, s * 1.3));
            p.rect_stroke(screen, CornerRadius::same(2), st, eframe::egui::StrokeKind::Middle);
            p.line_segment([c + Vec2::new(0.0, s * 0.45), c + Vec2::new(0.0, s * 0.85)], st);
            p.line_segment([c + Vec2::new(-s * 0.45, s * 0.85), c + Vec2::new(s * 0.45, s * 0.85)], st);
        }
        Icon::People => {
            let head = |x: f32, k: f32| {
                let at = c + Vec2::new(x * s, 0.0);
                p.circle_filled(at + Vec2::new(0.0, -s * 0.42 * k), s * 0.36 * k, col);
                let body: Vec<Pos2> = (0..=12)
                    .map(|i| {
                        at + Vec2::new(0.0, s * 0.72)
                            + Vec2::angled(-TAU / 2.0 * (1.0 - i as f32 / 12.0)) * Vec2::new(s * 0.62 * k, s * 0.66 * k)
                    })
                    .collect();
                p.add(Shape::convex_polygon(body, col, Stroke::NONE));
            };
            head(0.5, 0.78);
            head(-0.28, 1.0);
        }
        Icon::Hidden => {
            let lid = |k: f32| (-5..=5).map(|i| i as f32 / 5.0).map(|x| c + Vec2::new(x * s * 0.95, k * s * 0.6 * (1.0 - x * x))).collect();
            p.add(Shape::line(lid(-1.0), st));
            p.add(Shape::line(lid(1.0), st));
            p.circle_filled(c, s * 0.24, col);
            p.line_segment([c + Vec2::new(-s * 0.7, s * 0.8), c + Vec2::new(s * 0.7, -s * 0.8)], st);
        }
        Icon::Send => {
            let at = |x: f32, y: f32| c + Vec2::new(x * s, y * s);
            p.add(Shape::convex_polygon(vec![at(-0.85, -0.8), at(0.95, 0.0), at(-0.5, -0.08)], col, Stroke::NONE));
            p.add(Shape::convex_polygon(vec![at(-0.5, 0.08), at(0.95, 0.0), at(-0.85, 0.8)], col, Stroke::NONE));
        }
        Icon::Pin => {
            let at = |x: f32, y: f32| c + Vec2::new(x * s, y * s);
            p.rect_filled(Rect::from_two_pos(at(-0.3, -0.9), at(0.3, 0.1)), CornerRadius::same(2), col);
            p.line_segment([at(-0.6, 0.15), at(0.6, 0.15)], Stroke::new(w * 1.3, col));
            p.line_segment([at(0.0, 0.15), at(0.0, 0.95)], st);
        }
        Icon::File => {
            let r = Rect::from_center_size(c, Vec2::new(size * 0.74, size * 0.94));
            p.rect_stroke(r, CornerRadius::same(2), st, eframe::egui::StrokeKind::Inside);
            for y in [-0.4, 0.0, 0.4] {
                p.line_segment([c + Vec2::new(-s * 0.38, y * s), c + Vec2::new(s * 0.38, y * s)], st);
            }
        }
        Icon::Plus => {
            p.line_segment([c - Vec2::new(s * 0.75, 0.0), c + Vec2::new(s * 0.75, 0.0)], Stroke::new(w * 1.3, col));
            p.line_segment([c - Vec2::new(0.0, s * 0.75), c + Vec2::new(0.0, s * 0.75)], Stroke::new(w * 1.3, col));
        }
        Icon::Heart | Icon::Liked => {
            let at = |i: usize| {
                let t = i as f32 / 40.0 * TAU;
                let (x, y) = (16.0 * t.sin().powi(3), 13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos());
                c + Vec2::new(x, -y - 1.5) * (s / 17.0)
            };
            let edge: Vec<Pos2> = (0..=40).map(at).collect();
            if matches!(icon, Icon::Liked) {
                let mut mesh = eframe::egui::Mesh::default();
                mesh.colored_vertex(c, col);
                edge.iter().for_each(|e| mesh.colored_vertex(*e, col));
                (1..=40).for_each(|i| mesh.add_triangle(0, i, i + 1));
                p.add(Shape::mesh(mesh));
            }
            for half in [&edge[..=20], &edge[20..]] {
                p.add(Shape::line(half.to_vec(), st));
            }
        }
        Icon::Talk => {
            let r = Rect::from_center_size(c - Vec2::new(0.0, s * 0.18), Vec2::new(s * 1.9, s * 1.35));
            p.rect_stroke(r, CornerRadius::same((s * 0.45) as u8), st, eframe::egui::StrokeKind::Middle);
            let tail = vec![
                r.left_bottom() + Vec2::new(s * 0.4, 0.0),
                r.left_bottom() + Vec2::new(s * 0.45, s * 0.55),
                r.left_bottom() + Vec2::new(s * 0.95, 0.0),
            ];
            p.add(Shape::convex_polygon(tail, col, Stroke::NONE));
        }
        Icon::Bell => {
            let at = |x: f32, y: f32| c + Vec2::new(x * s, y * s);
            let mut dome: Vec<Pos2> =
                (0..=12).map(|i| at(0.0, -0.18) + Vec2::angled(-TAU / 2.0 * (1.0 - i as f32 / 12.0)) * s * 0.58).collect();
            dome.extend([at(0.62, 0.3), at(0.85, 0.52), at(-0.85, 0.52), at(-0.62, 0.3)]);
            p.add(Shape::closed_line(dome, st));
            p.line_segment([at(0.0, -0.95), at(0.0, -0.75)], st);
            p.add(Shape::line((0..=8).map(|i| at(0.0, 0.62) + Vec2::angled(i as f32 / 8.0 * TAU / 2.0) * s * 0.28).collect(), st));
        }
        Icon::Full | Icon::Small => {
            let (corner, arm) = if matches!(icon, Icon::Full) { (0.85, -0.55) } else { (0.25, 0.55) };
            for (dx, dy) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                let at = c + Vec2::new(dx, dy) * s * corner;
                p.add(Shape::line(vec![at + Vec2::new(dx * arm * s, 0.0), at, at + Vec2::new(0.0, dy * arm * s)], st));
            }
        }
        Icon::Record => {
            p.circle_stroke(c, s * 0.9, st);
            p.circle_filled(c, s * 0.48, col);
        }
        Icon::Refresh => {
            let r = s * 0.7;
            let pts: Vec<Pos2> = (0..=24).map(|i| c + Vec2::angled(-0.3 + i as f32 / 24.0 * TAU * 0.8) * r).collect();
            let end = *pts.last().unwrap();
            p.add(Shape::line(pts, st));
            let tip = end;
            p.add(Shape::convex_polygon(
                vec![tip + Vec2::new(-s * 0.35, -s * 0.05), tip + Vec2::new(s * 0.3, -s * 0.15), tip + Vec2::new(0.0, s * 0.4)],
                col,
                Stroke::NONE,
            ));
        }
    }
}

pub fn button(ui: &mut eframe::egui::Ui, icon: Icon, name: &str, size: f32, fg: Color32, bg: Color32) -> eframe::egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), eframe::egui::Sense::click());
    let fill = if resp.hovered() { crate::theme::BG3() } else { bg };
    ui.painter().rect_filled(rect, crate::theme::corner(crate::theme::R_SM), fill);
    paint(ui.painter(), icon, rect.center(), size * 0.5, if resp.hovered() { crate::theme::WHITE() } else { fg });
    crate::theme::named(&resp, name);
    resp.on_hover_text(name)
}

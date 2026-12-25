use super::colour::{self, number, turn};
use super::sheet::parts;
use eframe::egui::{Color32, ColorImage, Pos2, Vec2};

const LONG: usize = 512;
const WIDE: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Shape {
    Line(Vec2),
    Round { at: Pos2, size: Vec2 },
    Circle { at: Pos2, from: f32 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Fade {
    shape: Shape,
    stops: Vec<(f32, Color32)>,
    again: bool,
}

fn share(word: &str) -> Option<f32> {
    match word.strip_suffix('%') {
        Some(p) => Some(number(p)? / 100.0),
        None if word == "0" || word == "0px" => Some(0.0),
        None => None,
    }
}

fn place(words: &[&str]) -> Pos2 {
    let mut at = Pos2::new(0.5, 0.5);
    let mut across = true;
    for w in words {
        match *w {
            "left" => at.x = 0.0,
            "right" => at.x = 1.0,
            "top" => at.y = 0.0,
            "bottom" => at.y = 1.0,
            w => {
                if let Some(v) = share(w) {
                    *(if across { &mut at.x } else { &mut at.y }) = v.clamp(-2.0, 3.0);
                }
            }
        }
        across = false;
    }
    at
}

fn line(words: &[&str]) -> Option<Shape> {
    if words.first() == Some(&"to") {
        let to = place(&words[1..]) - Pos2::new(0.5, 0.5);
        return (words.len() > 1 && to != Vec2::ZERO).then_some(Shape::Line(to * 2.0));
    }
    let [word] = words else { return None };
    let angle = turn(word).filter(|_| *word == "0" || word.ends_with(['d', 'g', 'n']))? * std::f32::consts::TAU;
    let tidy = |v: f32| if v.abs() < 1e-4 { 0.0 } else { v };
    Some(Shape::Line(Vec2::new(tidy(angle.sin()), tidy(-angle.cos()))))
}

fn round(words: &[&str]) -> Option<Shape> {
    let cut = words.iter().position(|w| *w == "at").unwrap_or(words.len());
    let (how, at) = (&words[..cut], place(words.get(cut + 1..).unwrap_or_default()));
    let (mut size, mut least, mut corner, mut found) = (Vec::new(), false, true, cut < words.len());
    for w in how {
        match *w {
            "circle" | "ellipse" | "farthest-corner" => {}
            "closest-side" => (least, corner) = (true, false),
            "closest-corner" => least = true,
            "farthest-side" => corner = false,
            w if share(w).is_some() || w.ends_with("px") => size.extend(share(w)),
            _ => return None,
        }
        found = true;
    }
    if !found {
        return None;
    }
    let far = |v: f32| if least { v.min(1.0 - v).abs() } else { v.max(1.0 - v) };
    let grow = if corner { std::f32::consts::SQRT_2 } else { 1.0 };
    let size = match size[..] {
        [x, y, ..] => Vec2::new(x, y),
        [x] => Vec2::splat(x),
        [] => Vec2::new(far(at.x), far(at.y)) * grow,
    };
    Some(Shape::Round { at, size: size.max(Vec2::splat(0.005)) })
}

fn circle(words: &[&str]) -> Option<Shape> {
    let cut = words.iter().position(|w| *w == "at").unwrap_or(words.len());
    let from = match words[..cut] {
        ["from", a] => turn(a)?,
        [] if cut < words.len() => 0.0,
        _ => return None,
    };
    Some(Shape::Circle { at: place(words.get(cut + 1..).unwrap_or_default()), from })
}

fn stops(all: &[&str], around: bool) -> Option<Vec<(f32, Color32)>> {
    let spot = |w: &str| share(w).or(if around { turn(w) } else { None });
    let mut found: Vec<(Option<f32>, Option<Color32>)> = Vec::new();
    for one in all.iter().take(64) {
        let words = parts(one, char::is_whitespace);
        let spots: Option<Vec<f32>> = words.iter().filter(|w| colour::read(w).is_none()).map(|w| spot(w)).collect();
        let spots = spots?;
        let mut colours = words.iter().filter_map(|w| colour::read(w));
        match (colours.next(), &spots[..]) {
            (Some(c), []) => found.push((None, Some(c))),
            (Some(c), [at]) => found.push((Some(*at), Some(c))),
            (Some(c), [from, to]) => found.extend([(Some(*from), Some(c)), (Some(*to), Some(c))]),
            (None, [at]) => found.push((Some(*at), None)),
            _ => return None,
        }
        if colours.next().is_some() {
            return None;
        }
    }
    if found.iter().filter(|(_, c)| c.is_some()).count() < 2 || found.first()?.1.is_none() || found.last()?.1.is_none() {
        return None;
    }
    let last = found.len() - 1;
    found[0].0.get_or_insert(0.0);
    found[last].0.get_or_insert(1.0);
    let mut most = f32::MIN;
    for (at, _) in &mut found {
        if let Some(v) = at {
            *v = v.max(most);
            most = *v;
        }
    }
    let mut out: Vec<(f32, Color32)> = Vec::new();
    for i in 0..found.len() {
        let at = found[i].0.unwrap_or_else(|| {
            let (before, from) = (0..i).rev().find_map(|n| Some((n, found[n].0?))).unwrap_or((0, 0.0));
            let (after, to) = (i..found.len()).find_map(|n| Some((n, found[n].0?))).unwrap_or((last, 1.0));
            from + (to - from) * (i - before) as f32 / (after - before) as f32
        });
        let colour = found[i].1.or_else(|| Some(found[i - 1].1?.lerp_to_gamma(found.get(i + 1)?.1?, 0.5)))?;
        out.push((at, colour));
    }
    Some(out)
}

impl Fade {
    pub fn read(words: &str) -> Option<Fade> {
        let words = words.trim().to_ascii_lowercase();
        let (again, words) = words.strip_prefix("repeating-").map_or((false, words.as_str()), |w| (true, w));
        let (name, inner) = words.strip_suffix(')')?.split_once('(')?;
        let mut all = parts(inner, |c| c == ',');
        let mut first = parts(all.first()?, char::is_whitespace);
        if let Some(at) = first.iter().position(|w| *w == "in") {
            first.drain(at..(at + 2).min(first.len()));
        }
        let (shape, usual) = match name {
            "linear-gradient" => (line(&first), Shape::Line(Vec2::DOWN)),
            "radial-gradient" => (round(&first), round(&["ellipse"])?),
            "conic-gradient" => (circle(&first), Shape::Circle { at: Pos2::new(0.5, 0.5), from: 0.0 }),
            _ => return None,
        };
        if shape.is_some() || first.is_empty() {
            all.remove(0);
        }
        Some(Fade { shape: shape.unwrap_or(usual), stops: stops(&all, name.starts_with("conic"))?, again })
    }

    pub fn at(&self, mut t: f32) -> Color32 {
        let (first, last) = (self.stops[0], self.stops[self.stops.len() - 1]);
        if self.again && last.0 > first.0 {
            t = first.0 + (t - first.0).rem_euclid(last.0 - first.0);
        }
        if t < first.0 {
            return first.1;
        }
        let next = self.stops.partition_point(|(at, _)| *at <= t);
        let Some((to, b)) = self.stops.get(next) else { return last.1 };
        let (from, a) = self.stops[next - 1];
        a.lerp_to_gamma(*b, ((t - from) / (to - from)).clamp(0.0, 1.0))
    }

    fn spot(&self, x: f32, y: f32) -> f32 {
        let p = Pos2::new(x, y);
        match self.shape {
            Shape::Line(d) => 0.5 + (p - Pos2::new(0.5, 0.5)).dot(d) / (d.x.abs() + d.y.abs()).max(0.001),
            Shape::Round { at, size } => ((p - at) / size).length(),
            Shape::Circle { at, from } => {
                let d = p - at;
                (d.x.atan2(-d.y) / std::f32::consts::TAU - from).rem_euclid(1.0)
            }
        }
    }

    pub fn picture(&self) -> ColorImage {
        let [w, h] = match self.shape {
            Shape::Line(d) if d.y == 0.0 => [LONG, 1],
            Shape::Line(d) if d.x == 0.0 => [1, LONG],
            _ => [WIDE, WIDE],
        };
        let part = |i: usize, n: usize| (i as f32 + 0.5) / n as f32;
        let dots = (0..h).flat_map(|y| (0..w).map(move |x| (part(x, w), part(y, h)))).map(|(x, y)| self.at(self.spot(x, y))).collect();
        ColorImage::new([w, h], dots)
    }

    pub fn middle(&self) -> Color32 {
        let mut sum = [0u32; 4];
        for i in 0..64 {
            let c = self.at(self.spot((i % 8) as f32 / 7.0, (i / 8) as f32 / 7.0));
            for (s, v) in sum.iter_mut().zip(c.to_array()) {
                *s += u32::from(v);
            }
        }
        let [r, g, b, a] = sum.map(|v| (v / 64) as u8);
        Color32::from_rgba_premultiplied(r, g, b, a)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Color32 = Color32::from_rgb(255, 0, 0);
    const BLUE: Color32 = Color32::from_rgb(0, 0, 255);

    fn corners(words: &str) -> [Color32; 4] {
        let p = Fade::read(words).unwrap().picture();
        let ([w, h], p) = (p.resolution(), p.pixels());
        [p[0], p[w - 1], p[w * (h - 1)], p[w * h - 1]]
    }

    fn near(a: Color32, b: Color32) -> bool {
        a.to_array().iter().zip(b.to_array()).all(|(x, y)| x.abs_diff(y) <= 6)
    }

    #[test]
    fn gradients_go_where_they_should() {
        for (words, want) in [
            ("linear-gradient(red, blue)", [RED, RED, BLUE, BLUE]),
            ("linear-gradient(to right, red, blue)", [RED, BLUE, RED, BLUE]),
            ("linear-gradient(90deg, red, blue)", [RED, BLUE, RED, BLUE]),
            ("linear-gradient(0.75turn, red, blue)", [BLUE, RED, BLUE, RED]),
            ("LINEAR-GRADIENT(0deg, #F00 0%, #00F 100%)", [BLUE, BLUE, RED, RED]),
        ] {
            let got = corners(words);
            assert!(got.iter().zip(want).all(|(a, b)| near(*a, b)), "{words}: {got:?}");
        }
        let slant = corners("linear-gradient(to bottom right, red, blue)");
        assert!(near(slant[0], RED) && near(slant[3], BLUE) && near(slant[1], slant[2]));
        assert_eq!(Fade::read("linear-gradient(135deg, red, blue)"), Fade::read("linear-gradient(135deg in oklab, red, blue)"));
    }

    #[test]
    fn round_gradients_start_in_the_middle() {
        let f = Fade::read("radial-gradient(red, blue)").unwrap();
        assert!(near(f.at(f.spot(0.5, 0.5)), RED) && near(f.at(f.spot(0.0, 0.0)), BLUE));
        let f = Fade::read("radial-gradient(circle at top left, red 0%, blue 50%)").unwrap();
        assert!(near(f.at(f.spot(0.0, 0.0)), RED) && near(f.at(f.spot(1.0, 1.0)), BLUE));
        let f = Fade::read("radial-gradient(60% 40% at 50% 0%, red, transparent 70%)").unwrap();
        assert!(near(f.at(f.spot(0.5, 0.0)), RED) && f.at(f.spot(0.5, 1.0)).a() == 0);
        let f = Fade::read("conic-gradient(from 90deg at 50% 50%, red, blue)").unwrap();
        assert!(near(f.at(f.spot(1.0, 0.501)), RED) && near(f.at(f.spot(1.0, 0.499)), BLUE));
    }

    #[test]
    fn stops_can_be_left_out_doubled_or_repeated() {
        let f = Fade::read("linear-gradient(90deg, red, lime, blue)").unwrap();
        assert_eq!(f.stops.iter().map(|s| s.0).collect::<Vec<_>>(), [0.0, 0.5, 1.0]);
        let hard = Fade::read("linear-gradient(90deg, red 0 50%, blue 50% 100%)").unwrap();
        assert_eq!((hard.at(0.49), hard.at(0.51)), (RED, BLUE));
        let back = Fade::read("linear-gradient(red 60%, blue 20%)").unwrap();
        assert_eq!((back.at(0.59), back.at(0.61)), (RED, BLUE));
        let hint = Fade::read("linear-gradient(red, 20%, blue)").unwrap();
        assert!(hint.at(0.5).b() > 150);
        let again = Fade::read("repeating-linear-gradient(90deg, red 0%, blue 10%)").unwrap();
        assert!(near(again.at(0.301), RED) && near(again.at(0.299), BLUE));
        assert!(near(Fade::read("linear-gradient(red, blue)").unwrap().middle(), Color32::from_rgb(127, 0, 127)));
    }

    #[test]
    fn odd_gradients_are_turned_down() {
        for bad in [
            "",
            "linear-gradient()",
            "linear-gradient(red)",
            "linear-gradient(red, nope)",
            "linear-gradient(90deg, red 10px, blue 20px)",
            "radial-gradient(banana, red, blue)",
            "conic-gradient(from here, red, blue)",
            "linear-gradient(red blue, red)",
            "gradient(red, blue)",
            "linear-gradient(20%, red, blue)",
            "linear-gradient(red, blue",
            "element(#x)",
        ] {
            assert_eq!(Fade::read(bad), None, "{bad}");
        }
        for odd in [
            "radial-gradient(0% 0% at 900% -900%, red, blue)",
            "conic-gradient(red 0deg, blue 0deg)",
            "repeating-linear-gradient(red 50%, blue 50%)",
        ] {
            assert_eq!(Fade::read(odd).unwrap().picture().pixels().len(), if odd.contains("linear") { LONG } else { WIDE * WIDE });
        }
    }
}

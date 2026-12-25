use super::sheet::parts;
use eframe::egui::Color32;

const NAMES: &[(&str, u32)] = &[
    ("aliceblue", 0xF0F8FF),
    ("antiquewhite", 0xFAEBD7),
    ("aqua", 0x00FFFF),
    ("aquamarine", 0x7FFFD4),
    ("azure", 0xF0FFFF),
    ("beige", 0xF5F5DC),
    ("bisque", 0xFFE4C4),
    ("black", 0x000000),
    ("blanchedalmond", 0xFFEBCD),
    ("blue", 0x0000FF),
    ("blueviolet", 0x8A2BE2),
    ("brown", 0xA52A2A),
    ("burlywood", 0xDEB887),
    ("cadetblue", 0x5F9EA0),
    ("chartreuse", 0x7FFF00),
    ("chocolate", 0xD2691E),
    ("coral", 0xFF7F50),
    ("cornflowerblue", 0x6495ED),
    ("cornsilk", 0xFFF8DC),
    ("crimson", 0xDC143C),
    ("cyan", 0x00FFFF),
    ("darkblue", 0x00008B),
    ("darkcyan", 0x008B8B),
    ("darkgoldenrod", 0xB8860B),
    ("darkgray", 0xA9A9A9),
    ("darkgreen", 0x006400),
    ("darkgrey", 0xA9A9A9),
    ("darkkhaki", 0xBDB76B),
    ("darkmagenta", 0x8B008B),
    ("darkolivegreen", 0x556B2F),
    ("darkorange", 0xFF8C00),
    ("darkorchid", 0x9932CC),
    ("darkred", 0x8B0000),
    ("darksalmon", 0xE9967A),
    ("darkseagreen", 0x8FBC8F),
    ("darkslateblue", 0x483D8B),
    ("darkslategray", 0x2F4F4F),
    ("darkslategrey", 0x2F4F4F),
    ("darkturquoise", 0x00CED1),
    ("darkviolet", 0x9400D3),
    ("deeppink", 0xFF1493),
    ("deepskyblue", 0x00BFFF),
    ("dimgray", 0x696969),
    ("dimgrey", 0x696969),
    ("dodgerblue", 0x1E90FF),
    ("firebrick", 0xB22222),
    ("floralwhite", 0xFFFAF0),
    ("forestgreen", 0x228B22),
    ("fuchsia", 0xFF00FF),
    ("gainsboro", 0xDCDCDC),
    ("ghostwhite", 0xF8F8FF),
    ("gold", 0xFFD700),
    ("goldenrod", 0xDAA520),
    ("gray", 0x808080),
    ("green", 0x008000),
    ("greenyellow", 0xADFF2F),
    ("grey", 0x808080),
    ("honeydew", 0xF0FFF0),
    ("hotpink", 0xFF69B4),
    ("indianred", 0xCD5C5C),
    ("indigo", 0x4B0082),
    ("ivory", 0xFFFFF0),
    ("khaki", 0xF0E68C),
    ("lavender", 0xE6E6FA),
    ("lavenderblush", 0xFFF0F5),
    ("lawngreen", 0x7CFC00),
    ("lemonchiffon", 0xFFFACD),
    ("lightblue", 0xADD8E6),
    ("lightcoral", 0xF08080),
    ("lightcyan", 0xE0FFFF),
    ("lightgoldenrodyellow", 0xFAFAD2),
    ("lightgray", 0xD3D3D3),
    ("lightgreen", 0x90EE90),
    ("lightgrey", 0xD3D3D3),
    ("lightpink", 0xFFB6C1),
    ("lightsalmon", 0xFFA07A),
    ("lightseagreen", 0x20B2AA),
    ("lightskyblue", 0x87CEFA),
    ("lightslategray", 0x778899),
    ("lightslategrey", 0x778899),
    ("lightsteelblue", 0xB0C4DE),
    ("lightyellow", 0xFFFFE0),
    ("lime", 0x00FF00),
    ("limegreen", 0x32CD32),
    ("linen", 0xFAF0E6),
    ("magenta", 0xFF00FF),
    ("maroon", 0x800000),
    ("mediumaquamarine", 0x66CDAA),
    ("mediumblue", 0x0000CD),
    ("mediumorchid", 0xBA55D3),
    ("mediumpurple", 0x9370DB),
    ("mediumseagreen", 0x3CB371),
    ("mediumslateblue", 0x7B68EE),
    ("mediumspringgreen", 0x00FA9A),
    ("mediumturquoise", 0x48D1CC),
    ("mediumvioletred", 0xC71585),
    ("midnightblue", 0x191970),
    ("mintcream", 0xF5FFFA),
    ("mistyrose", 0xFFE4E1),
    ("moccasin", 0xFFE4B5),
    ("navajowhite", 0xFFDEAD),
    ("navy", 0x000080),
    ("oldlace", 0xFDF5E6),
    ("olive", 0x808000),
    ("olivedrab", 0x6B8E23),
    ("orange", 0xFFA500),
    ("orangered", 0xFF4500),
    ("orchid", 0xDA70D6),
    ("palegoldenrod", 0xEEE8AA),
    ("palegreen", 0x98FB98),
    ("paleturquoise", 0xAFEEEE),
    ("palevioletred", 0xDB7093),
    ("papayawhip", 0xFFEFD5),
    ("peachpuff", 0xFFDAB9),
    ("peru", 0xCD853F),
    ("pink", 0xFFC0CB),
    ("plum", 0xDDA0DD),
    ("powderblue", 0xB0E0E6),
    ("purple", 0x800080),
    ("rebeccapurple", 0x663399),
    ("red", 0xFF0000),
    ("rosybrown", 0xBC8F8F),
    ("royalblue", 0x4169E1),
    ("saddlebrown", 0x8B4513),
    ("salmon", 0xFA8072),
    ("sandybrown", 0xF4A460),
    ("seagreen", 0x2E8B57),
    ("seashell", 0xFFF5EE),
    ("sienna", 0xA0522D),
    ("silver", 0xC0C0C0),
    ("skyblue", 0x87CEEB),
    ("slateblue", 0x6A5ACD),
    ("slategray", 0x708090),
    ("slategrey", 0x708090),
    ("snow", 0xFFFAFA),
    ("springgreen", 0x00FF7F),
    ("steelblue", 0x4682B4),
    ("tan", 0xD2B48C),
    ("teal", 0x008080),
    ("thistle", 0xD8BFD8),
    ("tomato", 0xFF6347),
    ("turquoise", 0x40E0D0),
    ("violet", 0xEE82EE),
    ("wheat", 0xF5DEB3),
    ("white", 0xFFFFFF),
    ("whitesmoke", 0xF5F5F5),
    ("yellow", 0xFFFF00),
    ("yellowgreen", 0x9ACD32),
];

fn rgba(r: f32, g: f32, b: f32, a: f32) -> Color32 {
    let part = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgba_unmultiplied(part(r), part(g), part(b), part(a))
}

fn hex(digits: &str) -> Option<Color32> {
    if !digits.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let v = u32::from_str_radix(digits, 16).ok()?;
    let twice = |n: u32| ((v >> n & 0xF) * 17) as u8;
    let byte = |n: u32| (v >> n) as u8;
    Some(match digits.len() {
        3 => Color32::from_rgb(twice(8), twice(4), twice(0)),
        4 => Color32::from_rgba_unmultiplied(twice(12), twice(8), twice(4), twice(0)),
        6 => Color32::from_rgb(byte(16), byte(8), byte(0)),
        8 => Color32::from_rgba_unmultiplied(byte(24), byte(16), byte(8), byte(0)),
        _ => return None,
    })
}

pub fn number(word: &str) -> Option<f32> {
    word.parse::<f32>().ok().filter(|v| v.is_finite())
}

fn share(word: &str, whole: f32) -> Option<f32> {
    match word.strip_suffix('%') {
        Some(p) => Some(number(p)? / 100.0),
        None if word == "none" => Some(0.0),
        None => Some(number(word)? / whole),
    }
}

pub fn turn(word: &str) -> Option<f32> {
    for (unit, full) in [("grad", 400.0), ("deg", 360.0), ("rad", std::f32::consts::TAU), ("turn", 1.0)] {
        if let Some(n) = word.strip_suffix(unit) {
            return Some(number(n)? / full);
        }
    }
    if word == "none" { Some(0.0) } else { Some(number(word)? / 360.0) }
}

fn hsl(h: f32, s: f32, l: f32, a: f32) -> Color32 {
    let (h, s, l) = (h.rem_euclid(1.0) * 12.0, s.clamp(0.0, 1.0), l.clamp(0.0, 1.0));
    let part = |n: f32| {
        let k = (n + h) % 12.0;
        l - s * l.min(1.0 - l) * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
    };
    rgba(part(0.0), part(8.0), part(4.0), a)
}

pub fn hsv([h, s, v]: [f32; 3]) -> Color32 {
    let part = |n: f32| {
        let k = (n + h.rem_euclid(1.0) * 6.0) % 6.0;
        v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)
    };
    rgba(part(5.0), part(3.0), part(1.0), 1.0)
}

pub fn to_hsv(c: Color32) -> [f32; 3] {
    let [r, g, b, _] = c.to_srgba_unmultiplied().map(|v| f32::from(v) / 255.0);
    let (most, least) = (r.max(g).max(b), r.min(g).min(b));
    let wide = most - least;
    let turn = if wide <= 0.0 {
        0.0
    } else if most == r {
        (g - b) / wide
    } else if most == g {
        (b - r) / wide + 2.0
    } else {
        (r - g) / wide + 4.0
    };
    [(turn / 6.0).rem_euclid(1.0), if most > 0.0 { wide / most } else { 0.0 }, most]
}

pub fn alike(a: Color32, b: Color32) -> bool {
    a.to_array().iter().zip(b.to_array()).all(|(a, b)| a.abs_diff(b) <= 2)
}

pub fn typed(words: &str) -> Option<Color32> {
    let words = words.trim().trim_end_matches(';').trim_end();
    read(words).or_else(|| read(&format!("#{words}")))
}

fn oklab(l: f32, a: f32, b: f32, alpha: f32) -> Color32 {
    let cube = |v: f32| v * v * v;
    let x = cube(l + 0.396_337_78 * a + 0.215_803_76 * b);
    let y = cube(l - 0.105_561_346 * a - 0.063_854_17 * b);
    let z = cube(l - 0.089_484_18 * a - 1.291_485_5 * b);
    let gamma = |v: f32| if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
    rgba(
        gamma(4.076_741_7 * x - 3.307_711_6 * y + 0.230_969_94 * z),
        gamma(-1.268_438 * x + 2.609_757_4 * y - 0.341_319_4 * z),
        gamma(-0.004_196_086_3 * x - 0.703_418_6 * y + 1.707_614_7 * z),
        alpha,
    )
}

fn mixed(inner: &str) -> Option<Color32> {
    let all = parts(inner, |c| c == ',');
    let [how, one, two] = all[..] else { return None };
    if !how.starts_with("in ") {
        return None;
    }
    let side = |words: &str| {
        let words = parts(words, char::is_whitespace);
        let share = words.iter().find_map(|w| w.strip_suffix('%')).map(number);
        let colour = words.iter().find(|w| !w.ends_with('%') || w.contains('('))?;
        Some((
            read(colour)?,
            match share {
                Some(n) => Some(n?.clamp(0.0, 100.0)),
                None => None,
            },
        ))
    };
    let ((a, m), (b, n)) = (side(one)?, side(two)?);
    let (m, n) = match (m, n) {
        (None, None) => (50.0, 50.0),
        (Some(m), None) => (m, 100.0 - m),
        (None, Some(n)) => (100.0 - n, n),
        (Some(m), Some(n)) => (m, n),
    };
    let (sum, thin) = (m + n, ((m + n) / 100.0).min(1.0));
    if sum <= 0.0 {
        return None;
    }
    let ([ar, ag, ab, aa], [br, bg, bb, ba]) = (a.to_srgba_unmultiplied(), b.to_srgba_unmultiplied());
    let f = |v: u8| f32::from(v) / 255.0;
    let (wa, wb) = (m / sum * f(aa), n / sum * f(ba));
    let alpha = wa + wb;
    let part = |x: u8, y: u8| if alpha > 0.0 { (f(x) * wa + f(y) * wb) / alpha } else { 0.0 };
    Some(rgba(part(ar, br), part(ag, bg), part(ab, bb), alpha * thin))
}

pub fn read(words: &str) -> Option<Color32> {
    let words = words.trim().to_ascii_lowercase();
    if let Some(digits) = words.strip_prefix('#') {
        return hex(digits);
    }
    if words == "transparent" {
        return Some(Color32::TRANSPARENT);
    }
    let Some((name, inner)) = words.strip_suffix(')').and_then(|w| w.split_once('(')) else {
        let at = NAMES.binary_search_by_key(&words.as_str(), |n| n.0).ok()?;
        let v = NAMES[at].1;
        return Some(Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8));
    };
    if name == "color-mix" {
        return mixed(inner);
    }
    let all = parts(inner, |c| c.is_whitespace() || c == ',' || c == '/');
    if !(3..=4).contains(&all.len()) {
        return None;
    }
    let alpha = all.get(3).map_or(Some(1.0), |w| share(w, 1.0))?;
    Some(match name {
        "rgb" | "rgba" => rgba(share(all[0], 255.0)?, share(all[1], 255.0)?, share(all[2], 255.0)?, alpha),
        "hsl" | "hsla" => hsl(turn(all[0])?, share(all[1], 100.0)?, share(all[2], 100.0)?, alpha),
        "oklab" => oklab(share(all[0], 1.0)?, share(all[1], 1.0)?, share(all[2], 1.0)?, alpha),
        "oklch" => {
            let strong = if let Some(p) = all[1].strip_suffix('%') { number(p)? * 0.004 } else { share(all[1], 1.0)? };
            let (y, x) = (turn(all[2])? * std::f32::consts::TAU).sin_cos();
            oklab(share(all[0], 1.0)?, strong * x, strong * y, alpha)
        }
        _ => return None,
    })
}

pub fn write(c: Color32) -> String {
    match c.to_srgba_unmultiplied() {
        [r, g, b, 255] => format!("#{r:02x}{g:02x}{b:02x}"),
        [r, g, b, a] => format!("#{r:02x}{g:02x}{b:02x}{a:02x}"),
    }
}

pub fn light(c: Color32) -> f32 {
    let part = |v: u8| {
        let v = f32::from(v) / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * part(c.r()) + 0.7152 * part(c.g()) + 0.0722 * part(c.b())
}

pub fn contrast(a: Color32, b: Color32) -> f32 {
    let (a, b) = (light(a), light(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

pub fn readable(ink: Color32, backs: &[Color32], least: f32) -> Color32 {
    let worst = |c: Color32| backs.iter().map(|b| contrast(c, *b)).fold(f32::MAX, f32::min);
    if worst(ink) >= least {
        return ink;
    }
    let to = if worst(Color32::WHITE) >= worst(Color32::BLACK) { Color32::WHITE } else { Color32::BLACK };
    (1..=20).map(|i| ink.lerp_to_gamma(to, i as f32 / 20.0)).find(|c| worst(*c) >= least).unwrap_or(to)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_read_in_every_usual_way() {
        let pink = Color32::from_rgb(255, 105, 180);
        for words in [
            "#ff69b4",
            "#FF69B4",
            "hotpink",
            " HotPink ",
            "rgb(255, 105, 180)",
            "rgb(255 105 180)",
            "rgba(255,105,180,1)",
            "hsl(330, 100%, 70.6%)",
        ] {
            assert_eq!(read(words), Some(pink), "{words}");
        }
        assert_eq!(read("#f0a"), Some(Color32::from_rgb(255, 0, 170)));
        assert_eq!(read("#f0a8"), Some(Color32::from_rgba_unmultiplied(255, 0, 170, 136)));
        assert_eq!(read("rgb(255 0 0 / 50%)"), Some(Color32::from_rgba_unmultiplied(255, 0, 0, 128)));
        assert_eq!(read("hsl(0.5turn 100% 50%)"), Some(Color32::from_rgb(0, 255, 255)));
        assert_eq!(read("transparent"), Some(Color32::TRANSPARENT));
        let near = |words: &str, want: [u8; 3]| {
            let c = read(words).unwrap();
            assert!(c.to_array().iter().zip(want).all(|(a, b)| a.abs_diff(b) <= 2), "{words}: {c:?}");
        };
        near("oklch(62.8% 0.2577 29.23)", [255, 0, 0]);
        near("oklch(0.866 0.295 142.5)", [0, 255, 0]);
        near("oklab(0.452 -0.032 -0.312)", [0, 0, 255]);
        near("color-mix(in srgb, red, blue)", [128, 0, 128]);
        near("color-mix(in oklab, white 25%, black)", [64, 64, 64]);
        near("color-mix(in srgb, rgb(255, 0, 0) 10%, #000 90%)", [26, 0, 0]);
        assert_eq!(read("color-mix(in srgb, #fff 50%, transparent)"), Some(Color32::from_rgba_unmultiplied(255, 255, 255, 128)));
        for bad in [
            "",
            "#",
            "#12",
            "#ggg",
            "#12345",
            "blurple",
            "rgb(1,2)",
            "rgb(a,b,c)",
            "rgb(1,2,3",
            "hsl()",
            "url(#fff)",
            "color-mix(red, blue)",
            "color-mix(in srgb, red 0%, blue 0%)",
            "rgb(nan,0,0)",
            "rgb(inf 0 0)",
        ] {
            assert_eq!(read(bad), None, "{bad}");
        }
        assert!(NAMES.is_sorted_by_key(|n| n.0));
        assert!(NAMES.iter().all(|(n, v)| read(n) == hex(&format!("{v:06x}"))));
    }

    #[test]
    fn colours_are_written_the_way_they_are_read() {
        for c in [Color32::from_rgb(1, 2, 3), Color32::from_rgba_unmultiplied(255, 0, 170, 136), Color32::WHITE] {
            assert_eq!(read(&write(c)), Some(c));
        }
    }

    #[test]
    fn a_picker_finds_the_place_of_every_colour() {
        for r in (0..=255).step_by(17) {
            for g in (0..=255).step_by(15) {
                for b in (0..=255).step_by(51) {
                    let c = Color32::from_rgb(r, g, b);
                    assert_eq!(hsv(to_hsv(c)), c);
                }
            }
        }
        assert_eq!(to_hsv(Color32::from_rgb(0, 255, 0)), [1.0 / 3.0, 1.0, 1.0]);
        assert_eq!((to_hsv(Color32::BLACK), to_hsv(Color32::WHITE)), ([0.0; 3], [0.0, 0.0, 1.0]));
        assert_eq!(hsv([1.0, 1.0, 1.0]), Color32::from_rgb(255, 0, 0));
    }

    #[test]
    fn colours_can_be_pasted_from_anywhere() {
        let blue = Color32::from_rgb(0x5b, 0xce, 0xfa);
        for words in ["#5bcefa", "5bcefa", " 5BCEFA ", "#5bcefa;", "rgb(91, 206, 250);"] {
            assert_eq!(typed(words), Some(blue), "{words}");
        }
        assert_eq!((typed("tan"), typed("fff")), (read("tan"), Some(Color32::WHITE)));
        assert_eq!((typed(""), typed("5bcef"), typed("blurple")), (None, None, None));
        assert!(alike(blue, Color32::from_rgb(0x5c, 0xcd, 0xfa)) && !alike(blue, Color32::from_rgb(0x5b, 0xc0, 0xfa)));
    }

    #[test]
    fn text_becomes_readable_and_good_text_stays() {
        let (night, paper) = (Color32::from_rgb(10, 10, 20), Color32::from_rgb(250, 248, 240));
        assert_eq!(readable(Color32::WHITE, &[night], 4.5), Color32::WHITE);
        for back in [night, paper, Color32::from_rgb(120, 120, 120)] {
            for ink in [Color32::BLACK, Color32::WHITE, Color32::from_rgb(130, 120, 130), Color32::RED] {
                assert!(contrast(readable(ink, &[back], 4.0), back) >= 4.0, "{ink:?} on {back:?}");
            }
        }
    }
}

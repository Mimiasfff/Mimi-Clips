//! Themes: colour palettes, flag stripes and hand-drawn decorations.
//!
//! Every decoration is drawn with vector shapes at runtime (paw prints,
//! hearts, petals …), so themes ship no third-party artwork. People who
//! want a picture can set their own header and background image in
//! Settings › Appearance.

use eframe::egui::{self, Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, Vec2, epaint::Vertex};
use std::f32::consts::{PI, TAU};
use std::sync::RwLock;
use std::sync::atomic::{AtomicUsize, Ordering};

const fn hex(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub bg0: Color32,
    pub bg1: Color32,
    pub bg2: Color32,
    pub bg3: Color32,
    pub line: Color32,
    pub hover: Color32,
    pub active: Color32,
    pub text: Color32,
    pub dim: Color32,
    pub faint: Color32,
    /// First accent (buttons, selection). Shown as "BLUE" in the code.
    pub accent: Color32,
    /// Second accent (sizes, highlights). Shown as "PINK" in the code.
    pub accent2: Color32,
    /// Brightest text / flag white.
    pub hi: Color32,
    pub red: Color32,
    pub green: Color32,
    /// Fourth audio track colour.
    pub music: Color32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deco {
    Paws,
    Hearts,
    Sparkles,
    Petals,
    Stars,
    Moons,
    Bubbles,
    Dots,
    Fish,
    Bows,
    Notes,
    Leaves,
    /// Thigh-high sock stripes across the header.
    Stripes,
    /// Vaporwave perspective grid across the header.
    Grid,
}

impl Deco {
    fn animated(self) -> bool {
        matches!(self, Deco::Petals | Deco::Sparkles | Deco::Stars | Deco::Bubbles | Deco::Leaves | Deco::Hearts)
    }
}

pub struct Theme {
    pub id: &'static str,
    pub name: &'static str,
    pub blurb: &'static str,
    pub group: &'static str,
    pub pal: Palette,
    /// Stripes for the top ribbon and selection bars.
    pub flag: &'static [Color32],
    pub deco: &'static [Deco],
    /// Cat (or fox) ears on the sidebar avatar.
    pub ears: bool,
}

/// Builds a dark palette from a few key colours.
#[allow(clippy::too_many_arguments)] // reads as one row per theme in THEMES
const fn dark(base: [u32; 4], line: u32, text: u32, dim: u32, faint: u32, accent: u32, accent2: u32, hi: u32, music: u32) -> Palette {
    Palette {
        bg0: hex(base[0]),
        bg1: hex(base[1]),
        bg2: hex(base[2]),
        bg3: hex(base[3]),
        line: hex(line),
        hover: hex(line),
        active: hex(line),
        text: hex(text),
        dim: hex(dim),
        faint: hex(faint),
        accent: hex(accent),
        accent2: hex(accent2),
        hi: hex(hi),
        red: hex(0xFF6B8B),
        green: hex(0x7DE3B5),
        music: hex(music),
    }
}

const NEUTRAL: [u32; 4] = [0x0B0B10, 0x111117, 0x18181F, 0x212129];

pub static THEMES: &[Theme] = &[
    // --- Signature ----------------------------------------------------------
    Theme {
        id: "trans",
        name: "Trans Midnight",
        blurb: "The original: deep midnight with trans flag accents",
        group: "Signature",
        pal: Palette {
            hover: hex(0x2B2B3E),
            active: hex(0x33334A),
            ..dark([0x0A0A10, 0x101018, 0x171722, 0x20202E], 0x2A2A3B, 0xEEEEF4, 0x8E8EA6, 0x5A5A70, 0x5BCEFA, 0xF5A9B8, 0xFFFFFF, 0xC9B6FF)
        },
        flag: &[hex(0x5BCEFA), hex(0xF5A9B8), hex(0xFFFFFF), hex(0xF5A9B8), hex(0x5BCEFA)],
        deco: &[Deco::Sparkles],
        ears: false,
    },
    // --- Anime --------------------------------------------------------------
    Theme {
        id: "catgirl",
        name: "Catgirl Café",
        blurb: "Strawberry latte pinks, lilac and paw prints everywhere. Nya~",
        group: "Anime",
        pal: dark([0x140F16, 0x1B1420, 0x241A2B, 0x2E2238], 0x3A2C46, 0xF6EEF8, 0xB09ABA, 0x6E5A7A, 0xFFB3D9, 0xC9A7FF, 0xFFF4FA, 0xFFD59E),
        flag: &[hex(0xFFB3D9), hex(0xC9A7FF), hex(0xFFF4FA), hex(0xC9A7FF), hex(0xFFB3D9)],
        deco: &[Deco::Paws, Deco::Fish],
        ears: true,
    },
    Theme {
        id: "femboy",
        name: "Femboy Pastel",
        blurb: "Femboy flag pinks and baby blue, hearts and thigh-high stripes",
        group: "Anime",
        pal: dark([0x0F0C15, 0x15111D, 0x1D1727, 0x262033], 0x342B44, 0xF8F0FA, 0xAE9CC0, 0x6B5E80, 0xF4A6D7, 0x8FD8F8, 0xFFFFFF, 0xD7B5FF),
        flag: &[hex(0xD260A5), hex(0xE4AFCD), hex(0xFEFEFE), hex(0x57CEF8), hex(0xFEFEFE), hex(0xE4AFCD), hex(0xD260A5)],
        deco: &[Deco::Hearts, Deco::Stripes, Deco::Bows],
        ears: false,
    },
    Theme {
        id: "neko-night",
        name: "Neko Night",
        blurb: "Neon pink cat ears under an indigo sky",
        group: "Anime",
        pal: dark([0x0A0918, 0x100E22, 0x17142E, 0x201C3B], 0x2C2750, 0xEDEBFF, 0x9C97C8, 0x5F5A8A, 0xFF7EB6, 0x9D8CFF, 0xFFFFFF, 0x7FE7FF),
        flag: &[hex(0xFF7EB6), hex(0x9D8CFF), hex(0x7FE7FF), hex(0x9D8CFF), hex(0xFF7EB6)],
        deco: &[Deco::Paws, Deco::Moons, Deco::Stars],
        ears: true,
    },
    Theme {
        id: "sakura",
        name: "Sakura Dream",
        blurb: "Cherry blossoms drifting through a spring night",
        group: "Anime",
        pal: dark([0x140D12, 0x1B1218, 0x241820, 0x2E1F2A], 0x3B2836, 0xFBEFF4, 0xB79AAA, 0x775A6B, 0xFFB7C5, 0xA8E6CF, 0xFFF5F8, 0xFFD3E0),
        flag: &[hex(0xFFB7C5), hex(0xFFD3E0), hex(0xFFF5F8), hex(0xFFD3E0), hex(0xFFB7C5)],
        deco: &[Deco::Petals],
        ears: false,
    },
    Theme {
        id: "bubblegum",
        name: "Bubblegum Kawaii",
        blurb: "Bubblegum pink and mint soda with floating hearts",
        group: "Anime",
        pal: dark([0x130C14, 0x1A111C, 0x231726, 0x2D1E31], 0x3A2840, 0xFFF0FB, 0xBF9CBA, 0x7A5C78, 0xFF8FCF, 0x8FF0E0, 0xFFFFFF, 0xFFE08A),
        flag: &[hex(0xFF8FCF), hex(0xFFC2E6), hex(0xFFFFFF), hex(0xBDF7EE), hex(0x8FF0E0)],
        deco: &[Deco::Hearts, Deco::Bubbles],
        ears: false,
    },
    Theme {
        id: "magical-girl",
        name: "Magical Girl",
        blurb: "Transformation sequence: gold stars, crescent moons, violet sparkles",
        group: "Anime",
        pal: dark([0x110A1C, 0x170F25, 0x1F1530, 0x291C3D], 0x37264F, 0xF7F0FF, 0xAE9CC8, 0x6C5A88, 0xFFD36E, 0xE58BFF, 0xFFFDF2, 0x8FD3FF),
        flag: &[hex(0xFFD36E), hex(0xE58BFF), hex(0xFFFDF2), hex(0xE58BFF), hex(0xFFD36E)],
        deco: &[Deco::Stars, Deco::Moons, Deco::Sparkles],
        ears: false,
    },
    Theme {
        id: "kitsune",
        name: "Kitsune Autumn",
        blurb: "Foxgirl orange and cream with falling maple leaves",
        group: "Anime",
        pal: dark([0x140E0A, 0x1B130E, 0x241A13, 0x2E2219], 0x3D2E22, 0xFFF4EA, 0xBFA48E, 0x7D6553, 0xFFA45B, 0xFFE1B5, 0xFFFAF3, 0xFF7B7B),
        flag: &[hex(0xFF7A2F), hex(0xFFA45B), hex(0xFFE1B5), hex(0xFFFAF3), hex(0xFFE1B5)],
        deco: &[Deco::Leaves, Deco::Paws],
        ears: true,
    },
    Theme {
        id: "strawberry-milk",
        name: "Strawberry Milk",
        blurb: "Soft strawberry pink and milk white, polka dots and bows",
        group: "Anime",
        pal: dark([0x170D11, 0x1F1217, 0x29181F, 0x341F28], 0x452A36, 0xFFF2F6, 0xC4A0AE, 0x80606E, 0xFF9AB5, 0xFFE3EC, 0xFFFFFF, 0xB8E0FF),
        flag: &[hex(0xFF6F96), hex(0xFF9AB5), hex(0xFFE3EC), hex(0xFFFFFF), hex(0xFFE3EC)],
        deco: &[Deco::Dots, Deco::Bows, Deco::Hearts],
        ears: false,
    },
    Theme {
        id: "idol",
        name: "Idol Stage",
        blurb: "Concert lights: hot pink, aqua and music notes",
        group: "Anime",
        pal: dark([0x0C0A14, 0x120F1D, 0x191527, 0x221C33], 0x2F2745, 0xF5F2FF, 0xA49EC4, 0x645E86, 0xFF5FA2, 0x5FF2E6, 0xFFFFFF, 0xFFE66D),
        flag: &[hex(0xFF5FA2), hex(0xC77DFF), hex(0x5FF2E6), hex(0xC77DFF), hex(0xFF5FA2)],
        deco: &[Deco::Notes, Deco::Stars],
        ears: false,
    },
    Theme {
        id: "cyber-kitty",
        name: "Cyber Kitty",
        blurb: "Terminal-green cat hacker with hot magenta",
        group: "Anime",
        pal: dark([0x05080A, 0x0A0F12, 0x10171B, 0x172126], 0x1F2E35, 0xE6FFF2, 0x86A89A, 0x4F6B60, 0x39FF88, 0xFF3DCF, 0xF2FFF8, 0x40C8FF),
        flag: &[hex(0x39FF88), hex(0x0A0F12), hex(0xFF3DCF), hex(0x0A0F12), hex(0x39FF88)],
        deco: &[Deco::Paws, Deco::Dots],
        ears: true,
    },
    Theme {
        id: "vaporwave",
        name: "Vaporwave",
        blurb: "A E S T H E T I C sunset grid",
        group: "Anime",
        pal: dark([0x0D0718, 0x140B22, 0x1C102E, 0x25163B], 0x33204F, 0xFDF3FF, 0xB39CCB, 0x6F5A8A, 0xFF71CE, 0x01CDFE, 0xFFFB96, 0x05FFA1),
        flag: &[hex(0xFF71CE), hex(0xB967FF), hex(0x01CDFE), hex(0x05FFA1), hex(0xFFFB96)],
        deco: &[Deco::Grid, Deco::Stars],
        ears: false,
    },
    Theme {
        id: "lavender",
        name: "Lavender Haze",
        blurb: "Dreamy lilac and blush with soft sparkles",
        group: "Anime",
        pal: dark([0x100E16, 0x16131F, 0x1E1A29, 0x272234], 0x332D44, 0xF4F0FF, 0xA8A0C2, 0x696183, 0xC3B1E1, 0xF7CAD0, 0xFFFFFF, 0xA0E7E5),
        flag: &[hex(0xC3B1E1), hex(0xF7CAD0), hex(0xFFFFFF), hex(0xF7CAD0), hex(0xC3B1E1)],
        deco: &[Deco::Sparkles, Deco::Bubbles],
        ears: false,
    },
    Theme {
        id: "mint-choco",
        name: "Mint Choco",
        blurb: "Mint chocolate chip ice cream, scoop included",
        group: "Anime",
        pal: dark([0x14100C, 0x1B1611, 0x241D17, 0x2E261F], 0x3C3128, 0xF4FFF9, 0xB3A596, 0x75685B, 0x98F5D2, 0xD7A57E, 0xFFFFFF, 0xFFC1D9),
        flag: &[hex(0x98F5D2), hex(0xC9FBE8), hex(0x6B4A33), hex(0xC9FBE8), hex(0x98F5D2)],
        deco: &[Deco::Dots],
        ears: false,
    },
    // --- Pride --------------------------------------------------------------
    Theme {
        id: "lesbian",
        name: "Lesbian Sunset",
        blurb: "Sunset orange to rose",
        group: "Pride",
        pal: dark(NEUTRAL, 0x2C2A33, 0xF7F2F2, 0xA89C9C, 0x6A5F60, 0xFF9A56, 0xD362A4, 0xFFFFFF, 0xC9B6FF),
        flag: &[hex(0xD52D00), hex(0xFF9A56), hex(0xFFFFFF), hex(0xD362A4), hex(0xA30262)],
        deco: &[Deco::Hearts],
        ears: false,
    },
    Theme {
        id: "bi",
        name: "Bi Lights",
        blurb: "Magenta, lavender and royal blue",
        group: "Pride",
        pal: dark(NEUTRAL, 0x2A2A36, 0xF4F2FA, 0xA09CB4, 0x625E78, 0xE85BA8, 0x7D9BFF, 0xFFFFFF, 0xB98DE0),
        flag: &[hex(0xD60270), hex(0xD60270), hex(0x9B4F96), hex(0x0038A8), hex(0x0038A8)],
        deco: &[Deco::Hearts],
        ears: false,
    },
    Theme {
        id: "pan",
        name: "Pan Pop",
        blurb: "Pink, yellow and cyan",
        group: "Pride",
        pal: dark(NEUTRAL, 0x2A2A33, 0xF6F6F6, 0xA3A3B0, 0x646472, 0xFF5FAE, 0x4FC3FF, 0xFFE45C, 0xFFE45C),
        flag: &[hex(0xFF218C), hex(0xFFD800), hex(0x21B1FF)],
        deco: &[Deco::Sparkles],
        ears: false,
    },
    Theme {
        id: "nonbinary",
        name: "Enby Glow",
        blurb: "Yellow, white, purple and black",
        group: "Pride",
        pal: dark(NEUTRAL, 0x2B2933, 0xF6F4FA, 0xA6A0B6, 0x666078, 0xFCF434, 0xB98AE6, 0xFFFFFF, 0x9EE6A0),
        flag: &[hex(0xFCF434), hex(0xFFFFFF), hex(0x9C59D1), hex(0x2C2C2C)],
        deco: &[Deco::Stars],
        ears: false,
    },
    Theme {
        id: "ace",
        name: "Ace Spade",
        blurb: "Grey, white and purple",
        group: "Pride",
        pal: dark(NEUTRAL, 0x2A2A30, 0xF4F4F6, 0xA3A3AA, 0x63636C, 0xB57EDC, 0xD8D8D8, 0xFFFFFF, 0x9AD0FF),
        flag: &[hex(0x000000), hex(0xA3A3A3), hex(0xFFFFFF), hex(0x800080)],
        deco: &[Deco::Sparkles],
        ears: false,
    },
    Theme {
        id: "genderfluid",
        name: "Genderfluid Flow",
        blurb: "Pink, white, violet, black and blue",
        group: "Pride",
        pal: dark(NEUTRAL, 0x2B2A34, 0xF6F3FA, 0xA6A0B8, 0x665F7A, 0xFF76A4, 0x6E7BFF, 0xFFFFFF, 0xD36BEB),
        flag: &[hex(0xFF76A4), hex(0xFFFFFF), hex(0xC011D7), hex(0x000000), hex(0x2F3CBE)],
        deco: &[Deco::Bubbles],
        ears: false,
    },
    Theme {
        id: "rainbow",
        name: "Pride Rainbow",
        blurb: "All six stripes",
        group: "Pride",
        pal: dark(NEUTRAL, 0x2A2A33, 0xF6F6F8, 0xA3A3B0, 0x646472, 0xFF8C3A, 0x5EA8FF, 0xFFFFFF, 0xB07BE0),
        flag: &[hex(0xE40303), hex(0xFF8C00), hex(0xFFED00), hex(0x008026), hex(0x24408E), hex(0x732982)],
        deco: &[Deco::Hearts],
        ears: false,
    },
    // --- Minimal ------------------------------------------------------------
    Theme {
        id: "midnight",
        name: "Midnight",
        blurb: "Calm blues, no decorations",
        group: "Minimal",
        pal: dark([0x0B0D14, 0x10131C, 0x161A26, 0x1E2332], 0x283044, 0xE9EDF7, 0x8C95AD, 0x58607A, 0x7AA2F7, 0xBB9AF7, 0xFFFFFF, 0x9ECE6A),
        flag: &[hex(0x7AA2F7), hex(0xBB9AF7)],
        deco: &[],
        ears: false,
    },
    Theme {
        id: "oled",
        name: "OLED Black",
        blurb: "True black for OLED screens, nothing extra",
        group: "Minimal",
        pal: dark([0x000000, 0x070707, 0x0F0F10, 0x18181A], 0x232326, 0xF2F2F2, 0x8F8F95, 0x56565C, 0xF2F2F2, 0xF5A9B8, 0xFFFFFF, 0x9AD0FF),
        flag: &[hex(0xF2F2F2)],
        deco: &[],
        ears: false,
    },
];

static CURRENT: AtomicUsize = AtomicUsize::new(0);
static PALETTE: RwLock<Option<Palette>> = RwLock::new(None);

pub fn current_theme() -> &'static Theme {
    &THEMES[CURRENT.load(Ordering::Relaxed).min(THEMES.len() - 1)]
}

pub fn palette() -> Palette {
    PALETTE.read().ok().and_then(|p| *p).unwrap_or(THEMES[0].pal)
}

pub fn find(id: &str) -> usize {
    THEMES.iter().position(|t| t.id == id).unwrap_or(0)
}

/// Switch theme, with optional accent overrides from Settings.
pub fn set(ctx: &egui::Context, id: &str, accent: Option<[u8; 3]>, accent2: Option<[u8; 3]>) {
    let ix = find(id);
    CURRENT.store(ix, Ordering::Relaxed);
    let mut pal = THEMES[ix].pal;
    if let Some([r, g, b]) = accent {
        pal.accent = Color32::from_rgb(r, g, b);
    }
    if let Some([r, g, b]) = accent2 {
        pal.accent2 = Color32::from_rgb(r, g, b);
    }
    if let Ok(mut p) = PALETTE.write() {
        *p = Some(pal);
    }
    crate::theme::apply_style(ctx);
    ctx.request_repaint();
}

/// Does this theme draw anything that moves?
pub fn has_motion(t: &Theme) -> bool {
    t.deco.iter().any(|d| d.animated())
}

// ---------------------------------------------------------------------------
// Decorations

/// Small deterministic hash → [0, 1).
fn rnd(seed: u32) -> f32 {
    let mut x = seed.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    x = x.wrapping_mul(0x297A_2D39);
    x ^= x >> 15;
    (x >> 8) as f32 / (1u32 << 24) as f32
}

pub struct DecoOpts {
    pub time: f32,
    pub animate: bool,
    /// 0 = none … 2 = lots
    pub density: f32,
    /// Overall strength (0.0 – 1.0) of the scattered shapes.
    pub strength: f32,
}

/// Scatter the theme's decorations over `rect` (backgrounds, headers).
pub fn scatter(p: &Painter, rect: Rect, theme: &Theme, o: &DecoOpts, seed: u32) {
    let kinds: Vec<Deco> = theme.deco.iter().copied().filter(|d| !matches!(d, Deco::Stripes | Deco::Grid)).collect();
    if kinds.is_empty() || o.density <= 0.0 {
        return;
    }
    let pal = palette();
    let cell = (110.0 / o.density.sqrt()).clamp(60.0, 260.0);
    let cols = (rect.width() / cell).ceil() as i32 + 1;
    let rows = (rect.height() / cell).ceil() as i32 + 1;
    for gy in 0..rows {
        for gx in 0..cols {
            let k = seed.wrapping_add((gy * 977 + gx * 131) as u32);
            if rnd(k) > 0.55 {
                continue;
            }
            let kind = kinds[(rnd(k ^ 7) * kinds.len() as f32) as usize % kinds.len()];
            let size = 9.0 + rnd(k ^ 11) * 14.0;
            let mut c = Pos2::new(rect.left() + (gx as f32 + rnd(k ^ 3)) * cell, rect.top() + (gy as f32 + rnd(k ^ 5)) * cell);
            let rot = (rnd(k ^ 13) - 0.5) * 1.2;
            let col_pick = rnd(k ^ 17);
            let base = if col_pick < 0.45 {
                pal.accent
            } else if col_pick < 0.85 {
                pal.accent2
            } else {
                pal.hi
            };
            let mut alpha = o.strength * (0.55 + rnd(k ^ 19) * 0.45);
            let mut spin = rot;
            if o.animate && kind.animated() {
                let ph = rnd(k ^ 23) * TAU;
                match kind {
                    Deco::Petals | Deco::Leaves => {
                        // drift down and sway
                        let speed = 10.0 + rnd(k ^ 29) * 14.0;
                        let h = rect.height() + cell;
                        let y = (c.y - rect.top() + o.time * speed).rem_euclid(h);
                        c.y = rect.top() + y - cell * 0.5;
                        c.x += (o.time * 0.6 + ph).sin() * 10.0;
                        spin += o.time * 0.5 + ph;
                    }
                    Deco::Bubbles | Deco::Hearts => {
                        let speed = 6.0 + rnd(k ^ 29) * 8.0;
                        let h = rect.height() + cell;
                        let y = (c.y - rect.top() - o.time * speed).rem_euclid(h);
                        c.y = rect.top() + y - cell * 0.5;
                        c.x += (o.time * 0.8 + ph).sin() * 4.0;
                    }
                    _ => alpha *= 0.55 + 0.45 * (o.time * 1.6 + ph).sin().abs(),
                }
            }
            if !rect.expand(size).contains(c) {
                continue;
            }
            draw(p, kind, c, size, spin, base.gamma_multiply(alpha.clamp(0.0, 1.0)), pal.bg0);
        }
    }
}

/// Decorations specific to wide headers (stripes, grid), drawn under text.
pub fn header_art(p: &Painter, rect: Rect, theme: &Theme, o: &DecoOpts) {
    let pal = palette();
    for d in theme.deco {
        match d {
            Deco::Stripes => {
                // thigh-high sock stripes: diagonal bands fading out to the right
                let band = 16.0;
                let cols = [pal.accent2, pal.hi, pal.accent];
                let w = rect.width() * 0.5;
                let mut i = 0;
                let mut x = rect.left() - rect.height();
                while x < rect.left() + w {
                    let c = cols[i % cols.len()];
                    let fade = 1.0 - ((x - rect.left()).max(0.0) / w);
                    let a = c.gamma_multiply(0.10 * fade * o.strength * 2.0);
                    let pts = vec![
                        Pos2::new(x, rect.bottom()),
                        Pos2::new(x + band, rect.bottom()),
                        Pos2::new(x + band + rect.height(), rect.top()),
                        Pos2::new(x + rect.height(), rect.top()),
                    ];
                    p.add(Shape::convex_polygon(pts, a, Stroke::NONE));
                    x += band * 2.0;
                    i += 1;
                }
            }
            Deco::Grid => {
                let horizon = rect.top() + rect.height() * 0.55;
                let col = pal.accent.gamma_multiply(0.22 * o.strength * 2.0);
                let st = Stroke::new(1.0, col);
                // sun
                let sun_c = Pos2::new(rect.left() + rect.width() * 0.28, horizon);
                let sun_r = rect.height() * 0.32;
                for i in 0..8 {
                    let y0 = horizon - sun_r + i as f32 * sun_r / 8.0;
                    let dy = (horizon - y0).max(0.0);
                    let half = (sun_r * sun_r - dy * dy).max(0.0).sqrt();
                    let t = i as f32 / 8.0;
                    let c = lerp(pal.hi, pal.accent, t).gamma_multiply(0.18 * o.strength * 2.0);
                    p.rect_filled(
                        Rect::from_min_max(Pos2::new(sun_c.x - half, y0), Pos2::new(sun_c.x + half, y0 + sun_r / 8.0 - 2.0)),
                        0.0,
                        c,
                    );
                }
                p.line_segment(
                    [Pos2::new(rect.left(), horizon), Pos2::new(rect.right(), horizon)],
                    Stroke::new(1.5, pal.accent2.gamma_multiply(0.3 * o.strength * 2.0)),
                );
                let vanish = Pos2::new(rect.center().x * 0.6 + rect.left() * 0.4, horizon);
                for i in -14..=14 {
                    let xb = vanish.x + i as f32 * rect.width() / 14.0;
                    p.line_segment([vanish, Pos2::new(xb, rect.bottom())], st);
                }
                let shift = if o.animate { (o.time * 0.25).fract() } else { 0.0 };
                for j in 0..8 {
                    let t = ((j as f32 + shift) / 8.0).powf(2.0);
                    let y = horizon + (rect.bottom() - horizon) * t;
                    p.line_segment([Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)], st);
                }
            }
            _ => {}
        }
    }
}

/// Cat/fox ears on top of a circular avatar.
pub fn ears(p: &Painter, center: Pos2, radius: f32) {
    let pal = palette();
    for side in [-1.0f32, 1.0] {
        let base_a = center + Vec2::angled(-PI / 2.0 + side * 0.95) * radius * 0.98;
        let base_b = center + Vec2::angled(-PI / 2.0 + side * 0.30) * radius * 0.98;
        let tip = center + Vec2::new(side * radius * 0.78, -radius * 1.45);
        p.add(Shape::convex_polygon(vec![base_a, tip, base_b], pal.accent, Stroke::new(2.0, pal.bg1)));
        let inner_a = base_a + (tip - base_a) * 0.22 + (base_b - base_a) * 0.18;
        let inner_b = base_b + (tip - base_b) * 0.22 + (base_a - base_b) * 0.18;
        let inner_t = tip + (center - tip) * 0.18;
        p.add(Shape::convex_polygon(vec![inner_a, inner_t, inner_b], pal.accent2, Stroke::NONE));
    }
}

fn lerp(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

/// Draw one decoration centred at `c`, `s` ≈ its radius.
pub fn draw(p: &Painter, kind: Deco, c: Pos2, s: f32, rot: f32, col: Color32, bg: Color32) {
    let r = |v: Vec2| rotate(v, rot);
    match kind {
        Deco::Paws => {
            ellipse(p, c + r(Vec2::new(0.0, s * 0.25)), Vec2::new(s * 0.55, s * 0.45), rot, col);
            for (dx, dy, k) in [(-0.62, -0.28, 0.22), (-0.24, -0.66, 0.24), (0.24, -0.66, 0.24), (0.62, -0.28, 0.22)] {
                ellipse(p, c + r(Vec2::new(dx * s, dy * s)), Vec2::new(s * k, s * k * 1.2), rot + dx * 0.6, col);
            }
        }
        Deco::Hearts => heart(p, c, s, rot, col),
        Deco::Sparkles => sparkle(p, c, s, rot * 0.3, col),
        Deco::Stars => star(p, c, s, s * 0.45, 5, rot, col),
        Deco::Petals => {
            for i in 0..5 {
                let a = rot + i as f32 * TAU / 5.0;
                let off = Vec2::angled(a) * s * 0.42;
                ellipse(p, c + off, Vec2::new(s * 0.42, s * 0.24), a, col);
            }
            p.circle_filled(c, s * 0.14, col);
        }
        Deco::Leaves => {
            ellipse(p, c, Vec2::new(s * 0.75, s * 0.32), rot, col);
            p.line_segment([c + r(Vec2::new(-s * 0.9, 0.0)), c + r(Vec2::new(s * 0.7, 0.0))], Stroke::new(1.2, bg.gamma_multiply(0.6)));
        }
        Deco::Moons => {
            // crescent: strip between an outer arc and an inner, offset arc
            let mut mesh = Mesh::default();
            let n = 18;
            for i in 0..=n {
                let t = -PI / 2.0 + PI * i as f32 / n as f32;
                let outer = c + r(Vec2::angled(t) * s);
                let inner_x = (t.cos() * s) * 0.35;
                let inner = c + r(Vec2::new(inner_x, t.sin() * s));
                mesh.vertices.push(vert(outer, col));
                mesh.vertices.push(vert(inner, col));
            }
            for i in 0..n as u32 {
                let a = i * 2;
                mesh.add_triangle(a, a + 1, a + 2);
                mesh.add_triangle(a + 1, a + 3, a + 2);
            }
            p.add(Shape::mesh(mesh));
        }
        Deco::Bubbles => {
            p.circle_stroke(c, s * 0.7, Stroke::new(1.4, col));
            p.circle_filled(c + Vec2::new(-s * 0.25, -s * 0.25), s * 0.13, col);
        }
        Deco::Dots => {
            p.circle_filled(c, s * 0.38, col);
        }
        Deco::Fish => {
            ellipse(p, c, Vec2::new(s * 0.65, s * 0.34), rot, col);
            let tail = c + r(Vec2::new(s * 0.6, 0.0));
            p.add(Shape::convex_polygon(
                vec![tail, tail + r(Vec2::new(s * 0.45, -s * 0.35)), tail + r(Vec2::new(s * 0.45, s * 0.35))],
                col,
                Stroke::NONE,
            ));
            p.circle_filled(c + r(Vec2::new(-s * 0.32, -s * 0.06)), s * 0.07, bg);
        }
        Deco::Bows => {
            let l = c + r(Vec2::new(-s * 0.75, 0.0));
            let rr = c + r(Vec2::new(s * 0.75, 0.0));
            p.add(Shape::convex_polygon(vec![c, l + r(Vec2::new(0.0, -s * 0.5)), l + r(Vec2::new(0.0, s * 0.5))], col, Stroke::NONE));
            p.add(Shape::convex_polygon(vec![c, rr + r(Vec2::new(0.0, s * 0.5)), rr + r(Vec2::new(0.0, -s * 0.5))], col, Stroke::NONE));
            p.circle_filled(c, s * 0.2, col);
        }
        Deco::Notes => {
            let head = c + r(Vec2::new(-s * 0.2, s * 0.45));
            ellipse(p, head, Vec2::new(s * 0.3, s * 0.22), rot - 0.4, col);
            let top = head + r(Vec2::new(s * 0.27, -s * 1.1));
            p.line_segment([head + r(Vec2::new(s * 0.27, 0.0)), top], Stroke::new(s * 0.1, col));
            p.line_segment([top, top + r(Vec2::new(s * 0.35, s * 0.3))], Stroke::new(s * 0.12, col));
        }
        Deco::Stripes | Deco::Grid => {}
    }
}

fn rotate(v: Vec2, a: f32) -> Vec2 {
    let (s, c) = a.sin_cos();
    Vec2::new(v.x * c - v.y * s, v.x * s + v.y * c)
}

fn vert(pos: Pos2, color: Color32) -> Vertex {
    Vertex { pos, uv: egui::epaint::WHITE_UV, color }
}

fn ellipse(p: &Painter, c: Pos2, radii: Vec2, rot: f32, col: Color32) {
    let n = 20;
    let pts = (0..n)
        .map(|i| {
            let t = TAU * i as f32 / n as f32;
            c + rotate(Vec2::new(t.cos() * radii.x, t.sin() * radii.y), rot)
        })
        .collect();
    p.add(Shape::convex_polygon(pts, col, Stroke::NONE));
}

fn heart(p: &Painter, c: Pos2, s: f32, rot: f32, col: Color32) {
    // classic construction: a diamond plus two circles
    let r = s * 0.36;
    let d = r * std::f32::consts::SQRT_2;
    let top = c + rotate(Vec2::new(0.0, -s * 0.12), rot);
    let pts = vec![
        top + rotate(Vec2::new(0.0, -d * 0.5), rot),
        top + rotate(Vec2::new(d, d * 0.5), rot),
        top + rotate(Vec2::new(0.0, d * 1.5 + s * 0.12), rot),
        top + rotate(Vec2::new(-d, d * 0.5), rot),
    ];
    p.add(Shape::convex_polygon(pts, col, Stroke::NONE));
    p.circle_filled(top + rotate(Vec2::new(-d * 0.5, 0.0), rot), r * 1.02, col);
    p.circle_filled(top + rotate(Vec2::new(d * 0.5, 0.0), rot), r * 1.02, col);
}

fn sparkle(p: &Painter, c: Pos2, s: f32, rot: f32, col: Color32) {
    for (a, len, w) in [(0.0, 1.0, 0.18), (PI / 2.0, 1.0, 0.18), (PI / 4.0, 0.45, 0.12), (-PI / 4.0, 0.45, 0.12)] {
        let dir = Vec2::angled(a + rot);
        let side = Vec2::new(-dir.y, dir.x);
        let pts = vec![c + dir * s * len, c + side * s * w, c - dir * s * len, c - side * s * w];
        p.add(Shape::convex_polygon(pts, col, Stroke::NONE));
    }
}

fn star(p: &Painter, c: Pos2, ro: f32, ri: f32, n: usize, rot: f32, col: Color32) {
    let mut mesh = Mesh::default();
    mesh.vertices.push(vert(c, col));
    for i in 0..n * 2 {
        let a = rot - PI / 2.0 + PI * i as f32 / n as f32;
        let rr = if i % 2 == 0 { ro } else { ri };
        mesh.vertices.push(vert(c + Vec2::angled(a) * rr, col));
    }
    for i in 0..(n * 2) as u32 {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % (n as u32 * 2));
    }
    p.add(Shape::mesh(mesh));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_ids_unique_and_findable() {
        let mut ids: Vec<_> = THEMES.iter().map(|t| t.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), THEMES.len());
        for (i, t) in THEMES.iter().enumerate() {
            assert_eq!(find(t.id), i);
            assert!(!t.flag.is_empty());
        }
        assert_eq!(find("no-such-theme"), 0);
    }
}

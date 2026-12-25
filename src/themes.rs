use eframe::egui::{self, Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, Vec2, epaint::Vertex};
use std::f32::consts::{PI, TAU};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, RwLock};

pub mod colour;
mod fade;
pub mod links;
pub mod presets;
pub mod seasons;
pub mod sheet;
pub mod shelf;
pub mod skin;
pub mod store;

pub use skin::{Dress, Glow, Layer, Part, Skin, State};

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
    pub accent: Color32,
    pub accent2: Color32,
    pub hi: Color32,
    pub red: Color32,
    pub green: Color32,
    pub music: Color32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deco {
    Paws,
    Fox,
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
    Snow,
    Embers,
    Rain,
    Bolts,
    Planets,
    Pixels,
    Combs,
    Ghosts,
    Suns,
    Pumpkins,
    Bats,
    Trees,
    Baubles,
    Fireworks,
    Stripes,
    Grid,
    Waves,
    Peaks,
}

impl Deco {
    fn animated(self) -> bool {
        use Deco::*;
        match self {
            Petals | Sparkles | Stars | Bubbles | Leaves | Hearts | Snow | Embers | Rain | Bolts | Ghosts | Waves => true,
            Suns | Bats | Baubles | Fireworks => true,
            Paws | Fox | Moons | Dots | Fish | Bows | Notes | Planets | Pixels | Combs | Pumpkins | Trees | Stripes | Grid | Peaks => false,
        }
    }

    pub fn is_scene(self) -> bool {
        matches!(self, Deco::Stripes | Deco::Grid | Deco::Waves | Deco::Peaks)
    }
}

pub const GROUPS: [&str; 6] = ["Classic", "Nature", "Seasons", "Gaming", "Cute", "Pride"];

pub struct Theme {
    pub id: &'static str,
    pub name: &'static str,
    pub blurb: &'static str,
    pub group: &'static str,
    pub pal: Palette,
    pub ribbon: &'static [Color32],
    pub deco: &'static [Deco],
    pub ears: bool,
}

const fn mix(a: u32, b: u32, t: f32) -> Color32 {
    const fn part(a: u32, b: u32, t: f32, shift: u32) -> u32 {
        let (a, b) = ((a >> shift & 0xFF) as f32, (b >> shift & 0xFF) as f32);
        ((a + (b - a) * t + 0.5) as u32) << shift
    }
    hex(part(a, b, t, 16) | part(a, b, t, 8) | part(a, b, t, 0))
}

const fn look(bg: u32, ink: u32, accent: u32, accent2: u32, music: u32) -> Palette {
    Palette {
        bg0: hex(bg),
        bg1: mix(bg, ink, 0.035),
        bg2: mix(bg, ink, 0.07),
        bg3: mix(bg, ink, 0.12),
        line: mix(bg, ink, 0.16),
        hover: mix(bg, ink, 0.18),
        active: mix(bg, ink, 0.23),
        text: hex(ink),
        dim: mix(bg, ink, 0.66),
        faint: mix(bg, ink, 0.48),
        accent: hex(accent),
        accent2: hex(accent2),
        hi: mix(ink, 0xFFFFFF, 0.8),
        red: hex(0xFF6B7D),
        green: hex(0x7DE3B5),
        music: hex(music),
    }
}

pub static THEMES: &[Theme] = &[
    Theme {
        id: "trans",
        name: "MimiClip Original",
        blurb: "Midnight with soft blue, pink and white",
        group: "Classic",
        pal: look(0x0B0B12, 0xEEEEF4, 0x5BCEFA, 0xF5A9B8, 0xC9B6FF),
        ribbon: &[hex(0x5BCEFA), hex(0xF5A9B8), hex(0xFFFFFF), hex(0xF5A9B8), hex(0x5BCEFA)],
        deco: &[Deco::Sparkles],
        ears: false,
    },
    Theme {
        id: "midnight",
        name: "Midnight Blue",
        blurb: "Calm deep blue without decorations",
        group: "Classic",
        pal: look(0x0C1020, 0xE6EBFA, 0x7AA2F7, 0xBB9AF7, 0x9ECE6A),
        ribbon: &[hex(0x3D59A1), hex(0x7AA2F7), hex(0xBB9AF7), hex(0x7AA2F7), hex(0x3D59A1)],
        deco: &[],
        ears: false,
    },
    Theme {
        id: "graphite",
        name: "Graphite",
        blurb: "Neutral grey with one clean blue",
        group: "Classic",
        pal: look(0x141517, 0xECEDEF, 0x6CB2FF, 0xFFB870, 0xB79CFF),
        ribbon: &[hex(0x3A3D42), hex(0x6A6F78), hex(0x6CB2FF), hex(0x6A6F78), hex(0x3A3D42)],
        deco: &[],
        ears: false,
    },
    Theme {
        id: "oled",
        name: "Pure Black",
        blurb: "True black for OLED screens",
        group: "Classic",
        pal: look(0x000000, 0xF0F0F2, 0x9CC2FF, 0xFFA6BC, 0x8FE3C0),
        ribbon: &[hex(0x9CC2FF), hex(0xF0F0F2), hex(0xFFA6BC)],
        deco: &[],
        ears: false,
    },
    Theme {
        id: "arctic",
        name: "Arctic",
        blurb: "Cool slate and frosty blue",
        group: "Classic",
        pal: look(0x171D28, 0xE8EEF6, 0x88D0E8, 0xF0B48A, 0xB9A4E8),
        ribbon: &[hex(0x5E81AC), hex(0x88D0E8), hex(0xE8EEF6), hex(0x88D0E8), hex(0x5E81AC)],
        deco: &[Deco::Snow],
        ears: false,
    },
    Theme {
        id: "coffee",
        name: "Coffee",
        blurb: "Dark roast, caramel and cream",
        group: "Classic",
        pal: look(0x18110D, 0xF6EDE4, 0xE8B27A, 0x9CCFB0, 0x9DB8F0),
        ribbon: &[hex(0x5A3A26), hex(0xA9713F), hex(0xE8B27A), hex(0xF6E3C8), hex(0xA9713F)],
        deco: &[],
        ears: false,
    },
    Theme {
        id: "rose-gold",
        name: "Rose Gold",
        blurb: "Dusky rose with a golden edge",
        group: "Classic",
        pal: look(0x1A1215, 0xF8EEF0, 0xF5AFA6, 0xEFDB77, 0xA9C8F5),
        ribbon: &[hex(0xB76E79), hex(0xF5AFA6), hex(0xF9DDD2), hex(0xE9CF8C), hex(0xB76E79)],
        deco: &[Deco::Sparkles],
        ears: false,
    },
    Theme {
        id: "ocean",
        name: "Ocean",
        blurb: "Deep water, gentle waves and bubbles",
        group: "Nature",
        pal: look(0x061722, 0xE4F4FA, 0x45D5E6, 0xFFB58A, 0x93A9FF),
        ribbon: &[hex(0x0B5D7A), hex(0x1C9DB8), hex(0x45D5E6), hex(0xA8F0F2), hex(0xFFB58A)],
        deco: &[Deco::Waves, Deco::Bubbles],
        ears: false,
    },
    Theme {
        id: "forest",
        name: "Forest",
        blurb: "Mossy green hills and drifting leaves",
        group: "Nature",
        pal: look(0x0C1610, 0xEAF5EC, 0x7EDC8E, 0xE9CF7A, 0x8CC9F0),
        ribbon: &[hex(0x2F5D3A), hex(0x4E9A5B), hex(0x7EDC8E), hex(0xC9E8A2), hex(0xE9CF7A)],
        deco: &[Deco::Peaks, Deco::Leaves],
        ears: false,
    },
    Theme {
        id: "sunset",
        name: "Sunset",
        blurb: "Orange and rose over purple hills",
        group: "Nature",
        pal: look(0x1B1022, 0xFBEFF2, 0xFF9E6B, 0xFF7FB0, 0xB9A2FF),
        ribbon: &[hex(0x5B2A6E), hex(0xB0457B), hex(0xFF7FB0), hex(0xFF9E6B), hex(0xFFD27A)],
        deco: &[Deco::Peaks],
        ears: false,
    },
    Theme {
        id: "aurora",
        name: "Northern Lights",
        blurb: "Green and violet light on a starry night",
        group: "Nature",
        pal: look(0x07131C, 0xE8F6F4, 0x6FF0B5, 0xB394FF, 0x6FCBFF),
        ribbon: &[hex(0x2A6F7A), hex(0xB394FF), hex(0x6FCBFF), hex(0x6FF0B5), hex(0xE8F6F4)],
        deco: &[Deco::Peaks, Deco::Stars],
        ears: false,
    },
    Theme {
        id: "rain",
        name: "Rainy Day",
        blurb: "Slate blue with soft falling rain",
        group: "Nature",
        pal: look(0x111820, 0xE7EDF5, 0x86B6F0, 0xF2D28A, 0xA8E6A0),
        ribbon: &[hex(0x34506E), hex(0x5D86B5), hex(0x86B6F0), hex(0xBFD7F2), hex(0xF2D28A)],
        deco: &[Deco::Rain],
        ears: false,
    },
    Theme {
        id: "snow",
        name: "First Snow",
        blurb: "Icy blue with slow snowflakes",
        group: "Nature",
        pal: look(0x0F1826, 0xF0F6FC, 0xB0DCFF, 0xFFA9B5, 0xA392FF),
        ribbon: &[hex(0x7FB2E0), hex(0xB0DCFF), hex(0xFFFFFF), hex(0xB0DCFF), hex(0xFFA9B5)],
        deco: &[Deco::Snow],
        ears: false,
    },
    Theme {
        id: "sakura",
        name: "Cherry Blossom",
        blurb: "Petals drifting through a spring night",
        group: "Nature",
        pal: look(0x190F15, 0xFBEFF4, 0xFFB7C5, 0xA8E6CF, 0xC3B5FF),
        ribbon: &[hex(0xE07A95), hex(0xFFB7C5), hex(0xFFE3EA), hex(0xFFB7C5), hex(0xA8E6CF)],
        deco: &[Deco::Petals],
        ears: false,
    },
    Theme {
        id: "desert",
        name: "Golden Hour",
        blurb: "Warm sand dunes and a low sun",
        group: "Nature",
        pal: look(0x1B140B, 0xFAF2E4, 0xF7C768, 0xF07F78, 0x8FD0C8),
        ribbon: &[hex(0xA8503F), hex(0xF07F78), hex(0xD9954A), hex(0xF7C768), hex(0xFFE3A3)],
        deco: &[Deco::Peaks],
        ears: false,
    },
    Theme {
        id: "storm",
        name: "Thunderstorm",
        blurb: "Violet clouds and bright lightning",
        group: "Nature",
        pal: look(0x121020, 0xEFEDF8, 0xFFE36B, 0x9F92FF, 0x6FE0F0),
        ribbon: &[hex(0x3A3563), hex(0x6A5FB8), hex(0x9F92FF), hex(0xFFE36B), hex(0x6FE0F0)],
        deco: &[Deco::Bolts, Deco::Rain],
        ears: false,
    },
    Theme {
        id: "winter",
        name: "Winter",
        blurb: "Ice blue nights over snowy hills",
        group: "Seasons",
        pal: look(0x0B1A2C, 0xF1F7FF, 0x86C5FF, 0xC9BBFF, 0xFFD9A0),
        ribbon: &[hex(0x5B8FCB), hex(0x86C5FF), hex(0xF4FAFF), hex(0xC9BBFF), hex(0xE3EEFF)],
        deco: &[Deco::Peaks, Deco::Snow],
        ears: false,
    },
    Theme {
        id: "spring",
        name: "Spring",
        blurb: "Fresh green with blossom in the wind",
        group: "Seasons",
        pal: look(0x0F1B14, 0xF3FBF3, 0x9BE58A, 0xFFB0CF, 0xFFE08A),
        ribbon: &[hex(0x4FA35A), hex(0x9BE58A), hex(0xFFFFFF), hex(0xFFB0CF), hex(0xFFE08A)],
        deco: &[Deco::Peaks, Deco::Petals],
        ears: false,
    },
    Theme {
        id: "summer",
        name: "Summer",
        blurb: "Sunshine over a turquoise sea",
        group: "Seasons",
        pal: look(0x0A1C28, 0xFFF9EC, 0xFFD45C, 0x4FDCD0, 0xFF9E8A),
        ribbon: &[hex(0x1C9DB8), hex(0x4FDCD0), hex(0xFFF3C9), hex(0xFFD45C), hex(0xFF9E8A)],
        deco: &[Deco::Waves, Deco::Suns, Deco::Bubbles],
        ears: false,
    },
    Theme {
        id: "autumn",
        name: "Autumn",
        blurb: "Amber leaves over russet hills",
        group: "Seasons",
        pal: look(0x1A100A, 0xFBF1E6, 0xF5924A, 0xF2D27C, 0xA9C987),
        ribbon: &[hex(0x8F3A1C), hex(0xA9C987), hex(0xF5924A), hex(0xF2D27C), hex(0xFFB65C)],
        deco: &[Deco::Peaks, Deco::Leaves],
        ears: false,
    },
    Theme {
        id: "halloween",
        name: "Halloween",
        blurb: "Pumpkins and bats on a purple night",
        group: "Seasons",
        pal: look(0x140A20, 0xF7F0FC, 0xFF8A2B, 0x9BE84F, 0xC08CFF),
        ribbon: &[hex(0x5F2F94), hex(0xC08CFF), hex(0x9BE84F), hex(0xFFC04D), hex(0xFF8A2B)],
        deco: &[Deco::Peaks, Deco::Pumpkins, Deco::Bats],
        ears: false,
    },
    Theme {
        id: "christmas",
        name: "Christmas",
        blurb: "Pine green and holly red with snow",
        group: "Seasons",
        pal: look(0x0A1B14, 0xF7FBF4, 0x7FE0A0, 0xFF8578, 0xF8D477),
        ribbon: &[hex(0x2F9E5B), hex(0xFFFFFF), hex(0xD63B3B), hex(0xFFFFFF), hex(0xF8D477)],
        deco: &[Deco::Peaks, Deco::Trees, Deco::Baubles, Deco::Snow],
        ears: false,
    },
    Theme {
        id: "new-year",
        name: "New Year",
        blurb: "Champagne gold and midnight fireworks",
        group: "Seasons",
        pal: look(0x0A0C1E, 0xF6F4FF, 0xFFD98A, 0x8FB4FF, 0xFF9AD0),
        ribbon: &[hex(0x8FB4FF), hex(0xFFD98A), hex(0xFFFFFF), hex(0xFFD98A), hex(0xFF9AD0)],
        deco: &[Deco::Fireworks, Deco::Stars],
        ears: false,
    },
    Theme {
        id: "crimson",
        name: "Crimson",
        blurb: "Bold red on black, nothing extra",
        group: "Gaming",
        pal: look(0x130A0C, 0xF8ECEE, 0xFF6673, 0xF5C86B, 0x8FB8FF),
        ribbon: &[hex(0x5E0F1A), hex(0xA81C2E), hex(0xFF6673), hex(0xA81C2E), hex(0x5E0F1A)],
        deco: &[],
        ears: false,
    },
    Theme {
        id: "stealth",
        name: "Stealth",
        blurb: "Matte black with one orange light",
        group: "Gaming",
        pal: look(0x101112, 0xECECEC, 0xFF9D42, 0x9FB4C8, 0x9BE38F),
        ribbon: &[hex(0x2A2C2F), hex(0x55595F), hex(0xFF9D42), hex(0x55595F), hex(0x2A2C2F)],
        deco: &[],
        ears: false,
    },
    Theme {
        id: "electric",
        name: "Electric Blue",
        blurb: "Bright blue and yellow lightning",
        group: "Gaming",
        pal: look(0x080D1F, 0xE9EEFF, 0x5AA2FF, 0xFFE14D, 0xFF86B4),
        ribbon: &[hex(0x1D3FBF), hex(0x5AA2FF), hex(0xE9EEFF), hex(0xFFE14D), hex(0x5AA2FF)],
        deco: &[Deco::Bolts],
        ears: false,
    },
    Theme {
        id: "toxic",
        name: "Toxic",
        blurb: "Acid green slime on near black",
        group: "Gaming",
        pal: look(0x0A100A, 0xEEF8E8, 0xB6F23C, 0x6FE3FF, 0xFF8AD0),
        ribbon: &[hex(0x3C5A0E), hex(0x7DB51C), hex(0xB6F23C), hex(0xE4FF9A), hex(0x6FE3FF)],
        deco: &[Deco::Bubbles],
        ears: false,
    },
    Theme {
        id: "volcano",
        name: "Volcano",
        blurb: "Hot lava with floating embers",
        group: "Gaming",
        pal: look(0x170C08, 0xFBEEE6, 0xFF8347, 0xFFD25E, 0x8FC7FF),
        ribbon: &[hex(0x6B1D0C), hex(0xC8401A), hex(0xFF8347), hex(0xFFD25E), hex(0xFFF0C2)],
        deco: &[Deco::Peaks, Deco::Embers],
        ears: false,
    },
    Theme {
        id: "gold",
        name: "Champion",
        blurb: "Black and gold, like a trophy",
        group: "Gaming",
        pal: look(0x130F07, 0xF9F3E3, 0xFFCB45, 0xDB9558, 0x8CC6F5),
        ribbon: &[hex(0x7A5A14), hex(0xC9971F), hex(0xFFCB45), hex(0xFFE9A8), hex(0xDB9558)],
        deco: &[Deco::Stars],
        ears: false,
    },
    Theme {
        id: "galaxy",
        name: "Galaxy",
        blurb: "Planets and stars in purple space",
        group: "Gaming",
        pal: look(0x0F0A20, 0xF0EBFF, 0xB08CFF, 0xFF8FC8, 0x6FDCFF),
        ribbon: &[hex(0x2E1F66), hex(0x6A45C9), hex(0xB08CFF), hex(0xFF8FC8), hex(0x6FDCFF)],
        deco: &[Deco::Planets, Deco::Stars],
        ears: false,
    },
    Theme {
        id: "arcade",
        name: "Arcade",
        blurb: "Pixel invaders in bright cabinet colours",
        group: "Gaming",
        pal: look(0x0C0A18, 0xF0EFFA, 0xFF6F9F, 0xFFE14D, 0x4FD8FF),
        ribbon: &[hex(0xFF6F9F), hex(0xFFE14D), hex(0x5BE37D), hex(0x4FD8FF), hex(0xB07BFF)],
        deco: &[Deco::Pixels],
        ears: false,
    },
    Theme {
        id: "neon-city",
        name: "Neon City",
        blurb: "Yellow signs, cyan lights and rain",
        group: "Gaming",
        pal: look(0x0B0D14, 0xF2F4EE, 0xF2EE3A, 0x35E0F0, 0xFF7396),
        ribbon: &[hex(0xF2EE3A), hex(0x35E0F0), hex(0x14181F), hex(0xFF7396), hex(0xF2EE3A)],
        deco: &[Deco::Rain],
        ears: false,
    },
    Theme {
        id: "cyber-kitty",
        name: "Hacker Cat",
        blurb: "Terminal green and hot magenta",
        group: "Gaming",
        pal: look(0x050C08, 0xE6FFF2, 0x39FF88, 0xFF66DA, 0x40C8FF),
        ribbon: &[hex(0x39FF88), hex(0x0E3B22), hex(0xFF66DA), hex(0x0E3B22), hex(0x39FF88)],
        deco: &[Deco::Paws, Deco::Pixels],
        ears: true,
    },
    Theme {
        id: "vaporwave",
        name: "Retro Sunset",
        blurb: "Eighties pink and blue on a neon grid",
        group: "Gaming",
        pal: look(0x120A20, 0xFDF3FF, 0xFF71CE, 0x2BD4FF, 0x05FFA1),
        ribbon: &[hex(0xFF71CE), hex(0xB967FF), hex(0x01CDFE), hex(0x05FFA1), hex(0xFFFB96)],
        deco: &[Deco::Grid, Deco::Stars],
        ears: false,
    },
    Theme {
        id: "furry",
        name: "Furry",
        blurb: "Apricot foxes and mint paws on deep violet",
        group: "Cute",
        pal: look(0x150F24, 0xFAF1FF, 0xFFB36E, 0x66E5CB, 0xC29BFF),
        ribbon: &[hex(0x8156D9), hex(0xC29BFF), hex(0xFFE3C2), hex(0xFFB36E), hex(0x66E5CB)],
        deco: &[Deco::Fox, Deco::Paws],
        ears: true,
    },
    Theme {
        id: "catgirl",
        name: "Catgirl",
        blurb: "Strawberry pink, lilac and paw prints",
        group: "Cute",
        pal: look(0x170F1A, 0xF6EEF8, 0xFFB3D9, 0xC9A7FF, 0xFFD59E),
        ribbon: &[hex(0xFFB3D9), hex(0xC9A7FF), hex(0xFFF4FA), hex(0xC9A7FF), hex(0xFFB3D9)],
        deco: &[Deco::Paws, Deco::Fish],
        ears: true,
    },
    Theme {
        id: "femboy",
        name: "Femboy",
        blurb: "Pink and baby blue, hearts and stripes",
        group: "Cute",
        pal: look(0x120D19, 0xF8F0FA, 0xF4A6D7, 0x8FD8F8, 0xFFDF9E),
        ribbon: &[hex(0xD260A5), hex(0xE4AFCD), hex(0xFEFEFE), hex(0x57CEF8), hex(0xFEFEFE), hex(0xE4AFCD), hex(0xD260A5)],
        deco: &[Deco::Hearts, Deco::Stripes, Deco::Bows],
        ears: false,
    },
    Theme {
        id: "neko-night",
        name: "Neon Cat",
        blurb: "Neon pink ears under an indigo moon",
        group: "Cute",
        pal: look(0x0C0A1E, 0xEDEBFF, 0xFF5FA8, 0x8F7BFF, 0x7FE7FF),
        ribbon: &[hex(0xFF7EB6), hex(0x9D8CFF), hex(0x7FE7FF), hex(0x9D8CFF), hex(0xFF7EB6)],
        deco: &[Deco::Paws, Deco::Moons, Deco::Stars],
        ears: true,
    },
    Theme {
        id: "bubblegum",
        name: "Bubblegum",
        blurb: "Bubblegum pink and fresh mint",
        group: "Cute",
        pal: look(0x190E1A, 0xFFF0FB, 0xFF8FCF, 0x8FF0E0, 0xFFE08A),
        ribbon: &[hex(0xFF8FCF), hex(0xFFC2E6), hex(0xFFFFFF), hex(0xBDF7EE), hex(0x8FF0E0)],
        deco: &[Deco::Hearts, Deco::Bubbles],
        ears: false,
    },
    Theme {
        id: "strawberry-milk",
        name: "Strawberry Milk",
        blurb: "Soft strawberry with dots and bows",
        group: "Cute",
        pal: look(0x1C1015, 0xFFF2F6, 0xFF9AB5, 0xB8E0FF, 0xFFDFA0),
        ribbon: &[hex(0xFF6F96), hex(0xFF9AB5), hex(0xFFE3EC), hex(0xFFFFFF), hex(0xFFE3EC)],
        deco: &[Deco::Dots, Deco::Bows, Deco::Hearts],
        ears: false,
    },
    Theme {
        id: "peach",
        name: "Peach Soda",
        blurb: "Fizzy peach, coral and cream",
        group: "Cute",
        pal: look(0x1C110E, 0xFFF2EB, 0xFFB08F, 0xFF6F8F, 0xA6DDF0),
        ribbon: &[hex(0xFF8296), hex(0xFFB08F), hex(0xFFD9B8), hex(0xFFF2DC), hex(0xFFB08F)],
        deco: &[Deco::Bubbles, Deco::Dots],
        ears: false,
    },
    Theme {
        id: "lavender",
        name: "Lavender",
        blurb: "Quiet lilac with a hint of blush",
        group: "Cute",
        pal: look(0x130F1C, 0xF4F0FF, 0xC3AEF0, 0xF7BFCB, 0xA0E7E5),
        ribbon: &[hex(0x9A7FD1), hex(0xC3AEF0), hex(0xF4F0FF), hex(0xF7BFCB), hex(0xC3AEF0)],
        deco: &[Deco::Sparkles],
        ears: false,
    },
    Theme {
        id: "mint-choco",
        name: "Mint Chocolate",
        blurb: "Mint ice cream with chocolate chips",
        group: "Cute",
        pal: look(0x17110C, 0xF4FFF9, 0x98F5D2, 0xD7A57E, 0xFFC1D9),
        ribbon: &[hex(0x98F5D2), hex(0xC9FBE8), hex(0x6B4A33), hex(0xC9FBE8), hex(0x98F5D2)],
        deco: &[Deco::Dots],
        ears: false,
    },
    Theme {
        id: "honey",
        name: "Honey Bee",
        blurb: "Golden honey and little honeycombs",
        group: "Cute",
        pal: look(0x19130A, 0xFFF7E3, 0xFFC94D, 0xFFE9B0, 0xFF8A7A),
        ribbon: &[hex(0x3A2A0C), hex(0xFFC94D), hex(0x3A2A0C), hex(0xFFC94D), hex(0x3A2A0C)],
        deco: &[Deco::Combs],
        ears: false,
    },
    Theme {
        id: "kitsune",
        name: "Little Fox",
        blurb: "Fox orange, cream and maple leaves",
        group: "Cute",
        pal: look(0x180F0A, 0xFFF4EA, 0xFFA45B, 0xFFE1B5, 0x9AD4C0),
        ribbon: &[hex(0xFF7A2F), hex(0xFFA45B), hex(0xFFE1B5), hex(0xFFFAF3), hex(0xFFE1B5)],
        deco: &[Deco::Leaves, Deco::Paws],
        ears: true,
    },
    Theme {
        id: "ghost",
        name: "Spooky Cute",
        blurb: "Friendly ghosts and pumpkin orange",
        group: "Cute",
        pal: look(0x130D1A, 0xF6F0FA, 0xFFA14A, 0xB18CFF, 0x8FE39A),
        ribbon: &[hex(0xFFA14A), hex(0x2B1B3D), hex(0xB18CFF), hex(0x2B1B3D), hex(0x8FE39A)],
        deco: &[Deco::Ghosts, Deco::Moons],
        ears: false,
    },
    Theme {
        id: "magical-girl",
        name: "Magical Girl",
        blurb: "Gold stars, moons and violet sparkles",
        group: "Cute",
        pal: look(0x140B20, 0xF7F0FF, 0xFFD36E, 0xE58BFF, 0x8FD3FF),
        ribbon: &[hex(0xFFD36E), hex(0xE58BFF), hex(0xFFFDF2), hex(0xE58BFF), hex(0xFFD36E)],
        deco: &[Deco::Stars, Deco::Moons, Deco::Sparkles],
        ears: false,
    },
    Theme {
        id: "idol",
        name: "Pop Star",
        blurb: "Hot pink, aqua and music notes",
        group: "Cute",
        pal: look(0x0F0B19, 0xF5F2FF, 0xFF6BA9, 0x5FF2E6, 0xFFE66D),
        ribbon: &[hex(0xFF5FA2), hex(0xC77DFF), hex(0x5FF2E6), hex(0xC77DFF), hex(0xFF5FA2)],
        deco: &[Deco::Notes, Deco::Stars],
        ears: false,
    },
    Theme {
        id: "rainbow",
        name: "Rainbow",
        blurb: "All six stripes of the pride flag",
        group: "Pride",
        pal: look(0x101116, 0xF6F6F8, 0xFF9548, 0x5EA8FF, 0xB98AE8),
        ribbon: &[hex(0xE40303), hex(0xFF8C00), hex(0xFFED00), hex(0x008026), hex(0x24408E), hex(0x732982)],
        deco: &[Deco::Hearts],
        ears: false,
    },
    Theme {
        id: "lesbian",
        name: "Lesbian",
        blurb: "Sunset orange to deep rose",
        group: "Pride",
        pal: look(0x170E10, 0xF7F2F2, 0xFF9A56, 0xDB70AE, 0xC9B6FF),
        ribbon: &[hex(0xD52D00), hex(0xFF9A56), hex(0xFFFFFF), hex(0xD362A4), hex(0xA30262)],
        deco: &[Deco::Hearts],
        ears: false,
    },
    Theme {
        id: "bi",
        name: "Bisexual",
        blurb: "Magenta, lavender and royal blue",
        group: "Pride",
        pal: look(0x110E1C, 0xF4F2FA, 0xEE66B0, 0x7D9BFF, 0xBE96E4),
        ribbon: &[hex(0xD60270), hex(0xD60270), hex(0x9B4F96), hex(0x0038A8), hex(0x0038A8)],
        deco: &[Deco::Hearts],
        ears: false,
    },
    Theme {
        id: "pan",
        name: "Pansexual",
        blurb: "Pink, yellow and sky blue",
        group: "Pride",
        pal: look(0x130F19, 0xF6F6F6, 0xFF6BB4, 0x4FC3FF, 0xFFE45C),
        ribbon: &[hex(0xFF218C), hex(0xFFD800), hex(0x21B1FF)],
        deco: &[Deco::Sparkles],
        ears: false,
    },
    Theme {
        id: "nonbinary",
        name: "Non-binary",
        blurb: "Yellow, white, purple and black",
        group: "Pride",
        pal: look(0x131019, 0xF6F4FA, 0xFCF434, 0xBC90E8, 0x9EE6A0),
        ribbon: &[hex(0xFCF434), hex(0xFFFFFF), hex(0x9C59D1), hex(0x2C2C2C)],
        deco: &[Deco::Stars],
        ears: false,
    },
    Theme {
        id: "ace",
        name: "Asexual",
        blurb: "Purple, white and grey",
        group: "Pride",
        pal: look(0x131014, 0xF4F4F6, 0xC08CE6, 0xA3AFBE, 0x9AD0FF),
        ribbon: &[hex(0x000000), hex(0xA3A3A3), hex(0xFFFFFF), hex(0x800080)],
        deco: &[Deco::Sparkles],
        ears: false,
    },
    Theme {
        id: "genderfluid",
        name: "Genderfluid",
        blurb: "Pink, white, violet, black and blue",
        group: "Pride",
        pal: look(0x120F1C, 0xF6F3FA, 0xFF82AC, 0x8D97FF, 0xD876EE),
        ribbon: &[hex(0xFF76A4), hex(0xFFFFFF), hex(0xC011D7), hex(0x000000), hex(0x2F3CBE)],
        deco: &[Deco::Bubbles],
        ears: false,
    },
];

static WORN: RwLock<Option<Arc<Skin>>> = RwLock::new(None);
static PALETTE: RwLock<Option<Palette>> = RwLock::new(None);
static ROUND: AtomicU32 = AtomicU32::new(1.0f32.to_bits());

pub fn now() -> Arc<Skin> {
    let worn = WORN.read().ok().and_then(|s| s.clone());
    worn.unwrap_or_else(|| Arc::new(Skin::of(&THEMES[0])))
}

pub fn rounded(n: u8) -> u8 {
    let by = f32::from_bits(ROUND.load(Ordering::Relaxed));
    match n {
        0 => 0,
        255 if by >= 1.0 => 255,
        255 => (18.0 * by).round() as u8,
        n => (f32::from(n) * by).round().min(254.0) as u8,
    }
}

pub fn palette() -> Palette {
    PALETTE.read().ok().and_then(|p| *p).unwrap_or(THEMES[0].pal)
}

pub fn find(id: &str) -> usize {
    THEMES.iter().position(|t| t.id == id).unwrap_or(0)
}

pub fn wear(ctx: &egui::Context, skin: Skin) {
    let skin = Arc::new(skin);
    ROUND.store(skin.round.to_bits(), Ordering::Relaxed);
    if let Ok(mut p) = PALETTE.write() {
        *p = Some(skin.pal);
    }
    let before = WORN.write().ok().and_then(|mut w| w.replace(skin.clone()));
    if before.map(|b| b.letters.names()).unwrap_or_default() != skin.letters.names() {
        crate::theme::set_letters(ctx, &skin.letters);
    }
    crate::theme::apply_style(ctx);
    ctx.request_repaint();
}

pub fn has_motion(deco: &[Deco]) -> bool {
    deco.iter().any(|d| d.animated())
}

fn rnd(seed: u32) -> f32 {
    let mut x = seed.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    x = x.wrapping_mul(0x297A_2D39);
    x ^= x >> 15;
    (x >> 8) as f32 / (1u32 << 24) as f32
}

#[derive(Default)]
pub struct Motion {
    pub time: f64,
    pub on: bool,
    seen: f64,
    touched: f64,
}

impl Motion {
    const REST: f64 = 20.0;

    pub fn tick(&mut self, now: f64, focused: bool, touched: bool) {
        if touched {
            self.touched = now;
        }
        let step = (now - self.seen).clamp(0.0, 0.1);
        self.seen = now;
        self.on = focused && now - self.touched < Self::REST;
        if self.on {
            self.time += step;
        }
    }
}

pub struct DecoOpts {
    pub time: f32,
    pub animate: bool,
    pub density: f32,
    pub strength: f32,
}

pub fn scatter(p: &Painter, rect: Rect, deco: &[Deco], o: &DecoOpts, seed: u32) {
    let kinds: Vec<Deco> = deco.iter().copied().filter(|d| !d.is_scene()).collect();
    let pal = palette();
    scatter_of(p, rect, &kinds, [pal.accent, pal.accent2, pal.hi], pal.bg0, o, seed);
}

pub fn scatter_of(p: &Painter, rect: Rect, kinds: &[Deco], tints: [Color32; 3], bg: Color32, o: &DecoOpts, seed: u32) {
    if kinds.is_empty() || o.density <= 0.0 {
        return;
    }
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
            let mut size = 9.0 + rnd(k ^ 11) * 14.0;
            let mut c = Pos2::new(rect.left() + (gx as f32 + rnd(k ^ 3)) * cell, rect.top() + (gy as f32 + rnd(k ^ 5)) * cell);
            let rot = (rnd(k ^ 13) - 0.5) * 1.2;
            let col_pick = rnd(k ^ 17);
            let base = tints[usize::from(col_pick >= 0.45) + usize::from(col_pick >= 0.85)];
            let mut alpha = o.strength * (0.55 + rnd(k ^ 19) * 0.45);
            let mut spin = rot;
            if o.animate && kind.animated() {
                let ph = rnd(k ^ 23) * TAU;
                match kind {
                    Deco::Rain => {
                        let h = rect.height() + cell;
                        let fallen = o.time * (70.0 + rnd(k ^ 29) * 50.0);
                        c.y = rect.top() + (c.y - rect.top() + fallen).rem_euclid(h) - cell * 0.5;
                    }
                    Deco::Petals | Deco::Leaves | Deco::Snow => {
                        let speed = 10.0 + rnd(k ^ 29) * 14.0;
                        let h = rect.height() + cell;
                        let y = (c.y - rect.top() + o.time * speed).rem_euclid(h);
                        c.y = rect.top() + y - cell * 0.5;
                        c.x += (o.time * 0.6 + ph).sin() * 10.0;
                        spin += o.time * 0.5 + ph;
                    }
                    Deco::Bubbles | Deco::Hearts | Deco::Embers | Deco::Ghosts => {
                        let speed = 6.0 + rnd(k ^ 29) * 8.0;
                        let h = rect.height() + cell;
                        let y = (c.y - rect.top() - o.time * speed).rem_euclid(h);
                        c.y = rect.top() + y - cell * 0.5;
                        c.x += (o.time * 0.8 + ph).sin() * 4.0;
                    }
                    Deco::Bats => {
                        let speed = 12.0 + rnd(k ^ 29) * 16.0;
                        let w = rect.width() + cell;
                        c.x = rect.left() + (c.x - rect.left() + o.time * speed).rem_euclid(w) - cell * 0.5;
                        c.y += (o.time * 1.4 + ph).sin() * 7.0;
                        spin = (o.time * 1.4 + ph).cos() * 0.3;
                    }
                    Deco::Baubles => spin = (o.time * 1.3 + ph).sin() * 0.35,
                    Deco::Suns => spin += o.time * 0.25,
                    Deco::Fireworks => {
                        let t = (o.time * (0.22 + rnd(k ^ 29) * 0.12) + rnd(k ^ 31)).fract();
                        size *= 0.3 + 1.5 * (1.0 - (1.0 - t).powi(3));
                        alpha *= 1.7 * (1.0 - t * t);
                    }
                    _ => alpha *= 0.55 + 0.45 * (o.time * 1.6 + ph).sin().abs(),
                }
            }
            if !rect.expand(size).contains(c) {
                continue;
            }
            draw(p, kind, c, size, spin, base.gamma_multiply(alpha.clamp(0.0, 1.0)), bg);
        }
    }
}

pub fn header_art(p: &Painter, rect: Rect, deco: &[Deco], ribbon: &[Color32], pal: &Palette, o: &DecoOpts) {
    for d in deco {
        match d {
            Deco::Stripes => {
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
            Deco::Waves => {
                for (i, col) in [pal.accent2, pal.accent, pal.accent].into_iter().enumerate() {
                    let i = i as f32;
                    let drift = if o.animate { o.time * (0.5 - i * 0.12) } else { 0.0 };
                    let base = 0.34 - i * 0.09;
                    let height = |x: f32| base + 0.05 * (x * (9.0 + i * 3.0) + drift + i * 2.1).sin() + 0.02 * (x * 23.0 - drift).sin();
                    ridge(p, rect, col.gamma_multiply((0.22 + i * 0.1) * o.strength * 2.0), height);
                }
            }
            Deco::Peaks => {
                let (land, sky) = (*ribbon.first().unwrap_or(&pal.accent2), *ribbon.last().unwrap_or(&pal.accent));
                let sun = Pos2::new(rect.left() + rect.width() * 0.3, rect.top() + rect.height() * 0.5);
                for (size, alpha) in [(0.34, 0.15), (0.24, 0.6)] {
                    p.circle_filled(sun, rect.height() * size, sky.gamma_multiply(alpha * o.strength * 2.0));
                }
                let far = |x: f32| 0.36 + 0.12 * (x * 7.0 + 0.6).sin() + 0.04 * (x * 19.0).sin();
                let near = |x: f32| 0.2 + 0.1 * (x * 5.0 + 2.6).sin() + 0.03 * (x * 15.0 + 1.0).sin();
                ridge(p, rect, lerp(pal.bg1, land, (2.0 * o.strength).min(1.0)), far);
                ridge(p, rect, lerp(pal.bg1, land, (1.1 * o.strength).min(1.0)), near);
            }
            _ => {}
        }
    }
}

fn ridge(p: &Painter, rect: Rect, col: Color32, height: impl Fn(f32) -> f32) {
    let steps = 56;
    let mut mesh = Mesh::default();
    for i in 0..=steps {
        let x = i as f32 / steps as f32;
        let at = rect.left() + rect.width() * x;
        let col = col.gamma_multiply(((1.0 - x) * 2.5).min(1.0));
        mesh.vertices.push(vert(Pos2::new(at, rect.bottom() - rect.height() * height(x)), col));
        mesh.vertices.push(vert(Pos2::new(at, rect.bottom()), col));
    }
    for a in (0..steps * 2).step_by(2) {
        mesh.add_triangle(a, a + 1, a + 2);
        mesh.add_triangle(a + 1, a + 3, a + 2);
    }
    p.add(Shape::mesh(mesh));
}

pub fn ears(p: &Painter, center: Pos2, radius: f32) {
    let pal = palette();
    ears_of(p, center, radius, [pal.accent, pal.accent2, pal.bg1]);
}

pub fn ears_of(p: &Painter, center: Pos2, radius: f32, [outer, inner, edge]: [Color32; 3]) {
    for side in [-1.0f32, 1.0] {
        let base_a = center + Vec2::angled(-PI / 2.0 + side * 0.95) * radius * 0.98;
        let base_b = center + Vec2::angled(-PI / 2.0 + side * 0.30) * radius * 0.98;
        let tip = center + Vec2::new(side * radius * 0.78, -radius * 1.45);
        p.add(Shape::convex_polygon(vec![base_a, tip, base_b], outer, Stroke::new(2.0, edge)));
        let inner_a = base_a + (tip - base_a) * 0.22 + (base_b - base_a) * 0.18;
        let inner_b = base_b + (tip - base_b) * 0.22 + (base_a - base_b) * 0.18;
        let inner_t = tip + (center - tip) * 0.18;
        p.add(Shape::convex_polygon(vec![inner_a, inner_t, inner_b], inner, Stroke::NONE));
    }
}

fn lerp(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

pub fn draw(p: &Painter, kind: Deco, c: Pos2, s: f32, rot: f32, col: Color32, bg: Color32) {
    let r = |v: Vec2| rotate(v, rot);
    match kind {
        Deco::Fox => {
            let at = |x, y| c + r(Vec2::new(x, y) * s);
            let mark = |points: &[(f32, f32)], ink| {
                p.add(Shape::convex_polygon(points.iter().map(|&(x, y)| at(x, y)).collect(), ink, Stroke::NONE));
            };
            let dark = bg.gamma_multiply(f32::from(col.a()) / 255.0);
            let light = Color32::from_white_alpha(col.a());
            for k in [-1.0, 1.0] {
                mark(&[(0.13 * k, -0.34), (0.83 * k, -1.0), (0.72 * k, 0.08)], col);
                mark(&[(0.41 * k, -0.37), (0.71 * k, -0.73), (0.62 * k, -0.13)], dark);
            }
            mark(&[(-0.96, 0.27), (-0.45, -0.46), (0.45, -0.46), (0.96, 0.27), (0.0, 0.91)], col);
            for k in [-1.0, 1.0] {
                mark(&[(0.96 * k, 0.27), (0.5 * k, 0.23), (0.0, 0.64), (0.0, 0.91)], light);
                ellipse(p, at(0.35 * k, 0.08), Vec2::new(0.08, 0.115) * s, rot, dark);
            }
            mark(&[(-0.16, 0.54), (0.16, 0.54), (0.0, 0.74)], dark);
        }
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
        Deco::Snow => {
            for i in 0..3 {
                let arm = Vec2::angled(rot + i as f32 * PI / 3.0) * s * 0.8;
                p.line_segment([c - arm, c + arm], Stroke::new(1.3, col));
                for end in [-1.0, 1.0] {
                    let from = c + arm * 0.55 * end;
                    for turn in [-PI / 4.0, PI / 4.0] {
                        p.line_segment([from, from + rotate(arm, turn) * 0.32 * end], Stroke::new(1.1, col));
                    }
                }
            }
        }
        Deco::Embers => {
            p.circle_filled(c, s * 0.42, col.gamma_multiply(0.3));
            p.circle_filled(c, s * 0.2, col);
        }
        Deco::Rain => {
            let fall = Vec2::new(-s * 0.18, s * 0.75);
            p.line_segment([c - fall, c + fall], Stroke::new(1.5, col));
        }
        Deco::Bolts => {
            let mut mesh = Mesh::default();
            for (x, y) in [(0.22, -1.0), (-0.5, 0.14), (0.08, 0.14), (-0.22, 1.0), (0.5, -0.14), (-0.08, -0.14)] {
                mesh.vertices.push(vert(c + rotate(Vec2::new(x, y) * s, rot * 0.4), col));
            }
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(3, 4, 5);
            p.add(Shape::mesh(mesh));
        }
        Deco::Planets => {
            p.circle_filled(c, s * 0.5, col);
            let ring = (0..=28).map(|i| {
                let t = TAU * i as f32 / 28.0;
                c + rotate(Vec2::new(t.cos() * s, t.sin() * s * 0.28), rot * 0.5 - 0.35)
            });
            p.add(Shape::line(ring.collect(), Stroke::new(1.5, col)));
        }
        Deco::Pixels => {
            let mut mesh = Mesh::default();
            let dot = s / 5.0;
            for (y, row) in INVADER.iter().enumerate() {
                for x in (0..8).filter(|x| row >> (7 - x) & 1 == 1) {
                    let at = c + Vec2::new(x as f32 - 4.0, y as f32 - 4.0) * dot;
                    mesh.add_colored_rect(Rect::from_min_size(at, Vec2::splat(dot)), col);
                }
            }
            p.add(Shape::mesh(mesh));
        }
        Deco::Combs => {
            let corners = (0..6).map(|i| c + Vec2::angled(PI / 6.0 + i as f32 * PI / 3.0) * s * 0.8).collect();
            p.add(Shape::closed_line(corners, Stroke::new(1.6, col)));
        }
        Deco::Ghosts => {
            let tilt = |x: f32, y: f32| c + rotate(Vec2::new(x, y) * s, rot * 0.25);
            let mut outline: Vec<Pos2> =
                (0..=12).map(|i| PI + PI * i as f32 / 12.0).map(|a| tilt(a.cos() * 0.6, a.sin() * 0.6 - 0.1)).collect();
            outline.extend(
                [(0.6, 0.75), (0.4, 0.55), (0.2, 0.75), (0.0, 0.55), (-0.2, 0.75), (-0.4, 0.55), (-0.6, 0.75)].map(|(x, y)| tilt(x, y)),
            );
            fan(p, c, &outline, col);
            for x in [-0.22, 0.22] {
                p.circle_filled(tilt(x, -0.15), s * 0.1, bg);
            }
        }
        Deco::Suns => {
            p.circle_filled(c, s * 0.42, col);
            for i in 0..8 {
                let ray = Vec2::angled(rot + i as f32 * PI / 4.0) * s;
                p.line_segment([c + ray * 0.6, c + ray], Stroke::new(s * 0.13, col));
            }
        }
        Deco::Pumpkins => {
            let at = |x: f32, y: f32| c + rotate(Vec2::new(x, y) * s, rot * 0.4);
            let mark = |points: &[(f32, f32)], ink| {
                p.add(Shape::convex_polygon(points.iter().map(|&(x, y)| at(x, y)).collect(), ink, Stroke::NONE));
            };
            mark(&[(-0.1, -0.42), (0.02, -0.82), (0.2, -0.82), (0.12, -0.42)], col);
            for (x, wide) in [(-0.44, 0.4), (0.44, 0.4), (0.0, 0.46)] {
                ellipse(p, at(x, 0.12), Vec2::new(wide, 0.58) * s, rot * 0.4, col);
            }
            for k in [-1.0, 1.0] {
                mark(&[(0.4 * k, 0.04), (0.14 * k, 0.04), (0.28 * k, -0.2)], bg);
            }
            mark(&[(-0.44, 0.22), (0.44, 0.22), (0.2, 0.46), (-0.2, 0.46)], bg);
        }
        Deco::Bats => {
            let half = [(0.12, -0.42), (0.2, -0.2), (0.4, -0.24), (1.05, -0.46), (0.88, 0.14), (0.6, 0.1), (0.5, 0.32), (0.26, 0.2)];
            let right = half.iter().map(|&(x, y)| (x, y));
            let left = half.iter().rev().map(|&(x, y)| (-x, y));
            let outline: Vec<Pos2> =
                right.chain([(0.0, 0.46)]).chain(left).chain([(0.0, -0.24)]).map(|(x, y)| c + r(Vec2::new(x, y) * s)).collect();
            fan(p, c, &outline, col);
        }
        Deco::Trees => {
            let at = |x: f32, y: f32| c + rotate(Vec2::new(x, y) * s, rot * 0.12);
            let mut mesh = Mesh::default();
            for (wide, top, low) in [(0.42, -1.0, -0.4), (0.6, -0.4, 0.2), (0.78, 0.2, 0.8)] {
                let first = mesh.vertices.len() as u32;
                let narrow = if top > -1.0 { wide * 0.38 } else { 0.0 };
                mesh.vertices.extend([(-narrow, top), (narrow, top), (wide, low), (-wide, low)].map(|(x, y)| vert(at(x, y), col)));
                mesh.add_triangle(first, first + 1, first + 2);
                mesh.add_triangle(first, first + 2, first + 3);
            }
            let first = mesh.vertices.len() as u32;
            mesh.vertices.extend([(-0.12, 0.8), (0.12, 0.8), (0.12, 1.05), (-0.12, 1.05)].map(|(x, y)| vert(at(x, y), col)));
            mesh.add_triangle(first, first + 1, first + 2);
            mesh.add_triangle(first, first + 2, first + 3);
            p.add(Shape::mesh(mesh));
        }
        Deco::Baubles => {
            let hook = c - Vec2::new(0.0, s * 0.75);
            let at = |x: f32, y: f32| hook + rotate(Vec2::new(x, y) * s, rot);
            p.line_segment([at(0.0, -0.5), at(0.0, 0.12)], Stroke::new(1.1, col));
            p.add(Shape::convex_polygon(vec![at(-0.14, 0.12), at(0.14, 0.12), at(0.14, 0.3), at(-0.14, 0.3)], col, Stroke::NONE));
            p.circle_filled(at(0.0, 0.82), s * 0.54, col);
            p.circle_filled(at(-0.2, 0.64), s * 0.11, bg.gamma_multiply(0.6));
        }
        Deco::Fireworks => {
            for i in 0..12 {
                let ray = Vec2::angled(rot + i as f32 * TAU / 12.0) * s * if i % 2 == 0 { 1.0 } else { 0.68 };
                p.line_segment([c + ray * 0.35, c + ray * 0.82], Stroke::new(1.3, col));
                p.circle_filled(c + ray, s * 0.075, col);
            }
        }
        Deco::Stripes | Deco::Grid | Deco::Waves | Deco::Peaks => {}
    }
}

const INVADER: [u8; 8] = [0x18, 0x3C, 0x7E, 0xDB, 0xFF, 0x24, 0x5A, 0xA5];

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
    let tips: Vec<Pos2> =
        (0..n * 2).map(|i| c + Vec2::angled(rot - PI / 2.0 + PI * i as f32 / n as f32) * if i % 2 == 0 { ro } else { ri }).collect();
    fan(p, c, &tips, col);
}

fn fan(p: &Painter, c: Pos2, outline: &[Pos2], col: Color32) {
    let mut mesh = Mesh::default();
    mesh.vertices.push(vert(c, col));
    mesh.vertices.extend(outline.iter().map(|at| vert(*at, col)));
    let n = outline.len() as u32;
    for i in 0..n {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    p.add(Shape::mesh(mesh));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_ids_unique_and_findable() {
        let mut ids: Vec<_> = THEMES.iter().map(|t| t.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), THEMES.len());
        for (i, t) in THEMES.iter().enumerate() {
            assert_eq!(find(t.id), i);
            assert!(t.ribbon.len() >= 3 && GROUPS.contains(&t.group), "{}", t.name);
            assert!(t.name.len() <= 20 && t.blurb.len() <= 46, "{} has to fit on its card", t.name);
        }
        assert_eq!(find("no-such-theme"), 0);
        let mut names: Vec<_> = THEMES.iter().map(|t| t.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), THEMES.len());
    }

    #[test]
    fn themes_from_older_versions_are_still_there() {
        for id in [
            "trans",
            "catgirl",
            "femboy",
            "neko-night",
            "sakura",
            "bubblegum",
            "magical-girl",
            "kitsune",
            "strawberry-milk",
            "idol",
            "cyber-kitty",
            "vaporwave",
            "lavender",
            "mint-choco",
            "lesbian",
            "bi",
            "pan",
            "nonbinary",
            "ace",
            "genderfluid",
            "rainbow",
            "midnight",
            "oled",
        ] {
            assert_eq!(THEMES[find(id)].id, id);
        }
    }

    #[test]
    fn everything_is_readable_in_every_theme() {
        let apart = |a: Color32, b: Color32| {
            let d = |x: u8, y: u8| (f32::from(x) - f32::from(y)).powi(2);
            (d(a.r(), b.r()) + d(a.g(), b.g()) + d(a.b(), b.b())).sqrt()
        };
        let mut wrong = vec![];
        for t in THEMES {
            let p = &t.pal;
            for (what, ink, on, least) in [
                ("text", p.text, p.bg3, 7.0),
                ("dim text", p.dim, p.bg2, 4.5),
                ("faint text", p.faint, p.bg1, 3.0),
                ("main accent", p.accent, p.bg2, 4.5),
                ("second accent", p.accent2, p.bg2, 4.5),
                ("music", p.music, p.bg2, 4.5),
                ("red", p.red, p.bg2, 4.5),
            ] {
                let found = colour::contrast(ink, on);
                if found < least {
                    wrong.push(format!("{}: {what} {found:.1}", t.name));
                }
            }
            let tracks = [("game", p.accent), ("chat", p.accent2), ("mic", p.hi), ("music", p.music)];
            for (i, (a, x)) in tracks.iter().enumerate() {
                for (b, y) in &tracks[i + 1..] {
                    if apart(*x, *y) < 60.0 {
                        wrong.push(format!("{}: {a} and {b} look alike ({:.0})", t.name, apart(*x, *y)));
                    }
                }
            }
        }
        for (i, a) in THEMES.iter().enumerate() {
            for b in &THEMES[i + 1..] {
                let gap = apart(a.pal.accent, b.pal.accent) + apart(a.pal.accent2, b.pal.accent2) + apart(a.pal.bg0, b.pal.bg0);
                if gap < 40.0 {
                    wrong.push(format!("{} and {} look alike ({gap:.0})", a.name, b.name));
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn decorations_rest_when_nobody_is_there_and_carry_on_where_they_stopped() {
        let mut m = Motion::default();
        let mut now = 0.0;
        let mut run = |m: &mut Motion, secs: f64, focused: bool| {
            for _ in 0..(secs * 25.0) as usize {
                now += 0.04;
                m.tick(now, focused, false);
            }
            now
        };
        run(&mut m, 10.0, true);
        assert!(m.on && (m.time - 10.0).abs() < 0.1);
        let at = run(&mut m, 60.0, true);
        assert!(!m.on && (m.time - 20.0).abs() < 0.1, "{}", m.time);
        let stopped = m.time;
        m.tick(at + 500.0, true, true);
        assert!(m.on && m.time - stopped < 0.11, "no jump: {} after {stopped}", m.time);
        m.tick(at + 500.04, false, false);
        assert!(!m.on);
    }
}

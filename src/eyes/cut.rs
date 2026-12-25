use super::look::{EDGE, Grid};
use crate::effects::Area;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Crop {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
}

pub fn grid_of(a: Area, (w, h): (u32, u32)) -> Grid {
    Grid::of((a.w * w as f32).max(1.0), (a.h * h as f32).max(1.0))
}

fn with_edge(a: Area, grid: Grid) -> Area {
    let (across, down) = (a.w / grid.cols as f32 * EDGE as f32, a.h / grid.rows as f32 * EDGE as f32);
    Area { x: a.x - across, y: a.y - down, w: a.w + 2.0 * across, h: a.h + 2.0 * down }
}

impl Crop {
    pub fn around(areas: &[(Area, Grid)], (w, h): (u32, u32)) -> Crop {
        let mut all = areas.iter().map(|(a, g)| with_edge(*a, *g));
        let first = all.next().unwrap_or(Area::FULL);
        let (l, t, r, b) = all.fold((first.x, first.y, first.x + first.w, first.y + first.h), |(l, t, r, b), a| {
            (l.min(a.x), t.min(a.y), r.max(a.x + a.w), b.max(a.y + a.h))
        });
        let low = |v: f32, all: u32| ((v * all as f32).floor() as i64 - 2).clamp(0, i64::from(all).max(16) - 16) as usize & !1;
        let high = |v: f32, all: u32, from: usize| {
            (((v * all as f32).ceil() as i64 + 2).clamp(from as i64 + 16, i64::from(all).max(16)) as usize - from) & !1
        };
        let (x, y) = (low(l, w), low(t, h));
        Crop { x, y, w: high(r, w, x), h: high(b, h, y) }
    }

    pub fn filter(self) -> String {
        format!("crop={}:{}:{}:{},showinfo=checksum=0,format=rgb24", self.w, self.h, self.x, self.y)
    }

    pub fn bytes(self) -> usize {
        self.w * self.h * 3
    }

    pub fn cut(self, rgb: &[u8], (w, h): (u32, u32), area: Area, grid: Grid) -> Vec<u8> {
        let a = with_edge(area, grid);
        let (cols, rows) = grid.size();
        let across = shares(a.x * w as f32 - self.x as f32, a.w * w as f32, cols, self.w);
        let down = shares(a.y * h as f32 - self.y as f32, a.h * h as f32, rows, self.h);
        let first = down.iter().map(|(from, _)| *from).min().unwrap_or(0);
        let last = down.iter().map(|(from, s)| from + s.len()).max().unwrap_or(0);
        let mut lines = vec![0.0f32; (last - first) * cols * 3];
        for (line, row) in lines.chunks_exact_mut(cols * 3).zip(first..last) {
            for (to, (from, share)) in line.as_chunks_mut::<3>().0.iter_mut().zip(&across) {
                let source = rgb[(row * self.w + from) * 3..].as_chunks::<3>().0;
                for (s, part) in source.iter().zip(share) {
                    (0..3).for_each(|c| to[c] += f32::from(s[c]) * part);
                }
            }
        }
        let mut out = Vec::with_capacity(grid.bytes());
        for (from, share) in &down {
            for i in 0..cols * 3 {
                let v: f32 = share.iter().enumerate().map(|(k, part)| lines[(from - first + k) * cols * 3 + i] * part).sum();
                out.push(v.round().clamp(0.0, 255.0) as u8);
            }
        }
        out
    }
}

fn shares(from: f32, length: f32, to: usize, all: usize) -> Vec<(usize, Vec<f32>)> {
    let step = length / to as f32;
    let reach = step.max(1.0);
    let one = |i: usize| {
        let middle = (from + (i as f32 + 0.5) * step - 0.5).clamp(0.0, all as f32 - 1.0);
        let first = (middle - reach).ceil().max(0.0) as usize;
        let last = ((middle + reach).floor() as usize).min(all - 1);
        let parts: Vec<f32> = (first..=last).map(|x| (1.0 - (x as f32 - middle).abs() / reach).max(0.0)).collect();
        let sum = parts.iter().sum::<f32>().max(1e-6);
        (first, parts.iter().map(|p| p / sum).collect())
    };
    (0..to).map(one).collect()
}

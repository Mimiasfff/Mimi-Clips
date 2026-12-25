use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;

pub const CELL: usize = 4;
pub const EDGE: usize = 1;
const ACROSS: usize = 2 * EDGE + 1;
const PLACES: usize = ACROSS * ACROSS;
const MIDDLE: usize = PLACES / 2;
const CELLS: f32 = 144.0;
const TURNS: usize = 8;
const COLORS: usize = 3;
const PARTS: usize = TURNS + COLORS;
const FAINT: f32 = 0.04;
const MOST: f32 = 0.5;
const COLOR: f32 = 0.35;
const SWEEPS: usize = 60;
const SOFT: f32 = 0.5;
const LESSONS: usize = 5;
const CLOSE: f32 = -0.9;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grid {
    pub cols: usize,
    pub rows: usize,
}

impl Grid {
    pub fn of(width: f32, height: f32) -> Grid {
        let long = (width / height).clamp(1.0 / 16.0, 16.0).sqrt();
        let side = |s: f32| (CELLS.sqrt() * s).round().clamp(3.0, 48.0) as usize;
        Grid { cols: side(long), rows: side(1.0 / long) }
    }

    pub fn size(self) -> (usize, usize) {
        ((self.cols + 2 * EDGE) * CELL, (self.rows + 2 * EDGE) * CELL)
    }

    pub fn bytes(self) -> usize {
        let (w, h) = self.size();
        w * h * 3
    }

    pub fn parts(self) -> usize {
        self.cols * self.rows * PARTS
    }
}

pub struct Map {
    grid: Grid,
    parts: Vec<f32>,
}

impl Map {
    pub fn of(grid: Grid, rgb: &[u8]) -> Map {
        let (w, h) = grid.size();
        let (cols, rows) = (w / CELL, h / CELL);
        let at = |x: usize, y: usize, c: usize| f32::from(rgb[(y * w + x) * 3 + c]) / 255.0;
        let mut turns = vec![0.0f32; cols * rows * TURNS];
        let mut colors = vec![0.0f32; cols * rows * COLORS];
        for y in 0..h {
            for x in 0..w {
                let cell = y / CELL * cols + x / CELL;
                (0..COLORS).for_each(|c| colors[cell * COLORS + c] += at(x, y, c) / (CELL * CELL) as f32);
                let slope = |c: usize| {
                    let dx = at((x + 1).min(w - 1), y, c) - at(x.saturating_sub(1), y, c);
                    (dx, at(x, (y + 1).min(h - 1), c) - at(x, y.saturating_sub(1), c))
                };
                let (dx, dy) = (0..COLORS).map(slope).max_by(|a, b| a.0.hypot(a.1).total_cmp(&b.0.hypot(b.1))).unwrap_or_default();
                let turn = (dy.atan2(dx) / TAU).rem_euclid(1.0) * TURNS as f32;
                let (cx, cy) = ((x as f32 + 0.5) / CELL as f32 - 0.5, (y as f32 + 0.5) / CELL as f32 - 0.5);
                for (col, a) in [(cx.floor(), 1.0 - cx.rem_euclid(1.0)), (cx.floor() + 1.0, cx.rem_euclid(1.0))] {
                    for (row, b) in [(cy.floor(), 1.0 - cy.rem_euclid(1.0)), (cy.floor() + 1.0, cy.rem_euclid(1.0))] {
                        if col < 0.0 || row < 0.0 || col >= cols as f32 || row >= rows as f32 {
                            continue;
                        }
                        let to = (row as usize * cols + col as usize) * TURNS;
                        let power = dx.hypot(dy) * a * b / (CELL * CELL) as f32;
                        turns[to + turn as usize % TURNS] += power * (1.0 - turn.fract());
                        turns[to + (turn as usize + 1) % TURNS] += power * turn.fract();
                    }
                }
            }
        }
        let power: Vec<f32> = turns.as_chunks::<TURNS>().0.iter().map(|t| t.iter().map(|v| v * v).sum()).collect();
        let around = |cell: usize| {
            let (col, row) = (cell % cols, cell / cols);
            let (across, down) = (col.saturating_sub(1)..(col + 2).min(cols), row.saturating_sub(1)..(row + 2).min(rows));
            let n = across.len() * down.len();
            let sum: f32 = down.map(|r| power[r * cols..][across.clone()].iter().sum::<f32>()).sum();
            (sum / n as f32 + FAINT * FAINT).sqrt()
        };
        let mut parts = Vec::with_capacity(cols * rows * PARTS);
        for cell in 0..cols * rows {
            let even = around(cell);
            parts.extend(turns[cell * TURNS..][..TURNS].iter().map(|v| (v / even).min(MOST)));
            parts.extend(colors[cell * COLORS..][..COLORS].iter().map(|v| (v - 0.5) * COLOR));
        }
        Map { grid, parts }
    }

    fn lines(&self, place: usize) -> impl Iterator<Item = &[f32]> {
        let all = self.grid.cols + 2 * EDGE;
        let (col, row) = (place % ACROSS, place / ACROSS);
        (0..self.grid.rows).map(move |r| &self.parts[((row + r) * all + col) * PARTS..][..self.grid.cols * PARTS])
    }

    fn look(&self, place: usize) -> Vec<f32> {
        self.lines(place).flatten().copied().collect()
    }

    fn times(&self, place: usize, other: &[f32]) -> f32 {
        self.lines(place).zip(other.chunks_exact(self.grid.cols * PARTS)).map(|(a, b)| dot(a, b)).sum()
    }

    fn like(&self, other: &[f32]) -> (f32, usize) {
        let size = dot(other, other);
        let all = (0..PLACES).map(|p| (self.times(p, other) / (size * self.lines(p).map(|l| dot(l, l)).sum::<f32>()).sqrt().max(1e-9), p));
        all.max_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or_default()
    }

    pub fn alike(&self, other: &Map) -> f32 {
        self.like(&other.look(MIDDLE)).0
    }
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Judge {
    weights: Vec<f32>,
    from: f32,
}

impl Judge {
    pub fn fits(&self, grid: Grid) -> bool {
        self.weights.len() == grid.parts() && self.weights.iter().chain([&self.from]).all(|v| v.is_finite())
    }

    pub fn learn(yes: &[&Map], no: &[&Map]) -> Judge {
        let Some(first) = yes.first().map(|m| m.look(MIDDLE)) else { return Judge::default() };
        let mut good: Vec<Vec<f32>> = yes.iter().map(|m| m.look(m.like(&first).1)).collect();
        let mut hard: Vec<(usize, usize)> = (0..no.len()).map(|i| (i, MIDDLE)).collect();
        let mut bad: Vec<Vec<f32>> = no.iter().map(|m| m.look(MIDDLE)).collect();
        let mut judge = Judge::weigh(&good, &bad);
        for _ in 1..LESSONS {
            let near = |i: usize, p: usize| no[i].times(p, &judge.weights) + judge.from > CLOSE;
            let all = (0..no.len()).flat_map(|i| (0..PLACES).map(move |p| (i, p)));
            let more: Vec<(usize, usize)> = all.filter(|(i, p)| near(*i, *p) && !hard.contains(&(*i, *p))).collect();
            if more.is_empty() {
                break;
            }
            good = yes.iter().map(|m| m.look(judge.best(m).1)).collect();
            bad.extend(more.iter().map(|(i, p)| no[*i].look(*p)));
            hard.extend(more);
            judge = Judge::weigh(&good, &bad);
        }
        judge
    }

    fn weigh(yes: &[Vec<f32>], no: &[Vec<f32>]) -> Judge {
        let all: Vec<(&[f32], f32)> = yes.iter().map(|l| (&l[..], 1.0)).chain(no.iter().map(|l| (&l[..], -1.0))).collect();
        let mut weights = vec![0.0f32; all.first().map_or(0, |(l, _)| l.len())];
        let mut from = 0.0f32;
        let mut push = vec![0.0f32; all.len()];
        let many = (no.len() as f32 / yes.len().max(1) as f32).clamp(1.0, 20.0);
        let gives = |side: f32| 1.0 / (2.0 * SOFT * if side > 0.0 { many } else { 1.0 });
        let sizes: Vec<f32> = all.iter().map(|(l, _)| dot(l, l) + 1.0).collect();
        for sweep in 0..SWEEPS {
            for k in 0..all.len() {
                let i = (k * 7919 + sweep * 104_729) % all.len();
                let (look, side) = all[i];
                let off = side * (dot(&weights, look) + from) - 1.0 + push[i] * gives(side);
                let next = (push[i] - off / (sizes[i] + gives(side))).max(0.0);
                let step = (next - push[i]) * side;
                push[i] = next;
                if step != 0.0 {
                    weights.iter_mut().zip(look).for_each(|(w, v)| *w += step * v);
                    from += step;
                }
            }
        }
        Judge { weights, from }
    }

    fn best(&self, map: &Map) -> (f32, usize) {
        let all = (0..PLACES).map(|p| (map.times(p, &self.weights) + self.from, p));
        all.max_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or_default()
    }

    pub fn sees(&self, map: &Map) -> f32 {
        self.best(map).0
    }
}

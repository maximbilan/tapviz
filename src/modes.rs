//! The effects. Each draws one frame into the canvas from the analyzer state.

use crate::analysis::Analyzer;
use crate::render::{Canvas, Rgb};
use crate::tree::Tree;

pub const NAMES: [&str; 5] = ["tree", "bars", "radial", "fire", "scope"];

pub const PALETTES: [(&str, &[(f32, Rgb)]); 4] = [
    (
        "synthwave",
        &[
            (0.00, [0.42, 0.12, 1.00]),
            (0.35, [1.00, 0.16, 0.58]),
            (0.65, [1.00, 0.52, 0.12]),
            (1.00, [1.00, 0.93, 0.32]),
        ],
    ),
    (
        "ice",
        &[
            (0.00, [0.10, 0.16, 0.85]),
            (0.50, [0.05, 0.75, 1.00]),
            (1.00, [0.80, 1.00, 1.00]),
        ],
    ),
    (
        "phosphor",
        &[
            (0.00, [0.02, 0.40, 0.10]),
            (0.60, [0.15, 0.95, 0.35]),
            (1.00, [0.80, 1.00, 0.75]),
        ],
    ),
    (
        "rainbow",
        &[
            (0.00, [1.00, 0.10, 0.25]),
            (0.20, [1.00, 0.55, 0.05]),
            (0.40, [0.95, 1.00, 0.10]),
            (0.60, [0.10, 1.00, 0.45]),
            (0.80, [0.10, 0.55, 1.00]),
            (1.00, [0.70, 0.20, 1.00]),
        ],
    ),
];

const FIRE: &[(f32, Rgb)] = &[
    (0.00, [0.00, 0.00, 0.00]),
    (0.18, [0.35, 0.02, 0.02]),
    (0.40, [0.85, 0.12, 0.02]),
    (0.62, [1.00, 0.45, 0.04]),
    (0.82, [1.00, 0.82, 0.20]),
    (1.00, [1.00, 1.00, 0.85]),
];

pub fn gradient(stops: &[(f32, Rgb)], t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    for w in stops.windows(2) {
        let ((t0, a), (t1, b)) = (w[0], w[1]);
        if t <= t1 {
            let k = (t - t0) / (t1 - t0);
            return [
                a[0] + (b[0] - a[0]) * k,
                a[1] + (b[1] - a[1]) * k,
                a[2] + (b[2] - a[2]) * k,
            ];
        }
    }
    stops[stops.len() - 1].1
}

fn mix(a: Rgb, b: Rgb, k: f32) -> Rgb {
    [
        a[0] + (b[0] - a[0]) * k,
        a[1] + (b[1] - a[1]) * k,
        a[2] + (b[2] - a[2]) * k,
    ]
}

fn scale(c: Rgb, k: f32) -> Rgb {
    [c[0] * k, c[1] * k, c[2] * k]
}

const WHITE: Rgb = [1.0, 1.0, 1.0];

struct Particle {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    life: f32,
    max: f32,
    hue: f32,
}

pub struct Effects {
    pub mode: usize,
    pub palette: usize,
    rot: f32,
    particles: Vec<Particle>,
    heat: Vec<f32>,
    cool_map: Vec<f32>,
    cool_off: usize,
    scope_gain: f32,
    rng: u64,
    tree: Option<Tree>,
}

impl Effects {
    pub fn new(mode: usize, palette: usize) -> Self {
        Self {
            mode,
            palette,
            rot: 0.0,
            particles: Vec::new(),
            heat: Vec::new(),
            cool_map: Vec::new(),
            cool_off: 0,
            scope_gain: 4.0,
            rng: 0x9E37_79B9_7F4A_7C15,
            tree: None,
        }
    }

    fn rand(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng >> 40) as f32 / (1u64 << 24) as f32
    }

    /// Blurred white noise scaled to 0..2 (mean ~1), wrapping vertically.
    fn smooth_noise(&mut self, w: usize, h: usize) -> Vec<f32> {
        let mut m: Vec<f32> = (0..w * h).map(|_| self.rand()).collect();
        let mut tmp = m.clone();
        for _ in 0..4 {
            for y in 0..h {
                for x in 0..w {
                    let (l, r) = ((x + w - 1) % w, (x + 1) % w);
                    let (u, d) = ((y + h - 1) % h, (y + 1) % h);
                    tmp[y * w + x] = (m[y * w + x] * 2.0
                        + m[y * w + l]
                        + m[y * w + r]
                        + m[u * w + x]
                        + m[d * w + x])
                        / 6.0;
                }
            }
            std::mem::swap(&mut m, &mut tmp);
        }
        let (lo, hi) = m
            .iter()
            .fold((f32::MAX, f32::MIN), |(lo, hi), &v| (lo.min(v), hi.max(v)));
        m.iter()
            .map(|v| 2.0 * ((v - lo) / (hi - lo)).powf(1.5) * 1.25)
            .collect()
    }

    fn pal(&self, t: f32) -> Rgb {
        gradient(PALETTES[self.palette].1, t)
    }

    pub fn draw(&mut self, c: &mut Canvas, a: &Analyzer, dt: f32) {
        match self.mode {
            0 => {
                if self.tree.as_ref().is_none_or(|t| t.w != c.w || t.h != c.h) {
                    self.tree = Some(Tree::new(c.w, c.h));
                }
                self.tree.as_mut().unwrap().draw(c, a, dt);
            }
            1 => self.bars(c, a),
            2 => self.radial(c, a, dt),
            3 => self.fire(c, a),
            _ => self.scope(c, a),
        }
    }

    /// Mirrored spectrum: bass in the middle, highs at both edges, a horizon
    /// line and a dim reflection under it.
    fn bars(&mut self, c: &mut Canvas, a: &Analyzer) {
        c.clear();
        let (w, h) = (c.w as i32, c.h as f32);
        let horizon = (h * 0.68).round();
        let room = horizon - 2.0;
        let pitch = 3;
        let n = (w / pitch).max(8);
        let x0 = (w - (n * pitch - 1)) / 2;
        let half = (n as f32 - 1.0) / 2.0;

        // Beat glow rising off the horizon.
        let glow = 0.07 + 0.22 * a.beat_env + 0.08 * a.bass;
        let base = self.pal(0.1);
        for y in 0..horizon as i32 {
            let k = (y as f32 / horizon).powf(3.0) * glow;
            for x in 0..w {
                c.set(x, y, scale(base, k));
            }
        }

        for i in 0..n {
            let f = ((i as f32 - half).abs() / half).powf(1.15);
            let v = a.band_at(f);
            let pk = a.peak_at(f);
            let col = self.pal(f);
            let bh = v * room;
            let x = x0 + i * pitch;
            for dx in 0..pitch - 1 {
                let px = x + dx;
                let mut y = 0.0;
                while y < bh {
                    let t = y / room;
                    let tip = ((y - bh + 3.0) / 3.0).clamp(0.0, 1.0);
                    let lit = scale(col, 0.45 + 0.75 * t);
                    c.set(px, (horizon - 1.0 - y) as i32, mix(lit, WHITE, tip * 0.55));
                    y += 1.0;
                }
                // Reflection, about a third as tall and fading out.
                let rh = (bh * 0.45).min(h - horizon - 1.0);
                let mut y = 0.0;
                while y < rh {
                    let k = 0.28 * (1.0 - y / rh.max(1.0));
                    c.set(px, (horizon + 1.0 + y) as i32, scale(col, k));
                    y += 1.0;
                }
                if pk > 0.02 {
                    let py = (horizon - 2.0 - pk * room).round() as i32;
                    c.set(px, py, mix(col, WHITE, 0.7));
                }
            }
        }
        let line = mix(self.pal(0.2), WHITE, 0.15 + 0.5 * a.beat_env);
        for x in 0..w {
            c.set(x, horizon as i32, scale(line, 0.55 + 0.45 * a.beat_env));
        }
    }

    /// Spectrum as rays around a pulsing ring: bass points up and down,
    /// highs left and right, mirrored so the shape stays balanced. Sparks
    /// fly off on every beat.
    fn radial(&mut self, c: &mut Canvas, a: &Analyzer, dt: f32) {
        c.fade(0.35);
        let (w, h) = (c.w as f32, c.h as f32);
        let (cx, cy) = (w * 0.5, h * 0.5);
        let m = w.min(h);
        let r0 = m * (0.16 + 0.03 * a.bass + 0.03 * a.beat_env);
        let len = m * 0.32;
        self.rot += dt * (0.08 + 0.35 * a.mid);

        // A faint core and a bright ring.
        let core = 0.02 + 0.06 * a.bass + 0.12 * a.beat_env;
        for y in (cy - r0) as i32..=(cy + r0) as i32 {
            for x in (cx - r0) as i32..=(cx + r0) as i32 {
                let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
                let r = (dx * dx + dy * dy).sqrt();
                if r < r0 - 1.0 {
                    c.add(x, y, self.pal(0.05), core * (1.0 - r / r0).powf(0.5));
                }
            }
        }
        let ring = mix(self.pal(0.3), WHITE, 0.25 + 0.4 * a.beat_env);
        let steps = (std::f32::consts::TAU * r0 * 1.5) as usize;
        for i in 0..steps {
            let th = i as f32 / steps as f32 * std::f32::consts::TAU;
            c.add(
                (cx + th.cos() * r0) as i32,
                (cy + th.sin() * r0) as i32,
                ring,
                0.35 + 0.4 * a.beat_env,
            );
        }

        let spokes = 64;
        for j in 0..spokes {
            let u = j as f32 / spokes as f32;
            let f = 1.0 - (2.0 * (2.0 * u).fract() - 1.0).abs();
            let v = a.band_at(f).powf(0.8);
            let th = (u + self.rot) * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
            let (dx, dy) = (th.cos(), th.sin());
            let col = self.pal(f);
            let reach = v * len;
            let mut d = 1.5;
            while d < reach + 1.5 {
                let t = d / len;
                let tip = ((d - reach + 0.5) / 2.0).clamp(0.0, 1.0);
                let lit = mix(scale(col, 0.45 + 0.9 * t), WHITE, tip * 0.6);
                c.glow(cx + dx * (r0 + d), cy + dy * (r0 + d), lit, 0.55);
                d += 0.7;
            }
        }

        if a.beat {
            let n = 30 + (60.0 * a.bass) as usize;
            for _ in 0..n {
                let th = self.rand() * std::f32::consts::TAU;
                let sp = m * (0.35 + 0.9 * self.rand()) * (0.6 + a.bass);
                let life = 0.6 + 0.9 * self.rand();
                let hue = self.rand();
                self.particles.push(Particle {
                    x: cx + th.cos() * r0,
                    y: cy + th.sin() * r0,
                    vx: th.cos() * sp,
                    vy: th.sin() * sp,
                    life,
                    max: life,
                    hue,
                });
            }
        }
        let drag = (-dt * 1.6).exp();
        for p in &mut self.particles {
            p.x += p.vx * dt;
            p.y += p.vy * dt;
            p.vx *= drag;
            p.vy *= drag;
            p.life -= dt;
        }
        self.particles.retain(|p| p.life > 0.0);
        let pal = PALETTES[self.palette].1;
        for p in &self.particles {
            let k = p.life / p.max;
            c.glow(p.x, p.y, mix(gradient(pal, p.hue), WHITE, 0.3), 1.2 * k);
        }
    }

    /// Fire fed from the bottom row by the spectrum (bass in the middle).
    /// Each pixel averages the ones below it and cools by a smooth noise
    /// map that scrolls up with the flames, which shapes them into tongues.
    fn fire(&mut self, c: &mut Canvas, a: &Analyzer) {
        let (w, h) = (c.w, c.h);
        if self.heat.len() != w * h {
            self.heat = vec![0.0; w * h];
            self.cool_map = self.smooth_noise(w, h);
        }
        let half = (w as f32 - 1.0) / 2.0;
        for x in 0..w {
            let f = ((x as f32 - half).abs() / half).powf(1.15);
            let v = a.band_at(f).powf(1.2);
            let flick = 0.75 + 0.25 * self.rand();
            let heat = (v * flick * 1.35 + 0.2 * a.beat_env).min(1.35);
            self.heat[(h - 1) * w + x] = heat;
            self.heat[(h - 2) * w + x] = heat;
        }
        // Several steps per frame so flames answer the music in a fraction
        // of a second instead of crawling up the screen.
        let steps = (h / 40).max(1);
        let cool = 2.0 / h as f32;
        for _ in 0..steps {
            self.cool_off = (self.cool_off + 1) % h;
            for y in 0..h - 2 {
                let my = (y + self.cool_off) % h;
                for x in 0..w {
                    let (l, r) = (x.saturating_sub(1), (x + 1).min(w - 1));
                    let row = (y + 1) * w;
                    let avg = (self.heat[row + l]
                        + self.heat[row + x]
                        + self.heat[row + r]
                        + self.heat[row + w + x])
                        * 0.25;
                    self.heat[y * w + x] = (avg - cool * self.cool_map[my * w + x]).max(0.0);
                }
            }
        }
        for y in 0..h {
            for x in 0..w {
                c.set(x as i32, y as i32, gradient(FIRE, self.heat[y * w + x]));
            }
        }
    }

    /// Oscilloscope with phosphor persistence, triggered on a rising zero
    /// crossing so the wave stands still.
    fn scope(&mut self, c: &mut Canvas, a: &Analyzer) {
        c.fade(0.35);
        let (w, h) = (c.w as f32, c.h as f32);
        let cy = h * 0.5;
        let span = 1200.min(a.wave.len() / 2);
        let wave = &a.wave;
        let start = wave.len() - span;
        let search = start - wave.len() / 4;
        let mut trig = search;
        for i in (search..start).rev() {
            if wave[i - 1] < 0.0 && wave[i] >= 0.0 {
                trig = i;
                break;
            }
        }
        let peak = wave[trig..trig + span]
            .iter()
            .fold(0.0f32, |m, s| m.max(s.abs()));
        let want = 0.8 / peak.max(0.01);
        // Drop fast when it would clip, recover slowly.
        let k = if want < self.scope_gain { 0.5 } else { 0.04 };
        self.scope_gain += (want - self.scope_gain) * k;

        for x in (0..c.w as i32).step_by(8) {
            c.add(x, cy as i32, self.pal(0.0), 0.15);
        }
        let mut prev: Option<(f32, f32)> = None;
        let cols = w as usize;
        for xi in 0..cols {
            let s = wave[trig + xi * span / cols] * self.scope_gain;
            let y = cy - s.tanh() * h * 0.44;
            let col = mix(
                self.pal(0.25 + 0.75 * s.abs().min(1.0)),
                WHITE,
                0.25 * a.beat_env,
            );
            let x = xi as f32;
            if let Some((px, py)) = prev {
                c.line(px, py, x, y, col, 0.9 + 0.6 * a.beat_env);
            }
            prev = Some((x, y));
        }
    }
}

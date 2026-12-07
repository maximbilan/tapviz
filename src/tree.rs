//! Christmas tree mode. The tree, sky and snowbank are drawn once per size;
//! the music drives everything that glows or moves:
//! - bulbs: bass lights the bottom of the tree, treble the top, and every
//!   beat flashes one color group in turn
//! - the star flares and throws rays on beats
//! - present lids hop on the kick
//! - snow falls in front, and gusts on beats
//!
//! Without sound the lights twinkle slowly, so the tree is never dark.

use std::f32::consts::{PI, TAU};

use crate::analysis::Analyzer;
use crate::render::{Canvas, Rgb};

const BULB_COLORS: [Rgb; 5] = [
    [1.00, 0.14, 0.10], // red
    [1.00, 0.66, 0.10], // gold
    [0.18, 0.42, 1.00], // blue
    [0.20, 1.00, 0.32], // green
    [1.00, 0.28, 0.72], // pink
];

const ORNAMENT_COLORS: [Rgb; 5] = [
    [0.85, 0.08, 0.10],
    [0.95, 0.68, 0.18],
    [0.78, 0.82, 0.92],
    [0.18, 0.32, 0.90],
    [0.62, 0.20, 0.85],
];

struct Bulb {
    x: f32,
    y: f32,
    color: usize,
    f: f32,
    phase: f32,
    /// Recent peak of this bulb's band, so each bulb flashes on the notes in
    /// its own range instead of being drowned out by the kick.
    peak: f32,
}

struct Ornament {
    x: f32,
    y: f32,
    r: f32,
    color: Rgb,
    f: f32,
}

struct Flake {
    x: f32,
    y: f32,
    speed: f32,
    layer: u8,
    phase: f32,
}

struct Present {
    x: f32,
    w: f32,
    h: f32,
    body: Rgb,
    ribbon: Rgb,
    hop: f32,
}

struct Tier {
    apex: f32,
    bottom: f32,
    hw: f32,
}

pub struct Tree {
    pub w: usize,
    pub h: usize,
    base: Vec<Rgb>,
    cx: f32,
    top: f32,
    height: f32,
    ground: f32,
    base_hw: f32,
    bulbs: Vec<Bulb>,
    ornaments: Vec<Ornament>,
    flakes: Vec<Flake>,
    presents: Vec<Present>,
    sky_stars: Vec<(i32, i32, f32)>,
    wind: f32,
    t: f32,
    rng: u64,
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

/// Stable per-pixel noise in 0..1.
fn hash(x: i32, y: i32) -> f32 {
    let mut n = (x as u32).wrapping_mul(374_761_393) ^ (y as u32).wrapping_mul(668_265_263);
    n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
    (n ^ (n >> 16)) as f32 / u32::MAX as f32
}

const WHITE: Rgb = [1.0, 1.0, 1.0];

impl Tree {
    pub fn new(w: usize, h: usize) -> Self {
        let (wf, hf) = (w as f32, h as f32);
        let ground = hf * 0.87;
        let top = hf * 0.13;
        let trunk_h = (ground - top) * 0.07;
        let height = ground - trunk_h - top;
        let mut t = Tree {
            w,
            h,
            base: vec![[0.0; 3]; w * h],
            cx: wf * 0.5,
            top,
            height,
            ground,
            base_hw: (height * 0.44).min(wf * 0.44),
            bulbs: Vec::new(),
            ornaments: Vec::new(),
            flakes: Vec::new(),
            presents: Vec::new(),
            sky_stars: Vec::new(),
            wind: 0.0,
            t: 0.0,
            rng: 0x2545_F491_4F6C_DD1D,
        };
        t.paint_base();
        t.place_lights();
        t.place_ornaments();
        t.place_presents();
        t.place_sky();
        let n = w * h / 70;
        for _ in 0..n {
            let flake = t.new_flake(true);
            t.flakes.push(flake);
        }
        t
    }

    fn rand(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng >> 40) as f32 / (1u64 << 24) as f32
    }

    fn tiers(&self) -> [Tier; 4] {
        let (top, hgt, hw) = (self.top, self.height, self.base_hw);
        let tier = |a: f32, b: f32, k: f32| Tier {
            apex: top + hgt * a,
            bottom: top + hgt * b,
            hw: hw * k,
        };
        [
            tier(0.00, 0.33, 0.42),
            tier(0.17, 0.56, 0.62),
            tier(0.36, 0.79, 0.82),
            tier(0.56, 1.00, 1.00),
        ]
    }

    /// The tier a point is in (lowest one wins) and how far down it is (0..1).
    fn inside(&self, x: f32, y: f32) -> Option<(usize, f32, f32)> {
        let dx = x - self.cx;
        for (i, t) in self.tiers().iter().enumerate().rev() {
            // Branch tips droop: the bottom edge is scalloped.
            let edge = t.bottom - 1.6 * (dx * 0.34).sin().abs();
            if y >= t.apex && y <= edge {
                let k = (y - t.apex) / (t.bottom - t.apex);
                let hw = t.hw * k.powf(0.92);
                if dx.abs() <= hw {
                    return Some((i, k, dx / hw.max(0.5)));
                }
            }
        }
        None
    }

    fn half_width(&self, y: f32) -> f32 {
        self.tiers()
            .iter()
            .filter(|t| y >= t.apex && y <= t.bottom)
            .map(|t| t.hw * ((y - t.apex) / (t.bottom - t.apex)).powf(0.92))
            .fold(0.0, f32::max)
    }

    fn snow_line(&self, x: f32) -> f32 {
        self.ground + 1.4 * (x * 0.07).sin() + 1.0 * (x * 0.19 + 1.3).sin() - 0.5
    }

    fn paint_base(&mut self) {
        let (w, h) = (self.w, self.h);
        let trunk_w = (self.height * 0.08).max(2.0);
        for y in 0..h {
            for x in 0..w {
                let (xf, yf) = (x as f32 + 0.5, y as f32 + 0.5);
                let sky_k = yf / h as f32;
                let mut c = mix([0.012, 0.016, 0.05], [0.04, 0.05, 0.12], sky_k);

                if (xf - self.cx).abs() <= trunk_w * 0.5
                    && yf > self.top + self.height - 3.0
                    && yf < self.ground + 2.0
                {
                    let rel = (xf - self.cx) / (trunk_w * 0.5);
                    c = scale(
                        [0.30, 0.16, 0.07],
                        0.9 - 0.35 * rel + 0.1 * hash(x as i32, y as i32 / 2),
                    );
                }
                if let Some((_, k, rel)) = self.inside(xf, yf) {
                    let (xi, yi) = (x as i32, y as i32);
                    let mut lum = 0.62 + 0.38 * k - 0.30 * rel;
                    lum *= 0.82 + 0.32 * hash(xi, yi);
                    // Needles slant down and out from the middle.
                    let streak = if rel < 0.0 {
                        (xi + 2 * yi).rem_euclid(5)
                    } else {
                        (xi - 2 * yi).rem_euclid(5)
                    };
                    if streak == 0 {
                        lum *= 0.72;
                    }
                    c = scale([0.05, 0.30, 0.13], lum * 1.15);
                    if k > 0.86 && hash(xi * 7, yi * 3) < 0.35 {
                        c = mix(c, [0.80, 0.86, 0.95], 0.75);
                    }
                }
                let sl = self.snow_line(xf);
                if yf >= sl {
                    let depth = (yf - sl) / (h as f32 - sl).max(1.0);
                    let sparkle = if hash(x as i32 * 3, y as i32 * 5) > 0.97 {
                        0.12
                    } else {
                        0.0
                    };
                    c = scale([0.70, 0.76, 0.90], 0.95 - 0.45 * depth + sparkle);
                }
                self.base[y * w + x] = c;
            }
        }
    }

    fn place_lights(&mut self) {
        let garlands = 7;
        let mut idx = 0;
        for j in 0..garlands {
            let yc = self.top + self.height * (0.14 + 0.122 * j as f32);
            let slant = self.height * 0.035 * if j % 2 == 0 { 1.0 } else { -1.0 };
            let sag = self.height * 0.025;
            let span = 2.0 * self.half_width(yc);
            let n = (span / 4.2).round().max(2.0) as usize;
            for i in 0..=n {
                let u = i as f32 / n as f32;
                let y = yc - slant + 2.0 * slant * u + sag * (PI * u).sin();
                let x = self.cx + (2.0 * u - 1.0) * self.half_width(y) * 0.88;
                // Where garlands zig-zag into each other, keep bulbs apart so
                // their halos don't merge into a smear.
                if self.inside(x, y).is_none()
                    || self.bulbs.iter().any(|b| (b.x - x).hypot(b.y - y) < 3.4)
                {
                    continue;
                }
                let jitter = (self.rand() - 0.5) * 0.1;
                let phase = self.rand() * TAU;
                let pos = (1.0 - (y - self.top) / self.height + jitter).clamp(0.0, 1.0);
                self.bulbs.push(Bulb {
                    x,
                    y,
                    color: (idx + j) % BULB_COLORS.len(),
                    // Bottom to top covers ~60 Hz .. 6.5 kHz, where music lives.
                    f: 0.08 + 0.78 * pos,
                    phase,
                    peak: 0.1,
                });
                idx += 1;
            }
        }
    }

    fn place_ornaments(&mut self) {
        let want = (self.height * 0.16) as usize;
        let mut tries = 0;
        while self.ornaments.len() < want && tries < 2000 {
            tries += 1;
            let y = self.top + self.height * (0.2 + 0.75 * self.rand());
            let hw = self.half_width(y) - 3.0;
            if hw < 2.0 {
                continue;
            }
            let x = self.cx + (self.rand() * 2.0 - 1.0) * hw;
            if self.inside(x, y).is_none()
                || self.bulbs.iter().any(|b| (b.x - x).hypot(b.y - y) < 3.5)
                || self
                    .ornaments
                    .iter()
                    .any(|o| (o.x - x).hypot(o.y - y) < 7.0)
            {
                continue;
            }
            let r = 1.6 + 0.8 * self.rand();
            let color = ORNAMENT_COLORS
                [(self.rand() * ORNAMENT_COLORS.len() as f32) as usize % ORNAMENT_COLORS.len()];
            let f = self.rand() * 0.6 + 0.2;
            self.ornaments.push(Ornament { x, y, r, color, f });
        }
    }

    fn place_presents(&mut self) {
        let s = self.height;
        let trunk = s * 0.04 + 1.0;
        let specs = [
            (
                -(trunk + 2.0 + s * 0.20),
                s * 0.20,
                s * 0.13,
                [0.78, 0.08, 0.10],
                [0.98, 0.78, 0.25],
            ),
            (
                trunk + 2.0,
                s * 0.16,
                s * 0.10,
                [0.12, 0.25, 0.75],
                [0.85, 0.88, 0.95],
            ),
            (
                -(s * 0.07),
                s * 0.13,
                s * 0.08,
                [0.10, 0.55, 0.25],
                [0.95, 0.15, 0.20],
            ),
        ];
        for (dx, w, h, body, ribbon) in specs {
            self.presents.push(Present {
                x: self.cx + dx,
                w: w.max(5.0),
                h: h.max(4.0),
                body,
                ribbon,
                hop: 0.0,
            });
        }
    }

    fn place_sky(&mut self) {
        for _ in 0..(self.w * self.h / 250) {
            let x = (self.rand() * self.w as f32) as i32;
            let y = (self.rand() * self.ground * 0.75) as i32;
            if self.inside(x as f32, y as f32).is_some()
                || ((x as f32 - self.cx).abs() < self.height * 0.15 && (y as f32) < self.top + 4.0)
            {
                continue;
            }
            let phase = self.rand() * TAU;
            self.sky_stars.push((x, y, phase));
        }
    }

    fn new_flake(&mut self, anywhere: bool) -> Flake {
        let r = self.rand();
        let layer = if r < 0.6 {
            0
        } else if r < 0.9 {
            1
        } else {
            2
        };
        let speed = [5.0, 9.0, 15.0][layer as usize] * (0.8 + 0.4 * self.rand());
        Flake {
            x: self.rand() * self.w as f32,
            y: if anywhere {
                self.rand() * self.h as f32
            } else {
                -2.0
            },
            speed,
            layer,
            phase: self.rand() * TAU,
        }
    }

    pub fn draw(&mut self, c: &mut Canvas, a: &Analyzer, dt: f32) {
        self.t += dt;
        let t = self.t;
        c.load(&self.base);

        // Twinkling sky.
        for &(x, y, ph) in &self.sky_stars {
            let k = 0.12 + 0.25 * (t * 1.3 + ph).sin().powi(2) + 0.35 * a.treble;
            c.add(x, y, [0.75, 0.8, 1.0], k);
        }

        // How much of the picture comes from the music vs the idle twinkle.
        let quiet = (1.0 - a.rms * 60.0).clamp(0.0, 1.0);
        let chase = (a.beats % BULB_COLORS.len() as u64) as usize;

        // Ornaments shimmer with their band.
        for o in &self.ornaments {
            let lvl = a.band_at(o.f);
            let k = 0.75 + 0.6 * lvl + 0.25 * quiet * (t * 0.9 + o.x).sin().abs();
            let r = o.r;
            let ri = r.ceil() as i32 + 1;
            for dy in -ri..=ri {
                for dx in -ri..=ri {
                    let (fx, fy) = (dx as f32, dy as f32);
                    let d = fx.hypot(fy);
                    if d > r + 0.3 {
                        continue;
                    }
                    let hl = 1.0 - ((fx + r * 0.45).hypot(fy + r * 0.45) / (r * 1.5)).min(1.0);
                    let col = mix(scale(o.color, 0.55 * k), WHITE, hl * hl * 0.85);
                    c.set((o.x + fx).round() as i32, (o.y + fy).round() as i32, col);
                }
            }
        }

        // Bulbs: a bright core and a soft halo that tints the needles.
        let mut glow_sum = [0.0f32; 3];
        let peak_decay = (-dt / 1.2).exp();
        for b in &mut self.bulbs {
            let lvl = a.band_at(b.f);
            b.peak = lvl.max(b.peak * peak_decay).max(0.1);
            let rel = (lvl / b.peak).powi(3);
            let idle = 0.32 + 0.28 * (t * 1.4 + b.phase).sin();
            let flash = if b.color == chase {
                0.9 * a.beat_env
            } else {
                0.0
            };
            let k = (0.1 + 1.5 * rel * lvl.sqrt() + flash) * (1.0 - quiet) + idle * quiet;
            let col = BULB_COLORS[b.color];
            let sigma = 1.1 + 1.1 * k.min(1.5);
            let reach = (sigma * 2.2).ceil() as i32;
            let (bx, by) = (b.x.round() as i32, b.y.round() as i32);
            for dy in -reach..=reach {
                for dx in -reach..=reach {
                    let d2 = (dx * dx + dy * dy) as f32;
                    let g = (-d2 / (2.0 * sigma * sigma)).exp() * k * 0.6;
                    c.add(bx + dx, by + dy, col, g);
                }
            }
            // A plus-shaped bulb with a hot center.
            let core = mix(col, WHITE, (0.15 + 0.35 * k).min(0.8));
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                c.add(bx + dx, by + dy, core, 0.35 + 0.5 * k);
            }
            c.add(bx, by, mix(col, WHITE, (0.35 + 0.4 * k).min(0.95)), 0.7 + k);
            for i in 0..3 {
                glow_sum[i] += col[i] * k;
            }
        }

        // Presents, lids hopping on the kick.
        for i in 0..self.presents.len() {
            let target = a.beat_env.powi(2) * (1.5 + 3.0 * a.bass) * [1.0, 0.7, 1.3][i];
            let p = &mut self.presents[i];
            p.hop = p.hop.max(target) * (-dt * 8.0).exp();
            let p = &self.presents[i];
            let floor = self.snow_line(p.x + p.w * 0.5) + 1.0;
            let (x0, x1) = (p.x.round() as i32, (p.x + p.w).round() as i32);
            let body_top = (floor - p.h).round() as i32;
            let lid_h = (p.h * 0.25).max(1.0).round() as i32;
            let mid = ((x0 + x1) as f32 * 0.5).round() as i32;
            for y in body_top..floor as i32 {
                for x in x0..x1 {
                    let shade = 0.75 + 0.35 * (1.0 - (x - x0) as f32 / (x1 - x0) as f32);
                    let col = if (x - mid).abs() <= 0 {
                        p.ribbon
                    } else {
                        p.body
                    };
                    c.set(x, y, scale(col, shade));
                }
            }
            let lift = p.hop.round() as i32;
            for y in (body_top - lid_h - lift)..(body_top - lift) {
                for x in (x0 - 1)..(x1 + 1) {
                    let col = if (x - mid).abs() <= 0 {
                        p.ribbon
                    } else {
                        scale(p.body, 1.1)
                    };
                    c.set(x, y, col);
                }
            }
            let bow_y = body_top - lid_h - lift - 1;
            for (dx, dy) in [(-2, 0), (-1, -1), (1, -1), (2, 0), (0, 0)] {
                c.set(mid + dx, bow_y + dy, p.ribbon);
            }
        }

        // Warm light from the tree on the snow.
        let n = self.bulbs.len().max(1) as f32;
        let glow = scale(glow_sum, 0.22 / n);
        let gy = self.ground + 2.0;
        let (rx, ry) = (self.base_hw * 1.5, (self.h as f32 - gy).max(3.0));
        for y in (gy - 2.0) as i32..self.h as i32 {
            for x in (self.cx - rx) as i32..(self.cx + rx) as i32 {
                let (dx, dy) = ((x as f32 - self.cx) / rx, (y as f32 - gy) / ry);
                let d = dx * dx + dy * dy;
                if d < 1.0 && y as f32 >= self.snow_line(x as f32) {
                    c.add(x, y, glow, 1.0 - d);
                }
            }
        }

        self.draw_star(c, a);

        // Snow in front of everything; beats push a gust.
        self.wind = self.wind * (-dt * 1.5).exp() + if a.beat { 4.0 + 8.0 * a.bass } else { 0.0 };
        let fall = 1.0 + 0.6 * a.mid;
        for i in 0..self.flakes.len() {
            let f = &mut self.flakes[i];
            let depth = [0.4, 0.7, 1.0][f.layer as usize];
            f.y += f.speed * fall * dt;
            f.x += ((t * 0.8 + f.phase).sin() * 2.5 + self.wind * depth) * dt;
            if f.x < -2.0 {
                f.x += self.w as f32 + 4.0;
            } else if f.x > self.w as f32 + 2.0 {
                f.x -= self.w as f32 + 4.0;
            }
            if f.y > self.h as f32 + 1.0 {
                self.flakes[i] = self.new_flake(false);
                continue;
            }
            let f = &self.flakes[i];
            let (a_, col) = match f.layer {
                0 => (0.30, [0.75, 0.8, 0.95]),
                1 => (0.55, [0.85, 0.9, 1.0]),
                _ => (0.85, WHITE),
            };
            if f.layer == 2 {
                c.glow(f.x, f.y, col, a_);
            } else {
                c.add(f.x.round() as i32, f.y.round() as i32, col, a_);
            }
        }
    }

    /// Five-point star; on a beat it whitens and throws rays.
    fn draw_star(&self, c: &mut Canvas, a: &Analyzer) {
        let r_out = (self.height * 0.075).max(3.0);
        let r_in = r_out * 0.42;
        let (sx, sy) = (self.cx, self.top - r_out * 0.15);
        let flare = a.beat_env;
        let body = mix([1.0, 0.80, 0.28], WHITE, 0.15 + 0.6 * flare);

        let halo_r = r_out * 3.2;
        let hi = halo_r.ceil() as i32;
        for dy in -hi..=hi {
            for dx in -hi..=hi {
                let d = (dx as f32).hypot(dy as f32) / halo_r;
                if d < 1.0 {
                    let k = (1.0 - d).powi(2) * (0.22 + 0.55 * flare + 0.15 * a.bass);
                    c.add(sx as i32 + dx, sy as i32 + dy, [1.0, 0.78, 0.35], k);
                }
            }
        }

        // Rays: four long, four short.
        let len = r_out * (1.4 + 3.2 * flare * (0.5 + a.bass));
        for i in 0..8 {
            let th = i as f32 * TAU / 8.0 - PI / 2.0;
            let l = if i % 2 == 0 { len } else { len * 0.55 };
            let mut d = r_out * 0.6;
            while d < l {
                let k = (1.0 - d / l) * (0.25 + 0.7 * flare);
                c.add(
                    (sx + th.cos() * d).round() as i32,
                    (sy + th.sin() * d).round() as i32,
                    [1.0, 0.9, 0.6],
                    k,
                );
                d += 0.6;
            }
        }

        let ri = r_out.ceil() as i32 + 1;
        for dy in -ri..=ri {
            for dx in -ri..=ri {
                let (fx, fy) = (dx as f32, dy as f32);
                let d = fx.hypot(fy);
                let ang = (fy.atan2(fx) + PI / 2.0).rem_euclid(TAU / 5.0) / (TAU / 5.0);
                let tip = (2.0 * ang - 1.0).abs();
                let edge = r_in + (r_out - r_in) * tip.powf(2.2);
                if d <= edge {
                    let shade = 0.85 + 0.25 * (1.0 - d / r_out);
                    c.set(sx as i32 + dx, sy as i32 + dy, scale(body, shade));
                }
            }
        }
    }
}

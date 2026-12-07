//! A float RGB canvas at two pixels per terminal cell (half blocks), and a
//! screen that turns it into truecolor ANSI, writing only cells that changed.

use std::io::Write;

pub type Rgb = [f32; 3];

pub struct Canvas {
    pub w: usize,
    pub h: usize,
    px: Vec<Rgb>,
}

impl Canvas {
    pub fn new(w: usize, h: usize) -> Self {
        Self {
            w,
            h,
            px: vec![[0.0; 3]; w * h],
        }
    }

    /// Copy a prepared background of the same size.
    pub fn load(&mut self, src: &[Rgb]) {
        self.px.copy_from_slice(src);
    }

    pub fn clear(&mut self) {
        self.px.fill([0.0; 3]);
    }

    /// Multiply everything by `k`: phosphor-style trails.
    pub fn fade(&mut self, k: f32) {
        for p in &mut self.px {
            p[0] *= k;
            p[1] *= k;
            p[2] *= k;
        }
    }

    pub fn set(&mut self, x: i32, y: i32, c: Rgb) {
        if x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h {
            self.px[y as usize * self.w + x as usize] = c;
        }
    }

    pub fn add(&mut self, x: i32, y: i32, c: Rgb, a: f32) {
        if x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h {
            let p = &mut self.px[y as usize * self.w + x as usize];
            p[0] += c[0] * a;
            p[1] += c[1] * a;
            p[2] += c[2] * a;
        }
    }

    /// Additive anti-aliased dot with a soft one-pixel halo.
    pub fn glow(&mut self, x: f32, y: f32, c: Rgb, a: f32) {
        let (xi, yi) = (x.round() as i32, y.round() as i32);
        self.add(xi, yi, c, a);
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            self.add(xi + dx, yi + dy, c, a * 0.28);
        }
    }

    pub fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, c: Rgb, a: f32) {
        let n = (x1 - x0).abs().max((y1 - y0).abs()).ceil().max(1.0) as usize;
        for i in 0..=n {
            let t = i as f32 / n as f32;
            self.glow(
                x0 + (x1 - x0) * t,
                y0 + (y1 - y0) * t,
                c,
                a / (n as f32).sqrt().max(1.0),
            );
        }
    }
}

/// Bright additive light spills into white instead of clipping one channel.
fn to_u8(c: Rgb) -> Option<[u8; 3]> {
    let m = c[0].max(c[1]).max(c[2]);
    if m < 0.02 {
        return None;
    }
    let spill = ((m - 1.0) * 0.6).max(0.0);
    let ch = |v: f32| ((v + spill).clamp(0.0, 1.0).powf(1.0 / 1.1) * 255.0) as u8;
    Some([ch(c[0]), ch(c[1]), ch(c[2])])
}

/// One terminal cell. `None` colors mean the terminal's default.
#[derive(Clone, Copy, PartialEq)]
pub struct Cell {
    pub ch: char,
    pub fg: Option<[u8; 3]>,
    pub bg: Option<[u8; 3]>,
}

const BLANK: Cell = Cell {
    ch: ' ',
    fg: None,
    bg: None,
};

/// Canvas pixels to half-block cells, with text drawn on top.
pub fn compose(canvas: &Canvas, texts: &[Text], cols: usize, rows: usize, cells: &mut [Cell]) {
    for row in 0..rows {
        for col in 0..cols {
            let top = to_u8(canvas.px[(row * 2) * canvas.w + col]);
            let bot = to_u8(canvas.px[(row * 2 + 1) * canvas.w + col]);
            cells[row * cols + col] = match (top, bot) {
                (None, None) => BLANK,
                (Some(t), None) => Cell {
                    ch: '▀',
                    fg: Some(t),
                    bg: None,
                },
                (None, Some(b)) => Cell {
                    ch: '▄',
                    fg: Some(b),
                    bg: None,
                },
                (Some(t), Some(b)) if t == b => Cell {
                    ch: '█',
                    fg: Some(t),
                    bg: None,
                },
                (Some(t), Some(b)) => Cell {
                    ch: '▀',
                    fg: Some(t),
                    bg: Some(b),
                },
            };
        }
    }
    for t in texts {
        for (i, ch) in t.s.chars().enumerate() {
            let col = t.col + i;
            if t.row < rows && col < cols {
                let cell = &mut cells[t.row * cols + col];
                // Keep the picture behind text as a dimmed cell background.
                let bg = cell.bg.or(if cell.ch == '█' || cell.ch == '▀' {
                    cell.fg
                } else {
                    None
                });
                *cell = Cell {
                    ch,
                    fg: Some(t.color),
                    bg: bg.map(|c| c.map(|v| v / 3)),
                };
            }
        }
    }
}

pub struct Text {
    pub row: usize,
    pub col: usize,
    pub s: String,
    pub color: [u8; 3],
}

pub struct Screen {
    cols: usize,
    rows: usize,
    prev: Vec<Cell>,
    cur: Vec<Cell>,
    out: Vec<u8>,
    full: bool,
}

impl Screen {
    pub fn new(cols: usize, rows: usize) -> Self {
        Self {
            cols,
            rows,
            prev: vec![BLANK; cols * rows],
            cur: vec![BLANK; cols * rows],
            out: Vec::with_capacity(1 << 20),
            full: true,
        }
    }

    pub fn present(
        &mut self,
        canvas: &Canvas,
        texts: &[Text],
        w: &mut impl Write,
    ) -> std::io::Result<()> {
        compose(canvas, texts, self.cols, self.rows, &mut self.cur);

        let o = &mut self.out;
        o.clear();
        o.extend_from_slice(b"\x1b[?2026h");
        if self.full {
            o.extend_from_slice(b"\x1b[0m\x1b[2J");
        }
        // Last color sent to the terminal; outer None = nothing sent yet.
        type Sent = Option<Option<[u8; 3]>>;
        let (mut fg, mut bg): (Sent, Sent) = (None, None);
        let mut cursor: Option<(usize, usize)> = None;
        for row in 0..self.rows {
            for col in 0..self.cols {
                let i = row * self.cols + col;
                let c = self.cur[i];
                if !self.full && c == self.prev[i] {
                    continue;
                }
                if cursor != Some((row, col)) {
                    let _ = write!(o, "\x1b[{};{}H", row + 1, col + 1);
                }
                if c.ch != ' ' && fg != Some(c.fg) {
                    match c.fg {
                        Some([r, g, b]) => {
                            let _ = write!(o, "\x1b[38;2;{r};{g};{b}m");
                        }
                        None => o.extend_from_slice(b"\x1b[39m"),
                    }
                    fg = Some(c.fg);
                }
                if bg != Some(c.bg) {
                    match c.bg {
                        Some([r, g, b]) => {
                            let _ = write!(o, "\x1b[48;2;{r};{g};{b}m");
                        }
                        None => o.extend_from_slice(b"\x1b[49m"),
                    }
                    bg = Some(c.bg);
                }
                let mut buf = [0u8; 4];
                o.extend_from_slice(c.ch.encode_utf8(&mut buf).as_bytes());
                cursor = Some((row, col + 1));
            }
        }
        o.extend_from_slice(b"\x1b[0m\x1b[?2026l");
        w.write_all(o)?;
        w.flush()?;
        std::mem::swap(&mut self.prev, &mut self.cur);
        self.full = false;
        Ok(())
    }
}

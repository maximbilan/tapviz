//! Offline mode: run the same analysis and effects over a WAV file and write
//! every frame as terminal cells, so a video lines up with its soundtrack to
//! the frame. Turning the cells into pixels is up to the reader.
//!
//! The MTRX format, all integers little-endian:
//! - header, 14 bytes: `MTRX`, columns u16, rows u16, fps u16, frame count u32
//! - per frame: title length u16, the title in UTF-8, then columns x rows
//!   cells, row by row
//! - per cell, 10 bytes: code point u32, foreground r g b, background r g b

use std::fs::File;
use std::io::{BufWriter, Write};

use anyhow::{Context, Result};

use crate::analysis::{Analyzer, FFT_SIZE};
use crate::modes::{Effects, NAMES};
use crate::render::{Canvas, Cell, compose};

pub struct Job {
    pub wav: String,
    pub out: String,
    pub cols: usize,
    pub rows: usize,
    pub fps: f32,
    /// (start second, mode) pairs, ascending.
    pub cuts: Vec<(f32, usize)>,
    pub palette: usize,
    /// Only write frames at these seconds (stills); all frames if empty.
    pub times: Vec<f32>,
    pub title: String,
    /// Drawn in the top-right corner of every frame, e.g. a handle.
    pub text: Option<String>,
}

/// Terminal background in the video: Ghostty-ish near black.
const BG: [u8; 3] = [12, 12, 16];

pub fn run(job: &Job) -> Result<()> {
    let mut reader =
        hound::WavReader::open(&job.wav).with_context(|| format!("open {}", job.wav))?;
    let spec = reader.spec();
    let ch = spec.channels as usize;
    let raw: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => reader.samples::<f32>().collect::<Result<_, _>>()?,
        hound::SampleFormat::Int => {
            let s = 1.0 / (1i64 << (spec.bits_per_sample - 1)) as f32;
            reader
                .samples::<i32>()
                .map(|v| v.map(|v| v as f32 * s))
                .collect::<Result<_, _>>()?
        }
    };
    let frames: Vec<[f32; 2]> = raw
        .chunks_exact(ch)
        .map(|f| [f[0], if ch > 1 { f[1] } else { f[0] }])
        .collect();
    let sr = spec.sample_rate as f32;
    let total = (frames.len() as f32 / sr * job.fps).floor() as usize;

    let mut an = Analyzer::new(spec.sample_rate);
    let mut fx = Effects::new(job.cuts.first().map_or(0, |c| c.1), job.palette);
    let mut canvas = Canvas::new(job.cols, job.rows * 2);
    let mut cells = vec![
        Cell {
            ch: ' ',
            fg: None,
            bg: None
        };
        job.cols * job.rows
    ];
    let mut window = vec![[0.0f32; 2]; FFT_SIZE];
    let dt = 1.0 / job.fps;

    let wanted: Vec<usize> = job
        .times
        .iter()
        .map(|t| (t * job.fps).round() as usize)
        .collect();
    let count = if wanted.is_empty() {
        total
    } else {
        wanted.len()
    };
    let mut f = BufWriter::new(File::create(&job.out)?);
    f.write_all(b"MTRX")?;
    f.write_all(&(job.cols as u16).to_le_bytes())?;
    f.write_all(&(job.rows as u16).to_le_bytes())?;
    f.write_all(&(job.fps.round() as u16).to_le_bytes())?;
    f.write_all(&(count as u32).to_le_bytes())?;

    let mut buf = Vec::with_capacity(job.cols * job.rows * 10);
    for i in 0..total {
        let t = i as f32 / job.fps;
        if let Some(&(_, m)) = job.cuts.iter().rev().find(|c| c.0 <= t) {
            fx.mode = m;
        }
        let end = (t * sr) as isize;
        for (k, w) in window.iter_mut().enumerate() {
            let idx = end - FFT_SIZE as isize + k as isize;
            *w = if idx >= 0 {
                frames.get(idx as usize).copied().unwrap_or([0.0; 2])
            } else {
                [0.0; 2]
            };
        }
        an.update(&window, dt);
        fx.draw(&mut canvas, &an, dt);

        if !wanted.is_empty() && !wanted.contains(&i) {
            continue;
        }
        compose(&canvas, &[], job.cols, job.rows, &mut cells);
        if let Some(text) = &job.text {
            // Text over the picture, keeping what's behind it as the cell
            // background (no dimmed box: this is a watermark, not a HUD).
            let col0 = job.cols.saturating_sub(text.chars().count() + 2);
            for (i, ch) in text.chars().enumerate() {
                let cell = &mut cells[job.cols + col0 + i];
                let bg = cell.bg.or(cell.fg);
                *cell = Cell {
                    ch,
                    fg: Some([150, 160, 195]),
                    bg,
                };
            }
        }
        buf.clear();
        buf.extend_from_slice(&(job.title.len() as u16).to_le_bytes());
        buf.extend_from_slice(job.title.as_bytes());
        // Light adds onto the terminal background, as it would on a screen.
        let lift = |c: [u8; 3]| [0, 1, 2].map(|i| c[i].saturating_add(BG[i]));
        for c in &cells {
            let bg = c.bg.map_or(BG, lift);
            let fg = if c.ch == ' ' {
                bg
            } else {
                c.fg.map_or(bg, lift)
            };
            buf.extend_from_slice(&(c.ch as u32).to_le_bytes());
            buf.extend_from_slice(&fg);
            buf.extend_from_slice(&bg);
        }
        f.write_all(&buf)?;
    }
    f.flush()?;
    eprintln!(
        "wrote {} frames ({}x{} @ {} fps, modes: {}) to {}",
        count,
        job.cols,
        job.rows,
        job.fps,
        job.cuts
            .iter()
            .map(|c| format!("{}s {}", c.0, NAMES[c.1]))
            .collect::<Vec<_>>()
            .join(", "),
        job.out
    );
    Ok(())
}

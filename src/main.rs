//! tapviz: a terminal music visualizer for whatever your Mac is playing.

mod analysis;
mod audio;
mod modes;
mod record;
mod render;
mod tree;

use std::collections::VecDeque;
use std::io::{self, Write};
use std::time::{Duration, Instant};

use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use crossterm::{cursor, execute, terminal};

use analysis::{Analyzer, FFT_SIZE};
use modes::{Effects, NAMES, PALETTES};
use render::{Canvas, Screen, Text};

const HELP: &str = "\
tapviz - terminal music visualizer for system audio (macOS 14.6+)

USAGE: tapviz [options]

  --mode <name|1-5>   tree, bars, radial, fire, scope  (default: tree)
  --palette <name>    synthwave, ice, phosphor, rainbow (default: synthwave)
  --delay <ms>        hold the picture back, e.g. 180 for Bluetooth headphones
  --fps <n>           frame rate (default: 60)
  --no-hud            start with the status line hidden
  --probe             print levels for 5 s instead of drawing (checks capture)

OFFLINE (for videos): tapviz --record song.wav --out film.mtrx [--grid 211x63] [--fps 30]
                      [--cuts 0:tree,8:bars,16:fire] [--times 1,2.5] [--title text] [--text @handle]

KEYS: space/arrows next/prev mode  1-5 mode  p palette  a auto-cycle  h hud  q quit
";

struct Opts {
    mode: usize,
    palette: usize,
    delay_ms: f32,
    fps: f32,
    hud: bool,
    probe: bool,
    record: Option<record::Job>,
}

fn parse_args() -> Result<Opts> {
    let mut o = Opts {
        mode: 0,
        palette: 0,
        delay_ms: 0.0,
        fps: 60.0,
        hud: true,
        probe: false,
        record: None,
    };
    let mut job = record::Job {
        wav: String::new(),
        out: "film.mtrx".into(),
        cols: 211,
        rows: 63,
        fps: 30.0,
        cuts: Vec::new(),
        palette: 0,
        times: Vec::new(),
        title: "tapviz".into(),
        text: None,
    };
    let mode_index = |v: &str| {
        NAMES
            .iter()
            .position(|n| *n == v)
            .or_else(|| {
                v.parse::<usize>()
                    .ok()
                    .filter(|n| (1..=NAMES.len()).contains(n))
                    .map(|n| n - 1)
            })
            .ok_or_else(|| anyhow::anyhow!("unknown mode {v}"))
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut val = || {
            args.next()
                .ok_or_else(|| anyhow::anyhow!("{arg} needs a value"))
        };
        match arg.as_str() {
            "--mode" => {
                o.mode = mode_index(&val()?)?;
            }
            "--palette" => {
                let v = val()?;
                o.palette = PALETTES
                    .iter()
                    .position(|p| p.0 == v)
                    .ok_or_else(|| anyhow::anyhow!("unknown palette {v}"))?;
            }
            "--delay" => o.delay_ms = val()?.parse()?,
            "--fps" => o.fps = val()?.parse::<f32>()?.clamp(10.0, 240.0),
            "--no-hud" => o.hud = false,
            "--probe" => o.probe = true,
            "--record" => job.wav = val()?,
            "--out" => job.out = val()?,
            "--title" => job.title = val()?,
            "--text" => job.text = Some(val()?),
            "--grid" => {
                let v = val()?;
                let (c, r) = v
                    .split_once('x')
                    .ok_or_else(|| anyhow::anyhow!("--grid wants COLSxROWS"))?;
                (job.cols, job.rows) = (c.parse()?, r.parse()?);
            }
            "--cuts" => {
                for part in val()?.split(',') {
                    let (t, m) = part
                        .split_once(':')
                        .ok_or_else(|| anyhow::anyhow!("--cuts wants sec:mode,..."))?;
                    job.cuts.push((t.parse()?, mode_index(m)?));
                }
            }
            "--times" => {
                for t in val()?.split(',') {
                    job.times.push(t.parse()?);
                }
            }
            "-h" | "--help" => {
                print!("{HELP}");
                std::process::exit(0);
            }
            other => anyhow::bail!("unknown option {other}\n\n{HELP}"),
        }
    }
    if !job.wav.is_empty() {
        if job.cuts.is_empty() {
            job.cuts.push((0.0, o.mode));
        }
        job.palette = o.palette;
        if std::env::args().any(|a| a == "--fps") {
            job.fps = o.fps;
        }
        o.record = Some(job);
    }
    Ok(o)
}

/// Keeps recent stereo frames so analysis can look at a window that ends
/// `delay` samples in the past.
struct History {
    buf: VecDeque<[f32; 2]>,
    delay: usize,
    window: Vec<[f32; 2]>,
}

impl History {
    fn new(delay: usize) -> Self {
        Self {
            buf: VecDeque::from(vec![[0.0; 2]; FFT_SIZE + delay]),
            delay,
            window: vec![[0.0; 2]; FFT_SIZE],
        }
    }

    fn pull(&mut self, cap: &mut audio::Capture) {
        while let Ok(f) = cap.frames.pop() {
            self.buf.push_back(f);
        }
        let keep = FFT_SIZE + self.delay;
        if self.buf.len() > keep {
            self.buf.drain(..self.buf.len() - keep);
        }
    }

    fn window(&mut self) -> &[[f32; 2]] {
        for (dst, src) in self.window.iter_mut().zip(self.buf.iter()) {
            *dst = *src;
        }
        &self.window
    }
}

fn main() -> Result<()> {
    let opts = parse_args()?;
    if let Some(job) = &opts.record {
        return record::run(job);
    }
    let mut cap = audio::start()?;
    let delay = (opts.delay_ms / 1000.0 * cap.sample_rate as f32) as usize;
    let mut hist = History::new(delay);
    let mut an = Analyzer::new(cap.sample_rate);

    if opts.probe {
        return probe(&mut cap, &mut hist, &mut an);
    }

    let mut out = io::stdout();
    terminal::enable_raw_mode()?;
    execute!(out, terminal::EnterAlternateScreen, cursor::Hide)?;
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore();
        default_hook(info);
    }));
    let result = run(&opts, &mut cap, &mut hist, &mut an, &mut out);
    restore();
    result
}

fn restore() {
    let mut out = io::stdout();
    let _ = execute!(
        out,
        crossterm::style::ResetColor,
        cursor::Show,
        terminal::LeaveAlternateScreen
    );
    let _ = terminal::disable_raw_mode();
}

fn run(
    opts: &Opts,
    cap: &mut audio::Capture,
    hist: &mut History,
    an: &mut Analyzer,
    out: &mut impl Write,
) -> Result<()> {
    let mut fx = Effects::new(opts.mode, opts.palette);
    let (mut cols, mut rows) = terminal::size()?;
    let mut canvas = Canvas::new(cols as usize, rows as usize * 2);
    let mut screen = Screen::new(cols as usize, rows as usize);
    let frame = Duration::from_secs_f32(1.0 / opts.fps);
    let mut hud = opts.hud;
    let mut hud_until = 6.0f32;
    let mut auto = false;
    let mut auto_beats = 0u64;
    let start = Instant::now();
    let mut last = Instant::now();

    loop {
        let t0 = Instant::now();
        while event::poll(Duration::ZERO)? {
            match event::read()? {
                Event::Key(KeyEvent {
                    code,
                    modifiers,
                    kind: KeyEventKind::Press,
                    ..
                }) => {
                    let n = NAMES.len();
                    match code {
                        KeyCode::Char('q') | KeyCode::Esc => return Ok(()),
                        KeyCode::Char('c') if modifiers.contains(KeyModifiers::CONTROL) => {
                            return Ok(());
                        }
                        KeyCode::Char(' ') | KeyCode::Right | KeyCode::Down => {
                            fx.mode = (fx.mode + 1) % n
                        }
                        KeyCode::Left | KeyCode::Up => fx.mode = (fx.mode + n - 1) % n,
                        KeyCode::Char(d @ '1'..='9') if (d as usize - '1' as usize) < n => {
                            fx.mode = d as usize - '1' as usize
                        }
                        KeyCode::Char('p') => fx.palette = (fx.palette + 1) % PALETTES.len(),
                        KeyCode::Char('a') => {
                            auto = !auto;
                            auto_beats = an.beats;
                        }
                        KeyCode::Char('h') => {
                            hud = !hud;
                            hud_until = f32::INFINITY;
                        }
                        _ => {}
                    }
                    hud_until = hud_until.max(start.elapsed().as_secs_f32() + 3.0);
                }
                Event::Resize(c, r) => {
                    (cols, rows) = (c, r);
                    canvas = Canvas::new(cols as usize, rows as usize * 2);
                    screen = Screen::new(cols as usize, rows as usize);
                }
                _ => {}
            }
        }

        if cols < 16 || rows < 6 {
            std::thread::sleep(frame);
            continue;
        }
        let now = Instant::now();
        let dt = (now - last).as_secs_f32().min(0.1);
        last = now;
        hist.pull(cap);
        an.update(hist.window(), dt);

        if auto && an.beats >= auto_beats + 32 {
            fx.mode = (fx.mode + 1) % NAMES.len();
            auto_beats = an.beats;
        }
        fx.draw(&mut canvas, an, dt);

        let elapsed = start.elapsed().as_secs_f32();
        let mut texts = Vec::new();
        if hud && elapsed < hud_until {
            texts.push(status_line(fx.mode, fx.palette, auto, cap, rows as usize));
        }
        if an.silent_for > 2.5 {
            texts.extend(silence_hint(cols as usize, rows as usize, an.silent_for));
        }
        screen.present(&canvas, &texts, out)?;

        let spent = t0.elapsed();
        if spent < frame {
            std::thread::sleep(frame - spent);
        }
    }
}

fn status_line(mode: usize, palette: usize, auto: bool, cap: &audio::Capture, rows: usize) -> Text {
    let modes: Vec<String> = NAMES
        .iter()
        .enumerate()
        .map(|(i, n)| {
            if i == mode {
                format!("[{}]", n.to_uppercase())
            } else {
                n.to_string()
            }
        })
        .collect();
    Text {
        row: rows.saturating_sub(1),
        col: 1,
        s: format!(
            " ♪ {} · {:.1} kHz   {}   palette: {}{}   space next · p palette · a auto · h hide · q quit ",
            cap.device,
            cap.sample_rate as f32 / 1000.0,
            modes.join("  "),
            PALETTES[palette].0,
            if auto { " · AUTO" } else { "" },
        ),
        color: [170, 170, 190],
    }
}

fn silence_hint(cols: usize, rows: usize, silent: f32) -> Vec<Text> {
    let mut lines = vec!["waiting for sound... play something".to_string()];
    if silent > 6.0 {
        lines.push("music playing and still nothing? allow your terminal app in".into());
        lines.push("System Settings > Privacy & Security > Screen & System Audio Recording".into());
    }
    let top = rows / 2 - lines.len() / 2;
    lines
        .into_iter()
        .enumerate()
        .map(|(i, s)| Text {
            row: top + i,
            col: cols.saturating_sub(s.chars().count()) / 2,
            color: if i == 0 {
                [210, 210, 225]
            } else {
                [140, 140, 160]
            },
            s,
        })
        .collect()
}

/// No UI: print what the analyzer sees, to check capture works.
fn probe(cap: &mut audio::Capture, hist: &mut History, an: &mut Analyzer) -> Result<()> {
    println!(
        "capturing \"{}\" at {} Hz for 5 s...",
        cap.device, cap.sample_rate
    );
    let start = Instant::now();
    let mut last = Instant::now();
    let mut next_print = 0.5f32;
    let mut beats_before = 0;
    while start.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(16));
        let dt = last.elapsed().as_secs_f32();
        last = Instant::now();
        hist.pull(cap);
        an.update(hist.window(), dt);
        if start.elapsed().as_secs_f32() >= next_print {
            next_print += 0.5;
            let db = 20.0 * (an.rms + 1e-9).log10();
            let bar: String = an
                .bands
                .iter()
                .step_by(4)
                .map(|v| " ▁▂▃▄▅▆▇█".chars().nth((v * 8.0) as usize).unwrap_or('█'))
                .collect();
            println!(
                "rms {db:6.1} dB  bass {:.2} mid {:.2} treble {:.2}  beats +{}  {bar}",
                an.bass,
                an.mid,
                an.treble,
                an.beats - beats_before
            );
            beats_before = an.beats;
        }
    }
    if an.silent_for > 4.0 {
        println!("\nsilence the whole time: is something playing, and does your terminal have");
        println!(
            "System Audio Recording permission (Privacy & Security > Screen & System Audio Recording)?"
        );
    }
    Ok(())
}

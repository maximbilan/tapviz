//! Turns raw samples into things worth drawing: a log-spaced spectrum with
//! auto-gain, falling peak caps, bass/mid/treble levels and beat onsets.

use std::collections::VecDeque;
use std::sync::Arc;

use realfft::num_complex::Complex;
use realfft::{RealFftPlanner, RealToComplex};

pub const FFT_SIZE: usize = 4096;
pub const BANDS: usize = 96;
const F_LO: f32 = 32.0;
const F_HI: f32 = 16_000.0;
const RANGE_DB: f32 = 50.0;

pub struct Analyzer {
    sr: f32,
    fft: Arc<dyn RealToComplex<f32>>,
    window: Vec<f32>,
    input: Vec<f32>,
    spectrum: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
    edges: Vec<(f32, f32)>,
    ceiling_db: f32,

    /// Smoothed band levels, 0..1, low to high frequency.
    pub bands: Vec<f32>,
    /// Peak caps that hold, then fall with gravity.
    pub peaks: Vec<f32>,
    peak_hold: Vec<f32>,
    peak_vel: Vec<f32>,

    pub bass: f32,
    pub mid: f32,
    pub treble: f32,
    /// RMS of the window, linear.
    pub rms: f32,

    bass_hist: VecDeque<f32>,
    prev_bass_energy: f32,
    since_beat: f32,
    /// True on the frame a beat starts.
    pub beat: bool,
    /// 1.0 at a beat, decays toward 0.
    pub beat_env: f32,
    pub beats: u64,

    /// Seconds without sound.
    pub silent_for: f32,
    /// Last FFT_SIZE mono samples, oldest first.
    pub wave: Vec<f32>,
}

impl Analyzer {
    pub fn new(sample_rate: u32) -> Self {
        let sr = sample_rate as f32;
        let fft = RealFftPlanner::<f32>::new().plan_fft_forward(FFT_SIZE);
        let window = (0..FFT_SIZE)
            .map(|i| {
                let x = i as f32 / (FFT_SIZE - 1) as f32;
                0.5 - 0.5 * (std::f32::consts::TAU * x).cos()
            })
            .collect();
        let edges = (0..BANDS)
            .map(|i| {
                let f = |k: f32| F_LO * (F_HI / F_LO).powf(k / BANDS as f32);
                (f(i as f32), f(i as f32 + 1.0))
            })
            .collect();
        Self {
            sr,
            input: fft.make_input_vec(),
            spectrum: fft.make_output_vec(),
            scratch: fft.make_scratch_vec(),
            fft,
            window,
            edges,
            ceiling_db: -30.0,
            bands: vec![0.0; BANDS],
            peaks: vec![0.0; BANDS],
            peak_hold: vec![0.0; BANDS],
            peak_vel: vec![0.0; BANDS],
            bass: 0.0,
            mid: 0.0,
            treble: 0.0,
            rms: 0.0,
            bass_hist: VecDeque::with_capacity(64),
            prev_bass_energy: 0.0,
            since_beat: 1.0,
            beat: false,
            beat_env: 0.0,
            beats: 0,
            silent_for: 0.0,
            wave: vec![0.0; FFT_SIZE],
        }
    }

    /// `frames` is the newest FFT_SIZE stereo frames, oldest first.
    pub fn update(&mut self, frames: &[[f32; 2]], dt: f32) {
        debug_assert_eq!(frames.len(), FFT_SIZE);
        let mut sum_sq = 0.0;
        for (i, f) in frames.iter().enumerate() {
            let m = 0.5 * (f[0] + f[1]);
            self.wave[i] = m;
            self.input[i] = m * self.window[i];
            sum_sq += m * m;
        }
        self.rms = (sum_sq / FFT_SIZE as f32).sqrt();
        if self.rms < 1e-4 {
            self.silent_for += dt;
        } else {
            self.silent_for = 0.0;
        }

        let _ =
            self.fft
                .process_with_scratch(&mut self.input, &mut self.spectrum, &mut self.scratch);

        // Magnitude per band, in dBFS, tilted +3 dB/octave so a pink-ish
        // music spectrum reads roughly flat across the screen.
        let bin_hz = self.sr / FFT_SIZE as f32;
        let norm = 2.0 / (FFT_SIZE as f32 * 0.5);
        let mag = |bin: f32, spec: &[Complex<f32>]| {
            let i = bin.floor() as usize;
            let t = bin - i as f32;
            let a = spec[i.min(spec.len() - 1)].norm();
            let b = spec[(i + 1).min(spec.len() - 1)].norm();
            (a + (b - a) * t) * norm
        };
        let mut levels = [0.0f32; BANDS];
        let mut frame_max = -120.0f32;
        for (i, &(lo, hi)) in self.edges.iter().enumerate() {
            let (b0, b1) = (lo / bin_hz, hi / bin_hz);
            let m = if b1 - b0 < 1.0 {
                mag(0.5 * (b0 + b1), &self.spectrum)
            } else {
                let (s, e) = (
                    b0.ceil() as usize,
                    (b1.floor() as usize).min(self.spectrum.len() - 1),
                );
                (s..=e)
                    .map(|k| self.spectrum[k].norm() * norm)
                    .fold(0.0, f32::max)
            };
            let fc = (lo * hi).sqrt();
            let db = 20.0 * (m + 1e-9).log10() + 3.0 * (fc / 1000.0).log2();
            levels[i] = db;
            frame_max = frame_max.max(db);
        }

        // Auto-gain: the ceiling jumps up to the loudest band and sinks
        // slowly, but never below -45 dBFS so silence stays dark.
        self.ceiling_db = if frame_max > self.ceiling_db {
            frame_max
        } else {
            (self.ceiling_db - 4.0 * dt).max(-45.0)
        };
        let floor = self.ceiling_db - RANGE_DB;

        let fall = 1.0 - (-dt * 9.0).exp();
        for i in 0..BANDS {
            let v = ((levels[i] - floor) / RANGE_DB).clamp(0.0, 1.0).powf(1.6);
            let b = &mut self.bands[i];
            *b = if v > *b {
                *b + (v - *b) * 0.75
            } else {
                *b + (v - *b) * fall
            };

            if *b >= self.peaks[i] {
                self.peaks[i] = *b;
                self.peak_hold[i] = 0.35;
                self.peak_vel[i] = 0.0;
            } else if self.peak_hold[i] > 0.0 {
                self.peak_hold[i] -= dt;
            } else {
                self.peak_vel[i] += 2.2 * dt;
                self.peaks[i] = (self.peaks[i] - self.peak_vel[i] * dt).max(*b);
            }
        }

        let avg = |a: f32, b: f32| {
            let idx = |f: f32| ((f / F_LO).ln() / (F_HI / F_LO).ln() * BANDS as f32) as usize;
            let (s, e) = (idx(a).min(BANDS - 1), idx(b).min(BANDS));
            self.bands[s..e.max(s + 1)].iter().sum::<f32>() / (e.max(s + 1) - s) as f32
        };
        self.bass = avg(35.0, 160.0);
        self.mid = avg(300.0, 2500.0);
        self.treble = avg(4000.0, 14000.0);

        self.detect_beat(bin_hz, dt);
    }

    /// Onset in the kick-drum range: energy well above its recent average
    /// and still rising, with a short refractory period.
    fn detect_beat(&mut self, bin_hz: f32, dt: f32) {
        let (s, e) = ((40.0 / bin_hz) as usize, (150.0 / bin_hz) as usize);
        let energy: f32 = self.spectrum[s..=e].iter().map(|c| c.norm_sqr()).sum();
        let mean = if self.bass_hist.is_empty() {
            energy
        } else {
            self.bass_hist.iter().sum::<f32>() / self.bass_hist.len() as f32
        };
        self.since_beat += dt;
        self.beat = energy > mean * 1.45
            && energy > self.prev_bass_energy
            && self.since_beat > 0.24
            && self.rms > 0.003;
        if self.beat {
            self.since_beat = 0.0;
            self.beats += 1;
            self.beat_env = 1.0;
        } else {
            self.beat_env *= (-dt * 5.5).exp();
        }
        self.prev_bass_energy = energy;
        if self.bass_hist.len() == 48 {
            self.bass_hist.pop_front();
        }
        self.bass_hist.push_back(energy);
    }

    /// Band level at a fractional position 0..1, interpolated.
    pub fn band_at(&self, f: f32) -> f32 {
        sample(&self.bands, f)
    }

    pub fn peak_at(&self, f: f32) -> f32 {
        sample(&self.peaks, f)
    }
}

fn sample(v: &[f32], f: f32) -> f32 {
    let x = f.clamp(0.0, 1.0) * (v.len() - 1) as f32;
    let i = x.floor() as usize;
    let t = x - i as f32;
    let a = v[i];
    let b = v[(i + 1).min(v.len() - 1)];
    a + (b - a) * t
}

//! System audio capture.
//!
//! cpal records the *output* device when you ask it for an input stream on it:
//! on macOS 14.6+ that becomes a Core Audio process tap on every process,
//! wrapped in a private aggregate device. Whatever the Mac is playing
//! (Spotify, a browser tab, a game) arrives here as float samples.

use anyhow::{Context, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};
use rtrb::{Consumer, Producer, RingBuffer};

pub struct Capture {
    _stream: cpal::Stream,
    pub frames: Consumer<[f32; 2]>,
    pub sample_rate: u32,
    pub device: String,
}

pub fn start() -> Result<Capture> {
    let host = cpal::default_host();
    let device = host
        .default_output_device()
        .context("no default output device")?;
    let name = device
        .description()
        .map(|d| d.name().to_string())
        .unwrap_or_else(|_| "output".into());
    let config = device.default_output_config()?;
    let sample_rate = config.sample_rate();
    let channels = config.channels() as usize;

    // One second of stereo frames: the UI drains it every frame.
    let (producer, frames) = RingBuffer::<[f32; 2]>::new(sample_rate as usize);

    let stream = match config.sample_format() {
        SampleFormat::F32 => build::<f32>(&device, config.into(), channels, producer)?,
        SampleFormat::I16 => build::<i16>(&device, config.into(), channels, producer)?,
        SampleFormat::I32 => build::<i32>(&device, config.into(), channels, producer)?,
        SampleFormat::U16 => build::<u16>(&device, config.into(), channels, producer)?,
        other => anyhow::bail!("unsupported sample format {other:?}"),
    };
    stream.play()?;

    Ok(Capture {
        _stream: stream,
        frames,
        sample_rate,
        device: name,
    })
}

fn build<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    channels: usize,
    mut out: Producer<[f32; 2]>,
) -> Result<cpal::Stream>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let stream = device.build_input_stream(
        config,
        move |data: &[T], _| {
            for frame in data.chunks_exact(channels) {
                let l: f32 = frame[0].to_sample();
                let r = if channels > 1 {
                    frame[1].to_sample()
                } else {
                    l
                };
                // Full means the UI stalled: drop rather than block the audio thread.
                let _ = out.push([l, r]);
            }
        },
        |_err| {},
        None,
    )?;
    Ok(stream)
}

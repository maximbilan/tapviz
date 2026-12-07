# tapviz

A music visualizer for your terminal that listens to whatever your Mac is playing: Spotify, a YouTube tab, a game. No virtual audio driver. Written in Rust.

It's December, so the default mode is a Christmas tree, and every bulb listens to its own slice of the spectrum.

<p align="center"><img src="assets/tree.gif" width="720" alt="tapviz in a terminal: a Christmas tree whose lights, star and presents react to Carol of the Bells, with snow falling"></p>

## Run it

```sh
cargo install --git https://github.com/maximbilan/tapviz
tapviz
```

Or from a clone: `cargo run --release`. Then play something.

- **macOS 14.6 or later.** The first time, macOS asks whether your terminal may record system audio. If the lights only twinkle slowly while music plays, allow it in System Settings → Privacy & Security → Screen & System Audio Recording. `tapviz --probe` prints levels for 5 s to check that sound is getting through.
- **Windows** might work too: cpal records output devices there through WASAPI loopback. I haven't tried it.
- **Linux** isn't supported yet.
- Use a terminal with 24-bit color. Bigger windows get more detail.

## Modes

`1` tree · `2` bars · `3` radial · `4` fire · `5` scope

`space` or the arrows switch modes, `p` changes the palette, `a` switches by itself every 32 beats, `h` hides the status line, `q` quits.

<p align="center"><img src="assets/modes.jpg" width="720" alt="The other four modes: mirrored spectrum bars, a radial burst, fire, and an oscilloscope"></p>

**The tree:**
- **Bulbs:** from the bottom of the tree to the top, the bulbs cover about 60 Hz to 6.5 kHz. Each one flashes when its band jumps above its own recent peak, so bells light the top, voices the middle, and bass and kick the bottom.
- **Beats:** on every beat one bulb color flashes in turn, the star throws rays and the present lids hop.
- **Snow:** falls faster with the mids and gusts sideways on beats.
- **Silence:** with nothing playing, the lights twinkle slowly.

## How it works

- **Capture.** On macOS 14.6+, cpal can open an *input* stream on the *output* device. Under the hood that's a Core Audio process tap on every process, wrapped in a private aggregate device (`src/audio.rs`). Samples go to the UI thread through a wait-free ring buffer (`rtrb`).
- **Analysis.** A 4096-point FFT (`realfft`) with a Hann window, folded into 96 log-spaced bands from 32 Hz to 16 kHz. Then:
  - a +3 dB/octave tilt
  - auto-gain
  - fast attack with slow release
  - peak caps that hold and then fall

  A beat is kick-range energy that jumps 45% above its recent average (`src/analysis.rs`).
- **Drawing.** A float RGB canvas at two pixels per cell (`▀` half blocks, 24-bit color). Additive light spills into white. Each frame writes only the cells that changed, inside synchronized-output brackets so nothing tears (`src/render.rs`). Analysis plus drawing takes well under a millisecond per frame; the terminal is the bottleneck.

## Play it Щедрик

[`examples/shchedryk.py`](examples/shchedryk.py) makes the soundtrack from the GIF, so you can try tapviz without a playlist. "Щедрик" (Shchedryk) is Mykola Leontovych's 1916 setting of a Ukrainian New Year song, the tune the world knows as Carol of the Bells. The script reads his four choral voices and plays them on bells, pads and a plucked bass. It uses only Python's standard library and takes about 10 s.

```sh
python3 examples/shchedryk.py shchedryk.wav && afplay shchedryk.wav    # with tapviz running
```

## Options

```
--mode <name|1-5>   tree, bars, radial, fire, scope
--palette <name>    synthwave, ice, phosphor, rainbow (not the tree or fire)
--delay <ms>        hold the picture back; Bluetooth headphones play ~150-250 ms late
--fps <n>           default 60
--no-hud            start with the status line hidden
--probe             print levels for 5 s instead of drawing
```

**Offline:** `tapviz --record song.wav --out film.mtrx [--grid 211x63] [--fps 30] [--cuts 0:tree,8:bars]` runs the same analysis and effects over a WAV file and writes every frame as terminal cells. That's how the GIF above was made: frame-exact, in sync with its soundtrack. The format is described at the top of `src/record.rs`.

## License

MIT, except `examples/shchedryk.py`. Its note data is transcribed from Wikipedia (CC BY-SA 4.0), so that file is CC BY-SA 4.0. Leontovych's composition itself is in the public domain.

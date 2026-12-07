#!/usr/bin/env python3
"""Shchedryk (Mykola Leontovych, 1916), synthesized: the soundtrack of the
tapviz Christmas video. Play it while tapviz runs:

    python3 examples/shchedryk.py shchedryk.wav && afplay shchedryk.wav

Shchedryk is a Ukrainian New Year song, first sung by the Kyiv University
student choir in December 1916; the world knows it as Carol of the Bells.
The four choral voices below are Leontovych's (public domain), taken from the
LilyPond transcription in Wikipedia's "Shchedryk (song)" article (CC BY-SA
4.0), so this file is CC BY-SA 4.0 as well. It plays the first pass and his
original ending. Everything else is synthesized here with the standard
library: no samples, no recordings, and nothing from the 1936 English lyrics
or later arrangements.

Arrangement: soprano ostinato on celesta bells (an octave up), alto and tenor
as soft "ooh" pads, the bass an octave down as a plucked bass, a church-bell
toll every four bars, and from the climax (bar 17) a soft kick and sleigh bells.
"""

import array
import math
import random
import re
import sys
import wave

SR = 48000
TAU = 2 * math.pi
DOTTED_QUARTER = 120  # 4. = 120: one 3/4 bar per second
rnd = random.Random(7)

# ---------------------------------------------------------------- the score
# Voice bodies from the LilyPond source; \set lines, beams and slurs removed
# where they carried no pitch or rhythm.
SOPRANO = r"""\relative c'' {
  bes4 a8 bes g4 \repeat volta 2 { \repeat unfold 15 { bes4 a8 bes g4 | }
  \repeat unfold 4 { d'4 c8 d bes4 | }
  g'4 g8 g f ([es]) | d4 d8 d c ([bes]) | c4 c8 c d ([c]) | g4 g8 g g4 |
  d8 ([e fis g a bes]) | c ([d]) c4 bes |
  d,8 ([e fis g a bes]) | c ([d]) c4 bes |
  \repeat unfold 4 { bes4 a8 bes g4 | } }
  \alternative { { bes4 a8 bes g4 } { g2.~ | g2.~ | g2. |
    \tempo 4. = 72 d'4 c8 d \tempo 4. = 36 g,4 } }
}"""

ALTO = r"""\relative c' {
  R2. | \repeat volta 2 { R2.*3 | \repeat unfold 2 { g'2. | f | es | d | }
  \repeat unfold 4 { g4 g8 g g4 | }
  \repeat unfold 4 { bes4 a8 bes g4 | }
  \repeat unfold 4 { g4 g8 g g4 | }
  d2. | e4 fis g | d2. | e4 fis g |
  d2.( | c | f | es | }
  \alternative { { d2) r4 } { d2.~ | d~ | d | bes'4 a8 bes g4 } }
}"""

TENOR = r"""\relative c' {
  R2. | \repeat volta 2 { \repeat unfold 7 { R2. } es2. | bes | c | g |
  c4 c8 c c4 | d4 d8 d d4 | es4 es8 es es4 | d4 d8 d d4 |
  d2. | e | f4 (es) d | g8 ([f]) es4 d |
  d4 es8 es d ([c]) | d4 d8 d d4 | es es8 es f ([es]) | d4 d8 d d4 |
  \repeat unfold 4 { bes4 a8 bes g4 | }
  g2.~ | g~ | g~ | g~ | }
  \alternative { { g2 r4 } { \repeat unfold 3 { bes4 a8 bes g4 } R2. } }
}"""

BASS = r"""\relative c {
  R2. | \repeat volta 2 { \repeat unfold 11 { R2. }
  es4 es8 es es4 | g g8 g g4 | c c8 c c4 | g g8 g g4 |
  \repeat unfold 4 { g g8 g g4 | }
  \repeat unfold 4 { bes a8 bes g4 | }
  d2. | d | d~ | d2 es4 |
  f2.( | es | d | c | }
  \alternative { { g2) r4 } { g2.~ | g~ |g | R2. } }
}"""

STEP = {"c": 0, "d": 1, "e": 2, "f": 3, "g": 4, "a": 5, "b": 6}
SEMI = [0, 2, 4, 5, 7, 9, 11]
TOKEN = re.compile(
    r"\\[A-Za-z]+|[{}]|\"[^\"]*\"|=|R\d+\.*(?:\*\d+)?|r\d*\.*|[a-g](?:is|es|s)*[',]*\d*\.*~?|\d+\.*|~|[()\[\]|]"
)


def parse(src):
    """A small subset of LilyPond: \\relative, notes, rests, ties, \\repeat
    unfold/volta with \\alternative, \\tempo. Returns a tree with absolute
    pitches, computed in text order the way \\relative does."""
    src = src.replace("\\repeat unfold", "\\unfold").replace("\\repeat volta", "\\volta")
    toks = TOKEN.findall(src)
    st = {"i": 0, "dia": 0, "dur": 1.0}

    def dur_of(text, default):
        m = re.match(r"(\d+)(\.*)", text)
        if not m:
            return default
        d = 4.0 / int(m.group(1))
        add = d
        for _ in m.group(2):
            add /= 2
            d += add
        return d

    def note(tok):
        m = re.match(r"([a-g])((?:is|es|s)*)([',]*)(\d*\.*)(~?)", tok)
        step = STEP[m.group(1)]
        alter = m.group(2).count("is") - m.group(2).replace("is", "").count("s")
        prev = st["dia"]
        dia = next(prev + k for k in range(-3, 4) if (prev + k) % 7 == step)
        dia += 7 * (m.group(3).count("'") - m.group(3).count(","))
        st["dia"] = dia
        st["dur"] = dur_of(m.group(4), st["dur"])
        octave, s = divmod(dia, 7)
        return ("note", 12 * (octave + 1) + SEMI[s] + alter, st["dur"], m.group(5) == "~")

    def seq():
        out = []
        while st["i"] < len(toks):
            t = toks[st["i"]]
            st["i"] += 1
            if t == "}":
                return out
            if t == "{":
                out.append(("seq", seq()))
            elif t == "\\relative":
                ref = toks[st["i"]]
                st["i"] += 1
                m = re.match(r"([a-g])([',]*)", ref)
                st["dia"] = 3 * 7 + STEP[m.group(1)] + 7 * (m.group(2).count("'") - m.group(2).count(","))
            elif t == "\\unfold":
                n = int(toks[st["i"]])
                st["i"] += 2  # count and "{"
                out.append(("repeat", n, seq()))
            elif t == "\\volta":
                st["i"] += 2
                body = seq()
                alts = []
                if st["i"] < len(toks) and toks[st["i"]] == "\\alternative":
                    st["i"] += 2
                    while toks[st["i"]] == "{":
                        st["i"] += 1
                        alts.append(seq())
                    st["i"] += 1  # closing } of \alternative
                out.append(("volta", body, alts))
            elif t == "\\tempo":
                st["i"] += 2  # "4." and "="
                out.append(("tempo", float(toks[st["i"]]) * 1.5))
                st["i"] += 1
            elif t.startswith("R"):
                m = re.match(r"R(\d+\.*)(?:\*(\d+))?", t)
                st["dur"] = dur_of(m.group(1), st["dur"])
                out.append(("rest", st["dur"] * int(m.group(2) or 1)))
            elif t.startswith("r"):
                st["dur"] = dur_of(t[1:], st["dur"])
                out.append(("rest", st["dur"]))
            elif t[0] in STEP:
                out.append(note(t))
            elif t == "~" and out and out[-1][0] == "note":
                out[-1] = out[-1][:3] + (True,)
        return out

    return seq()


def flatten(tree, beat=0.0, events=None, tempos=None):
    """Notes as [start beat, beats, midi]; ties merged. A volta plays the
    body once, then the last alternative (the ending)."""
    if events is None:
        events, tempos = [], []
    tie = [False]

    def walk(items):
        nonlocal beat
        for it in items:
            kind = it[0]
            if kind == "note":
                _, midi, d, tied = it
                if tie[0] and events and events[-1][2] == midi:
                    events[-1][1] += d
                else:
                    events.append([beat, d, midi])
                tie[0] = tied
                beat += d
            elif kind == "rest":
                tie[0] = False
                beat += it[1]
            elif kind == "tempo":
                tempos.append((beat, it[1]))
            elif kind == "seq":
                walk(it[1])
            elif kind == "repeat":
                for _ in range(it[1]):
                    walk(it[2])
            elif kind == "volta":
                walk(it[1])
                if it[2]:
                    walk(it[2][-1])

    walk(tree)
    return events, tempos, beat


VOICES = {}
TEMPOS = []
TOTAL_BEATS = 0.0
for name, src in [("soprano", SOPRANO), ("alto", ALTO), ("tenor", TENOR), ("bass", BASS)]:
    ev, tp, end = flatten(parse(src))
    VOICES[name] = ev
    TEMPOS += tp
    TOTAL_BEATS = max(TOTAL_BEATS, end)
TEMPOS.sort()

BASE_QPM = DOTTED_QUARTER * 1.5


def sec(beat):
    """Beat position to seconds through the tempo map."""
    t, b, qpm = 0.0, 0.0, BASE_QPM
    for tb, tq in TEMPOS:
        if beat <= tb:
            break
        t += (tb - b) * 60.0 / qpm
        b, qpm = tb, tq
    return t + (beat - b) * 60.0 / qpm


def hz(midi):
    return 440.0 * 2 ** ((midi - 69) / 12)


NAMES = ["C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B"]


def note_name(m):
    return "%s%d" % (NAMES[m % 12], m // 12 - 1)


# ---------------------------------------------------------------- synthesis
END = sec(TOTAL_BEATS)
DUR = END + 4.0
N = int(SR * DUR)
L = array.array("d", bytes(8 * N))
R = array.array("d", bytes(8 * N))


def mix(samples, t0, gain, pan):
    """Add a mono buffer at t0 seconds; pan -1 left .. +1 right."""
    s = int(t0 * SR)
    gl, gr = gain * (1 - 0.45 * pan), gain * (1 + 0.45 * pan)
    end = min(len(samples), N - s)
    for i in range(max(0, -s), end):
        v = samples[i]
        L[s + i] += v * gl
        R[s + i] += v * gr


_cache = {}


def partials(key, f, length, parts, attack=0.002):
    """Sum of decaying sines: parts = [(ratio, amp, decay seconds)]."""
    k = (key, round(f, 3), round(length, 3))
    if k in _cache:
        return _cache[k]
    n = int(length * SR)
    out = array.array("d", bytes(8 * n))
    for ratio, amp, decay in parts:
        w = TAU * f * ratio / SR
        if f * ratio > SR * 0.45:
            continue
        g = math.exp(-1.0 / (decay * SR))
        a = amp
        for i in range(n):
            out[i] += a * math.sin(w * i)
            a *= g
    na = int(attack * SR)
    for i in range(min(na, n)):
        out[i] *= i / na
    nr = min(int(0.05 * SR), n)
    for i in range(nr):
        out[n - 1 - i] *= i / nr
    _cache[k] = out
    return out


def bell(f, length):
    return partials("bell", f, length, [(1, 1.0, 0.9), (2, 0.32, 0.45), (3, 0.10, 0.25), (4.07, 0.07, 0.15), (6.9, 0.04, 0.03)])


def toll(f):
    # Church bell: hum, prime, minor-third tierce, quint, nominal.
    return partials("toll", f, 4.0, [(0.5, 0.3, 1.2), (1.0, 0.8, 1.5), (1.19, 0.45, 1.3), (1.5, 0.25, 1.0), (2.0, 0.4, 0.9), (2.66, 0.14, 0.5), (3.01, 0.09, 0.35)], 0.003)


TABLE = 4096
OOH = array.array("d", (
    sum(a * math.sin(TAU * h * i / TABLE) for h, a in enumerate([1.0, 0.45, 0.22, 0.12, 0.07, 0.04, 0.025, 0.015], 1))
    for i in range(TABLE)
))
peak = max(abs(v) for v in OOH)
OOH = array.array("d", (v / peak for v in OOH))
PLUCK = array.array("d", (
    sum(a * math.sin(TAU * h * i / TABLE) for h, a in enumerate([1.0, 0.55, 0.25, 0.12], 1)) / 1.6
    for i in range(TABLE)
))


def pad(f, length, attack=0.12, release=0.35):
    """Two detuned wavetable voices with delayed vibrato: a soft 'ooh'."""
    n = int((length + release) * SR)
    out = array.array("d", bytes(8 * n))
    for detune in (0.9977, 1.0023):
        ph = rnd.random() * TABLE
        base = f * detune * TABLE / SR
        vib = 1.0
        for i in range(n):
            if i % 8 == 0:
                t = i / SR
                vib = 1 + 0.004 * min(1.0, t / 0.6) * math.sin(TAU * 5.2 * t)
            ph += base * vib
            out[i] += OOH[int(ph) & (TABLE - 1)] * 0.5
    na, nr, ns = int(attack * SR), int(release * SR), int(length * SR)
    for i in range(n):
        if i < na:
            out[i] *= i / na
        elif i >= ns:
            out[i] *= max(0.0, 1 - (i - ns) / nr)
    return out


def pluck(f, length):
    n = int((length + 0.15) * SR)
    out = array.array("d", bytes(8 * n))
    ph, inc = 0.0, f * TABLE / SR
    ns = int(length * SR)
    for i in range(n):
        t = i / SR
        env = (0.35 + 0.65 * math.exp(-t / 0.25)) * min(1.0, i / 96)
        if i >= ns:
            env *= max(0.0, 1 - (i - ns) / (0.15 * SR))
        ph += inc
        out[i] = PLUCK[int(ph) & (TABLE - 1)] * env
    return out


def kick():
    n = int(0.45 * SR)
    out = array.array("d", bytes(8 * n))
    ph = 0.0
    for i in range(n):
        t = i / SR
        f = 45 + 75 * math.exp(-t * 28)
        ph += TAU * f / SR
        out[i] = math.sin(ph) * math.exp(-t * 7) * min(1.0, i / 24)
    return out


def jingle():
    """Sleigh bells: a cluster of short high partials plus a noise tick."""
    n = int(0.16 * SR)
    out = array.array("d", bytes(8 * n))
    for _ in range(5):
        f = rnd.uniform(5200, 9800)
        w = TAU * f / SR
        a = rnd.uniform(0.5, 1.0)
        ph = rnd.random() * TAU
        for i in range(n):
            out[i] += a * math.sin(w * i + ph) * math.exp(-i / (0.035 * SR))
    prev = 0.0
    for i in range(int(0.02 * SR)):
        x = rnd.uniform(-1, 1)
        out[i] += (x - prev) * 0.8 * math.exp(-i / (0.006 * SR))
        prev = x
    return out


def bar_of(beat):
    return int(beat // 3)


def velocity(bar):
    """The arc: quiet bells, voices join, full from the climax, softer ending."""
    if bar < 8:
        return 0.75
    if bar < 16:
        return 0.88
    if bar < 32:
        return 1.0
    return 0.85


def render():
    sop, alto, ten, bass = (VOICES[k] for k in ("soprano", "alto", "tenor", "bass"))
    for b, d, m in sop:
        t0, t1 = sec(b), sec(b + d)
        ring = max(t1 - t0 + 0.5, 1.2)
        mix(bell(hz(m + 12), ring), t0, 0.16 * velocity(bar_of(b)), -0.15)
        if bar_of(b) >= 16:  # the climax doubles the melody at pitch
            mix(bell(hz(m), ring), t0, 0.07, 0.1)
    for b, d, m in alto:
        mix(pad(hz(m), sec(b + d) - sec(b)), sec(b), 0.075 * velocity(bar_of(b)), -0.45)
    for b, d, m in ten:
        mix(pad(hz(m), sec(b + d) - sec(b)), sec(b), 0.07 * velocity(bar_of(b)), 0.45)
    for b, d, m in bass:
        mix(pluck(hz(m - 12), sec(b + d) - sec(b)), sec(b), 0.24 * velocity(bar_of(b)), 0.0)

    bars = int(TOTAL_BEATS // 3)
    k = kick()
    for bar in range(bars):
        t = sec(bar * 3)
        if bar % 4 == 0 and bar < 32:
            mix(toll(hz(43)), t, 0.12, 0.0)  # G2 bell
        if 12 <= bar < 16:
            mix(k, t, 0.45, 0.0)
        elif 16 <= bar < 32:
            mix(k, t, 0.5, 0.0)
            mix(k, sec(bar * 3 + 2), 0.32, 0.0)
            for e in range(6):
                accent = 1.0 if e % 2 == 0 else 0.6
                mix(jingle(), sec(bar * 3 + e * 0.5), 0.05 * accent, 0.35 if e % 2 else -0.35)
    # The final g: a low bell under the last note.
    last = sec(TOTAL_BEATS - 1)
    mix(toll(hz(43)), last, 0.2, 0.0)
    mix(toll(hz(55)), last, 0.08, 0.0)


def reverb():
    """Schroeder reverb: four combs and two allpasses per channel."""
    for buf, spread in ((L, 0), (R, 23)):
        dry = array.array("d", buf)
        wet = array.array("d", bytes(8 * N))
        for ms in (29.7, 37.1, 41.1, 43.7):
            d = int((ms * SR / 1000)) + spread
            line = array.array("d", bytes(8 * N))
            for i in range(N):
                y = dry[i] + (0.8 * line[i - d] if i >= d else 0.0)
                line[i] = y
                wet[i] += y * 0.25
        for ms in (5.0, 1.7):
            d = int(ms * SR / 1000)
            out = array.array("d", bytes(8 * N))
            for i in range(N):
                x = wet[i]
                xd = wet[i - d] if i >= d else 0.0
                yd = out[i - d] if i >= d else 0.0
                out[i] = -0.7 * x + xd + 0.7 * yd
            wet = out
        for i in range(N):
            buf[i] = dry[i] * 0.85 + wet[i] * 0.22


def write(path):
    peak = max(max(abs(v) for v in L), max(abs(v) for v in R))
    g = 0.89 / peak
    fade0 = N - int(1.5 * SR)
    frames = array.array("h", bytes(4 * N))
    for i in range(N):
        f = 1.0 if i < fade0 else (N - i) / (N - fade0)
        frames[2 * i] = int(max(-1.0, min(1.0, L[i] * g * f)) * 32767)
        frames[2 * i + 1] = int(max(-1.0, min(1.0, R[i] * g * f)) * 32767)
    with wave.open(path, "wb") as w:
        w.setnchannels(2)
        w.setsampwidth(2)
        w.setframerate(SR)
        w.writeframes(frames.tobytes())


if __name__ == "__main__":
    if "--check" in sys.argv:
        for name, ev in VOICES.items():
            end = ev[-1][0] + ev[-1][1]
            print("%-8s %3d notes, ends at bar %.1f: %s" % (name, len(ev), end / 3, " ".join(note_name(m) for _, _, m in ev[:12])))
        print("tempo map:", TEMPOS, "length %.1f s" % END)
        sys.exit(0)
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    render()
    reverb()
    write(sys.argv[1])
    print("wrote %s (%.1f s)" % (sys.argv[1], DUR))

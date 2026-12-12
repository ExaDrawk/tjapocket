"""Pocket Simple effects, synthesized from scratch without recordings or samples.

Only the Python standard library is required and every sound is deterministic
(fixed seeds). No licence is granted to users of the distributed assets; the
project's existing proprietary terms apply.

Palette: a warm wooden mallet for menu feedback, glass bells for sparkle, a
soft brass-like pad for fanfares and a two-layer taiko (membrane modes plus a
skin/beater transient) for the drum. Low-mid content is kept on purpose so the
drum still reads on small phone speakers.
"""
from pathlib import Path
import array
import hashlib
import json
import math
import random
import sys
import wave

RATE = 48000
TAU = math.tau
ROOT = Path(__file__).resolve().parents[1]
DEST = ROOT / "app/src/main/assets/skins/pocket-simple/Sounds"


def frames(seconds):
    return max(1, round(seconds * RATE))


def midi_hz(midi):
    return 440.0 * 2 ** ((midi - 69) / 12)


def add(target, source, at=0.0, gain=1.0):
    start = round(at * RATE)
    end = start + len(source)
    if len(target) < end:
        target.extend([0.0] * (end - len(target)))
    for i, value in enumerate(source):
        target[start + i] += value * gain
    return target


def noise(seconds, seed):
    rng = random.Random(seed)
    return [rng.uniform(-1, 1) for _ in range(frames(seconds))]


def lowpass(x, hz):
    a = 1 - math.exp(-TAU * hz / RATE)
    y, out = 0.0, []
    for v in x:
        y += a * (v - y)
        out.append(y)
    return out


def highpass(x, hz):
    return [v - l for v, l in zip(x, lowpass(x, hz))]


def bandpass(x, hz, q, end_hz=None):
    """RBJ constant-peak band-pass; end_hz sweeps the centre exponentially."""
    out, x1, x2, y1, y2 = [], 0.0, 0.0, 0.0, 0.0
    count = len(x)
    for i, v in enumerate(x):
        centre = hz if end_hz is None else hz * (end_hz / hz) ** (i / max(1, count - 1))
        w = TAU * min(centre, RATE * .45) / RATE
        alpha = math.sin(w) / (2 * q)
        a0, a1, a2 = 1 + alpha, -2 * math.cos(w), 1 - alpha
        y = (alpha * v - alpha * x2 - a1 * y1 - a2 * y2) / a0
        x2, x1, y2, y1 = x1, v, y1, y
        out.append(y)
    return out


def decay(x, seconds, attack=8):
    return [v * min(1.0, i / attack) * math.exp(-i / RATE / seconds) for i, v in enumerate(x)]


def reverb(x, wet=.18, room=.80, damp=.30, tail=.9):
    """Small Schroeder room so tails sound like a space, not a cut."""
    x = x + [0.0] * frames(tail)
    combs = [[[0.0] * frames(ms / 1000), 0, 0.0] for ms in (29.7, 37.1, 41.1, 43.7)]
    passes = [[[0.0] * frames(ms / 1000), 0] for ms in (5.0, 1.7)]
    out = []
    for v in x:
        acc = 0.0
        for comb in combs:
            buf, idx, store = comb
            y = buf[idx]
            store = y * (1 - damp) + store * damp
            buf[idx] = v * .3 + store * room
            comb[1], comb[2] = (idx + 1) % len(buf), store
            acc += y
        for ap in passes:
            buf, idx = ap
            delayed = buf[idx]
            buf[idx] = acc + delayed * .5
            acc = delayed - acc * .5
            ap[1] = (idx + 1) % len(buf)
        out.append(v + wet * acc)
    return out


def drive(x, amount):
    norm = math.tanh(amount)
    return [math.tanh(v * amount) / norm for v in x]


# --- instruments -----------------------------------------------------------

def mallet(midi, length=.3, ring=.16, bright=1.0, seed=1):
    """Wooden bar: tuned 1:4:10 partials over a short felt click."""
    hz = midi_hz(midi)
    partials = [(r, a, d) for r, a, d in ((1.0, 1.0, 1.0), (3.98, .30 * bright, .32), (9.9, .09 * bright, .12))
                if hz * r < RATE * .45]
    out = []
    for i in range(frames(length)):
        t = i / RATE
        v = sum(a * math.sin(TAU * hz * r * t) * math.exp(-t / (ring * d)) for r, a, d in partials)
        out.append(v * min(1.0, i / 10))
    click = decay(lowpass(noise(.01, seed), min(7000, hz * 6)), .0015, attack=2)
    return add(out, click, gain=.35 * bright)


def bell(midi, length=1.0, ring=.45):
    """Glass bell: inharmonic partials, the upper ones dying first."""
    hz = midi_hz(midi)
    partials = [(r, a, d) for r, a, d in ((1.0, 1.0, 1.0), (2.0, .30, .55), (2.76, .26, .42), (5.40, .11, .22), (8.93, .05, .12))
                if hz * r < RATE * .45]
    return [sum(a * math.sin(TAU * hz * r * i / RATE) * math.exp(-i / RATE / (ring * d)) for r, a, d in partials)
            * min(1.0, i / 10) for i in range(frames(length))]


def horn(midi, length, attack=.014, release=.30, bright=.6):
    """Soft brass pad: band-limited saw with a falling brightness and two detuned voices."""
    out = []
    hold = length - release
    for cents, level in ((0, 1.0), (7, .55)):
        hz = midi_hz(midi) * 2 ** (cents / 1200)
        harmonics = [k for k in range(1, 11) if hz * k < RATE * .42]
        voice = []
        for i in range(frames(length)):
            t = i / RATE
            env = min(1.0, t / attack) * (1.0 if t < hold else math.exp(-(t - hold) / (release / 4)))
            shine = bright * (.55 + .45 * math.exp(-t / .18))
            vib = 1 + .0025 * math.sin(TAU * 5.2 * t) * min(1.0, t / .25)
            v = sum(math.sin(TAU * hz * k * t * vib) * shine ** (k - 1) / k for k in harmonics)
            voice.append(v * env)
        add(out, voice, gain=level)
    return out


def taiko_don(seed=160):
    """Membrane modes (ideal drum ratios) with a pitch drop, body and skin slap."""
    length, f0 = .42, 86.0
    modes = ((1.00, 1.00, .20), (1.59, .55, .12), (2.14, .48, .085), (2.30, .36, .070), (2.65, .24, .050), (2.92, .16, .040))
    phases = [0.0] * len(modes)
    out = []
    for i in range(frames(length)):
        t = i / RATE
        bend = 1 + .30 * math.exp(-t / .018)
        v = 0.0
        for m, (ratio, amp, life) in enumerate(modes):
            phases[m] += TAU * f0 * ratio * bend / RATE
            v += amp * math.sin(phases[m]) * math.exp(-t / life)
        out.append(v * min(1.0, i / 6))
    add(out, decay(bandpass(noise(.12, seed), 260, 2.5), .055, attack=4), gain=2.6)
    add(out, decay(bandpass(noise(.03, seed + 1), 950, .8), .0075, attack=2), gain=1.5)
    add(out, decay(highpass(noise(.01, seed + 2), 3200), .0012, attack=2), gain=.45)
    return drive(out, 1.7)


def taiko_ka(seed=713):
    """Rim knock: short wooden modes, a bright transient and a little shell."""
    out = []
    modes = ((1180, .55, .028), (1870, .42, .019), (2950, .28, .012), (4100, .15, .007))
    for i in range(frames(.16)):
        t = i / RATE
        v = sum(a * math.sin(TAU * hz * t) * math.exp(-t / life) for hz, a, life in modes)
        v += .26 * math.sin(TAU * 430 * t) * math.exp(-t / .024)
        out.append(v * min(1.0, i / 4))
    add(out, decay(bandpass(noise(.02, seed), 2600, 1.2), .004, attack=2), gain=1.6)
    return drive(out, 1.3)


def pop(seed=800):
    """Balloon burst: a crack, a rubber snap and a small thump."""
    out = decay(highpass(noise(.03, seed), 1200), .0025, attack=2)
    snap, thump = [], []
    p1 = p2 = 0.0
    for i in range(frames(.16)):
        t = i / RATE
        p1 += TAU * (250 + 650 * math.exp(-t / .006)) / RATE
        p2 += TAU * (90 + 70 * math.exp(-t / .010)) / RATE
        snap.append(.40 * math.sin(p1) * math.exp(-t / .020))
        thump.append(.60 * math.sin(p2) * math.exp(-t / .035) * min(1.0, i / 6))
    return drive(add(add(out, snap), thump), 1.4)


# --- composed effects -------------------------------------------------------

def sequence(notes, step, **kw):
    out = []
    for index, midi in enumerate(notes):
        add(out, mallet(midi, seed=index + 11, **kw), at=index * step)
    return out


def chord(builder, notes, at, out, gain=1.0, stagger=0.0, **kw):
    for index, midi in enumerate(notes):
        add(out, builder(midi, **kw), at=at + index * stagger, gain=gain / len(notes) ** .5)
    return out


def gauge():
    """Result gauge fill: one tick per 2% (59ms), rising; the engine truncates it at the reached gauge."""
    out = []
    for k in range(50):
        add(out, mallet(72 + 24 * k / 49, length=.05, ring=.022, bright=.5, seed=k), at=k * .059, gain=.6 + .4 * k / 49)
    hiss = bandpass(noise(2.95, 31), 400, 1.5, end_hz=3200)
    return add(out, [v * min(1.0, i / 48) for i, v in enumerate(hiss)], gain=.10)


def fanfare(arpeggio, step, chords, sparkle, length):
    out = taiko_don()
    add(out, sequence(arpeggio, step, ring=.22, length=.5), gain=.8)
    for at, notes, hold in chords:
        chord(horn, notes, at, out, gain=.55, length=hold)
        chord(mallet, notes[-2:], at, out, gain=.5, ring=.3, length=.8)
    for index, (at, midi) in enumerate(sparkle):
        add(out, bell(midi, length=1.2), at=at, gain=.28)
    return reverb(out, wet=.22, tail=max(.3, length - len(out) / RATE))


def build():
    don, ka = taiko_don(), taiko_ka()
    swish = bandpass(noise(.12, 51), 700, 2.0, end_hz=5200)
    skip = add(mallet(91, length=.08, ring=.03), [v * math.sin(math.pi * i / len(swish)) ** .5 for i, v in enumerate(swish)],
               at=.01, gain=1.6)
    error = []
    for at in (0.0, .10):
        buzz = [sum(math.sin(TAU * midi_hz(52) * k * i / RATE) / k for k in (1, 3, 5, 7)) * min(1.0, i / 12)
                * math.exp(-i / RATE / .05) for i in range(frames(.09))]
        add(error, lowpass(buzz, 2600), at=at)
    error = add(error, mallet(52, length=.2, ring=.06, bright=.4), gain=.5)
    glide, phase = [], 0.0
    for i in range(frames(.55)):
        t = i / RATE
        phase += TAU * midi_hz(70 - 12 * min(1.0, t / .42)) / RATE
        glide.append((math.sin(phase) + .3 * math.sin(2 * phase)) * min(1.0, t / .01) * math.exp(-t / .22))
    miss = add(mallet(74, length=.25, ring=.08, bright=.6), lowpass(glide, 2400), at=.02, gain=.8)
    bomb = add(decay(highpass(noise(.02, 90), 800), .004, attack=2),
               decay(lowpass(noise(.6, 91), 380), .12, attack=4), gain=1.4)
    boom, phase = [], 0.0
    for i in range(frames(.6)):
        t = i / RATE
        phase += TAU * (45 + 40 * math.exp(-t / .04)) / RATE
        boom.append(math.sin(phase) * math.exp(-t / .16) * min(1.0, i / 8))
    bomb = drive(add(bomb, boom, gain=.9), 2.0)
    kusudama = add(pop(), [], 0)
    for index, midi in enumerate((84, 86, 88, 91, 93, 96, 98, 100)):
        add(kusudama, bell(midi, length=.9, ring=.35), at=.03 + index * .04, gain=.30)
    section = add(list(don), don, at=.18, gain=.85)
    chord(bell, [84, 88], .36, section, gain=.5, length=.9)
    first = add(add(list(don), don, at=.15, gain=.85), don, at=.30, gain=.95)
    chord(horn, [72, 79, 84], .45, first, gain=.6, length=.55)
    dan_failed = add(lowpass(don, 900), sequence([69, 65, 62], .14, ring=.2, bright=.5, length=.6), at=.02, gain=.8)
    rank = add(lowpass(don, 1500), [], 0)
    chord(bell, [84, 88, 91], 0.0, rank, gain=.9, length=1.0)
    crown = sequence([84, 88, 91, 96], .05, ring=.18, length=.6)
    for at, midi in ((.22, 100), (.28, 103), (.34, 108)):
        add(crown, bell(midi, length=.9, ring=.3), at=at, gain=.35)
    pon, phase = [], 0.0
    for i in range(frames(.2)):
        t = i / RATE
        phase += TAU * midi_hz(79) * (1 + .06 * math.exp(-t / .012)) / RATE
        pon.append((math.sin(phase) + .22 * math.sin(2 * phase)) * min(1.0, i / 8) * math.exp(-t / .07))
    failed = sequence([76, 72, 69], .16, ring=.25, bright=.5, length=.6)
    chord(horn, [57, 64, 69], .48, failed, gain=.6, length=.7, attack=.03, bright=.35)
    return {
        "Taiko/dong": (don, .88), "Taiko/ka": (ka, .66),
        "Move": (mallet(88, length=.07, ring=.025, bright=.6), .26),
        "Scroll": (mallet(84, length=.06, ring=.02, bright=.6), .24),
        "Change": (sequence([83, 88], .03, ring=.05, length=.13), .30),
        "Decide": (reverb(chord(mallet, [79, 86], 0, [], stagger=.015, ring=.12, length=.4) +
                          [], wet=.12, tail=.25), .42),
        "SongDecide": (reverb(add(add(list(don), sequence([72, 79, 84], .06, ring=.16, length=.5), gain=.9),
                                  bell(88, length=.8), at=.12, gain=.3), wet=.18, tail=.3), .50),
        "Cancel": (lowpass(sequence([79, 72], .06, ring=.08, bright=.5, length=.24), 3500), .34),
        "Error": (error, .46),
        "Skip": (skip, .30),
        "Pause": (reverb(lowpass(sequence([81, 76], .05, ring=.08, length=.25), 3000), wet=.1, tail=.15), .32),
        "Resume": (reverb(lowpass(sequence([76, 81], .05, ring=.08, length=.25), 3000), wet=.1, tail=.15), .32),
        "Jump Point": (sequence([79, 83, 86], .03, ring=.08, length=.2), .30),
        "balloon": (pop(), .92),
        "Bomb": (bomb, .86),
        "Kusudama": (reverb(kusudama, wet=.2, tail=.4), .62),
        "KusudamaMiss": (miss, .36),
        "Clear": (fanfare([72, 76, 79, 84], .09, [(.27, [72, 76, 79, 84], 1.0)], [(.27, 88), (.36, 91)], 1.9), .56),
        "FullCombo": (fanfare([67, 72, 76, 79, 84, 88], .075, [(.45, [72, 79, 84, 88], 1.2)],
                              [(.50, 91), (.58, 96), (.66, 100)], 2.4), .60),
        "AllPerfect": (fanfare([72, 76, 79, 84, 88, 91], .065, [(.39, [65, 72, 77, 81], .38), (.78, [72, 79, 84, 88, 91], 1.3)],
                               [(.80 + .06 * k, m) for k, m in enumerate((96, 100, 103, 108))], 2.9), .62),
        "Failed": (reverb(lowpass(failed, 2500), wet=.18, tail=.4), .40),
        "Gauge": (gauge(), .22),
        "Pon": (pon, .30),
        "ScoreDon": (don, .60),
        "ResultScreen/RankIn": (reverb(rank, wet=.15, tail=.3), .42),
        "ResultScreen/CrownIn": (reverb(crown, wet=.2, tail=.4), .44),
        "Dan/Section": (reverb(section, wet=.15, tail=.3), .46),
        "Dan/Section_First": (reverb(first, wet=.18, tail=.4), .50),
        "Dan/Failed": (reverb(dan_failed, wet=.18, tail=.4), .44),
    }


def pcm(samples, peak):
    # Remove DC, then fade the first 6 samples in and the final 4ms to exact silence.
    dc = sum(samples) / len(samples)
    values = [(v - dc) * min(1, i / 6, (len(samples) - 1 - i) / 192) for i, v in enumerate(samples)]
    maximum = max(abs(v) for v in values)
    assert maximum > 0 and math.isfinite(maximum)
    values = [round(v * peak / maximum * 32767) for v in values]
    assert max(abs(v) for v in values) < 32767
    assert values[0] == values[-1] == 0
    first = next(i for i, v in enumerate(values) if abs(v) > 327)
    assert first / RATE < .001, "Effect must start within 1ms"
    data = array.array("h", values)
    if sys.byteorder != "little":
        data.byteswap()
    return data.tobytes(), {"durationMs": len(values) / RATE * 1000,
                           "peakDbfs": 20 * math.log10(max(abs(v) for v in values) / 32768),
                           "rmsDbfs": 20 * math.log10(math.sqrt(sum(v * v for v in values) / len(values)) / 32768),
                           "onsetMs": first / RATE * 1000}


def generate(destination=DEST, only=None):
    manifest = {}
    for relative, (samples, peak) in build().items():
        if only is not None and relative not in only:
            continue
        path = destination / (relative + ".wav")
        path.parent.mkdir(parents=True, exist_ok=True)
        data, metrics = pcm(samples, peak)
        with wave.open(str(path), "wb") as stream:
            stream.setparams((1, 2, RATE, 0, "NONE", "not compressed"))
            stream.writeframes(data)
        manifest[relative + ".wav"] = {**metrics, "sha256": hashlib.sha256(path.read_bytes()).hexdigest()}
    return manifest


if __name__ == "__main__":
    print(json.dumps(generate(Path(sys.argv[1]) if len(sys.argv) > 1 else DEST), indent=2))

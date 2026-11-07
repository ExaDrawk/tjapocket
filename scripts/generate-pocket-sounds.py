"""Original Pocket Simple effects, synthesized without recordings or samples.

Only the Python standard library is required. No licence is granted to users
of the distributed assets; the project's existing proprietary terms apply.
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
ROOT = Path(__file__).resolve().parents[1]
DEST = ROOT / "app/src/main/assets/skins/pocket-simple/Sounds"


def drum(rim=False):
    """Damped membrane modes and a filtered impact, with a sub-ms attack."""
    duration = .13 if rim else .24
    rng = random.Random(713 if rim else 160)
    modes = ((1120, .56, .017), (1790, .25, .011), (2830, .13, .007)) if rim else (
        (108, .66, .048), (181, .24, .030), (263, .10, .018))
    phases = [0.0] * len(modes)
    low = 0.0
    samples = []
    for i in range(round(duration * RATE)):
        t = i / RATE
        noise = rng.uniform(-1, 1)
        low += (.55 if rim else .24) * (noise - low)
        impact = (noise - low if rim else low) * math.exp(-t / (.003 if rim else .002))
        value = impact * (.42 if rim else .30)
        for m, (hz, gain, decay) in enumerate(modes):
            phases[m] += math.tau * hz * (1 + .55 * math.exp(-t / .0035)) / RATE
            value += gain * math.sin(phases[m]) * math.exp(-t / decay)
        attack = min(1.0, i / 8)
        tail = min(1.0, (duration - t) / .006)
        samples.append(math.tanh(value * 1.35) * attack * tail)
    return samples


def chime(notes, step=.065, decay=.075, length=.32):
    """Short original interval gestures, not sampled melodies."""
    output = [0.0] * round(length * RATE)
    for index, midi in enumerate(notes):
        start = round(index * step * RATE)
        hz = 440 * 2 ** ((midi - 69) / 12)
        for i in range(max(0, len(output) - start)):
            t = i / RATE
            envelope = min(1.0, i / 24) * math.exp(-t / decay)
            tone = math.sin(math.tau * hz * t) + .18 * math.sin(math.tau * hz * 2.01 * t)
            output[start + i] += tone * envelope
    return output


def pop():
    rng = random.Random(800)
    return [min(1, i / 6) * (math.sin(150 * (1 - math.exp(-i / RATE / .012))) *
            math.exp(-i / RATE / .022) + .40 * rng.uniform(-1, 1) * math.exp(-i / RATE / .009))
            for i in range(round(.17 * RATE))]


def pcm(samples, peak):
    maximum = max(abs(v) for v in samples)
    assert maximum > 0
    # Remove the tiny DC component, then fade the final 4ms to exact silence.
    dc = sum(samples) / len(samples)
    values = [(v - dc) * min(1, i / 6, (len(samples) - 1 - i) / 192)
              for i, v in enumerate(samples)]
    gain = peak / max(abs(v) for v in values)
    values = [round(v * gain * 32767) for v in values]
    assert max(abs(v) for v in values) < 32767
    assert values[0] == values[-1] == 0
    first = next(i for i, v in enumerate(values) if abs(v) > 327)
    assert first / RATE < .001, "Effect must start within 1ms"
    data = array.array("h", values)
    if sys.byteorder != "little":
        data.byteswap()
    return data.tobytes(), {"durationMs": len(values) / RATE * 1000,
                           "peakDbfs": 20 * math.log10(max(abs(v) for v in values) / 32768),
                           "rmsDbfs": 20 * math.log10(math.sqrt(sum(v*v for v in values) / len(values)) / 32768),
                           "onsetMs": first / RATE * 1000}


def generate(destination=DEST, only=None):
    don, ka = drum(), drum(True)
    sounds = {
        "Taiko/dong": (don, .82), "Taiko/ka": (ka, .82),
        "Move": (chime([84], decay=.012, length=.055), .22),
        "Change": (chime([81, 88], step=.028, decay=.024, length=.12), .29),
        "Cancel": (chime([76, 69], step=.045, decay=.035, length=.19), .32),
        "Decide": (chime([76, 83], step=.035, decay=.045, length=.20), .40),
        "SongDecide": (chime([72, 79, 84], step=.055, length=.36), .44),
        "Error": (chime([58, 57], step=.065, decay=.025, length=.20), .29),
        "Skip": (chime([79, 84], step=.03, length=.18), .27),
        "Pause": (chime([76, 72],step=.04,length=.16),.27),
        "Resume": (chime([72, 79],step=.04,length=.16),.27),
        "Scroll": (chime([84],decay=.018,length=.07),.22),
        "Jump Point": (chime([79, 86],step=.025,length=.14),.27),
        "balloon": (pop(), .68),
        "Kusudama": (chime([72, 79, 84, 88], step=.055, length=.5), .58),
        "KusudamaMiss": (chime([67, 62], step=.08, length=.3), .32),
        "Clear": (chime([72, 76, 79], step=.10, decay=.14, length=.80), .53),
        "FullCombo": (chime([72, 79, 84, 88], step=.085, decay=.16, length=.95), .58),
        "AllPerfect": (chime([72, 76, 79, 84, 88], step=.075, decay=.18, length=1.05), .60),
        "Failed": (chime([67, 64, 60], step=.105, decay=.09, length=.65), .36),
        "Gauge": (chime([88], decay=.018, length=.08), .18),
        "Pon": (chime([79], decay=.025, length=.11), .27),
        "ScoreDon": (don, .45),
        "ResultScreen/RankIn": (chime([79, 86], step=.045, length=.25), .38),
        "ResultScreen/CrownIn": (chime([84, 88, 91], step=.04, length=.32), .42),
    }
    manifest = {}
    for relative, (samples, peak) in sounds.items():
        if only is not None and relative not in only:continue
        path = destination / (relative + ".wav")
        path.parent.mkdir(parents=True, exist_ok=True)
        data, metrics = pcm(samples, peak)
        with wave.open(str(path), "wb") as stream:
            stream.setparams((1, 2, RATE, 0, "NONE", "not compressed"))
            stream.writeframes(data)
        manifest[relative + ".wav"] = {**metrics, "sha256": hashlib.sha256(path.read_bytes()).hexdigest()}
    return manifest


if __name__ == "__main__":
    manifest = generate()
    print(json.dumps(manifest, indent=2))

"""Makes the game's sounds.

    python3 sounds.py <folder>
"""
import math
import random
import struct
import sys
import wave

RATE = 22050
TAU = math.tau


def write(folder, name, samples, level=0.85):
    peak = max(1e-6, max(abs(s) for s in samples))
    scale = level * 32767 / peak
    with wave.open(f"{folder}/{name}.wav", "wb") as out:
        out.setnchannels(1)
        out.setsampwidth(2)
        out.setframerate(RATE)
        out.writeframes(b"".join(struct.pack("<h", int(s * scale)) for s in samples))


def saw(phase):
    return 2.0 * (phase / TAU % 1.0) - 1.0


def square(phase):
    return 1.0 if phase / TAU % 1.0 < 0.5 else -1.0


def sweep(seconds, start, end, decay=0.0, shape=math.sin):
    """A tone that slides from one pitch to another and dies away."""
    out, phase = [], 0.0
    count = int(seconds * RATE)
    for i in range(count):
        t = i / count
        phase += TAU * (start + (end - start) * t) / RATE
        out.append(shape(phase) * math.exp(-decay * i / RATE))
    return out


def noise(seconds, keep=1.0, decay=0.0, seed=1):
    """Hiss, duller the smaller `keep` is."""
    rng = random.Random(seed)
    out, last = [], 0.0
    for i in range(int(seconds * RATE)):
        last += (rng.uniform(-1.0, 1.0) - last) * keep
        out.append(last * math.exp(-decay * i / RATE))
    return out


def mix(*parts):
    out = [0.0] * max(len(part) for part in parts)
    for part in parts:
        for i, sample in enumerate(part):
            out[i] += sample
    return out


def gain(samples, amount):
    return [s * amount for s in samples]


def after(seconds, samples):
    return [0.0] * int(seconds * RATE) + samples


def shaped(samples, rise, fall):
    """Fades in over `rise` seconds and out over `fall`."""
    count = len(samples)
    up, down = max(1, int(rise * RATE)), max(1, int(fall * RATE))
    return [
        s * min(1.0, i / up, (count - i) / down)
        for i, s in enumerate(samples)
    ]


def lowpass(samples, keep):
    out, last = [], 0.0
    for sample in samples:
        last += (sample - last) * keep
        out.append(last)
    return out


def main(folder):
    write(folder, "kick", mix(sweep(0.16, 190, 55, 22), gain(noise(0.03, 0.8, 90), 0.5)))
    write(folder, "bounce", sweep(0.12, 150, 80, 30), 0.6)
    write(folder, "thud", mix(sweep(0.2, 95, 45, 18), gain(noise(0.12, 0.25, 30, 2), 0.9)))
    write(folder, "boost", shaped(lowpass(noise(0.34, 0.5, 0, 3), 0.35), 0.06, 0.2), 0.5)
    write(folder, "jump", sweep(0.13, 300, 640, 14), 0.5)
    write(folder, "dodge", mix(shaped(noise(0.2, 0.4, 6, 4), 0.02, 0.12), gain(sweep(0.18, 520, 240, 12), 0.5)), 0.6)
    write(folder, "land", gain(noise(0.1, 0.18, 40, 5), 1.0), 0.6)

    horn = [0.0]
    for pitch in (196.0, 247.0, 294.0, 392.0):
        horn = mix(horn, sweep(1.5, pitch, pitch * 1.004, 0, saw))
    write(folder, "horn", shaped(lowpass(horn, 0.22), 0.04, 0.35), 0.8)

    crowd = noise(2.8, 0.16, 0, 6)
    roar = []
    for i, sample in enumerate(crowd):
        t = i / RATE
        swell = min(1.0, t / 0.35) * min(1.0, (2.8 - t) / 1.4)
        ripple = 0.75 + 0.25 * math.sin(TAU * 7.0 * t) * math.sin(TAU * 1.3 * t)
        roar.append(sample * swell * ripple)
    write(folder, "crowd", mix(roar, gain(shaped(noise(2.8, 0.6, 0, 7), 0.4, 1.6), 0.12)), 0.8)

    def trill(seconds):
        out, phase = [], 0.0
        for i in range(int(seconds * RATE)):
            t = i / RATE
            phase += TAU * (2150 + 120 * math.sin(TAU * 34 * t)) / RATE
            out.append(math.sin(phase))
        return shaped(out, 0.01, 0.04)

    write(folder, "whistle", mix(trill(0.22), after(0.3, trill(0.6))), 0.5)
    write(folder, "beep", shaped(sweep(0.13, 660, 660, 0, square), 0.005, 0.03), 0.35)
    write(folder, "go", shaped(sweep(0.4, 990, 990, 4, square), 0.005, 0.1), 0.4)
    write(folder, "pickup", sweep(0.1, 880, 1320, 16), 0.45)
    write(
        folder,
        "charge",
        mix(sweep(0.12, 660, 660, 14), after(0.08, sweep(0.12, 880, 880, 14)), after(0.16, sweep(0.22, 1320, 1320, 9))),
        0.5,
    )
    write(
        folder,
        "wreck",
        mix(lowpass(noise(0.8, 0.5, 6, 8), 0.3), sweep(0.6, 80, 32, 5), gain(noise(0.05, 1.0, 60, 9), 0.6)),
        0.9,
    )
    write(folder, "tick", sweep(0.035, 1200, 1200, 60), 0.35)
    write(folder, "select", sweep(0.09, 700, 1050, 18), 0.45)
    write(folder, "feat", mix(sweep(0.14, 990, 990, 12), after(0.09, sweep(0.26, 1320, 1320, 8))), 0.5)

    def tune(notes, shape):
        out = [0.0]
        for start, pitch, seconds in notes:
            note = shaped(sweep(seconds, pitch, pitch, 3.0, shape), 0.01, 0.08)
            out = mix(out, after(start, note), after(start, gain(sweep(seconds, pitch * 2, pitch * 2, 6.0), 0.3)))
        return lowpass(out, 0.5)

    write(
        folder,
        "win",
        tune([(0.0, 523, 0.16), (0.15, 659, 0.16), (0.3, 784, 0.16), (0.45, 1047, 0.7), (0.45, 659, 0.7)], square),
        0.5,
    )
    write(folder, "lose", tune([(0.0, 392, 0.3), (0.28, 330, 0.3), (0.56, 262, 0.8)], saw), 0.5)


if __name__ == "__main__":
    main(sys.argv[1] if len(sys.argv) > 1 else ".")

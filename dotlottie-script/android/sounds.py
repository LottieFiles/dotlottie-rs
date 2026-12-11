"""Makes the game's sounds: six effects and a four bar loop of music.

    python3 sounds.py <folder>
"""
import math
import random
import struct
import sys
import wave

RATE = 22050
TAU = math.tau


def write(folder, name, samples):
    peak = max(1e-6, max(abs(s) for s in samples))
    scale = 0.85 * 32767 / peak
    with wave.open(f"{folder}/{name}.wav", "wb") as out:
        out.setnchannels(1)
        out.setsampwidth(2)
        out.setframerate(RATE)
        out.writeframes(b"".join(struct.pack("<h", int(s * scale)) for s in samples))


def tone(seconds, pitch, decay, shape=math.sin):
    count = int(seconds * RATE)
    return [shape(TAU * pitch * i / RATE) * math.exp(-decay * i / RATE) for i in range(count)]


def saw(phase):
    return 2.0 * (phase / TAU % 1.0) - 1.0


def square(phase):
    return 1.0 if phase / TAU % 1.0 < 0.5 else -1.0


def mix(*parts):
    out = [0.0] * max(len(part) for part in parts)
    for part in parts:
        for i, sample in enumerate(part):
            out[i] += sample
    return out


def gain(samples, amount):
    return [s * amount for s in samples]


def lowpass(samples, keep):
    out, last = [], 0.0
    for sample in samples:
        last += (sample - last) * keep
        out.append(last)
    return out


def sweep(seconds, start, end, shape):
    out, phase = [], 0.0
    count = int(seconds * RATE)
    for i in range(count):
        pitch = start * (end / start) ** (i / count)
        phase += TAU * pitch / RATE
        out.append(shape(phase))
    return out


def noise(seconds, rng):
    return [rng.uniform(-1.0, 1.0) for _ in range(int(seconds * RATE))]


def faded(samples, rise, fall):
    count = len(samples)
    rise, fall = int(rise * RATE), int(fall * RATE)
    return [
        s * min(1.0, i / max(1, rise)) * min(1.0, (count - i) / max(1, fall))
        for i, s in enumerate(samples)
    ]


def effects(folder, rng):
    write(folder, "light", mix(tone(0.3, 1318.5, 14), gain(tone(0.3, 1975.5, 18), 0.5)))
    rush = mix(sweep(0.7, 110, 990, saw), gain(lowpass(noise(0.7, rng), 0.4), 0.6))
    write(folder, "boost", faded(lowpass(rush, 0.5), 0.05, 0.3))
    crack = [s * math.exp(-9 * i / RATE) for i, s in enumerate(lowpass(noise(0.6, rng), 0.25))]
    write(folder, "crash", mix(crack, gain(tone(0.6, 62, 7), 1.2)))
    whoosh = lowpass(noise(0.32, rng), 0.3)
    write(folder, "close", faded([s * math.sin(math.pi * i / len(whoosh)) for i, s in enumerate(whoosh)], 0.02, 0.1))
    rise = []
    for pitch in (440.0, 523.25, 659.25, 880.0):
        rise += tone(0.11, pitch, 9, lambda p: 0.6 * math.sin(p) + 0.4 * square(p) * 0.5)
    write(folder, "start", faded(rise + tone(0.3, 880.0, 8), 0.005, 0.2))
    fall = []
    for pitch in (659.25, 523.25, 440.0, 349.23):
        fall += tone(0.2, pitch, 5, lambda p: 0.7 * math.sin(p) + 0.3 * saw(p))
    write(folder, "over", faded(lowpass(fall, 0.5), 0.005, 0.3))


def music(folder, rng):
    beat = 60.0 / 124.0
    step = beat / 4.0
    bars = [(55.0, (220.0, 261.63, 329.63)), (43.65, (174.61, 220.0, 261.63)),
            (65.41, (261.63, 329.63, 392.0)), (49.0, (196.0, 246.94, 293.66))]
    length = int(16 * beat * RATE)
    # Two rounds, of which the second is kept: its start holds the echoes of its end.
    track = [0.0] * (length * 2)

    def put(samples, at, amount):
        start = int(at * RATE)
        for i, sample in enumerate(samples):
            if start + i < len(track):
                track[start + i] += sample * amount

    kick = [math.sin(TAU * (45 * t + 75 * (1 - math.exp(-t * 30)) / 30)) * math.exp(-t * 14)
            for t in (i / RATE for i in range(int(0.22 * RATE)))]
    hat = [s * math.exp(-i / RATE * 90) for i, s in enumerate(noise(0.05, rng))]
    hat = [a - b for a, b in zip(hat[1:], hat)]
    snare = mix([s * math.exp(-i / RATE * 26) for i, s in enumerate(lowpass(noise(0.16, rng), 0.6))],
                gain(tone(0.16, 190, 30), 0.5))
    for round_ in range(2):
        for bar, (root, chord) in enumerate(bars):
            origin = round_ * 16 * beat + bar * 4 * beat
            pad = [0.0] * int(4 * beat * RATE)
            for pitch in chord:
                for detune in (0.997, 1.003):
                    for i in range(len(pad)):
                        pad[i] += saw(TAU * pitch * detune * i / RATE)
            pad = faded(lowpass(lowpass(pad, 0.06), 0.06), 0.25, 0.3)
            for i in range(len(pad)):
                since = (i / RATE) % beat
                pad[i] *= 1.0 - 0.7 * math.exp(-since * 9)
            put(pad, origin, 0.05)
            for index in range(16):
                at = origin + index * step
                pitch = root * (2 if index % 4 == 2 else 1)
                note = [saw(TAU * pitch * i / RATE) * math.exp(-i / RATE * 11)
                        for i in range(int(step * 0.95 * RATE))]
                put(lowpass(note, 0.22), at, 0.34)
                lead = chord[(index * 2 + bar) % 3] * (2 if index % 8 >= 4 else 1)
                pluck = [(0.6 * math.sin(TAU * lead * i / RATE) + 0.2 * square(TAU * lead * i / RATE))
                         * math.exp(-i / RATE * 16) for i in range(int(step * 1.6 * RATE))]
                for echo in range(3):
                    put(pluck, at + echo * step * 3, 0.13 * 0.45 ** echo)
                if index % 4 == 0:
                    put(kick, at, 0.75)
                if index % 4 == 2:
                    put(hat, at, 0.16)
                if index % 8 == 4:
                    put(snare, at, 0.26)
    loop = [math.tanh(1.4 * track[length + i]) for i in range(length)]
    write(folder, "music", loop)
    return length / RATE


if __name__ == "__main__":
    rng = random.Random(7)
    effects(sys.argv[1], rng)
    print(f"music loop: {music(sys.argv[1], rng):.4f} s")

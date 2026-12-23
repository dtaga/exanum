"""Synthesizes every sound of the game. All of it is original.

  blender -b --python tools/make_sounds.py     (any Python with numpy also works)
"""
import os
import wave
import numpy as np

OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "../crates/client/assets/sounds")
os.makedirs(OUT, exist_ok=True)
RATE = 44100
rng = np.random.default_rng(5)


def t(seconds):
    return np.arange(int(seconds * RATE)) / RATE


def band(x, lo, hi):
    f = np.fft.rfft(x)
    k = np.fft.rfftfreq(len(x), 1 / RATE)
    f *= 1 / (1 + (lo / np.maximum(k, 0.01)) ** 4) * 1 / (1 + (k / hi) ** 4)
    return np.fft.irfft(f, len(x))


def noise(seconds, lo, hi):
    x = band(rng.standard_normal(int(seconds * RATE)), lo, hi)
    return x / np.max(np.abs(x))


def sweep(seconds, a, b, bend=6.0):
    x = t(seconds)
    f = b + (a - b) * np.exp(-x * bend)
    return np.sin(2 * np.pi * np.cumsum(f) / RATE)


def decay(seconds, rate, attack=0.002):
    x = t(seconds)
    return np.minimum(x / attack, 1) * np.exp(-x * rate)


def echo(x, tail=0.6, amount=0.25):
    """The sound of a stone street: a short dark reverberation."""
    n = int(tail * RATE)
    room = band(rng.standard_normal(n), 120, 2600) * np.exp(-np.arange(n) / RATE * 7 / tail)
    room /= np.sqrt(np.sum(room ** 2))
    size = len(x) + n
    wet = np.fft.irfft(np.fft.rfft(x, size) * np.fft.rfft(room, size), size)
    return np.concatenate([x, np.zeros(n)]) + wet * amount


def save(name, x, peak=0.85):
    x = np.tanh(x / np.max(np.abs(x)) * 1.3)
    x = x / np.max(np.abs(x)) * peak
    fade = min(400, len(x) // 4)
    if not name.startswith("loop"):
        x[-fade:] *= np.linspace(1, 0, fade)
    with wave.open(os.path.join(OUT, name + ".wav"), "wb") as f:
        f.setnchannels(1)
        f.setsampwidth(2)
        f.setframerate(RATE)
        f.writeframes((x * 32767).astype("<i2").tobytes())


def seamless(x, cross=1.0):
    n = int(cross * RATE)
    r = np.linspace(0, 1, n)
    head = x[:n] * np.sqrt(r) + x[-n:] * np.sqrt(1 - r)
    return np.concatenate([head, x[n:-n]])


save("shotgun", echo(noise(0.5, 60, 5000) * decay(0.5, 17) + sweep(0.5, 170, 38, 22) * decay(0.5, 13) * 1.1, 0.8, 0.5))
save("nailgun", echo(noise(0.14, 900, 7000) * decay(0.14, 48) + sweep(0.14, 900, 180, 40) * decay(0.14, 38) * 0.6, 0.25, 0.2), 0.6)
save("launch", echo(noise(0.7, 90, 2600) * decay(0.7, 6, 0.01) + sweep(0.7, 130, 45, 9) * decay(0.7, 8), 0.7, 0.4))
boom = noise(1.5, 25, 900) * decay(1.5, 4.2) + sweep(1.5, 95, 24, 7) * decay(1.5, 3.4) * 1.3
boom[: int(0.3 * RATE)] += noise(0.3, 500, 7000) * decay(0.3, 22) * 0.7
save("explosion", echo(boom, 1.6, 0.6), 0.95)
save("impact", noise(0.12, 1500, 9000) * decay(0.12, 60) + np.sin(2 * np.pi * 2900 * t(0.12)) * decay(0.12, 45) * 0.35, 0.5)
for i in range(3):
    f = [1.0, 0.92, 1.09][i]
    step = noise(0.22, 90 * f, 850 * f) * decay(0.22, 32)
    step += noise(0.22, 1800, 7500) * decay(0.22, 24, 0.012) * 0.3  # the splash
    save(f"step{i}", step, 0.5)
save("jump", noise(0.2, 250, 1500) * decay(0.2, 20, 0.03) + sweep(0.2, 120, 210, 9) * decay(0.2, 22) * 0.4, 0.4)
save("land", noise(0.28, 45, 600) * decay(0.28, 24) + noise(0.28, 2000, 8000) * decay(0.28, 20, 0.01) * 0.2, 0.6)
bell = sum(np.sin(2 * np.pi * f * t(0.7)) * decay(0.7, d) * a for f, d, a in [(660, 7, 1), (990, 9, 0.6), (1662, 13, 0.35), (2310, 18, 0.2)])
save("pickup", echo(bell, 0.5, 0.2), 0.5)
save("hit", (np.sin(2 * np.pi * 1850 * t(0.07)) + 0.5 * np.sin(2 * np.pi * 2790 * t(0.07))) * decay(0.07, 55), 0.45)
growl = np.sign(sweep(0.3, 190, 95, 8)) * 0.4 + noise(0.3, 200, 1400)
save("hurt", band(growl, 120, 1300) * decay(0.3, 12, 0.01), 0.6)
groan = np.sign(sweep(0.9, 170, 48, 4)) * 0.5 + noise(0.9, 100, 900)
save("death", echo(band(groan, 70, 900) * decay(0.9, 4.5, 0.02), 1.0, 0.5), 0.75)
toll = sum(np.sin(2 * np.pi * f * t(5)) * decay(5, d) * a for f, d, a in
           [(98, 0.7, 0.8), (196, 0.9, 1), (233, 1.2, 0.8), (294, 1.5, 0.5), (392, 1.9, 0.5), (523, 2.8, 0.25), (790, 4.5, 0.15)])
save("bell", echo(toll, 2.0, 0.4), 0.7)

rain = noise(9, 700, 9500) * 0.55 + noise(9, 150, 900) * 0.3
drops = np.zeros(9 * RATE)
for at in rng.integers(0, 9 * RATE - 1500, 900):
    n = 1200
    drops[at:at + n] += np.sin(2 * np.pi * rng.uniform(1400, 5200) * t(n / RATE)[:n]) * np.exp(-np.arange(n) / 160) * rng.uniform(0.05, 0.4)
save("loop_rain", seamless(rain + drops * 0.6), 0.5)
buzz = sum(np.sin(2 * np.pi * 120 * k * t(4)) / k for k in (1, 2, 3, 5, 7)) * (1 + 0.25 * noise(4, 2, 14))
save("loop_neon", seamless(buzz + noise(4, 2500, 8000) * 0.25, 0.5), 0.4)


# Music: a slow minor procession for synthetic strings, choir and a low pulse.
def voice(f, seconds, bright):
    x = t(seconds)
    y = np.zeros_like(x)
    for d in (-0.35, 0.0, 0.4):
        g = f * (1 + d / 100)
        for k in range(1, 12):
            if g * k < 5000:
                y += np.sin(2 * np.pi * g * k * x + k * d * 7) / k ** bright
    rise = np.minimum(x / 1.6, 1) * np.minimum((seconds - x) / 1.6, 1)
    return y * np.clip(rise, 0, 1)


def hz(n):
    return 440 * 2 ** ((n - 69) / 12)


bar, chords = 6.0, [(38, 50, 53, 57, 62), (34, 50, 53, 58, 65), (31, 50, 55, 58, 62), (33, 49, 52, 57, 64),
                    (38, 50, 53, 57, 65), (41, 48, 53, 57, 69), (31, 50, 55, 58, 67), (33, 49, 52, 57, 61)]
total = int(bar * len(chords) * RATE)
music = np.zeros(total + 3 * RATE)
for i, chord in enumerate(chords):
    at = int(i * bar * RATE)
    for k, n in enumerate(chord):
        v = voice(hz(n), bar + 1.6, 1.25 if k == 0 else 1.75) * (0.9 if k == 0 else 0.4)
        music[at:at + len(v)] += v
    for beat in range(8):
        b = at + int(beat * bar / 8 * RATE)
        k = sweep(0.5, 88, 36, 20) * decay(0.5, 8) * (3.2 if beat % 4 == 0 else 1.4)
        music[b:b + len(k)] += k
    lead = [chord[4] + 12, chord[3] + 12, chord[4] + 12, chord[2] + 12][i % 4]
    x = t(3.0)
    m = np.sin(2 * np.pi * hz(lead) * x + 1.4 * np.sin(2 * np.pi * hz(lead) * 2 * x) * np.exp(-x * 2)) * decay(3.0, 1.3) * 0.8
    b = at + int(bar * 0.5 * RATE)
    music[b:b + len(m)] += m
music[: 3 * RATE] += music[total:]
music = music[:total]
n = int(1.8 * RATE)
room = band(rng.standard_normal(n), 100, 3000) * np.exp(-np.arange(n) / RATE * 2.8)
room /= np.sqrt(np.sum(room ** 2))
padded = np.zeros(total)
padded[:n] = room
music = band(music + 0.6 * np.fft.irfft(np.fft.rfft(music) * np.fft.rfft(padded), total), 28, 5200)
save("loop_music", music, 0.7)

# Things breaking. Kept last: every sound draws from the same random numbers.
def pieces(seconds, count, make):
    x = np.zeros(int(seconds * RATE))
    for at in (rng.random(count) ** 2 * (seconds - 0.25) * RATE).astype(int):
        bit = make()
        x[at:at + len(bit)] += bit[: len(x) - at]
    return x


def tinkle():
    f, d = rng.uniform(2200, 7800), rng.uniform(0.05, 0.22)
    return (np.sin(2 * np.pi * f * t(d)) + 0.5 * np.sin(2 * np.pi * f * 1.58 * t(d))) * decay(d, 30) * rng.uniform(0.1, 0.5)


def clack(lo, hi):
    d = rng.uniform(0.06, 0.2)
    return noise(d, lo * 0.5, hi) * decay(d, 32) * rng.uniform(0.2, 0.9)


shatter = noise(1.3, 2500, 11000) * decay(1.3, 14) * 1.2 + pieces(1.3, 60, tinkle)
save("glass", echo(shatter, 0.9, 0.3), 0.8)
collapse = noise(1.8, 30, 500) * decay(1.8, 3.2, 0.02) * 1.2 + pieces(1.8, 34, lambda: clack(120, 1600))
save("crumble", echo(collapse, 1.3, 0.5), 0.9)
snap = noise(1.4, 200, 3500) * decay(1.4, 26) * 1.3 + sweep(1.4, 210, 60, 9) * decay(1.4, 9)
save("splinter", echo(snap + pieces(1.4, 26, lambda: clack(350, 2600)), 1.0, 0.4), 0.85)

# The horde.
shriek = np.sign(sweep(0.7, 880, 1500, 5)) * 0.25 + sweep(0.7, 1330, 620, 3) * 0.5 + noise(0.7, 1200, 5200) * 0.7
save("screech", echo(band(shriek, 500, 5200) * decay(0.7, 6, 0.04), 1.0, 0.45), 0.6)
swish = noise(0.35, 700, 5200) * np.exp(-((t(0.35) - 0.17) / 0.06) ** 2)
save("swipe", swish + np.concatenate([np.zeros(len(swish) // 2), (np.sin(2 * np.pi * 3100 * t(0.35)) * decay(0.35, 30) * 0.25)])[: len(swish)], 0.45)
rumble = np.sign(sweep(1.4, 74, 41, 2)) * 0.6 + noise(1.4, 60, 420)
save("roar", echo(band(rumble, 45, 900) * decay(1.4, 2.6, 0.12), 1.4, 0.5), 0.85)
crunch = noise(0.7, 200, 4200) * decay(0.7, 16) + pieces(0.7, 14, lambda: clack(700, 5200)) + sweep(0.7, 160, 45, 9) * decay(0.7, 12) * 0.8
save("wreckage", echo(crunch, 0.8, 0.35), 0.7)
blast = sum(np.sign(np.sin(2 * np.pi * f * t(3.0) + 0.3 * np.sin(2 * np.pi * 5 * t(3.0)))) * a for f, a in [(58.3, 1), (87.3, 0.7), (116.5, 0.4), (123.5, 0.3)])
save("horn", echo(band(blast, 40, 1100) * decay(3.0, 1.1, 0.25), 2.0, 0.5), 0.7)

print("sounds done", len(os.listdir(OUT)))

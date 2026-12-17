"""Build original, crank-synchronous engine grains from measured spectra.

Usage: python tools/audio/build_engine_grains.py REFERENCES [--cylinders 12]
Requires NumPy and ffmpeg. Supply v6.webm, v8.webm, v10.webm and v12.webm
from the onboard references below. Only statistical power spectra are retained.
"""

import argparse
import subprocess
from pathlib import Path

import numpy as np

# (YouTube reference, first second, last second, maximum tracked cycle frequency)
REFERENCES = {
    6: ("9xUfxpFn2ro", 6, 99, 101),
    8: ("CeKNb8IFzTM", 5, 98, 151),
    10: ("VrQrlzN_Teo", 5, 110, 158),
    12: ("fKw7K3d1o7Q", 6, 98, 146),
}
RATE = 24000
CYCLES = 12
LENGTH = CYCLES * 320
OUTPUT = Path(__file__).resolve().parents[2] / "game/audio/engines"


def measure(path, cylinders):
    """Follow the firing comb through gear changes, align in crank angle."""
    _, start, end, limit = REFERENCES[cylinders]
    audio = subprocess.check_output(
        [
            "ffmpeg",
            "-v",
            "error",
            "-ss",
            str(start),
            "-i",
            str(path),
            "-t",
            str(end - start),
            "-ar",
            str(RATE),
            "-ac",
            "1",
            "-f",
            "f32le",
            "-",
        ]
    )
    x = np.frombuffer(audio, dtype="<f4")
    # Evaluate the collector and merged exhaust, plus weaker engine orders.
    cand = np.arange(limit * 0.46, limit, 0.25)
    orders = np.arange(1, 22)
    weight = np.where(
        orders == cylinders // 2, 2.0, np.where(orders == cylinders, 1.5, 0.48)
    )
    bins = np.rint(cand[:, None] * orders * 8192 / RATE).astype(int)
    times = np.arange(RATE // 6, len(x) - RATE // 6, RATE // 40)
    if len(times) < 400:
        raise ValueError(f"{path}: need more clean onboard audio")
    window = np.hanning(1920)
    pitches, confidence = [], []
    for i in times:
        power = abs(np.fft.rfft(x[i - 960 : i + 960] * window, 8192))
        smooth = np.convolve(power, np.ones(35) / 35, "same")
        whitened = (power / (smooth + 1e-6)) ** 0.65 * power**0.35
        score = (whitened[bins] * weight).sum(axis=1)
        pitches.append(cand[score.argmax()])
        confidence.append(score.max() / (np.median(score) + 1e-6))
    f = np.array(pitches)
    slope = (np.roll(f, -2) - np.roll(f, 2)) / 0.10
    valid = (np.abs(slope) < 130) & (abs(np.roll(f, -1) + np.roll(f, 1) - 2 * f) < 3)
    valid[:3] = valid[-3:] = False
    # Remove acceleration within a frame before measuring harmonic bandwidth.
    cycle = (np.arange(LENGTH) - LENGTH / 2) / 320
    spectra = []
    for i, hz, rate in zip(times[valid], f[valid], slope[valid]):
        t = cycle / hz
        t -= 0.5 * rate * t * t / hz
        frame = np.interp(
            i + RATE * t, np.arange(i - 4000, i + 4000), x[i - 4000 : i + 4000]
        )
        fft = np.fft.rfft(frame * np.hanning(LENGTH))
        freq = np.arange(len(fft)) * hz / CYCLES
        # Reject subsonic microphone rumble and interpolation images.
        watts = (
            abs(fft) ** 2 * np.minimum(freq / 110, 1) ** 4 / (1 + (freq / 8400) ** 10)
        )
        spectra.append(watts / (watts.sum() + 1e-12))
    return (
        f[valid] / limit,
        slope[valid],
        np.asarray(confidence)[valid],
        np.asarray(spectra),
    )


def grains(path, cylinders):
    rpm, slope, confidence, spectra = measure(path, cylinders)
    rng = np.random.default_rng(7117 + cylinders)
    phase = rng.uniform(-np.pi, np.pi, spectra.shape[1])
    # Fix the phase of coherent exhaust orders across grains. Leave the
    # aperiodic residual uncorrelated, including the shoulders of each order.
    lines = np.arange(CYCLES, spectra.shape[1] - 3, CYCLES)
    # Correct the measured loss through the cockpit, distance filter and
    # overlap windows. Shorter collectors retain more high-order energy.
    presence = {6: 1.6, 8: 0.85, 10: 1.15, 12: 1.05}[cylinders]
    for power in (False, True):
        for target in np.linspace(0.48, 0.96, 6):
            cost = abs(target - rpm) + 0.09 / np.maximum(confidence - 1, 0.35)
            cost += np.where(slope < -6 if power else slope > -3, 0.16, 0.0)
            nearby = spectra[cost.argsort()[:48]]
            hz = (
                np.arange(spectra.shape[1])
                * REFERENCES[cylinders][-1]
                * target
                / CYCLES
            )
            eq = 1 + presence * hz**2 / (hz**2 + 2450**2)
            for group in range(8):
                # No source phases or sequence of consecutive frames are kept.
                pool = nearby[group::8]
                watts = (0.74 * pool.mean(0) + 0.26 * nearby.mean(0)) * eq**2
                band = watts[lines[:, None] + np.arange(-2, 3)]
                coherent = np.maximum(
                    band.sum(1) - 5 * np.minimum(band[:, 0], band[:, -1]), 0
                )
                if cylinders == 12:
                    # On the 412 T2 the shoulders of the strong collector notes
                    # are mostly window leakage. Randomising them adds a buzz
                    # around every harmonic. Estimate the noise between orders.
                    floor = np.median(
                        watts[lines[:, None] + [-5, -4, -3, 3, 4, 5]], axis=1
                    )
                    watts[lines[:, None] + np.arange(-2, 3)] = floor[:, None]
                    watts *= 0.82 if power else 1.45
                    # Preserve the three-cylinder branches feeding each bank.
                    # The merged exhaust remains audible under the rising sixth order.
                    coherent *= np.where(
                        np.arange(1, len(lines) + 1) % 3 == 0, 1.0, 0.36
                    )
                    coherent[[2, 5, 8, 11, 14, 17]] *= [1.9, 1.4, 1.55, 0.26, 1.65, 1.4]
                    coherent[[2, 5, 11]] += [0.028, 0.072, 0.009]
                else:
                    watts[lines[:, None] + np.arange(-2, 3)] *= 0.38 if power else 0.75
                    watts *= 1.9 if power else 2.3
                    # Maintain a clear firing pulse even on noisy corner exits.
                    coherent[cylinders - 1] *= {6: 0.38, 8: 0.49, 10: 0.91}[cylinders]
                    coherent[cylinders - 1] += 0.012
                    coherent[cylinders // 2 - 1] += 0.058
                    if cylinders == 6:
                        coherent[2:4] *= 1.45
                random = rng.uniform(-np.pi, np.pi, len(watts))
                z = np.sqrt(watts) * np.exp(1j * random)
                z[lines] = np.sqrt(coherent) * np.exp(
                    1j
                    * (
                        phase[lines]
                        + rng.normal(0, 0.14 if cylinders == 12 else 0.29, len(lines))
                    )
                )
                z[0] = 0.0
                y = np.fft.irfft(z)
                y = np.tanh(y / y.std() * 0.56)
                yield np.rint(y * 31000).astype("<i2")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("references", type=Path)
    parser.add_argument("--cylinders", type=int, choices=REFERENCES)
    args = parser.parse_args()
    OUTPUT.mkdir(exist_ok=True)
    for cylinders in [args.cylinders] if args.cylinders else REFERENCES:
        bank = np.concatenate(
            list(grains(args.references / f"v{cylinders}.webm", cylinders))
        )
        bank.tofile(OUTPUT / f"v{cylinders}.pcm")

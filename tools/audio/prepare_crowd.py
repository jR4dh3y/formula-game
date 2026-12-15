"""Create an embedded, band-limited mono stadium loop. Requires ffmpeg and NumPy."""

import hashlib
import subprocess
import sys
from pathlib import Path

import numpy as np

SHA256 = "76fed8896935c2b8164db7b13f3d9af925121cd6e44a6c9cb9ba1c12c9a4b5c3"
OUTPUT = Path(__file__).resolve().parents[2] / "game/audio/stands.pcm"


def build(source):
    if hashlib.sha256(source.read_bytes()).hexdigest() != SHA256:
        raise ValueError("Unexpected stadium recording")
    audio = subprocess.check_output(
        [
            "ffmpeg",
            "-loglevel",
            "error",
            "-i",
            source,
            "-ac",
            "1",
            "-ar",
            "16000",
            "-af",
            "highpass=f=280,lowpass=f=5400",
            "-f",
            "f32le",
            "-",
        ]
    )
    samples = np.frombuffer(audio, dtype="<f4")[16000 : 21 * 16000].copy()
    # Crossfade the tail over the first second for a seamless 19 s loop.
    theta = np.linspace(0, np.pi / 2, 16000)
    samples[:16000] = samples[-16000:] * np.cos(theta) + samples[:16000] * np.sin(theta)
    OUTPUT.write_bytes(
        np.rint(samples[:-16000] * 65534).clip(-32767, 32767).astype("<i2").tobytes()
    )


if __name__ == "__main__":
    build(Path(sys.argv[1]))

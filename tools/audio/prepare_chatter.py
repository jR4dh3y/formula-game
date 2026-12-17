"""Cut locally separated mono vocal stems named <YouTube ID>.wav into race lines."""
from pathlib import Path
import subprocess
import sys

OUTPUT = Path(__file__).resolve().parents[2] / "game/audio/radio"
CUTS = {
    "XbKXomViCjE": {
        "talk": (0.47, 2.12),
        "shouting": (2.12, 3.14),
        "hell": (14.19, 15.10),
        "stress": (25.78, 26.64),
        "god": (26.84, 27.79),
    },
    "_GS4Mmyi_aU": {
        "time": (0, 1.46),
        "panic": (5.58, 8.58),
        "lawson": (8.62, 9.70),
        "moving": (13.54, 14.97),
        "scene": (19.47, 20.92),
        "hey": (23.79, 24.32),
        "heyback": (24.52, 25.25),
        "scream": (27.17, 29.51),
        "nice": (34.65, 35.63),
        "view": (40.16, 41.57),
    },
    "6zOXX0tP3lk": {
        "engine": (0.60, 2.94),
        "same": (3.08, 4.72),
        "smooth": (5.19, 7.94),
        "shut": (7.97, 9.05),
        "okay": (9.24, 10.13),
        "please": (23.7, 25.71),
        "legend": (36.83, 38.85),
        "praise": (39.55, 41.95),
        "cackle": (48.02, 50.95),
    },
}


def prepare(source):
    OUTPUT.mkdir(exist_ok=True, parents=True)
    for video, cuts in CUTS.items():
        for name, (start, end) in cuts.items():
            data = subprocess.check_output([
                "ffmpeg", "-v", "error", "-ss", str(start), "-t", str(end - start),
                "-i", str(source / f"{video}.wav"), "-ac", "1", "-af",
                "highpass=f=120,lowpass=f=7400,loudnorm=I=-15:TP=-2:LRA=7,"
                "aresample=16000,afade=t=in:d=0.012,areverse,afade=t=in:d=0.045,areverse",
                "-f", "s16le", "-"
            ])
            if len(data) < 30000 * (end - start):
                raise ValueError(f"Short or missing audio for {name}")
            (OUTPUT / f"{name}.pcm").write_bytes(data)


if __name__ == "__main__":
    prepare(Path(sys.argv[1]))

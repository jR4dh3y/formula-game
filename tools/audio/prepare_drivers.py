"""Extract individual driver lines from local source videos named <ID>.webm."""
from pathlib import Path
import subprocess
import sys

OUTPUT = Path(__file__).resolve().parents[2] / "game/audio/radio"
# Times in the original uploads. Keep the engineer and commentary out of each cut.
CUTS = {
    "lawson_song": ("U1epDmZkBaQ", 2.23, 4.73),
    "hadjar_joke": ("eYsiFftA_rs", 7.31, 8.75),
    "hadjar_man": ("eYsiFftA_rs", 12.64, 14.61),
    "hadjar_believe": ("eYsiFftA_rs", 19.80, 24.00),
    "max_yes": ("vEX8ZaBC4Ts", 6.83, 10.40),
    "max_flying": ("vEX8ZaBC4Ts", 13.76, 15.00),
    "max_never": ("EWGhqWefMhQ", 13.98, 15.55),
    "lando_friday": ("ULIrN6xlFr8", 3.22, 7.67),
    "lando_bird": ("ta1pc-KmdVY", 20.94, 22.76),
    "lando_chat": ("ta1pc-KmdVY", 27.87, 31.90),
    "charles_water": ("nkfc7SrVrAU", 9.49, 13.72),
    "charles_leak": ("nkfc7SrVrAU", 6.15, 7.63),
    "george_yabba": ("e3UVnQcBrd4", 23.23, 26.28),
    "george_team": ("e3UVnQcBrd4", 31.55, 33.92),
    "george_kimi": ("vQAIk_Z9HGA", 7.70, 8.44),
    "kimi_yes": ("vQAIk_Z9HGA", 9.62, 10.36),
    "oscar_careful": ("BGfejBaHleY", 16.68, 18.64),
}


def prepare(source):
    OUTPUT.mkdir(parents=True, exist_ok=True)
    for name, (video, start, end) in CUTS.items():
        pcm = subprocess.check_output([
            "ffmpeg", "-v", "error", "-ss", str(start), "-i", str(source / f"{video}.webm"),
            "-t", str(end - start), "-ac", "1", "-af",
            f"atrim=duration={end-start},highpass=f=110,lowpass=f=7400,"
            "loudnorm=I=-15:TP=-2:LRA=7,aresample=16000,"
            "afade=t=in:d=0.012,areverse,afade=t=in:d=0.045,areverse",
            "-f", "s16le", "-"
        ])
        if len(pcm) < 30000 * (end - start):
            raise ValueError(f"Truncated clip {name}")
        (OUTPUT / f"{name}.pcm").write_bytes(pcm)


if __name__ == "__main__":
    prepare(Path(sys.argv[1]))

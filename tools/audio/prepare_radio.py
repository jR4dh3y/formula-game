"""Convert the local driver soundboard into short 16 kHz mono positional clips."""
import subprocess
import sys
from pathlib import Path

SOURCE = Path(sys.argv[1]) if len(sys.argv) > 1 else Path.home() / "Downloads"
OUTPUT = Path(__file__).resolve().parents[2] / "game/audio/radio"
CLIPS = {
    "dutch": "dutch-anthem-f1-podium",
    "mercedes": "mercedes-petronas-f1-team-anthem",
    "lovely": "verstappen-simply-lovely",
    "space": "all-the-time-you-have-to-leave-a-space",
    "disconnect": "alonso-i-will-disconnect-the-radio_QchF1vC",
    "no": "nooo-leclerc",
    "stupid": "i-am-stupid-leclarc",
    "broken": "its-broken-lando-norris",
    "destroyed": "i-destroyed-the-car-isack-hadjar",
    "pierre": "pierre-gaslyyyy",
    "nico": "nico-hulkenberg",
    "checo": "checo-perez-la-la-la",
    "through": "through-goes",
    "anger": "unnessesary-anger",
    "laugh": "f1-kekeke",
    "quiet": "no-more-radio-for-the-rest-of-the-race",
    "ring": "sebastian-vettel-ring-ding-ding",
}


def convert(key, name):
    seconds = 6 if key in ("nico", "checo") else 9
    tone = "bass=g=15:f=160:w=0.8" if key == "dutch" else "highpass=f=50"
    filters = (
        "silenceremove=start_periods=1:start_threshold=-45dB:start_duration=0.01,"
        f"atrim=duration={seconds},{tone},loudnorm=I=-15:TP=-2:LRA=7,aresample=16000,"
        "afade=t=in:d=0.005,areverse,afade=t=in:d=0.08,areverse"
    )
    return subprocess.check_output([
        "ffmpeg", "-v", "error", "-i", str(SOURCE / f"{name}.mp3"),
        "-ac", "1", "-af", filters, "-f", "s16le", "-"
    ])


if __name__ == "__main__":
    OUTPUT.mkdir(exist_ok=True)
    for key, name in CLIPS.items():
        voice = convert(key, name)
        if not voice:
            raise ValueError(f"Empty audio for {key}")
        (OUTPUT / f"{key}.pcm").write_bytes(voice)

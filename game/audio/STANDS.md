# Grandstand ambience

[Football stadium.wav by BeeProductive](https://freesound.org/people/BeeProductive/sounds/395592/)
is a field recording released under [CC0](https://creativecommons.org/publicdomain/zero/1.0/).
The mix uses a filtered excerpt of the public high-quality MP3 preview, downmixed to
16 kHz mono signed 16-bit little-endian samples and crossfaded at the loop point.

To rebuild from the repository root with NumPy and FFmpeg installed, run

```sh
curl -fsSL https://cdn.freesound.org/previews/395/395592_4298084-hq.mp3 -o target/stands.mp3
python3 tools/audio/prepare_crowd.py target/stands.mp3
```

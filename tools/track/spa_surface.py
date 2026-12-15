"""Bake track wear into the Spa road maps, preserving original paint and UVs."""

import sys
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFont
from read_glb import Glb
from scipy.ndimage import gaussian_filter
from spa_plants import fetch


def tile(path):
    fetch(
        (
            path,
            "https://dl.polyhaven.org/file/ph-assets/Textures/jpg/2k/asphalt_pit_lane/asphalt_pit_lane_diff_2k.jpg",
            "45339b41f99b4b5424882f8b4ae5d908",
        )
    )
    # U spans 50 metres, V crosses the track. Resample to square texels.
    grain = np.asarray(Image.open(path).convert("L").resize((1024, 1024)), dtype="f")
    rng = np.random.default_rng(9842)
    sections = [np.rot90(grain, i) for i in range(4)]
    road = np.concatenate(sections, axis=1)

    def noise(y, x):
        layer = gaussian_filter(
            rng.standard_normal((1024, 4096), dtype="f"), (y, x), mode="wrap"
        )
        return layer / layer.std()

    tones = (
        62 + (road - road.mean()) * 0.48 + noise(0.65, 22) * 2.0 + noise(6, 54) * 1.5
    )
    return np.clip(tones, 24, 134)


def graphics(root):
    """Original race graphics. The wall atlas wraps over both faces and the cap."""
    family = Path(__file__).resolve().parents[2] / "game/fonts/TitilliumWeb-Bold.ttf"

    def label(draw, text, center, height, fill):
        font = ImageFont.truetype(str(family), height)
        draw.text(
            center,
            text,
            font=font,
            anchor="mm",
            fill=fill,
            stroke_width=2,
            stroke_fill=fill,
        )

    for name, base, word, accent in [
        ("spa-wall-reles_L", "#bd1423", "RACECRAFT", "#ffbd20"),
        ("spa-wall-emigrated_L", "#122132", "BELGIUM", "#ee2730"),
    ]:
        panel = Image.new("RGB", (1536, 256), base)
        draw = ImageDraw.Draw(panel)
        label(draw, word, (903, 115), 192, "#fffdf2")
        for i, col in enumerate(("#141a22", accent, "#fffdf2")):
            x = 89 + 79 * i
            draw.polygon(
                [(x, 193), (x + 62, 60), (x + 129, 60), (x + 67, 193)], fill=col
            )
        draw.line((0, 0, 0, 255), fill="#351e28", width=4)
        atlas = Image.new("RGB", (1536, 768), base)
        atlas.paste(panel, (0, 512))
        atlas.paste(panel.transpose(Image.Transpose.ROTATE_180), (0, 0))
        # Mild weathering and darker contact at the base of the wall.
        pixels = np.array(atlas, dtype="f")
        noise = np.random.default_rng(127).normal(0, 4, pixels.shape[:2])
        pixels += noise[:, :, None]
        fade = np.linspace(0.62, 1.0, 62)[:, None, None]
        pixels[:62] *= fade
        pixels[-62:] *= fade[::-1]
        Image.fromarray(pixels.clip(0, 255).astype("B")).save(
            root / (name + ".jpg"), quality=96
        )
    board = Image.new("RGB", (1536, 768), "#131e2c")
    draw = ImageDraw.Draw(board)
    for i, color in enumerate(("#090c11", "#ffca0e", "#ef2b33")):
        x = 0 + i * 90
        draw.polygon([(x, 0), (x + 100, 0), (x + 375, 768), (x + 275, 768)], fill=color)
    label(draw, "SPA", (925, 294), 407, "#fffcf4")
    label(draw, "F R A N C O R C H A M P S", (947, 552), 88, "#fffcf4")
    board.save(root / "board.jpg", quality=95)


def build(root):
    graphics(root)
    source = Glb(root / "source.glb")
    surface = tile(root / "asphalt_pit_lane.jpg")
    for material in source.json["materials"]:
        name = material["name"].removeprefix("ground:")
        if name not in ("spa-asphalt", "spa-asphalt-l", "spa-asph-start"):
            continue
        original = source.image(material).convert("L").resize((4096, 1024))
        # Keep painted shoulders and the start stripe, including their weathering.
        paint = np.asarray(original, dtype="f")
        mask = np.clip((paint - 105) / 26, 0, 1)
        if name == "spa-asph-start":
            mask[:, :146] = 1
        pixels = surface * (1 - mask) + paint * mask
        Image.fromarray(np.clip(pixels, 0, 255).astype("B")).convert("RGB").save(
            root / (name + ".jpg"), quality=94
        )


if __name__ == "__main__":
    build(Path(sys.argv[1]))

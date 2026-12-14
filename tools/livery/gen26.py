"""Build additional GEN26 liveries for Dave Love's team models (CC BY 4.0).

See tools/car/gen26_teams.json for the source links. Each number sheet
uses different UVs. Coordinates below are fractions of a 1000-unit sheet.
Run python tools/livery/gen26.py assets OUTPUT_DIR.
"""

import argparse
import json
import struct
from pathlib import Path

import cv2
import numpy as np
from grid import BLACK, WHITE, atlas, label
from PIL import Image

# The original driver's sheet stays embedded in each model.
SHEETS = {
    "mclaren": ("mclaren_number_1", 1, (389, 430, 584, 871), BLACK),
    "ferrari": ("numbers", 44, (120, 486, 831, 852), WHITE),
    "redbull": ("redbull_number_3", 3, (337, 538, 666, 941), (224, 16, 32)),
    "mercedes": ("mercedes_number_63", 63, (58, 395, 445, 916), BLACK),
    "astonmartin": ("force_india_number_14", 14, (200, 407, 775, 895), (212, 233, 54)),
    "audi": ("sauber_number_27", 27, (174, 428, 825, 865), (247, 62, 9)),
    "cadillac": ("gm_cadillac_number_11", 11, (241, 273, 708, 724), WHITE),
}


def place(sheet, graphic, box, unit=1000):
    x, y, w, h = [round(v * s / unit) for v, s in zip(box, sheet.size * 2)]
    sheet.alpha_composite(
        graphic.resize((w - x, h - y), Image.Resampling.LANCZOS), (x, y)
    )


def numbers(team, driver, output):
    key = "redbull" if team in ("alpine", "racingbulls") else team
    if key not in SHEETS:
        return
    part, original, box, colour = SHEETS[key]
    if driver["number"] == original:
        return
    sheet = Image.new(
        "RGBA",
        (1024, 512 if key == "mercedes" else 1024),
        (0, 0, 0, 255) if key == "cadillac" else (0, 0, 0, 0),
    )
    digits = str(driver["number"])
    name = driver["name"].split()[-1].upper()
    place(sheet, label(digits, colour, 8 if key == "redbull" else 0), box)
    if key == "mercedes":
        place(sheet, label(digits, (83, 191, 212)), (558, 395, 940, 916))
        place(sheet, label(driver["name"].split()[0]), (90, 45, 417, 195))
    elif key == "mclaren":
        place(sheet, label(name), (245, 48, 707, 144))
        place(sheet, label(name, BLACK), (245, 195, 707, 290))
        place(sheet, label(digits), (816, 115, 889, 238))
    elif key == "ferrari":
        for x in [50, 560]:
            place(sheet, label(name), (x, 202, x + 387, 266))
        place(sheet, label(digits), (744, 58, 917, 133))
    elif key == "redbull":
        for y in [90, 267]:
            place(sheet, label(name), (232, y, 864, y + 78))
    elif key == "astonmartin":
        place(sheet, label(name), (56, 54, 315, 98))
        place(sheet, label(driver["abbr"] + digits), (650, 25, 913, 84))
    elif key == "audi":
        place(sheet, label(name, BLACK), (91, 269, 911, 344))
    elif key == "cadillac":
        place(sheet, label(name), (195, 43, 804, 153))
    directory = output / team / driver["id"]
    directory.mkdir(parents=True, exist_ok=True)
    sheet.save(directory / (part + ".png"))


def chassis_zones(path, size, alpine):
    """Clip paint boundaries in model space, then rasterize using wrapped UVs."""
    with path.open("rb") as stream:
        stream.seek(12)
        length, _ = struct.unpack("<I4s", stream.read(8))
        gltf = json.loads(stream.read(length))
        start = stream.tell() + 8

        def read(index, columns):
            accessor = gltf["accessors"][index]
            view = gltf["bufferViews"][accessor["bufferView"]]
            stream.seek(
                start + view.get("byteOffset", 0) + accessor.get("byteOffset", 0)
            )
            dtype = {5123: "<u2", 5125: "<u4", 5126: "<f4"}[accessor["componentType"]]
            return np.fromfile(
                stream, dtype, count=accessor["count"] * columns
            ).reshape(-1, columns)

        body = next(n for n in gltf["nodes"] if n["name"] == "body")
        paint = next(
            p
            for p in gltf["meshes"][body["mesh"]]["primitives"]
            if gltf["materials"][p["material"]]["name"].startswith("redbull_paint")
        )
        xyz = read(paint["attributes"]["POSITION"], 3)
        uv = read(paint["attributes"]["TEXCOORD_0"], 2)
        triangles = read(paint["indices"], 1).reshape(-1, 3)

    _, height, forward = xyz.T
    if alpine:
        # Pink nose, halo and diagonal sweep across the engine cover.
        region = np.maximum(
            forward - 2.4,
            np.minimum(height - 0.67, 0.115 - abs(forward - height + 1.61)),
        )
        region = np.maximum(
            region, np.minimum(height - 0.82, 0.41 - abs(forward - 0.45))
        )
    else:
        # Blue across the lower tub and flanks, sweeping up behind the sidepod.
        region = np.maximum(
            0.225 + 0.195 * forward - height,
            np.minimum(-forward - 0.87 - 0.45 * height, 0.72 - height),
        )
    mask = np.zeros((size, size), np.uint8)
    for tri in triangles[region[triangles].max(axis=1) > 0]:
        points = uv[tri]
        points = points - np.floor(points.mean(axis=0))
        dist = region[tri]
        poly = []
        for i in range(3):
            if (dist[i] > 0) != (dist[i - 1] > 0):
                t = dist[i - 1] / (dist[i - 1] - dist[i])
                poly.append(points[i - 1] + t * (points[i] - points[i - 1]))
            if dist[i] > 0:
                poly.append(points[i])
        cv2.fillConvexPoly(mask, np.rint(np.array(poly) * size).astype(np.int32), 255)
    return cv2.dilate(mask, np.ones((3, 3), np.uint8)) > 0


def shared_chassis(root, output, team):
    # Only the shared RB22 uses these material names and UVs.
    source = root / "cars/gen26/teams/redbull/car.glb"
    if not source.is_file():
        return
    paint = atlas(source, "redbull_paint").resize((2048, 2048))
    rgb = np.array(paint.convert("RGB"))
    r, g, b = rgb.transpose(2, 0, 1).astype(np.int16)
    alpine = team == "alpine"
    if alpine:
        rgb[:] = (0, 111, 200)
        rgb[(r > 100) & (g > 75) & (b < 75)] = (245, 128, 182)
    else:
        rgb[(b >= r) & (r < 100) & (g < 100)] = (240, 244, 251)
    rgb[chassis_zones(source, 2048, alpine)] = (
        (255, 139, 193) if alpine else (19, 56, 187)
    )
    decals = Image.new("RGBA", (2048, 2048))

    def decal(text, box, angle=0, colour=WHITE):
        place(decals, label(text, colour).rotate(angle, expand=True), box, 400)

    decal(
        "BWT" if alpine else "VISA",
        (35, 353, 243, 380),
        colour=(255, 160, 205) if alpine else (10, 35, 138),
    )
    decal(
        "ALPINE" if alpine else "Red Bull",
        (322, 135, 390, 385),
        -90,
        WHITE if alpine else (226, 20, 47),
    )
    decal(
        "eni" if alpine else "Red Bull",
        (156, 191, 194, 326),
        -90,
        WHITE if alpine else (215, 15, 37),
    )
    decal(
        "BWT" if alpine else "HUGO", (43, 119, 91, 325), -90, WHITE if alpine else BLACK
    )
    decal(
        "MSC" if alpine else "VISA",
        (151, 53, 211, 75),
        colour=WHITE if alpine else (10, 35, 138),
    )
    decal(
        "Castrol" if alpine else "HUGO",
        (245, 8, 299, 26),
        colour=WHITE if alpine else BLACK,
    )
    for lod, size in [("", 2048), ("lod1", 1024)]:
        directory = output / team / lod
        directory.mkdir(parents=True, exist_ok=True)
        for part, image in [("paint", Image.fromarray(rgb)), ("decals", decals)]:
            image.resize((size, size), Image.Resampling.LANCZOS).save(
                directory / f"redbull_{part}.png"
            )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("assets", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    for team in json.loads((args.assets / "cars/gen26/teams.json").read_text())[
        "teams"
    ]:
        for driver in team["drivers"]:
            numbers(team["id"], driver, args.output)
        if team["id"] in ("alpine", "racingbulls"):
            shared_chassis(args.assets, args.output, team["id"])

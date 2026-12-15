"""Project team colours and sponsor graphics onto GEN22's original UVs.

Use the GEN22 pos_main.npz and halo_mask.npy described in README.md.
Decals are sampled from the installed Dave Love cars (CC BY 4.0, source
links in tools/car/gen26_teams.json). No network or running editor needed.
"""

import argparse
import io
import json
import struct
from pathlib import Path

import cv2
import numpy as np
from PIL import Image, ImageDraw, ImageFont

# Coordinates in a 400-unit square on each model's own decal sheet.
CROPS = {
    "mclaren": [
        (277, 286, 342, 330),
        (76, 289, 235, 331, 180),
        (267, 26, 314, 56),
        (272, 243, 345, 274),
    ],
    "mercedes": [
        (6, 105, 45, 329, 90),
        (74, 197, 190, 229, 180),
        (205, 116, 245, 155),
        (29, 343, 256, 392),
    ],
    "redbull": [
        (31, 349, 248, 384),
        (151, 50, 214, 77),
        (3, 6, 22, 74, 90),
        (245, 7, 303, 30),
    ],
    "astonmartin": [
        (54, 327, 260, 367),
        (16, 44, 125, 65),
        (261, 118, 293, 151),
        (43, 118, 149, 145),
    ],
    "audi": [
        (63, 126, 108, 293, 90),
        (35, 315, 194, 376),
        (115, 27, 163, 93, -90),
        (245, 368, 342, 393),
    ],
    "williams": [
        (215, 121, 299, 148),
        (48, 65, 119, 166),
        (61, 246, 106, 268),
        (62, 201, 108, 219),
    ],
    "haas": [
        (72, 253, 95, 276),
        (155, 230, 201, 252),
        (69, 115, 100, 140),
        (307, 234, 348, 256),
    ],
}
WHITE = (249, 249, 246)
BLACK = (14, 16, 21)


def atlas(path, part="decal"):
    with path.open("rb") as stream:
        stream.seek(12)
        size, kind = struct.unpack("<I4s", stream.read(8))
        if kind != b"JSON":
            raise ValueError(path)
        gltf = json.loads(stream.read(size))
        offset = stream.tell() + 8
        material = next(
            m
            for m in gltf["materials"]
            if part in m["name"].lower() and "sw_decal" not in m["name"].lower()
        )
        texture = material["pbrMetallicRoughness"]["baseColorTexture"]["index"]
        image = gltf["images"][gltf["textures"][texture]["source"]]
        view = gltf["bufferViews"][image["bufferView"]]
        stream.seek(offset + view.get("byteOffset", 0))
        return Image.open(io.BytesIO(stream.read(view["byteLength"]))).convert("RGBA")


def crop(sheet, box):
    logo = sheet.crop(tuple(round(x * sheet.width / 400) for x in box[:4]))
    if len(box) == 5:
        logo = logo.rotate(box[4], expand=True)
    return logo.crop(logo.getbbox())


def label(text, colour=WHITE, outline=0):
    font = ImageFont.truetype("DejaVuSans-BoldOblique.ttf", 190)
    img = Image.new("RGBA", (int(font.getlength(text)) + 100, 300))
    ImageDraw.Draw(img).text(
        (30, 10),
        text,
        font=font,
        fill=colour,
        stroke_width=outline,
        stroke_fill=BLACK if colour == WHITE else WHITE,
    )
    return img.crop(img.getbbox())


def logos(root, team):
    if team == "alpine":
        return [
            label("BWT", (251, 112, 182), 8),
            label("eni"),
            label("A"),
            label("MSC"),
        ]
    if team == "racingbulls":
        return [
            label("VISA", (16, 40, 144)),
            label("Red Bull", (225, 18, 42), 4),
            label("V", (16, 40, 144)),
            label("Cash App", BLACK),
        ]
    sheet = atlas(root / "cars/gen26/teams" / team / "car.glb")
    return [crop(sheet, box) for box in CROPS[team]]


class Body:
    def __init__(self, ref):
        data = np.load(ref / "pos_main.npz")
        pos = data["pos"]
        mask = np.isfinite(pos[:, :, 0])
        self.row, self.col = np.nonzero(mask)
        self.x, self.y, self.z = pos[mask].T.copy()
        self.nx, _, self.nz = data["nrm"][mask].T.copy()
        self.halo = np.load(ref / "halo_mask.npy")[mask]
        self.shape = mask.shape
        # Extend each island into the unused border for bilinear and mip filtering.
        distance, ids = cv2.distanceTransformWithLabels(
            (~mask).astype("uint8"), cv2.DIST_L2, 5, labelType=cv2.DIST_LABEL_PIXEL
        )
        self.pad = np.nonzero((distance > 0) & (distance <= 16))
        self.nearest = ids[self.pad] - 1

    def paint(self, team):
        x, y, z = abs(self.x), self.y, self.z
        self.rgb = np.full((len(x), 3), BLACK, dtype=np.uint8)
        c = self.rgb
        edge = z - 0.12 * y
        if team == "mclaren":
            c[:] = (255, 125, 0)
            c[(z < 0.48 - 0.19 * y) & (y > -0.97) | (z < 0.22)] = BLACK
            c[(y > 0.14 - (z - 0.7) * 0.94) & (y < 0.99 - (z - 0.7) * 1.05)] = BLACK
            c[(abs(z - 0.48 + 0.19 * y) < 0.009) & (y > -0.9)] = (253, 166, 55)
            c[(z > 0.91) & (y < 0.43)] = (0, 118, 180)
        elif team == "mercedes":
            line = 0.528 - 0.136 * y
            c[(y < -1.19) | ((z > line) & (z < line + 0.044) & (y < 0.9))] = (
                175,
                183,
                188,
            )
            c[(abs(z - line) < 0.017) & (y < 1.05)] = (0, 226, 201)
            c[(abs(x - 0.064) < 0.009) & (y < -1.0)] = (0, 218, 191)
            for i in range(3):
                c[(abs(y + z - 0.71 - i * 0.16) < 0.048) & (z > line) & (z < 0.61)] = (
                    153,
                    158,
                    167,
                )
        elif team in ("redbull", "racingbulls"):
            c[:] = (12, 31, 104) if team == "redbull" else WHITE
            c[(z > 0.89 + y * 0.055) | (z < 0.225)] = (15, 18, 28)
            if team == "redbull":
                c[(abs(z - 0.29 + 0.06 * y) < 0.012) & (y > -0.4)] = (68, 108, 213)
                c[y < -2.65 + 1.4 * x] = (255, 195, 0)
            else:
                c[(z < 0.213 - 0.185 * y) | (y > 1.53 - 0.88 * z) | (y < -1.9)] = (
                    17,
                    57,
                    187,
                )
                c[(z > 0.55) & (y < 0.8) & (y > -2.1)] = WHITE
            c[(y < 0.2) & (z > 0.86)] = (255, 195, 0)
        elif team == "astonmartin":
            c[:] = (0, 102, 96)
            c[edge < 0.23] = BLACK
            c[abs(edge - 0.235) < 0.012] = (206, 251, 50)
            c[(abs(x - 0.10) < 0.009) & (y < -1.0)] = (206, 251, 50)
        elif team == "audi":
            c[:] = (189, 191, 196)
            c[(y > 0.28) & (z < 0.73 - 0.25 * y)] = (241, 33, 18)
            c[(y > 0.28) & (z >= 0.73 - 0.25 * y)] = BLACK
            c[z < 0.22] = BLACK
        elif team == "alpine":
            c[:] = (0, 117, 206)
            c[(y > 0.71) | (z < 0.22)] = BLACK
            c[(y < -2.42) | self.halo | ((abs(y + z - 1.42) < 0.14) & (z > 0.53))] = (
                255,
                137,
                194,
            )
        elif team == "haas":
            c[:] = WHITE
            c[(z < 0.24) | (y > 1.46 - 0.62 * z) | (y < -0.38) & (z < 0.4)] = BLACK
            c[abs(z - 0.596 + 0.036 * y) < 0.012] = (213, 20, 38)
            c[(abs(y + 0.85 * z - 1.2) < 0.083) & (z > 0.68)] = (205, 16, 31)
        elif team == "williams":
            c[:] = (14, 48, 210)
            c[(z < 0.51 - 0.14 * y) & (y > -0.6)] = (0, 145, 219)
            c[(z < 0.45 - 0.15 * y) & (y > 0.24)] = WHITE
            c[abs(z - 0.51 + 0.14 * y) < 0.013] = (91, 218, 255)
            c[(y < 0.15) & (z > 0.85)] = BLACK
        else:
            raise ValueError(team)
        c[(z < 0.18) & (y > -0.7)] = BLACK
        if team not in ("alpine", "racingbulls"):
            c[self.halo] = BLACK
        c[(x < 0.23) & (y > -0.98) & (y < -0.10) & (z < 0.63)] = BLACK

    def project(self, image, u, v, width, height, visible):
        use = visible & (abs(u) < width / 2) & (abs(v) < height / 2)
        a = ((u[use] / width + 0.5) * image.width).astype(np.float32)
        b = ((0.5 - v[use] / height) * image.height).astype(np.float32)
        if not a.size:
            raise ValueError("decal outside body")
        # remap is limited to 32767 rows. Sample only inside the projected box.
        indices = np.flatnonzero(use)
        for start in range(0, len(a), 30000):
            sl = slice(start, start + 30000)
            rgba = cv2.remap(
                np.asarray(image), a[sl, None], b[sl, None], cv2.INTER_LINEAR
            )[:, 0, :]
            alpha = rgba[:, 3:] / 255.0
            ix = indices[sl]
            self.rgb[ix] = rgba[:, :3] * alpha + self.rgb[ix] * (1 - alpha)

    def side(self, logo, y, z, w, h):
        self.project(
            logo,
            np.sign(self.x) * (self.y - y),
            self.z - z,
            w,
            h,
            (self.nx * self.x > 0.012) & ~self.halo,
        )

    def nose(self, logo, y, w, h):
        self.project(logo, self.x, self.y - y, w, h, self.nz > 0.42)

    def save(self, directory):
        pixels = np.full((*self.shape, 3), BLACK, np.uint8)
        pixels[self.row, self.col] = self.rgb
        pixels[self.pad] = self.rgb[self.nearest]
        full = Image.fromarray(pixels)
        for lod, size in [("", 4096), ("lod1", 2048), ("lod2", 1024)]:
            path = directory / lod / "main_body.png"
            path.parent.mkdir(exist_ok=True, parents=True)
            full.resize((size, size), Image.Resampling.LANCZOS).save(
                path, compress_level=3
            )


# Master artwork comes from the team's local transparent logo exports.
# Positions are in body metres, shared by both sides and all driver variants.
MARKS = {
    "mclaren": ("okx-white", "gemini-word-white", "mclaren-papaya", "velo-clean-black"),
    "mercedes": (
        "petronas-white",
        "microsoft-car",
        "mercedes-star-black",
        "crowdstrike-white",
    ),
    "redbull": (
        "oracle-white",
        "ford-oval-white",
        "redbull-red-consistent",
        "mobil-1-white-red",
    ),
    "williams": (
        "komatsu-white",
        "atlassian-white",
        "williams-w-white",
        "kraken-white",
    ),
    "racingbulls": ("visa-blue", "red-bull", "visa-blue", "cash-app-black"),
    "astonmartin": ("aramco-white", "maaden-white", "aston-white", "coinbase-white"),
    "haas": ("haas-side", "tgr-colour", "haas-roundel", "ic-black"),
    "audi": ("revolut-black", "audi-rings-red", "audi-rings-red", "adidas-black"),
    "alpine": ("bwt-white", "eni-white", "alpine-a", "msc-white"),
}


def mark(directory, team, key):
    folder = {"audi": "alfaromeo", "racingbulls": "alphatauri"}.get(team, team)
    with Image.open(directory / folder / (key + ".png")) as image:
        rgba = image.convert("RGBA")
        return rgba.crop(rgba.getbbox())


def details(body, name, folder):
    x, y, z = abs(body.x), body.y, body.z
    colour = body.rgb
    cover = (z > 0.55) & (y > 0.12) & (y < 1.4) & (x < 0.25)
    shoulder = (x > 0.29) & (y > -0.58) & (y < 1.1) & (body.nz > 0.38) & (z > 0.32)
    nose = (y < -1.06) & (z > 0.22) & (body.nz > 0.35)
    if name == "mercedes":
        line = 0.565 - 0.135 * y + 0.045 * np.sin(3 * y)
        colour[shoulder] = (177, 193, 195)
        colour[shoulder & (x < 0.53 - 0.14 * y)] = (26, 32, 37)
        colour[shoulder & (abs(x - 0.53 + 0.14 * y) < 0.015)] = (0, 218, 197)
        colour[(abs(z - line) < 0.011) & (y > -0.53) & (y < 1.36) & (x > 0.32)] = (
            0,
            220,
            197,
        )
        colour[(z > 0.93) & (y < 0.22)] = (129, 8, 38)
        star = mark(folder, name, "mercedes-field-star")
        # Staggered stars follow the taper of the engine cover.
        for row in range(4):
            for col in range(5 - row):
                sy = 0.68 + 0.095 * col + 0.045 * row
                sz = 0.727 + 0.056 * row - 0.15 * (sy - 0.68)
                body.side(star, sy, sz, 0.042, 0.042)
    elif name == "mclaren":
        colour[(z > 0.91) & (y < 0.43)] = BLACK
        colour[shoulder & (abs(x - 0.61 + 0.18 * y) < 0.015)] = (255, 166, 45)
        colour[nose & (abs(x - 0.108) < 0.008)] = BLACK
        colour[nose & (y < -2.65)] = BLACK
        body.side(mark(folder, name, "mastercard-colour"), 0.57, 0.332, 0.217, 0.135)
        body.side(mark(folder, name, "cisco-black"), -0.17, 0.61, 0.18, 0.064)
        body.side(mark(folder, name, "dp-world-white"), 0.486, 0.55, 0.202, 0.070)
    elif name in ("redbull", "racingbulls"):
        colour[cover & ((y - 0.33) ** 2 + (z - 0.87) ** 2 < 0.159**2)] = (255, 185, 0)
        bull = mark(folder, "redbull", "bull-livery-vector")
        for sign in (-1, 1):
            body.project(
                bull if sign == 1 else bull.transpose(Image.Transpose.FLIP_LEFT_RIGHT),
                body.y - 0.54,
                body.z - 0.836 + 0.178 * (body.y - 0.54),
                0.79,
                0.225,
                (body.nx * sign > 0.09) & cover,
            )
        if name == "racingbulls":
            body.side(
                mark(folder, "redbull", "redbull-red-consistent"),
                0.45,
                0.607,
                0.47,
                0.09,
            )
        if name == "redbull":
            colour[nose & (abs(x - 0.099) < 0.006)] = (233, 40, 51)
            colour[shoulder & (abs(x - 0.59 + 0.14 * y) < 0.013)] = (233, 40, 51)
            body.side(
                mark(folder, name, "redbull-red-consistent"), 0.466, 0.607, 0.47, 0.098
            )
            body.side(mark(folder, name, "rokt-white"), -0.101, 0.614, 0.24, 0.06)
    elif name == "williams":
        colour[(z > 0.885) & (y < 0.23)] = (27, 29, 34)
        colour[(z > 0.98) & (y < 0.23)] = (201, 106, 47)
        colour[nose & (abs(x - 0.092) < 0.012)] = (62, 201, 255)
        body.side(mark(folder, name, "duracell-white"), 0.062, 0.951, 0.24, 0.052)
        body.side(mark(folder, name, "barclays-white"), -0.026, 0.409, 0.46, 0.078)
        body.side(mark(folder, name, "gulf-colour"), -0.45, 0.495, 0.104, 0.104)
    elif name == "astonmartin":
        colour[shoulder & (abs(x - 0.685 + 0.119 * y) < 0.011)] = (210, 250, 54)
        colour[(y < -2.77) & (z > 0.21)] = (199, 239, 51)
        body.side(mark(folder, name, "honda-full-white"), 0.397, 0.682, 0.28, 0.052)
    elif name == "audi":
        colour[nose & (abs(x - 0.111) < 0.008)] = (225, 27, 30)
        colour[(z > 0.965) & (y < 0.3)] = (235, 27, 28)
        body.side(mark(folder, name, "castrol-colour"), 0.62, 0.36, 0.25, 0.076)
    elif name == "haas":
        colour[shoulder & (abs(x - 0.533 + 0.159 * y) < 0.024)] = (213, 16, 35)
        colour[nose & (abs(x - 0.09) < 0.013)] = (214, 14, 29)
        body.side(mark(folder, name, "playngo-colour"), -0.37, 0.465, 0.181, 0.061)
    elif name == "alpine":
        colour[(z < 0.295 - 0.08 * y) & (y > -0.3) & (y < 1.1)] = (255, 131, 190)
        colour[nose & (abs(x - 0.105) < 0.009)] = (255, 132, 194)
        body.side(mark(folder, name, "alpine-wordmark-white"), 0.23, 0.601, 0.38, 0.044)

    primary, engine, badge, small = [mark(folder, name, k) for k in MARKS[name]]
    if name == "mclaren":
        body.side(primary, 0.1, 0.36, 0.414, 0.103)
        body.side(engine, 0.438, 0.805, 0.52, 0.104)
    elif name == "williams":
        body.side(label("KOMATSU", BLACK), 0.598, 0.309, 0.44, 0.068)
        body.side(engine, 0.446, 0.71, 0.704, 0.104)
    elif name == "audi":
        body.side(primary, -0.038, 0.43, 0.522, 0.101)
        body.side(engine, 0.491, 0.81, 0.41, 0.137)
    elif name == "haas":
        body.side(primary, 0.18, 0.367, 0.752, 0.148)
        body.side(engine, 0.462, 0.798, 0.505, 0.138)
    else:
        body.side(
            primary, 0.124, 0.36, 0.766, 0.142 if name != "racingbulls" else 0.178
        )
        if name not in ("redbull", "racingbulls"):
            body.side(engine, 0.339, 0.831, 0.434, 0.10)
    if name == "mclaren":
        body.side(mark(folder, name, "arrow-white"), -0.768, 0.483, 0.265, 0.058)
    else:
        body.side(small, -0.826, 0.522, 0.329, 0.062)
    if name == "mclaren":
        badge = mark(folder, name, "okx-black")
    body.side(badge, -1.273, 0.486, 0.137, 0.084)
    if name == "mercedes":
        small = mark(folder, name, "crowdstrike-black")
    body.nose(small, -1.512, 0.247, 0.07)
    body.nose(badge, -2.112, 0.142, 0.103)
    # Use a high contrast wordmark on the narrowing tip.
    tip = {
        "mercedes": "amg-black",
        "mclaren": "dell-word-black",
        "williams": "barclays-white",
        "redbull": "oracle-white",
        "audi": "revolut-black",
        "alpine": "bwt-white",
        "haas": "haas-side",
        "racingbulls": "visa-white",
        "astonmartin": "aramco-white",
    }
    body.nose(mark(folder, name, tip[name]), -2.355, 0.18, 0.053)

    # Space the lower nose stack between the number and the wing pylons.
    extra = {
        "redbull": ("1password-white", "ford-oval-white", "at-t-white"),
        "mercedes": ("sap-black", "ubs_footer_logo-black", "ineos-white"),
        "williams": ("kraken-white", "komatsu-white", "anthropic-white"),
        "mclaren": ("dewalt-black", "cisco-black", "fxpro-white"),
        "alpine": ("apex-white", "accor-white", "etoro-white"),
        "haas": ("automation-black", "playngo-black", "ruckus-white"),
        "astonmartin": ("boss-white", "JCB-white", "glenfiddich-white"),
        "racingbulls": ("hugo-white", "mobil1-white", "siemens-white"),
        "audi": ("visit-qatar-black", "pirelli-black", "bp-white"),
    }
    upper, lower, side = extra[name]
    body.nose(mark(folder, name, upper), -2.515, 0.151, 0.048)
    body.nose(mark(folder, name, lower), -2.648, 0.128, 0.049)
    if name == "mercedes":
        body.side(mark(folder, name, side), 0.071, 0.985, 0.185, 0.058)
    elif name in ("audi", "williams", "redbull", "astonmartin", "mclaren"):
        body.side(mark(folder, name, side), 0.788, 0.547, 0.162, 0.043)


def finish_manual(body, source, team, output, marks):
    # Retain the hand-painted nose and engine cover of each driver.
    name = team["id"]
    for driver in team["drivers"]:
        part = Path(name) / driver["id"]
        with Image.open(source / part / "main_body.png") as original:
            body.rgb = np.asarray(original.convert("RGB"))[body.row, body.col].copy()
        if name == "ferrari":
            body.side(mark(marks, name, "rayban-white"), -0.398, 0.513, 0.155, 0.055)
            body.side(mark(marks, name, "puma-white"), -0.845, 0.495, 0.108, 0.068)
            body.side(
                mark(marks, name, "bitdefender-white"), 0.555, 0.484, 0.263, 0.043
            )
        else:
            # White ink on the black flank, black on the white flank.
            for sign, ink in [(1, "black"), (-1, "white")]:
                for key, y, z, w, h in [
                    ("cadillac-script", 0.397, 0.832, 0.466, 0.094),
                    ("gm", 0.738, 0.688, 0.093, 0.082),
                ]:
                    body.project(
                        mark(marks, name, key + "-" + ink),
                        sign * (body.y - y),
                        body.z - z,
                        w,
                        h,
                        (sign * body.nx > 0.12) & (sign * body.x > 0) & ~body.halo,
                    )
            body.nose(mark(marks, name, "cadillac-crest-black"), -2.133, 0.14, 0.108)
        body.save(output / part)
        print(name, driver["id"], flush=True)


def atlas_details(body, root, name):
    primary, engine, badge, small = logos(root, name)
    if name == "mclaren":
        body.side(primary, 0.56, 0.355, 0.232, 0.138)
        body.side(small, 0.12, 0.393, 0.42, 0.105)
        body.side(engine, 0.43, 0.808, 0.556, 0.120)
        small = label("VELO", BLACK)
        body.side(label("cisco", BLACK), -0.16, 0.61, 0.192, 0.055)
    elif name in ("redbull", "racingbulls"):
        bull = crop(
            atlas(root / "cars/gen26/teams/redbull/car.glb"), (23, 6, 48, 41, -90)
        )
        for sign in [-1, 1]:
            body.project(
                bull if sign == 1 else bull.transpose(Image.Transpose.FLIP_LEFT_RIGHT),
                body.y - 0.42,
                body.z - 0.874 + 0.165 * (body.y - 0.42),
                0.73,
                0.239,
                body.nx * sign > 0.13,
            )
        body.side(primary, 0.13, 0.37, 0.845, 0.139)
        body.side(label("Red Bull", (225, 18, 42), 5), 0.46, 0.625, 0.492, 0.107)
        if name == "redbull":
            body.side(label("ROKT"), -0.097, 0.618, 0.287, 0.065)
    elif name == "williams":
        body.side(primary, 0.606, 0.307, 0.474, 0.079)
        body.side(label("BARCLAYS"), -0.023, 0.414, 0.45, 0.06)
        body.side(label("ATLASSIAN"), 0.436, 0.695, 0.686, 0.092)
        body.side(label("DURACELL"), 0.035, 0.956, 0.26, 0.055)
        small, badge = label("brillio"), label("W")
    elif name == "haas":
        body.side(label("HAAS", BLACK), 0.14, 0.39, 0.83, 0.195)
        body.side(label("GR", BLACK), 0.467, 0.81, 0.57, 0.159)
        small, badge = label("Haas", BLACK), label("TGR", BLACK)
    elif name == "audi":
        body.side(primary, -0.04, 0.434, 0.485, 0.104)
        body.side(engine, 0.527, 0.837, 0.399, 0.124)
        body.side(badge, 0.923, 0.684, 0.164, 0.082)
        small = label("NEXO", BLACK)
    else:
        body.side(primary, 0.11, 0.394, 0.82, 0.166 if name == "alpine" else 0.124)
        body.side(engine, 0.375, 0.833, 0.48, 0.104)
    body.side(small, -0.82, 0.53, 0.344, 0.063)
    body.side(badge, -1.28, 0.49, 0.145, 0.088)
    body.nose(small, -1.53, 0.245, 0.068)
    body.nose(badge, -2.085, 0.148, 0.122)
    body.nose(primary, -2.31, 0.177, 0.057)


def build(body, root, team, output, marks=None):
    name = team["id"]
    body.paint(name)
    if marks:
        details(body, name, marks)
    else:
        atlas_details(body, root, name)
    base = body.rgb.copy()
    for driver in team["drivers"]:
        body.rgb[:] = base
        number = label(str(driver["number"]), WHITE, 9)
        body.nose(number, -1.83, 0.18 if driver["number"] >= 10 else 0.112, 0.212)
        body.side(
            number, 1.18, 0.621, 0.223 if driver["number"] >= 10 else 0.125, 0.123
        )
        body.save(output / name / driver["id"])
        print(name, driver["id"], flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ref", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--assets", type=Path, default=Path("assets"))
    parser.add_argument("--team", action="append")
    parser.add_argument("--marks", type=Path, help="Local logo exports grouped by team")
    parser.add_argument(
        "--manual",
        type=Path,
        help="Original manual Ferrari and Cadillac driver folders",
    )
    args = parser.parse_args()
    body = Body(args.ref)
    roster = Path(__file__).resolve().parents[1] / "car/teams.json" if args.marks else args.assets / "cars/gen26/teams.json"
    for team in json.loads(roster.read_text())["teams"]:
        if args.team and team["id"] not in args.team:
            continue
        if team["id"] in ("ferrari", "cadillac"):
            if args.manual and args.marks:
                finish_manual(body, args.manual, team, args.output, args.marks)
        else:
            build(body, args.assets, team, args.output, args.marks)

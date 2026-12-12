# /// script
# dependencies = ["embreex", "numpy", "pillow"]
# ///
"""Bake a static grid reflection probe from the converted Spa triangle mesh."""

import json
import struct
from io import BytesIO
from pathlib import Path

import numpy as np
from embreex import rtcore_scene
from embreex.mesh_construction import TriangleMesh
from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
SPA = ROOT / "assets/tracks/spa"
SIZE = 256


def geometry():
    with (SPA / "visual.glb").open("rb") as stream:
        stream.seek(12)
        length, tag = struct.unpack("<I4s", stream.read(8))
        assert tag == b"JSON"
        gltf = json.loads(stream.read(length))
        stream.read(8)
        data = stream.read()

    def view(index):
        v = gltf["bufferViews"][index]
        start = v.get("byteOffset", 0)
        return data[start : start + v["byteLength"]]

    def array(index):
        a = gltf["accessors"][index]
        return np.frombuffer(
            view(a["bufferView"]),
            {5123: "<u2", 5125: "<u4", 5126: "<f4"}[a["componentType"]],
        )

    triangles, colors = [], []
    # Approximate diffuse reflection with average albedo. Deliberately
    # omit cutout crowds and fencing so they don't occlude the skyline.
    for mesh in gltf["meshes"]:
        for p in mesh["primitives"]:
            m = gltf["materials"][p["material"]]
            if m.get("alphaMode", "OPAQUE") != "OPAQUE":
                continue
            pbr = m["pbrMetallicRoughness"]
            color = np.array(pbr.get("baseColorFactor", [1] * 4)[:3]) * 255
            if "baseColorTexture" in pbr:
                tex = gltf["textures"][pbr["baseColorTexture"]["index"]]
                image = Image.open(
                    BytesIO(view(gltf["images"][tex["source"]]["bufferView"]))
                )
                color *= np.array(image.convert("RGB").resize((1, 1)))[0, 0] / 255
            tri = (
                array(p["attributes"]["POSITION"])
                .reshape(-1, 3)[array(p["indices"])]
                .reshape(-1, 3, 3)
            )
            triangles.append(tri)
            colors.append(np.broadcast_to(color, (len(tri), 3)))
    return np.concatenate(triangles), np.concatenate(colors)


def bake():
    track = json.loads((SPA / "track.json").read_text())
    origin = np.array(track["centerline"][-12]) + [0, 0.85, 0]
    tri, colors = geometry()
    scene = rtcore_scene.EmbreeScene()
    TriangleMesh(scene, tri)
    sun = -np.array(track["sun_direction"])
    sun /= np.linalg.norm(sun)
    normal = np.cross(tri[:, 1] - tri[:, 0], tri[:, 2] - tri[:, 0])
    normal /= np.maximum(np.linalg.norm(normal, axis=1, keepdims=True), 1e-6)
    normal *= np.sign(((origin - tri[:, 0]) * normal).sum(1, keepdims=True))
    colors *= np.sqrt(0.19 + 0.88 * np.maximum(0, normal @ sun))[:, None]
    u, v = np.meshgrid(
        (np.arange(SIZE) + 0.5) * 2 / SIZE - 1, (np.arange(SIZE) + 0.5) * 2 / SIZE - 1
    )
    one = np.ones_like(u)
    faces = [
        (one, -v, -u),
        (-one, -v, u),
        (u, one, v),
        (u, -one, -v),
        (u, -v, one),
        (-u, -v, -one),
    ]
    rays = np.concatenate([np.stack(face, axis=-1) for face in faces]).reshape(-1, 3)
    # Match the sky-to-world rotation in sky.rs.
    theta = np.arctan2(sun[0], sun[2]) - 0.6289321
    c, s = np.cos(theta), np.sin(theta)
    rays = rays @ np.array([[c, 0, -s], [0, 1, 0], [s, 0, c]])
    ids = scene.run(np.tile(origin, (len(rays), 1)).astype("f"), rays.astype("f"))
    pixels = np.zeros((len(ids), 4), dtype=np.uint8)
    hit = ids >= 0
    pixels[hit, :3] = colors[ids[hit]].clip(0, 255)
    pixels[hit, 3] = 255
    Image.fromarray(pixels.reshape(-1, SIZE, 4)).save(ROOT / "game/sky/spa-grid.png")


if __name__ == "__main__":
    bake()

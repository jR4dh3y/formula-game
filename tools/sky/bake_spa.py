# /// script
# dependencies = ["embreex", "numpy", "pillow"]
# ///
"""Bake pit and woodland reflection probes from the converted Spa triangle mesh."""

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


def geometry(origin):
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

    # Spa exports a flat list of mesh instances in glTF world coordinates.
    assert len(gltf["nodes"]) == len(gltf["scenes"][0]["nodes"])
    triangles, colors = [], []
    palette = {}
    for node in gltf["nodes"]:
        position = np.array(node.get("translation", [0, 0, 0]))
        if "translation" in node and np.linalg.norm(position - origin) > 145:
            continue
        x, y, z, w = node.get("rotation", [0, 0, 0, 1])
        skew = np.array([[0, -z, y], [z, 0, -x], [-y, x, 0]])
        rotation = np.eye(3) + 2 * (w * skew + skew @ skew)
        transform = rotation * node.get("scale", [1, 1, 1])
        for p in gltf["meshes"][node["mesh"]]["primitives"]:
            key = p["material"]
            m = gltf["materials"][key]
            name = m["name"]
            crown = name in ("canopy", "woodland")
            if not crown and m.get("alphaMode", "OPAQUE") != "OPAQUE":
                continue
            if name in ("verge", "undergrowth", "fans_far"):
                continue
            if key not in palette:
                pbr = m["pbrMetallicRoughness"]
                color = np.array(pbr.get("baseColorFactor", [1] * 4)[:3]) ** 0.4545
                if "baseColorTexture" in pbr:
                    tex = gltf["textures"][pbr["baseColorTexture"]["index"]]
                    image = Image.open(BytesIO(view(gltf["images"][tex["source"]]["bufferView"])))
                    color *= np.array(image.convert("RGBA").resize((1, 1)))[0, 0, :3] / 255
                if crown:
                    # The foliage mask stores coverage. Match the warm canopy tint.
                    color *= np.array([0.64, 0.79, 0.48])
                palette[key] = color * 255
            vertices = array(p["attributes"]["POSITION"]).reshape(-1, 3)
            world = vertices @ transform.T + position
            if ((world.min(axis=0) > origin + 170) | (world.max(axis=0) < origin - 170)).any():
                continue
            indices = array(p["indices"]).reshape(-1, 3)
            triangles.append(world[indices].astype("f"))
            color = np.broadcast_to(palette[key], (len(indices), 3))
            if "COLOR_0" in p["attributes"]:
                tint = array(p["attributes"]["COLOR_0"]).reshape(len(vertices), -1)[:, :3]
                color = color * np.sqrt(tint[indices[:, 0]].clip(0, 1))
            colors.append(color.astype("f"))
    return np.concatenate(triangles), np.concatenate(colors)


def bake(name, station):
    track = json.loads((SPA / "track.json").read_text())
    origin = np.array(track["centerline"][station]) + [0, 0.85, 0]
    tri, colors = geometry(origin)
    scene = rtcore_scene.EmbreeScene()
    TriangleMesh(scene, tri)
    sun = -np.array(track["sun_direction"])
    # Match sky::afternoon, including the low elevation at Spa.
    c, s = np.cos(1.99), np.sin(1.99)
    sun = sun @ np.array([[c, 0, -s], [0, 0.41, 0], [s, 0, c]])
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
    Image.fromarray(pixels.reshape(-1, SIZE, 4)).save(ROOT / f"game/sky/spa-{name}.png")


if __name__ == "__main__":
    bake("grid", -12)
    bake("woodland", 357)

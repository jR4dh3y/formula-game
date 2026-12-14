"""Check actual exported wheel clearance with Blender's triangle BVH.

blender -b --factory-startup --python-exit-code 1 -P tools/car/check_gen26_wheels.py -- assets/cars/gen26
"""

import json
import math
import sys
from pathlib import Path

import numpy as np
from mathutils.bvhtree import BVHTree


class Geometry:
    """Read uncompressed triangle primitives without loading the car's textures."""

    def __init__(self, path):
        self.data = path.read_bytes()
        length = int.from_bytes(self.data[12:16], "little")
        self.doc = json.loads(self.data[20 : 20 + length])
        self.start = 28 + length
        self.nodes = {node["name"]: node for node in self.doc["nodes"]}

    def array(self, index):
        attr = self.doc["accessors"][index]
        view = self.doc["bufferViews"][attr["bufferView"]]
        offset = self.start + view.get("byteOffset", 0) + attr.get("byteOffset", 0)
        dtype = {5126: "<f4", 5125: "<u4", 5123: "<u2", 5121: "u1"}[
            attr["componentType"]
        ]
        n = {"SCALAR": 1, "VEC3": 3}[attr["type"]]
        return np.frombuffer(self.data, dtype, attr["count"] * n, offset).reshape(-1, n)

    def mesh(self, name):
        node = self.nodes[name]
        if any(field in node for field in ("matrix", "rotation", "scale")):
            raise ValueError(f"Unbaked transform on {name}")
        pos = []
        faces = []
        count = 0
        for prim in self.doc["meshes"][node["mesh"]]["primitives"]:
            p = self.array(prim["attributes"]["POSITION"])
            faces.append(
                self.array(prim["indices"]).astype(np.int32).reshape(-1, 3) + count
            )
            pos.append(p)
            count += len(p)
        return (
            np.vstack(pos),
            np.vstack(faces),
            np.array(node.get("translation", [0.0, 0.0, 0.0])),
        )


def tree(points, faces):
    return BVHTree.FromPolygons(points.tolist(), faces.tolist(), all_triangles=True)


def rotation(axis, angle):
    a = np.eye(3)
    i, j = (axis + 1) % 3, (axis + 2) % 3
    a[i, i] = a[j, j] = math.cos(angle)
    a[j, i] = math.sin(angle)
    a[i, j] = -a[j, i]
    return a


def check(path):
    g = Geometry(path)
    meta = json.loads(path.with_name("car.json").read_text())
    body = []
    for name in ["body", "front_flap"]:
        v, t, origin = g.mesh(name)
        body.append((v + origin, t))
    failures = []
    for key, spec in meta["wheels"].items():
        w, faces, origin = g.mesh("wheel_" + key)
        u, hardware, mount = g.mesh("upright_" + key)
        centre = np.array(spec["centre"])
        expected = spec["steering_pivot"] if key.startswith("f") else centre
        if not np.allclose(origin, expected) or not np.allclose(mount, origin):
            raise ValueError(f"{path}: mismatched pivots at {key}")
        if not np.allclose(origin[1:], centre[1:]):
            raise ValueError(f"{path}: eccentric spin axis at {key}")
        r = np.linalg.norm(w[:, 1:], axis=1)
        tyre_x = w[r > 0.25, 0] + origin[0]
        width = np.ptp(tyre_x)
        if abs((tyre_x.max() + tyre_x.min()) * 0.5 - centre[0]) > 0.0005:
            raise ValueError(f"{path}: lost track width at {key}")
        # A tilted or off-centre tyre can have the right bounding box in
        # neutral. Check radii around each crown ring rather than only its max.
        crown = np.flatnonzero(r > 0.340)
        rings = crown[np.argsort(w[crown, 0])]
        for band in np.split(rings, np.flatnonzero(np.diff(w[rings, 0]) > 0.0012) + 1):
            if len(band) > 25 and np.ptp(r[band]) > 0.0001:
                raise ValueError(f"{path}: uneven tread on {key}")
        if abs(width - spec["width"]) > 0.001 or abs(r.max() - spec["radius"]) > 0.0005:
            raise ValueError(f"{path}: tyre size at {key}: {width}, {r.max()}")
        stator = tree(u, hardware)
        for phase in (0.0, 0.51, 1.73, 3.08, 4.11, 5.6):
            spin = tree(w @ rotation(0, phase).T, faces)
            if spin.overlap(stator):
                failures.append((key, "wheel vs housing", phase))
        # Keep complete triangles in the suspension region.
        nearby = []
        for vertices, triangles in body:
            mask = (np.abs(vertices - centre) < [0.52, 0.48, 0.59]).all(axis=1)
            nearby.append(vertices[triangles[mask[triangles].any(axis=1)]])
        triangles = np.vstack(nearby).reshape(-1, 3)
        fixed = tree(triangles, np.arange(len(triangles)).reshape(-1, 3))
        racks = (-0.36, -0.18, 0.0, 0.18, 0.36) if key.startswith("f") else (0.0,)
        for rack in racks:
            angle = math.atan2(
                math.sin(rack), math.cos(rack) - centre[0] * math.sin(rack) / 3.4
            )
            steer = rotation(1, angle).T
            for travel in [-0.04, 0.0, 0.04]:
                at = origin + [0.0, travel, 0.0]
                spin = rotation(0, 7.0 * rack + 11.0 * travel).T
                hit = tree(w @ spin @ steer + at, faces).overlap(fixed)
                if hit:
                    pts = triangles.reshape(-1, 3, 3)[[j for i, j in hit]].mean((0, 1))
                    failures.append(
                        (
                            key,
                            "wheel vs chassis",
                            rack,
                            travel,
                            len(hit),
                            pts.round(3).tolist(),
                        )
                    )
                if not tree(u @ steer + at, hardware).overlap(fixed):
                    failures.append((key, "floating carrier", rack, travel))
    if failures:
        print(path, "FAIL", len(failures), failures[:5], flush=True)
        return False
    print(path, "OK", flush=True)
    return True


if __name__ == "__main__":
    root, *names = sys.argv[sys.argv.index("--") + 1 :]
    teams = json.loads(Path(__file__).with_name("gen26_teams.json").read_text())[
        "teams"
    ]
    results = [
        check(Path(root) / "teams" / team / file)
        for team in names or teams
        for file in ("car.glb", "car_lod1.glb")
    ]
    if not all(results):
        raise ValueError("GEN26 wheel checks failed")

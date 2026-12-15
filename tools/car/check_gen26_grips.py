"""Check exported driver morphs against the actual steering node in both GLBs."""

import json
import struct
import sys
from pathlib import Path

import numpy as np
from scipy.spatial import cKDTree


def check(path):
    raw = path.read_bytes()
    length = struct.unpack_from("<I", raw, 12)[0]
    doc = json.loads(raw[20 : 20 + length])

    def array(view, dtype, shape):
        ref = doc["bufferViews"][view["bufferView"]]
        start = 28 + length + ref.get("byteOffset", 0) + view.get("byteOffset", 0)
        return np.frombuffer(raw, dtype, int(np.prod(shape)), start).reshape(shape)

    def vectors(index):
        attr = doc["accessors"][index]
        shape = (attr["count"], 3)
        assert attr["componentType"] == 5126 and attr["type"] == "VEC3"
        if "sparse" not in attr:
            return array(attr, "<f4", shape)
        out = np.zeros(shape)
        sparse = attr["sparse"]
        indices = sparse["indices"]
        dtype = {5121: "u1", 5123: "<u2", 5125: "<u4"}[indices["componentType"]]
        ids = array(indices, dtype, (sparse["count"],))
        out[ids] = array(sparse["values"], "<f4", (sparse["count"], 3))
        return out

    nodes = {n["name"]: n for n in doc["nodes"]}

    def mesh(name):
        primitives = doc["meshes"][nodes[name]["mesh"]]["primitives"]
        return np.vstack(
            [vectors(p["attributes"]["POSITION"]) for p in primitives]
        ) + nodes[name].get("translation", [0] * 3)

    wheel = mesh("steering_wheel")
    hub = nodes["steering_wheel"]["translation"]
    driver = mesh("driver")
    primitives = doc["meshes"][nodes["driver"]["mesh"]]["primitives"]
    targets = [
        np.vstack([vectors(p["targets"][i]["POSITION"]) for p in primitives])
        for i in range(len(primitives[0]["targets"]))
    ]
    if len(targets) != (6 if path.name == "car.glb" else 2):
        raise ValueError(f"{path}: missing grip poses")
    radial = driver[:, :2] - hub[:2]
    quarter = radial[:, ::-1] * [-1, 1]
    rigid = (np.linalg.norm(targets[-2][:, :2] - (quarter - radial), axis=1) < 1e-5) & (
        np.linalg.norm(radial, axis=1) > 0.07
    )
    for arm in targets[:-2]:
        if np.any(np.abs(arm[rigid]) > 1e-4):
            raise ValueError(f"{path}: arm animation pulls glove off wheel")
    for angle in np.linspace(-2.16, 2.16, 25):
        c, s = np.cos(angle), np.sin(angle)
        delta = targets[-2][rigid] * ((1 - c + s) / 2) + targets[-1][rigid] * (
            (1 - c - s) / 2
        )
        expected = np.c_[
            radial[rigid] * (c - 1) + quarter[rigid] * s, np.zeros(rigid.sum())
        ]
        if not np.allclose(delta, expected, atol=3e-5):
            raise ValueError(f"{path}: glove slip at {angle}")
    tree = cKDTree(wheel)
    for sign in [-1, 1]:
        fingers = driver[rigid & (sign * driver[:, 0] > 0.085)]
        if len(fingers) < 20 or min(tree.query(fingers)[0]) > 0.006:
            raise ValueError(f"{path}: glove {sign} is clear of the rim")
    print(f"{path.parent.name} {path.name}: {rigid.sum()} pinned glove vertices")


if __name__ == "__main__":
    root = Path(sys.argv[1])
    for team in json.loads(Path(__file__).with_name("gen26_teams.json").read_text())[
        "teams"
    ]:
        for filename in ["car.glb", "car_lod1.glb"]:
            check(root / "teams" / team / filename)

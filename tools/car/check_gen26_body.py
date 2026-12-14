"""Inspect both exported GEN26 body meshes in Blender. See GEN26.md."""

import json
import sys
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
from check_gen26_wheels import Geometry, rotation, tree


def check(path, meta):
    model = Geometry(path)
    body, triangles, offset = model.mesh("body")
    body = body + offset
    floor = body[:, 1].min()
    if not 0.02 < floor < 0.05:
        raise ValueError(f"{path}: unexpected floor height {floor}")
    shell, faces, origin = model.mesh("helmet")
    shell = shell + origin
    if tree(shell, faces).overlap(tree(body, triangles)):
        raise ValueError(f"{path}: helmet intersects cockpit")
    if not np.isclose(np.mean([shell[:, 0].min(), shell[:, 0].max()]), 0, atol=0.002):
        raise ValueError(f"{path}: helmet off centre")

    bounds = []
    for name, angle in [("front_flap", -0.13), ("drs_flap", meta["drs"]["open_angle"])]:
        p, _, hinge = model.mesh(name)
        if name == "drs_flap":
            if not np.allclose(hinge, meta["drs"]["pivot"], atol=1e-5):
                raise ValueError(f"{path}: rear shaft differs from metadata")
            # There should be no stationary strip across the top of the
            # wing. Ignore the centre actuator and the outer endplates.
            strip = body[
                (np.abs(body[:, 0]) > 0.12)
                & (np.abs(body[:, 0]) < 0.46)
                & (body[:, 2] < -1.82)
            ]
            if strip[:, 1].max() > (p[:, 1].max() + hinge[1]) + 0.005:
                raise ValueError(f"{path}: fixed upper blade")
        elif path.parent.name == "redbull" and np.any(abs(p[:, 0]) < 0.05):
            raise ValueError(f"{path}: centre of nose attached to front wing")
        if min(-p[:, 0].min(), p[:, 0].max()) < 0.48 or abs(p[:, 2].min()) > 0.06:
            raise ValueError(f"{path}: check span and trailing edge of {name}")
        leading = p[:, 2] > p[:, 2].max() - 0.015
        last = -np.inf
        for fraction in np.linspace(0, 1, 5):
            q = p @ rotation(0, angle * fraction).T + hinge
            height = q[leading, 1].mean()
            if height <= last or q[:, 1].min() < 0.1:
                raise ValueError(f"{path}: {name} travel at {fraction}")
            bounds.extend([q.min(0), q.max(0)])
            last = height
    print(f"{path.parent.name} {path.name} floor {floor * 1000:.1f} mm OK", flush=True)
    return np.array(bounds)


if __name__ == "__main__":
    root, *names = sys.argv[sys.argv.index("--") + 1 :]
    teams = json.loads(Path(__file__).with_name("gen26_teams.json").read_text())[
        "teams"
    ]
    for team in names or teams:
        directory = Path(root) / "teams" / team
        meta = json.loads((directory / "car.json").read_text())
        full, opponent = (
            check(directory / file, meta) for file in ("car.glb", "car_lod1.glb")
        )
        if not np.allclose(full, opponent, atol=0.005):
            raise ValueError(
                f"{team}: active wing extents change between detail levels by {np.abs(full - opponent).max()}"
            )

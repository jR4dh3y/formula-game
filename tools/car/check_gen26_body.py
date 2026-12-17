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
    travel = json.loads((Path(__file__).resolve().parents[2] / "game/src/wing_travel.json").read_text())
    front, rear = -np.radians(travel[path.parent.name])
    for name, angle in [("front_flap", front), ("drs_flap", rear)]:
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
        # Measure the inboard leading edge, avoiding fixed endplate fittings.
        mid = p[(abs(p[:, 0]) > 0.20) & (abs(p[:, 0]) < 0.43)]
        edge = mid[mid[:, 2] > mid[:, 2].max() - 0.01].mean(0)
        travel_mm = 1000 * (edge @ rotation(0, angle).T - edge)[1]
        print(f"{path.parent.name} {path.name} {name} lift {travel_mm:.1f} mm")
        if not 30 < travel_mm < 110:
            raise ValueError(f"{path}: check {name} leading edge travel")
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

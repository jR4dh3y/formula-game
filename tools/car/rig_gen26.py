"""Rebuild converted GEN26 cars in Blender. See tools/car/GEN26.md."""

import json
import sys
from pathlib import Path

import bmesh
import bpy
import numpy as np

CORNERS = ("fl", "fr", "rl", "rr")
# Measured axle-to-tip ratios from the F1 team side views, in metres at
# 3.4 m wheelbase. Reference photos are not engineering drawings.
OVERHANG = {
    "mclaren": (1.00, 0.66),
    "redbull": (0.92, 0.65),
    "mercedes": (1.01, 0.66),
    "astonmartin": (1.02, 0.67),
    "audi": (1.05, 0.79),
    "ferrari": (1.01, 0.66),
    "cadillac": (0.99, 0.66),
    "haas": (1.03, 0.71),
    "williams": (1.04, 0.72),
}


def select(obj):
    bpy.ops.object.select_all(action="DESELECT")
    obj.select_set(True)
    bpy.context.view_layer.objects.active = obj


def separate(obj, indices, name):
    if not indices:
        raise ValueError(f"Empty {name}")
    select(obj)
    before = set(bpy.context.scene.objects)
    bpy.ops.object.mode_set(mode="EDIT")
    bpy.ops.mesh.select_all(action="DESELECT")
    bpy.context.tool_settings.mesh_select_mode = (False, False, True)
    bm = bmesh.from_edit_mesh(obj.data)
    bm.faces.ensure_lookup_table()
    for i in indices:
        bm.faces[i].select_set(True)
    bmesh.update_edit_mesh(obj.data)
    bpy.ops.mesh.separate(type="SELECTED")
    bpy.ops.object.mode_set(mode="OBJECT")
    (result,) = set(bpy.context.scene.objects) - before
    result.name = name
    return result


def coords(obj):
    xyz = np.empty(len(obj.data.vertices) * 3, dtype=np.float32)
    obj.data.vertices.foreach_get("co", xyz)
    return xyz.reshape(-1, 3)


def set_coords(obj, xyz):
    obj.data.vertices.foreach_set(
        "co", np.ascontiguousarray(xyz, dtype=np.float32).ravel()
    )
    obj.data.update()


def pivot(obj, point):
    set_coords(obj, coords(obj) + np.array(obj.location) - point)
    obj.location = point


def material_ids(obj, predicate):
    return {
        i
        for i, slot in enumerate(obj.material_slots)
        if slot.material and predicate(slot.name.lower().split(".")[0])
    }


def rotating(name):
    # In particular, carbon drum shrouds, ducts, vanes, brake calipers,
    # suspension and sensor wiring must never be part of the rotor.
    return name.endswith(("_wheel_hub", "_wheel")) or name.startswith(
        ("tyre_", "tire_", "sidewall", "tread", "discs")
    )


def recover_rims(body):
    # Some original rim islands extended beyond the converter's wheel box.
    ids = material_ids(body, rotating)
    if not ids:
        return
    for key in CORNERS:
        wheel = bpy.data.objects["wheel_" + key]
        sx = 1 if key[1] == "l" else -1
        sy = -1 if key[0] == "f" else 1
        ids = material_ids(body, rotating)
        faces = [
            p.index
            for p in body.data.polygons
            if p.material_index in ids
            and p.center.x * sx > 0.35
            and p.center.y * sy > 1.0
        ]
        if faces:
            extra = separate(body, faces, "rim")
            select(wheel)
            extra.select_set(True)
            bpy.ops.object.join()


def split_steering(body):
    ids = material_ids(
        body,
        lambda m: any(
            x in m
            for x in (
                "steeringwheel",
                "_sw",
                "sw_",
                "lcd",
                "clearled",
                "clared",
                "indicator",
                "kers_",
                "revs_type",
                "rev_lights",
                "whitelight",
                "tag_drs",
            )
        ),
    )
    faces = [
        p.index
        for p in body.data.polygons
        if p.material_index in ids
        and abs(p.center.x) < 0.18
        and -0.88 < p.center.y < -0.49
        and 0.45 < p.center.z < 0.82
    ]
    steering = separate(body, faces, "steering_wheel")
    points = coords(steering)
    pivot(steering, (points.min(0) + points.max(0)) * 0.5)
    return steering


def front_flap(body, team):
    # Keep skins intact. End plates and the continuous lower plane stay fixed.
    floor, span, peak = (0.205, 0.62, 0.278)
    if team == "astonmartin":
        floor = 0.18
    if team in ("haas", "williams"):
        floor, span, peak = (0.15, 0.73, 0.32)
    mesh = bmesh.new()
    mesh.from_mesh(body.data)
    faces = []
    for v in mesh.verts:
        if v.tag or v.co.y > -2.08:
            continue
        v.tag = True
        stack = [v]
        island = []
        while stack:
            a = stack.pop()
            island.append(a)
            for edge in a.link_edges:
                other = edge.other_vert(a)
                if not other.tag:
                    other.tag = True
                    stack.append(other)
        p = np.array([v.co[:] for v in island])
        lo, hi = p.min(0), p.max(0)
        if (
            hi[1] < -2.05
            and lo[1] > -2.66
            and lo[2] > floor
            and hi[2] < 0.44
            and max(abs(lo[0]), abs(hi[0])) < span
            and hi[2] > peak
            and hi[0] - lo[0] > 0.065
        ):
            faces.extend({f.index for v in island for f in v.link_faces})
    mesh.free()
    if not faces:
        raise ValueError(f"{team} front flap missing")
    flap = separate(body, faces, "front_flap")
    pts = coords(flap)
    pivot(flap, (0.0, pts[:, 1].min(), pts[:, 2].min()))


def fit_car(team, meta):
    body = bpy.data.objects["body"]
    recover_rims(body)
    # Split before altering the proportions, in the donor's coordinates.
    front_flap(body, team)
    steering = split_steering(body)
    wheels = {}
    for key in CORNERS:
        wheel = bpy.data.objects["wheel_" + key]
        rotor = material_ids(wheel, rotating)
        upright = separate(
            wheel,
            [p.index for p in wheel.data.polygons if p.material_index not in rotor],
            "upright_" + key,
        )
        pts = coords(wheel) + np.array(wheel.location)
        rubber = material_ids(
            wheel, lambda n: n.startswith(("tyre_", "tire_", "sidewall", "tread"))
        )
        tread = pts[
            [
                v
                for p in wheel.data.polygons
                if p.material_index in rubber
                for v in p.vertices
            ]
        ]
        lo, hi = tread.min(0), tread.max(0)
        centre = (lo + hi) / 2
        wheels[key] = (wheel, upright, centre, hi - lo)
    fa, ra = [np.mean([wheels[end + side][2][1] for side in "lr"]) for end in "fr"]
    nose, tail = OVERHANG[team]
    bounds = meta["extents"]
    # Compress overhangs separately so the wheels stay circular. Preserve
    # the cockpit, then move the suspension pick-ups with the axles.
    old = [
        -bounds["max"][2],
        fa - 0.37,
        fa + 0.37,
        -0.85,
        0.85,
        ra - 0.37,
        ra + 0.37,
        -bounds["min"][2],
    ]
    new = [-1.7 - nose, -2.07, -1.33, -0.85, 0.85, 1.33, 2.07, 1.7 + tail]
    for obj in list(bpy.context.scene.objects):
        if obj.name.startswith(("wheel_", "upright_")):
            continue
        p = coords(obj) + np.array(obj.location)
        p[:, 1] = np.interp(p[:, 1], old, new)
        obj.location.y = float(np.interp(obj.location.y, old, new))
        set_coords(obj, p - np.array(obj.location))
    for key, (wheel, upright, centre, size) in wheels.items():
        front = key.startswith("f")
        width = 0.350 if front else 0.414
        radius = 0.3542
        sign = 1 if key.endswith("l") else -1
        hub = np.array([sign * (0.95 - width / 2), -1.70 if front else 1.70, radius])
        for part in (wheel, upright):
            pivot(part, centre)
            p = coords(part)
            p *= np.array([width, size[1] * 2 * radius / size[2], 2 * radius]) / size
            set_coords(part, p)
            part.location = hub
        meta["wheels"][key] = {
            "centre": [round(hub[0], 5), radius, -hub[1]],
            "width": width,
            "radius": radius,
        }
    if "drs_flap" in bpy.data.objects:
        x, y, z = bpy.data.objects["drs_flap"].location
        meta["drs"]["pivot"] = [x, z, -y]
    meta["extents"] = {
        "min": [-0.95, 0, -1.7 - tail],
        "max": [0.95, bounds["max"][1], 1.7 + nose],
    }
    return steering


def prepare_driver(source, directory):
    for file in ["car", "car_lod1"]:
        bpy.ops.wm.read_factory_settings(use_empty=True)
        bpy.ops.import_scene.gltf(filepath=str(source / (file + ".glb")))
        keep = {bpy.data.objects[name] for name in ("driver", "helmet")}
        for obj in keep:
            obj.parent = None
        bpy.data.libraries.write(
            str(directory / (file + "_driver.blend")), keep, fake_user=True
        )


def driver(directory, file, steering):
    with bpy.data.libraries.load(str(directory / (file + "_driver.blend"))) as (
        _,
        target,
    ):
        target.objects = ["driver", "helmet"]
    # Fit the gloves to the new grip centre without shifting the head by
    # the same amount. Apply the same deformation to every steering pose.
    delta = np.array(steering.location) - np.array([0, -0.79505, 0.59395])
    for obj in target.objects:
        bpy.context.scene.collection.objects.link(obj)
        mesh = obj.data
        rest = coords(obj)
        reach = np.clip((-rest[:, 1] - 0.33) / 0.4, 0, 1)
        reach *= np.clip((rest[:, 2] - 0.27) / 0.20, 0, 1)
        shift = reach[:, None] * delta
        if mesh.shape_keys:
            for block in mesh.shape_keys.key_blocks:
                block.value = 0.0
                points = np.empty_like(rest)
                block.data.foreach_get("co", points.ravel())
                block.data.foreach_set("co", (points + shift).astype("f").ravel())
        set_coords(obj, rest + shift)


def controls():
    # Editable Blender preview. Only neutral transforms are exported to GLB.
    ctrl = bpy.data.objects.new("Rig controls", None)
    bpy.context.scene.collection.objects.link(ctrl)
    ctrl.empty_display_type = "PLAIN_AXES"
    ctrl.empty_display_size = 0.15
    for key, low, high in [
        ("steer", -0.36, 0.36),
        ("spin", 0.0, 6.283),
        ("aero", 0.0, 1.0),
        ("travel", -0.04, 0.04),
    ]:
        ctrl[key] = 0.0
        ctrl.id_properties_ui(key).update(min=low, max=high)

    def bind(obj, prop, axis, key, expr):
        if axis >= 0:
            obj.rotation_mode = "XYZ"
        curve = obj.driver_add(prop, axis)
        d = curve.driver
        var = d.variables.new()
        var.name = key
        var.targets[0].id = ctrl
        var.targets[0].data_path = f'["{key}"]'
        d.expression = expr

    for key in CORNERS:
        wheel = bpy.data.objects["wheel_" + key]
        bind(wheel, "rotation_euler", 0, "spin", "spin")
        for part in [wheel, bpy.data.objects["upright_" + key]]:
            bind(part, "location", 2, "travel", "0.3542+travel")
            if key[0] == "f":
                bind(
                    part,
                    "rotation_euler",
                    2,
                    "steer",
                    f"atan2(sin(steer),cos(steer)-({part.location.x}/3.4)*sin(steer))",
                )
    bind(bpy.data.objects["steering_wheel"], "rotation_euler", 1, "steer", "steer*6")
    for name, angle in [("drs_flap", -0.25), ("front_flap", -0.13)]:
        if name in bpy.data.objects:
            bind(bpy.data.objects[name], "rotation_euler", 0, "aero", f"{angle}*aero")
    keys = bpy.data.objects["driver"].data.shape_keys.key_blocks
    for angle in [-2.16, -1.08, 1.08, 2.16]:
        bind(
            keys[f"steer_{angle:+.2f}"],
            "value",
            -1,
            "steer",
            f"max(0,1-abs(-6*steer-({angle}))/1.08)",
        )
    select(ctrl)


def verify_export(path, meta):
    """Read the emitted GLB node table, including the opponent LOD."""
    with path.open("rb") as stream:
        stream.seek(12)
        length = int.from_bytes(stream.read(4), "little")
        if stream.read(4) != b"JSON":
            raise ValueError(f"{path}: invalid GLB")
        doc = json.loads(stream.read(length))
    nodes = {n["name"]: n for n in doc["nodes"]}

    def materials(name):
        mesh = doc["meshes"][nodes[name]["mesh"]]
        return {
            doc["materials"][prim["material"]]["name"].lower().split(".")[0]
            for prim in mesh["primitives"]
        }

    for name in (
        "body",
        "steering_wheel",
        "drs_flap",
        "front_flap",
        "driver",
        "helmet",
    ):
        if not materials(name) or any(map(rotating, materials(name))):
            raise ValueError(f"{path}: unexpected materials on {name}")
    for key in CORNERS:
        wheel, upright = "wheel_" + key, "upright_" + key
        centre = meta["wheels"][key]["centre"]
        for name in (wheel, upright):
            if not np.allclose(nodes[name]["translation"], centre, atol=1e-5):
                raise ValueError(f"{path}: misplaced {name}")
        rotor = materials(wheel)
        if not all(map(rotating, rotor)) or not any("wheel" in m for m in rotor):
            raise ValueError(f"{path}: check rim and tyre on {wheel}: {rotor}")
        if not materials(upright) or any(map(rotating, materials(upright))):
            raise ValueError(f"{path}: check brake assembly on {upright}")
    if path.name == "car.glb":
        driver_mesh = doc["meshes"][nodes["driver"]["mesh"]]
        if len(driver_mesh.get("weights", [])) < 4 or any(driver_mesh["weights"]):
            raise ValueError(f"{path}: driver must start in the neutral pose")


def build(source, out, library):
    out.mkdir(parents=True, exist_ok=True)
    for file in ["car", "car_lod1"]:
        bpy.ops.wm.read_factory_settings(use_empty=True)
        bpy.ops.import_scene.gltf(filepath=str(source / (file + ".glb")))
        before = sum(len(o.data.polygons) for o in bpy.context.scene.objects)
        data = json.loads((source / "car.json").read_text())
        steering = fit_car(source.name, data)
        after = sum(len(o.data.polygons) for o in bpy.context.scene.objects)
        if before != after:
            raise ValueError(f"Face count changed from {before} to {after}")
        if file == "car":
            meta = data
        driver(library, file, steering)
        for obj in bpy.context.scene.objects:
            select(obj)
            bpy.ops.object.material_slot_remove_unused()
            while len(obj.data.uv_layers) > 2:
                obj.data.uv_layers.remove(obj.data.uv_layers[-1])
        counts = {o.name: len(o.data.polygons) for o in bpy.context.scene.objects}
        meta["faces" if file == "car" else "lod1_faces"] = counts
        print("RIG", source.name, file, counts, flush=True)
        bpy.ops.export_scene.gltf(
            filepath=str(out / (file + ".glb")),
            export_format="GLB",
            export_yup=True,
            export_animations=False,
            export_morph=True,
            export_image_format="AUTO",
        )
        verify_export(out / (file + ".glb"), meta)
        if file == "car":
            bpy.context.preferences.filepaths.save_version = 0
            controls()
            bpy.ops.file.pack_all()
            bpy.ops.wm.save_as_mainfile(
                filepath=str(library / (source.name + ".blend")), compress=True
            )
    meta["driver_poses"] = [-2.16, -1.08, 1.08, 2.16]
    meta["cockpit_eye"] = [0.0, 0.78, 0.32]
    (out / "car.json").write_text(json.dumps(meta, indent=2) + "\n")


if __name__ == "__main__":
    src, dst, library = (
        Path(s).resolve() for s in sys.argv[sys.argv.index("--") + 1 :]
    )
    library.mkdir(exist_ok=True, parents=True)
    if src.name == "gen22":
        prepare_driver(src, library)
    else:
        build(src, dst, library)

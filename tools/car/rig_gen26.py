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


# Extra materials on the wheel share slots with the static cockpit.
# Limit selection to the measured local wheel envelope (mm).
WHEELS = {
    # hub height, grip height, grip depth, grip radius, extra slots
    "astonmartin": (646, 651, 632, 125, {"force_india_carbon4"}),
    "audi": (
        643,
        655,
        603,
        122,
        {"sauber_carbon3", "sauber_number_27", "sauber_decals", "chrome", "chrome_ao"},
    ),
    "cadillac": (661, 673, 626, 124, {"gm_cadillac_carbon4", "chrome"}),
    "ferrari": (681, 692, 694, 122, {"plastic_interior", "numbers"}),
    "haas": (627, 643, 746, 126, {"carbon", "black"}),
    "mclaren": (617, 629, 597, 122, {"mclaren_number_1"}),
    "mercedes": (596, 607, 668, 124, {"mercedes_number_63"}),
    "redbull": (612, 625, 677, 115, {"redbull_carbon2", "black_s", "redbull_number_3"}),
    "williams": (627, 643, 746, 126, {"carbon", "black"}),
}


def split_steering(body, team):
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
    height, _, depth, _, slots = WHEELS[team]
    extra = material_ids(body, slots.__contains__)
    # Move whole connected islands, never slices of the monocoque.
    candidates = [p for p in body.data.polygons if p.material_index in extra]
    xyz = coords(body) * 1000
    valid = (
        (abs(xyz[:, 0]) < 150)
        & (abs(xyz[:, 2] - height) < 108)
        & (xyz[:, 1] > -depth - 72)
        & (xyz[:, 1] < -depth + 48)
    )
    linked = {}
    for poly in candidates:
        for i in poly.vertices:
            linked.setdefault(i, []).append(poly)
    while linked:
        todo = [next(iter(linked))]
        island = set()
        inside = True
        while todo:
            i = todo.pop()
            inside = inside and valid[i]
            for poly in linked.pop(i, []):
                if poly.index not in island:
                    island.add(poly.index)
                    todo.extend(poly.vertices)
        if inside:
            faces.extend(island)
    if team == "mercedes":
        # The stationary bracket bolts use the wheel texture. They must
        # stay on the silver mounting plate behind the hub at every lock.
        def bracket(i):
            x, y, z = xyz[list(body.data.polygons[i].vertices)].mean(0)
            return (abs(abs(x) - 24) < 5 and abs(z - 674) < 6 and abs(y + 730) < 4) or (
                abs(x) < 5 and abs(z - 640) < 3 and abs(y + 727) < 6
            )

        faces = [i for i in faces if not bracket(i)]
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
    blade = set()
    caps = []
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
            # Red Bull’s centre nose bridge spans the two independent blades.
            and not (team == "redbull" and max(abs(lo[0]), abs(hi[0])) < 0.14)
        ):
            faces.extend({f.index for v in island for f in v.link_faces})
            blade.update(map(tuple, np.rint(p * 100000)))
        elif hi[1] < -2.05 and lo[1] > -2.66 and len(island) <= 64:
            caps.append((island, p))
    # Some blade ends are separate UV islands too narrow for the span
    # test. Keep the closing faces on the blade if their perimeter matches.
    for island, points in caps:
        seam = set(map(tuple, np.rint(points * 100000)))
        if len(seam) >= 3 and len(seam & blade) >= 0.65 * len(seam):
            faces.extend({f.index for v in island for f in v.link_faces})
    mesh.free()
    if not faces:
        raise ValueError(f"{team} front flap missing")
    separate(body, faces, "front_flap")


# Forward limit of the moving skins, height of the lower edge and the
# cross-shaft (distance aft, height), in mm after the wheelbase correction.
# The two lower skins of the Haas/Williams wing are one fixed mainplane.
REAR_WING = {
    "astonmartin": (2100, 845, 2240, 968),
    "audi": (2060, 826, 2320, 949),
    "cadillac": (2036, 823, 2235, 942),
    "ferrari": (2104, 857, 2232, 1007),
    "haas": (1970, 797, 2145, 911),
    "mclaren": (2149, 832, 2252, 944),
    "mercedes": (2155, 840, 2250, 948),
    "redbull": (2136, 839, 2210, 944),
    "williams": (1970, 797, 2148, 911),
}


def rear_flap(body, team):
    """Reassemble the static converter's box cut, then move complete blades."""
    select(body)
    bpy.data.objects["drs_flap"].select_set(True)
    bpy.ops.object.join()
    start, bottom, axis_y, axis_z = REAR_WING[team]
    pts = (coords(body) + np.array(body.location)) * 1000
    # Match duplicate vertices along the original split and UV seams without
    # welding the render mesh or mixing the decal and structural layers.
    keys = [tuple(row) for row in np.rint(pts * 100).astype(int)]
    links = {}
    faces = {}
    for poly in body.data.polygons:
        if poly.center.y < 1.72 or poly.center.z < 0.65:
            continue
        ids = [(poly.material_index, keys[v]) for v in poly.vertices]
        faces[poly.index] = ids
        for k in ids:
            links.setdefault(k, []).append(poly.index)
    moving = []
    while links:
        todo = [next(iter(links))]
        island = set()
        while todo:
            for index in links.pop(todo.pop(), []):
                if index not in island:
                    island.add(index)
                    todo.extend(faces[index])
        verts = {i for f in island for i in body.data.polygons[f].vertices}
        p = pts[list(verts)]
        low, high = p.min(0), p.max(0)
        if low[1] < start or low[2] < bottom or high[1] < start + 25:
            continue
        # Outer pylons and the hydraulic spine stay attached to the car.
        if max(abs(low[0]), abs(high[0])) > 577 or high[2] > axis_z + 50:
            continue
        # These donors have a narrow stationary endplate fairing finished
        # in the same material as the outboard end of the flap.
        inner = min(abs(low[0]), abs(high[0]))
        if low[0] * high[0] > 0 and (
            (
                team == "mclaren"
                and (max(abs(low[0]), abs(high[0])) > 535 or high[1] > 2280)
            )
            or (team == "mercedes" and inner > 535)
            or (team == "cadillac" and (inner >= 530 or low[1] < 2100))
        ):
            continue
        moving.extend(island)
    flap = separate(body, moving, "drs_flap")
    pivot(flap, (0, axis_y / 1000, axis_z / 1000))


def tint_lenses(body, team):
    """Colour the rear lenses without tinting the mirror lights on the atlas."""
    grid = team in ("haas", "williams")
    name = "rtt_light" if grid else "rear_light"
    (slot,) = material_ids(body, lambda m: m.startswith(name))
    nodes = body.data.materials[slot].node_tree.nodes
    shader = nodes.get("Principled BSDF").inputs
    texture = shader["Base Color"].links[0].from_node
    atlas = texture.image
    width, height = atlas.size
    rgba = np.empty(width * height * 4, dtype=np.float32)
    atlas.pixels.foreach_get(rgba)
    pixels = rgba.reshape(height, width, 4)
    y, x = np.mgrid[0:height, 0:width] / np.array([height, width])[:, None, None]
    # The rectangular grid uses a single lens repeated fifteen times.
    # On the ring atlas the bottom row belongs to the mirror housings.
    if grid:
        lens = np.ones_like(x, dtype=bool)
    elif team == "ferrari":
        lens = x < 0.75
    else:
        lens = (x < 0.61) & (y > 0.20)
    pixels[lens, :3] *= [0.55, 0.006, 0.003]
    atlas.pixels.foreach_set(rgba)
    atlas.pack()
    shader["Metallic"].default_value = 0.18
    shader["Roughness"].default_value = 0.28


def fit_lower_body(body):
    # The source floors sit at different heights relative to the wheel axes.
    # Lower the plank and sidepod undercuts together. Blend out before the
    # cockpit sill and hold the outer suspension joints at axle height.
    drop = max(0.0, float(coords(body)[:, 2].min()) - 0.046)
    flap = bpy.data.objects["front_flap"]
    for obj in (body, flap):
        points = coords(obj) + np.array(obj.location)
        x, y, z = points.T
        axle = np.interp(abs(abs(y) - 1.70), [0.31, 0.49], [1.0, 0.0])
        pickup = (
            axle
            * np.interp(abs(x), [0.18, 0.42], [0.0, 1.0])
            * np.interp(z, [0.145, 0.195], [0.0, 1.0])
        )
        undercut = np.interp(z, [0.195, 0.53], [1.0, 0.0])
        nose = np.interp(-y, [1.74, 2.09], [0.0, 1.0])
        z -= drop * (undercut + (1 - undercut) * nose) * (1 - pickup)
        set_coords(obj, points - np.array(obj.location))
    # Open the slot by lifting the leading edge about the trailing spar.
    # A forward pivot pushes the trailing edge down into the mainplane.
    p = coords(flap) + np.array(flap.location)
    trailing = p[p[:, 1] > p[:, 1].max() - 0.04]
    pivot(flap, (0, p[:, 1].max() - 0.022, np.median(trailing[:, 2])))


def spindle_rotation(tread):
    """Remove baked camber and toe before applying wheel-local X spin."""
    # Fit parallel planes to the two outer sidewalls. Using extrema from
    # angular sectors avoids letting dense tread or lettering bias the fit.
    points = np.unique(tread, axis=0)
    centre = (points.max(0) + points.min(0)) / 2
    local = points - centre
    angle = np.arctan2(local[:, 2], local[:, 1])
    sectors = np.floor((angle + np.pi) * 24 / (2 * np.pi)).astype(int) % 24
    groups = [local[sectors == i] for i in range(24) if (sectors == i).any()]
    axis = np.array([1.0, 0.0, 0.0])
    for _ in range(4):
        sides = np.array(
            [
                [group[np.argmin(group @ axis)], group[np.argmax(group @ axis)]]
                for group in groups
            ]
        )
        surface = (sides - sides.mean(axis=0)).reshape(-1, 3)
        axis = np.linalg.svd(surface, full_matrices=False)[2][-1]
        if axis[0] < 0:
            axis = -axis
    if axis[0] < 0.99 or len(groups) < 20:
        raise ValueError("Cannot identify a reliable tyre axis")
    if np.linalg.norm(axis[1:]) < 0.002:
        return np.eye(3)
    # Rodrigues rotation taking the measured spindle to +X.
    y, z = axis[1:]
    k = np.array([[0.0, -y, -z], [y, 0.0, 0.0], [z, 0.0, 0.0]])
    rotation = np.eye(3) - k + k @ k / (1.0 + axis[0])
    if np.max(np.ptp(sides @ axis, axis=0)) > 0.002:
        raise ValueError("Residual tyre runout exceeds 2 mm")
    return rotation


def straighten_axle(tread, parts, rotation):
    centre = (tread.max(0) + tread.min(0)) / 2
    for part in parts:
        origin = np.array(part.location) - centre
        set_coords(part, (coords(part) + origin) @ rotation.T - origin)
        if part.data.has_custom_normals:
            normals = np.array([n.vector[:] for n in part.data.corner_normals])
            part.data.normals_split_custom_set(normals @ rotation.T)
    return (tread - centre) @ rotation.T + centre


def recover_hardware(wheel, body, team, key):
    """Small loose islands inside the donor's initial wheel bounding box."""
    if team in ("haas", "williams") and key[0] == "f":
        # Two little wing endplate fittings are fixed to the wing.
        ids = material_ids(wheel, lambda m: m == "chassis2")
        faces = [f.index for f in wheel.data.polygons if f.material_index in ids]
    elif team == "cadillac" and key[0] == "r":
        # Trailing floor fasteners, ahead of the rear tyre.
        carbon = material_ids(
            wheel, lambda m: m in ("gm_cadillac_detail", "gm_cadillac_carbon1")
        )
        faces = [
            f.index
            for f in wheel.data.polygons
            if f.center.y < -0.333
            and f.center.z < -0.155
            and f.material_index in carbon
        ]
    else:
        return
    if faces:
        extra = separate(wheel, faces, "body_fittings")
        select(body)
        extra.select_set(True)
        bpy.ops.object.join()


def dress_tread(wheel):
    """Fit concentric crown rings and analytic normals across the UV seams."""
    points = coords(wheel)
    radius = np.linalg.norm(points[:, 1:], axis=1)
    ids = np.flatnonzero(radius > 0.320)
    order = ids[np.argsort(points[ids, 0])]
    bands = np.split(order, np.flatnonzero(np.diff(points[order, 0]) > 0.0012) + 1)
    # The very edge of a shoulder can be sparsely sampled on the opponent LOD.
    bands = [idx for idx in bands if len(idx) > 25]
    x = np.array([np.median(points[idx, 0]) for idx in bands])
    r = np.array([np.mean(radius[idx]) for idx in bands])
    if len(bands) < 10 or np.any(np.diff(x) <= 0):
        raise ValueError(f"{wheel.name}: incomplete crown")
    r *= 0.3542 / r.max()
    slope = np.gradient(r, x)
    direction = np.zeros_like(points)
    for idx, offset, rad, gradient in zip(bands, x, r, slope):
        unit = points[idx, 1:] / radius[idx, None]
        points[idx, 0] = offset
        points[idx, 1:] = unit * rad
        direction[idx, 0] = -gradient
        direction[idx, 1:] = unit
        direction[idx] /= np.sqrt(1 + gradient**2)
    set_coords(wheel, points)
    mesh = wheel.data
    normals = np.empty((len(mesh.loops), 3), dtype=np.float32)
    mesh.corner_normals.foreach_get("vector", normals.ravel())
    loop_ids = np.empty(len(mesh.loops), dtype=np.int32)
    mesh.loops.foreach_get("vertex_index", loop_ids)
    fitted = direction[loop_ids]
    weight = np.clip((radius[loop_ids] - 0.321) / 0.016, 0, 1)[:, None]
    normals += weight * (fitted - normals)
    normals /= np.maximum(np.linalg.norm(normals, axis=1, keepdims=True), 1e-6)
    mesh.normals_split_custom_set(normals)


# Upper and lower pickup heights measured in the suspension mesh (metres).
PICKUPS = {
    "astonmartin": (0.303, 0.531),
    "audi": (0.269, 0.535),
    "cadillac": (0.315, 0.520),
    "ferrari": (0.338, 0.539),
    "haas": (0.322, 0.541),
    "mclaren": (0.319, 0.524),
    "mercedes": (0.324, 0.512),
    "redbull": (0.299, 0.526),
    "williams": (0.322, 0.541),
}


def carrier(part, key, team):
    """Turn a stub axle, bearing seats and front kingpin boss on the upright."""
    front = key[0] == "f"
    sign = 1 if key[1] == "l" else -1
    vertices = []
    faces = []

    def lathe(profile, vertical=False):
        count = 16
        start = len(vertices)
        for i, (height, radius) in enumerate(profile):
            for j in range(count):
                a = 2 * np.pi * j / count
                c = radius * np.cos(a)
                s = radius * np.sin(a)
                if vertical:
                    vertices.append((sign * 0.568 + c, s, height - 0.3542))
                else:
                    vertices.append((sign * height, c, sign * s))
                if i:
                    p = start + i * count + j
                    q = start + i * count + (j + 1) % count
                    faces.extend([(p - count, q - count, q), (p - count, q, p)])
        end = len(vertices) - count
        for j in range(1, count - 1):
            faces.append((start, start + j + 1, start + j))
            faces.append((end, end + j, end + j + 1))

    # The front is undriven. Its axle stops at the carrier. Rear sleeves
    # meet the inboard shaft already present on the gearbox.
    base = 0.52 if front else 0.453
    lathe(
        [
            (base, 0.018),
            (base + 0.003, 0.021),
            (base + 0.011, 0.021),
            (base + 0.011, 0.029),
            (base + 0.015, 0.034),
            (base + 0.039, 0.034),
            (base + 0.043, 0.029),
            (base + 0.043, 0.024),
            (base + 0.059, 0.024),
            (base + 0.059, 0.039),
            (base + 0.063, 0.043),
            (base + 0.073, 0.043),
            (base + 0.077, 0.031),
            (base + 0.081, 0.022),
            (base + 0.180, 0.022),
        ]
    )
    if front:
        low, high = PICKUPS[team]
        lathe(
            [
                (low - 0.038, 0.016),
                (low - 0.032, 0.024),
                (low + 0.027, 0.024),
                (low + 0.034, 0.019),
                (high - 0.034, 0.019),
                (high - 0.027, 0.024),
                (high + 0.032, 0.024),
                (high + 0.038, 0.016),
            ],
            True,
        )
    mesh = bpy.data.meshes.new("Bearing")
    mesh.from_pydata(
        (np.array(vertices) - np.array(part.location) * [1, 0, 0]).tolist(), [], faces
    )
    metal = bpy.data.materials.get("hub_carrier")
    if metal is None:
        metal = bpy.data.materials.new("hub_carrier")
        metal.diffuse_color = (0.075, 0.084, 0.092, 1.0)
        metal.metallic = 0.65
        metal.roughness = 0.36
        bsdf = metal.node_tree.nodes["Principled BSDF"].inputs
        bsdf["Base Color"].default_value = metal.diffuse_color
        bsdf["Metallic"].default_value = metal.metallic
        bsdf["Roughness"].default_value = metal.roughness
    mesh.materials.append(metal)
    sleeve = bpy.data.objects.new("Bearing", mesh)
    bpy.context.scene.collection.objects.link(sleeve)
    sleeve.location = part.location
    select(part)
    sleeve.select_set(True)
    bpy.ops.object.join()


# Wheel centres are physics data. The front GLB origin is the intersection
# of the kingpin and stub axle, on the same spin axis as the contact centre.
KINGPIN = 0.612


def clear_links(obj, team):
    """Route the outer ends of the arms inside the swept front rim."""
    points = coords(obj) + np.array(obj.location)
    x, y, z = points.T
    span = np.abs(x)
    # Taper the trailing ends of the front wing ahead of the outer lock.
    wing = (y < -1.987) & (span > 0.43)
    y[wing] -= np.interp(span[wing], [0.43, 0.60], [0, 1]) * np.interp(
        -y[wing], [2.03, 2.42], [0.102, 0]
    )
    # Both upper and lower wishbones converge on the carrier. Keep the
    # inboard roots, decals and steering rack on the chassis.
    # Blend into the long rear legs on these two wishbone designs.
    long_link = team in ("astonmartin", "cadillac")
    end = -1.105 if long_link else -1.365
    arm = (span > 0.32) & (y > -1.987) & (y < end) & (z > 0.19)
    fade = np.interp(y[arm], [-1.365, end], [1.0, 0.0]) if long_link else 1.0
    t = np.interp(span[arm], [0.32, 0.51, 0.58], [0.0, 0.51, 0.81])
    y[arm] = -1.7 + (y[arm] + 1.7) * (1 - t * fade)
    target = np.sign(x[arm]) * np.interp(
        span[arm], [0.32, 0.55, 0.60, 0.73], [0.32, 0.54, 0.579, 0.592]
    )
    x[arm] += (target - x[arm]) * fade
    # A few donors extend into the last centimetres of suspension travel.
    if team == "astonmartin":
        # The aft upper link has a long triangle spanning the lock envelope.
        rod = (span > 0.36) & (y > -1.65) & (y < -1.08) & (z > 0.38) & (z < 0.55)
        x[rod] -= (
            np.sign(x[rod])
            * np.interp(span[rod], [0.36, 0.49, 0.56], [0, 0.047, 0])
            * np.interp(y[rod], [-1.65, -1.56, -1.22, -1.08], [0.0, 1.0, 1.0, 0.0])
        )
    if team in ("haas", "williams"):
        # Relieve only the forward lower corner of the rear endplate.
        plate = (span > 0.45) & (y > 1.77) & (y < 2.17) & (z > 0.34)
        x[plate] -= (
            np.sign(x[plate])
            * np.interp(y[plate], [1.91, 2.17], [0.061, 0])
            * np.interp(z[plate], [0.63, 0.775], [1, 0])
            * np.interp(span[plate], [0.45, 0.535], [0, 1])
        )
    if team == "ferrari":
        link = (span > 0.405) & (y > 1.3) & (y < 1.72) & (z > 0.45) & (z < 0.6)
        x[link] -= np.sign(x[link]) * np.interp(span[link], [0.405, 0.55], [0, 0.034])
    set_coords(obj, points - np.array(obj.location))


def fit_carrier(part, key, team):
    """Seat the drum inside the rotating barrel, keeping the intake outside."""
    p = coords(part)
    sign = 1 if key[1] == "l" else -1
    x = p[:, 0] * sign
    lip = -0.175 if key[0] == "f" else -0.207
    barrel = np.interp(x - lip, [-0.032, -0.012, 0.006], [0.0, 0.67, 1.0])
    p[:, 1:] *= (1.0 - barrel * 0.081)[:, None]
    # Limit the outer extent of the brake cover before the spokes sweep
    # past it. The centre bore of the disc seats on the hub.
    clearance = -0.04 if team == "astonmartin" else 0.004
    p[:, 0] = sign * np.interp(
        x,
        [-0.5, lip - 0.02, lip, 0.0, 0.14],
        [-0.5, lip - 0.02, lip, clearance - 0.045, clearance],
    )
    if team == "redbull" and key == "fr":
        # The painted top of the right duct overhangs the inboard rim.
        ids = material_ids(part, lambda m: m == "redbull_paint")
        panel = np.unique(
            [
                i
                for f in part.data.polygons
                if f.material_index in ids
                for i in f.vertices
            ]
        )
        if panel.size:
            p[panel, 0] += 0.030
    set_coords(part, p)


def locate_wheels(team, meta):
    clear_links(bpy.data.objects["body"], team)
    clear_links(bpy.data.objects["front_flap"], team)
    fit_lower_body(bpy.data.objects["body"])
    tint_lenses(bpy.data.objects["body"], team)
    for key in CORNERS:
        wheel = bpy.data.objects["wheel_" + key]
        upright = bpy.data.objects["upright_" + key]
        dress_tread(wheel)
        fit_carrier(upright, key, team)
        carrier(upright, key, team)
        if key.startswith("f"):
            hub = np.array(wheel.location)
            hub[0] = np.copysign(KINGPIN, hub[0])
            for part in (wheel, upright):
                pivot(part, hub)
            meta["wheels"][key]["steering_pivot"] = [
                round(float(hub[0]), 5),
                0.3542,
                1.7,
            ]


def fit_car(team, meta, rotations):
    body = bpy.data.objects["body"]
    recover_rims(body)
    # Split before altering the proportions, in the donor's coordinates.
    front_flap(body, team)
    steering = split_steering(body, team)
    wheels = {}
    for key in CORNERS:
        wheel = bpy.data.objects["wheel_" + key]
        recover_hardware(wheel, body, team, key)
        rotor = material_ids(wheel, rotating)
        if team == "mercedes":
            # Four short valve stems are part of the spinning rims.
            rotor |= material_ids(wheel, lambda m: m == "mercedes_detail")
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
        # Decimation removes sidewall samples, so fit once at full resolution.
        if key not in rotations:
            rotations[key] = spindle_rotation(tread)
        tread = straighten_axle(tread, (wheel, upright), rotations[key])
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
    if team == "mercedes":
        # The static donor's steering column runs through the front of
        # the LCD. Shorten both concentric tubes to the back of the hub.
        points = coords(body) + np.array(body.location)
        generic = material_ids(body, lambda name: name == "generics")
        ids = np.unique(
            [
                i
                for p in body.data.polygons
                if p.material_index in generic
                for i in p.vertices
            ]
        )
        x, y, z = points[ids].T
        shaft = ids[(np.hypot(x, z - 0.633) < 0.014) & (y > -0.725) & (y < -0.60)]
        if not shaft.size:
            raise ValueError("Mercedes column missing")
        points[shaft, 1] = -0.725 + (points[shaft, 1] + 0.725) * 0.13
        set_coords(body, points - np.array(body.location))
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
    rear_flap(body, team)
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


def driver(directory, file, steering, team):
    with bpy.data.libraries.load(str(directory / (file + "_driver.blend"))) as (
        _,
        target,
    ):
        target.objects = ["driver", "helmet"]
    _, height, depth, radius, _ = WHEELS[team]
    hub = np.array(steering.location)
    # Centre the helmet shell and move the collar with it. The deeper
    # headrests on Haas and Williams require a more forward seating position.
    forward = {"haas": 0.096, "williams": 0.096, "ferrari": 0.032}.get(team, 0.012)
    for obj in target.objects:
        bpy.context.scene.collection.objects.link(obj)
        if obj.name != "driver":
            obj.scale = (1.105,) * 3
            obj.location = (-0.00442, 0.241 * 0.105 - forward, 0.777 - 0.766 * 1.105)
            select(obj)
            bpy.ops.object.transform_apply(location=True, rotation=False, scale=True)
            for material in obj.data.materials:
                if material.name.startswith("source_PP."):
                    visor = material.node_tree.nodes.get("Principled BSDF").inputs
                    visor["Base Color"].default_value = (0.032, 0.061, 0.095, 1)
                    visor["Metallic"].default_value = 0.74
                    visor["Roughness"].default_value = 0.16
            if obj.data.shape_keys:
                for block in obj.data.shape_keys.key_blocks:
                    block.value = 0
            continue
        rest = coords(obj)
        # The GEN22 rubber grip centre is at (+/-124, -784, 594) mm.
        shift = np.zeros_like(rest)
        shift[:, 0] = np.sign(rest[:, 0]) * (radius - 124) / 1000
        shift[:, 1] = (784 - depth) / 1000
        shift[:, 2] = (height - 594) / 1000
        arm = np.clip((rest[:, 2] - 0.39) / 0.11, 0, 1)
        reach = arm * np.clip((-rest[:, 1] - 0.34) / 0.36, 0, 1)
        fit = rest + shift * reach[:, None]
        collar = np.interp(rest[:, 2], [0.38, 0.64], [0, 1]) * np.interp(
            -rest[:, 1], [0.29, 0.52], [1, 0]
        )
        fit[:, 1] -= collar * forward
        fit[:, 2] += collar * 0.011
        keys = obj.data.shape_keys
        if not keys:
            # The lightweight opponent driver has no baked IK. Give it
            # the two grip targets and distribute the twist up the sleeve.
            obj.shape_key_add(name="Basis", from_mix=False)
            keys = obj.data.shape_keys
        if keys:
            # Retain IK at the elbow, blend into exact rigid motion at the wrist.
            start = 0.56 if file == "car" else 0.39
            grip = arm * np.clip((-rest[:, 1] - start) / (0.71 - start), 0, 1)
            grip = (grip * grip * (3 - 2 * grip))[:, None]
            for block in list(keys.key_blocks)[1:]:
                if not block.name.startswith("steer_"):
                    obj.shape_key_remove(block)
                    continue
                posed = np.empty_like(rest)
                block.data.foreach_get("co", posed.ravel())
                block.data.foreach_set(
                    "co", (fit + (posed - rest) * (1 - grip)).ravel()
                )
                block.value = 0
            keys.key_blocks[0].data.foreach_set("co", fit.ravel())
            for sign, name in [(1, "grip_left"), (-1, "grip_right")]:
                rotated = fit.copy()
                rotated[:, 0] = hub[0] - sign * (fit[:, 2] - hub[2])
                rotated[:, 2] = hub[2] + sign * (fit[:, 0] - hub[0])
                key = obj.shape_key_add(name=name, from_mix=False)
                key.slider_min = -1
                key.slider_max = 2
                key.value = 0
                key.data.foreach_set("co", (fit + (rotated - fit) * grip).ravel())
        set_coords(obj, fit)


def suspension():
    """Find complete carbon links, including islands split at UV seams."""
    body = bpy.data.objects["body"]
    points = coords(body) + np.array(body.location)
    materials = material_ids(body, lambda name: "carbon" in name or "decal" in name)
    # Group triangles by coincident vertices without welding the actual mesh.
    faces = [f for f in body.data.polygons if f.material_index in materials]
    vertices = np.array([f.vertices[:] for f in faces])
    _, ids = np.unique(points.round(5), axis=0, return_inverse=True)
    corners = ids.ravel()[vertices]
    parent = np.arange(len(points))
    while True:
        roots = parent[corners]
        if (roots == roots[:, :1]).all():
            break
        np.minimum.at(parent, roots, roots.min(axis=1)[:, None])
        parent = parent[parent]
    groups = {}
    for face, root in zip(faces, roots[:, 0]):
        groups.setdefault(root, []).append(face.index)
    selected = []
    for group in groups.values():
        xyz = points[[i for j in group for i in body.data.polygons[j].vertices]]
        x, y, z = np.abs(xyz).T
        # A low rear leg on Haas and Williams runs forward of the diffuser.
        low_rear = xyz[:, 1].min() > 1.1 and y.max() < 1.6 and x.max() > 0.48
        if (
            z.min() > (0.125 if low_rear else 0.18)
            and z.max() < 0.72
            and y.min() > 0.85
            and y.max() < 2.1
            and x.max() < 0.65
            and x.max() > 0.39
            and x.min() < 0.38
            and np.ptp(x) > 0.08
        ):
            selected.extend(group)
    links = separate(body, selected, "suspension")
    links.shape_key_add(name="Basis")
    neutral = coords(links)
    x, y, _ = (neutral + np.array(links.location)).T
    for key in CORNERS:
        front = key[0] == "f"
        side = x if key[1] == "l" else -x
        # A 100 mm shape gives the game signed travel in decimetres.
        span = (0.20, 0.55) if front else (0.18, 0.48)
        weight = np.interp(side, span, [0.0, 1.0]) * ((y < 0) == front)
        if weight.max() < 1:
            raise ValueError(f"Missing suspension pickup at {key}")
        target = links.shape_key_add(name="travel_" + key, from_mix=False)
        target.slider_min = -1
        displaced = neutral.copy()
        displaced[:, 2] += 0.1 * weight
        target.data.foreach_set("co", displaced.ravel())


def controls(front_angle, rear_angle):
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

    travel = bpy.data.objects["suspension"].data.shape_keys.key_blocks
    for key in CORNERS:
        bind(travel["travel_" + key], "value", -1, "travel", "travel*10")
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
                    f"atan2(sin(steer),cos(steer)-({np.copysign(0.775, part.location.x)}/3.4)*sin(steer))",
                )
    bind(bpy.data.objects["steering_wheel"], "rotation_euler", 1, "steer", "steer*6")
    for name, angle in [("drs_flap", rear_angle), ("front_flap", front_angle)]:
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
    for name, sign in [("grip_left", 1), ("grip_right", -1)]:
        bind(
            keys[name],
            "value",
            -1,
            "steer",
            f"(1-cos(6*steer)-({sign})*sin(6*steer))/2",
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
        spec = meta["wheels"][key]
        centre = spec.get("steering_pivot", spec["centre"])
        for name in (wheel, upright):
            if not np.allclose(nodes[name]["translation"], centre, atol=1e-5):
                raise ValueError(f"{path}: misplaced {name}")
        rotor = materials(wheel)
        if not all(rotating(m) or m == "mercedes_detail" for m in rotor) or not any(
            "wheel" in m for m in rotor
        ):
            raise ValueError(f"{path}: check rim and tyre on {wheel}: {rotor}")
        if not materials(upright) or any(map(rotating, materials(upright))):
            raise ValueError(f"{path}: check brake assembly on {upright}")
    links = doc["meshes"][nodes["suspension"]["mesh"]]
    if links["extras"]["targetNames"] != ["travel_" + key for key in CORNERS]:
        raise ValueError(f"{path}: unexpected suspension targets")
    driver_mesh = doc["meshes"][nodes["driver"]["mesh"]]
    targets = driver_mesh["extras"]["targetNames"]
    if targets[-2:] != ["grip_left", "grip_right"] or len(targets) != (
        6 if path.name == "car.glb" else 2
    ):
        raise ValueError(f"{path}: unexpected steering targets {targets}")
    if any(driver_mesh["weights"]):
        raise ValueError(f"{path}: driver must start in the neutral pose")


def build(source, out, library):
    rotations = {}
    out.mkdir(parents=True, exist_ok=True)
    for file in ["car", "car_lod1"]:
        bpy.ops.wm.read_factory_settings(use_empty=True)
        bpy.ops.import_scene.gltf(filepath=str(source / (file + ".glb")))
        before = sum(len(o.data.polygons) for o in bpy.context.scene.objects)
        data = json.loads((source / "car.json").read_text())
        steering = fit_car(source.name, data, rotations)
        after = sum(len(o.data.polygons) for o in bpy.context.scene.objects)
        if before != after:
            raise ValueError(f"Face count changed from {before} to {after}")
        if file == "car":
            meta = data
        elif source.name == "ferrari":
            # The decimated front sidewalls have a flat spot. Reuse the
            # concentric rotors, keeping the low-detail chassis and uprights.
            with bpy.data.libraries.load(str(library / "ferrari.blend")) as (_, full):
                full.objects = ["wheel_fl", "wheel_fr"]
            for key, donor in zip(("wheel_fl", "wheel_fr"), full.objects):
                # The donor has its inboard pivot already. Put its mesh in
                # hub coordinates before applying the paired wheel transforms.
                wheel = bpy.context.scene.objects[key]
                wheel.data = donor.data
                set_coords(
                    wheel, coords(wheel) + [donor.location.x - wheel.location.x, 0, 0]
                )
                bpy.data.objects.remove(donor)
        locate_wheels(source.name, data)
        suspension()
        driver(library, file, steering, source.name)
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
            travel = json.loads((Path(__file__).resolve().parents[2] / "game/src/wing_travel.json").read_text())
            front, rear = -np.radians(travel[source.name])
            meta["drs"]["open_angle"] = float(rear)
            controls(front, rear)
            bpy.ops.file.pack_all()
            bpy.ops.wm.save_as_mainfile(
                filepath=str(library / (source.name + ".blend")), compress=True
            )
    meta["rigid_grips"] = True
    meta["driver_poses"] = [-2.16, -1.08, 1.08, 2.16]
    # These two tubs have a headrest protruding 82 mm past the shared eye.
    eye_z = 0.42 if source.name in {"haas", "williams"} else 0.32
    meta["cockpit_eye"] = [0.0, 0.78, eye_z]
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

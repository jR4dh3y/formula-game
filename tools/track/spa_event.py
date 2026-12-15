"""Fit race-day architecture and linked crowd sections to the Spa source mesh.

Blender coordinates in metres. Each local section faces -Y with Z up.
"""

import math
import random
from functools import lru_cache

import bpy
from mathutils import Vector

UP = Vector((0, 0, 1))
rng = random.Random(2539)


@lru_cache(None)
def rgb(code):
    return tuple((int(code[i : i + 2], 16) / 255) ** 2.2 for i in (0, 2, 4))


@lru_cache(None)
def paint(name):
    mat = bpy.data.materials.new(name)
    tree = mat.node_tree
    bsdf = tree.nodes.get("Principled BSDF")
    bsdf.inputs["Roughness"].default_value = 0.72
    colors = tree.nodes.new("ShaderNodeVertexColor")
    colors.layer_name = "Tint"
    tree.links.new(colors.outputs["Color"], bsdf.inputs["Base Color"])
    if name == "paddock_glass":
        bsdf.inputs["Roughness"].default_value = 0.19
        bsdf.inputs["Metallic"].default_value = 0.54
    if name == "strip_lights":
        bsdf.inputs["Emission Color"].default_value = (1.0, 0.89, 0.67, 1.0)
        bsdf.inputs["Emission Strength"].default_value = 3.0
    return mat


class Batch:
    """Material batches are shared across grandstands and garage bays."""

    def __init__(self):
        self.vertices = []
        self.colors = []
        self.faces = []

    def add(self, points, faces, color):
        start = len(self.vertices)
        self.vertices.extend(points)
        self.colors.extend([(*rgb(color), 1.0)] * len(points))
        self.faces.extend(tuple(start + i for i in face) for face in faces)

    def box(self, center, size, color):
        x, y, z = center
        a, b, c = (d / 2 for d in size)
        self.add(
            [
                (x + u * a, y + v * b, z + w * c)
                for w in (-1, 1)
                for u, v in ((-1, -1), (1, -1), (1, 1), (-1, 1))
            ],
            [
                (0, 3, 2, 1),
                (4, 5, 6, 7),
                (0, 1, 5, 4),
                (1, 2, 6, 5),
                (2, 3, 7, 6),
                (3, 0, 4, 7),
            ],
            color,
        )

    def rod(self, start, end, r, color, n=4, top=None):
        a, b = Vector(start), Vector(end)
        axis = (b - a).normalized()
        side = axis.orthogonal().normalized()
        cross = axis.cross(side)
        ring = [
            math.cos(i * math.tau / n) * side + math.sin(i * math.tau / n) * cross
            for i in range(n)
        ]
        faces = [(i, (i + 1) % n, (i + 1) % n + n, i + n) for i in range(n)]
        faces.extend((tuple(reversed(range(n))), tuple(range(n, 2 * n))))
        self.add(
            [a + r * v for v in ring] + [b + (top or r) * v for v in ring], faces, color
        )

    def mesh(self, name, material):
        mesh = bpy.data.meshes.new(name)
        mesh.from_pydata(self.vertices, [], self.faces)
        mesh.materials.append(paint(material))
        layer = mesh.color_attributes.new(
            name="Tint", type="BYTE_COLOR", domain="POINT"
        )
        layer.data.foreach_set("color", [v for c in self.colors for v in c])
        mesh.update()
        return mesh


def put(mesh, origin, angle=0, scale=(1, 1, 1)):
    obj = bpy.data.objects.new(mesh.name, mesh)
    obj.location = origin
    obj.rotation_euler.z = angle
    obj.scale = scale
    bpy.context.collection.objects.link(obj)
    return obj


STEEL = "485464"
ALLOY = "c2c8cd"
DARK = "202632"
WHITE = "eee9de"
RED = "dd2124"
JERSEYS = [
    RED,
    "f7411c",
    "ff8008",
    "ee161e",
    "fc8e13",
    "f6cc21",
    "1d3151",
    "136ac7",
    "056451",
    "161d30",
    "303541",
    WHITE,
    "c6cbd0",
    "52b2cb",
    "7c283e",
]
SKIN = ["edb687", "d8976e", "b7805c", "efc3ac", "935743", "64392b"]


def person(batch, x, standing, shirt, raised, marshal=False):
    skin = rng.choice(SKIN)
    trousers = shirt if marshal else rng.choice([DARK, "304061", "48597c", "756353"])
    hip = 0.87 if standing else 0.48
    head = hip + rng.uniform(0.59, 0.75)
    shoulder = head - 0.14
    lean = rng.uniform(-0.13, 0.04)
    batch.rod((x, 0, hip - 0.05), (x, lean, shoulder), 0.16, shirt, 6, 0.22)
    batch.rod((x, lean, shoulder), (x, lean, head), 0.20, shirt, 6, 0.086)
    batch.rod((x, lean, head - 0.02), (x, lean - 0.02, head + 0.20), 0.123, skin, 6)
    cap = marshal or rng.random() < 0.59
    batch.rod(
        (x, lean - 0.01, head + 0.13),
        (x, lean, head + 0.25),
        0.137,
        shirt if cap else rng.choice(["473023", "231b1a", "b69360"]),
        6,
        0.095,
    )
    if cap:
        batch.box((x, lean - 0.128, head + 0.153), (0.22, 0.17, 0.029), shirt)
    for sign in (-1, 1):
        foot = x + sign * 0.107
        knee = (foot, -0.04 if standing else -0.32, 0.46)
        batch.rod((foot, 0, hip), knee, 0.102, trousers)
        batch.rod(
            knee, (foot, -0.27 if not standing else 0, 0.015), 0.093, trousers, 4, 0.072
        )
        arm = x + sign * 0.193
        waving = raised and (sign == 1 or rng.random() < 0.64)
        elbow = (
            arm + sign * 0.085,
            lean - 0.09,
            shoulder + (0.235 if waving else -0.255),
        )
        hand = (arm + sign * 0.06, lean - 0.21, shoulder + (0.55 if waving else -0.34))
        batch.rod((arm, lean, shoulder), elbow, 0.102, shirt, 5, 0.072)
        batch.rod(elbow, hand, 0.068, skin, 5, 0.048)
    if marshal:
        batch.box((x, lean - 0.16, shoulder - 0.12), (0.32, 0.06, 0.063), WHITE)


@lru_cache(None)
def fans(kind, variant):
    distant = Batch()
    batch = Batch()
    standing = kind != "seat"
    count = 2 if kind == "marshal" else 10
    for i in range(count):
        x = (i - (count - 1) / 2) * 0.63
        if kind == "seat":
            batch.box((x, 0, 0.32), (0.47, 0.41, 0.095), "274871")
            batch.box((x, 0.19, 0.52), (0.47, 0.094, 0.45), "35527c")
            if rng.random() < 0.08:
                continue
        marshal = kind == "marshal"
        shirt = (
            "fd6511"
            if marshal
            else (JERSEYS[variant % 8] if rng.random() < 0.32 else rng.choice(JERSEYS))
        )
        if not standing:
            # Same shirt and seat at both distances. A closed volume keeps
            # side-on views populated, even before the detailed fans fade in.
            distant.box((x, 0, 0.71), (0.46, 0.32, 0.68), shirt)
            distant.box((x, -0.06, 1.22), (0.23, 0.23, 0.31), "bc8766")
        person(
            batch,
            x + rng.uniform(-0.04, 0.04),
            standing,
            shirt,
            not marshal and rng.random() < 0.27,
            marshal,
        )
    moving = variant < 5 and kind != "marshal"
    material = "race_crowd" if standing else "fans_static"
    if moving:
        material = "fans_" + kind
    mesh = batch.mesh(f"fans_{kind}_{variant}", material)
    for poly in mesh.polygons:
        poly.use_smooth = True
    if not standing:
        return mesh, distant.mesh(f"terrace_far_{variant}", "fans_far")
    return (mesh,)


def place_fans(kind, variant, origin, angle):
    for mesh in fans(kind, variant):
        put(mesh, origin, angle)


FLAGS = [
    ("14151a", "ffcd19", "ec2337"),
    ("147945", WHITE, "e33134"),
    ("15388d", WHITE, "e42637"),
    ("df2539", WHITE, "183e9e"),
    ("161820", "df2127", "ffbf01"),
    ("ff6205", "ff8a0a", "ff6205"),
]


@lru_cache(None)
def flag(variant):
    batch = Batch()
    for i in range(18):
        for j in range(6):
            stripe = i // 6 if variant < 3 else 2 - j // 2
            x = i * 0.14
            z = j * 0.255
            batch.add(
                [
                    (x, 0, z),
                    (x + 0.14, 0, z),
                    (x + 0.14, 0, z + 0.255),
                    (x, 0, z + 0.255),
                ],
                [(0, 1, 2, 3)],
                FLAGS[variant][stripe],
            )
    return batch.mesh("supporter_flag_" + str(variant), "race_flag")


def rails(batch, wide, y, z):
    for h in (0.49, 1.02):
        batch.box((0, y, z + h), (wide, 0.056, 0.056), ALLOY)
    count = math.ceil(wide / 2.6)
    for i in range(count + 1):
        batch.box((wide * (i / count - 0.5), y, z + 0.51), (0.055, 0.055, 1.02), STEEL)


def stand(a, b, back, number):
    width = (b - a).length
    origin = (a + b) * 0.5
    rise = back.z
    back.z = 0
    depth = back.length
    back.normalize()
    across = back.cross(UP)
    angle = math.atan2(across.y, across.x)
    rows = round(depth / 0.81)
    run = depth / rows
    step = rise / rows
    blocks = int(width / 6.8)
    spacing = width / blocks
    frame = Batch()
    for j in range(rows):
        y = (j + 0.5) * run
        z = (j + 1) * step
        frame.box((0, y, z - step / 2), (width, run, step), "747c85")
        for section in range(blocks):
            x = (section + 0.5) * spacing - width / 2
            seat = origin + back * y + UP * z + across * x
            place_fans("seat", rng.randrange(16), seat, angle)
            if section:
                aisle = x - spacing / 2
                frame.box(
                    (aisle, y - run * 0.41, z + 0.009),
                    (spacing - 6.23, 0.105, 0.018),
                    "f4c14b",
                )
    rails(frame, width, -0.18, 0)
    # Socketed poles along the front rail clear of the roof.
    for k in range(1, blocks, 2):
        x = (k - blocks / 2) * spacing
        frame.rod((x, -0.50, -0.21), (x, -0.50, 4.25), 0.046, ALLOY, 6)
        put(
            flag((k + number) % len(FLAGS)),
            origin + across * x - back * 0.50 + UP * 2.65,
            angle,
        )
    for side in (-1, 1):
        x = (width / 2 - 0.1) * side
        frame.rod((x, 0, 1.15), (x, depth, rise + 1.15), 0.047, ALLOY)
        for j in range(0, rows, 2):
            frame.box((x, j * run, j * step + 0.57), (0.065, 0.065, 1.16), STEEL)
    if depth > 14:
        # Covered seating uses a cantilever roof. Expose the truss chords,
        # the supporting braces and the lamps under the leading edge.
        lights = Batch()
        frame.box((0, 1.49, 10.65), (width, 3.25, 0.18), STEEL)
        frame.box((0, -0.16, 10.43), (width, 0.29, 0.63), RED)
        frame.box((0, -0.31, 10.70), (width, 0.075, 0.092), WHITE)
        for i in range(blocks):
            x = spacing * (i + 0.5) - width / 2
            frame.rod((x, 0, 10.43), (x, depth - 2, 8.97), 0.121, STEEL)
            frame.rod((x, 0, 9.81), (x, depth - 2, 8.69), 0.088, ALLOY)
            for k in range(9):
                y = k * 1.3
                frame.rod(
                    (x, y, 9.81 - y * 0.086),
                    (x, y + 1.25, 10.30 - y * 0.11),
                    0.057,
                    ALLOY,
                )
            lights.box((x, 0.44, 9.72), (2.8, 0.32, 0.094), WHITE)
        put(lights.mesh("canopy_lamps", "strip_lights"), origin, angle)
    put(frame.mesh(f"terrace_{number}", "terrace"), origin, angle)


def populate(index):
    stands = 0
    for obj in list(bpy.context.scene.objects):
        name = obj.name.split("@")[0]
        if name in ("hk-people_arbor", "treeUGLIES01_n"):
            bpy.data.objects.remove(obj, do_unlink=True)
            continue
        if name not in (
            "new-stairs2",
            "spectator",
            "people5_n",
            "people_n",
            "marshalls",
        ):
            continue
        mesh = obj.data
        seating = name in ("new-stairs2", "spectator")
        for face in mesh.polygons:
            points = sorted(
                (obj.matrix_world @ mesh.vertices[i].co for i in face.vertices),
                key=lambda p: p.z,
            )
            a, b, c = points
            if seating:
                if c.z - a.z < 4 or b.z - a.z > 0.1:
                    continue
                back = c - min((a, b), key=lambda v: (c - v).length)
                stand(a, b, back, stands)
                stands += 1
            else:
                if c.z - b.z < 0.9:
                    continue
                origin = (a + b) * 0.5
                line = b - a
                line.z = 0
                nearest = index.find((origin.x, origin.y, 0))[0]
                if line.cross(UP).dot(nearest - origin) < 0:
                    line.negate()
                kind = "marshal" if name == "marshalls" else "bank"
                place_fans(
                    kind,
                    rng.randrange(3 if kind == "marshal" else 12),
                    origin,
                    math.atan2(line.y, line.x),
                )
        if not seating:
            bpy.data.objects.remove(obj, do_unlink=True)
    print("GRANDSTANDS", stands, flush=True)
    assert stands == 48, "Unexpected Spa seating geometry"
    pit_complex()
    finish_bridge()


def garage_sign(shell, number, x):
    shell.box((x, -0.63, 4.15), (1.0, 0.08, 0.60), DARK)
    strokes = (
        "abcdef",
        "bc",
        "abdeg",
        "abcdg",
        "bcfg",
        "acdfg",
        "acdefg",
        "abc",
        "abcdefg",
        "abcdfg",
    )
    for digit, dx in zip(f"{number:02d}", (-0.156, 0.156)):
        for line in strokes[int(digit)]:
            if line in "agd":
                y = 0.19 * (1 - "agd".index(line))
                shell.box((x + dx, -0.68, 4.15 + y), (0.204, 0.022, 0.041), WHITE)
            else:
                side = 0.094 if line in "bc" else -0.094
                y = 0.093 if line in "bf" else -0.093
                shell.box((x + dx + side, -0.68, 4.15 + y), (0.041, 0.022, 0.17), WHITE)


def pit_complex():
    # Front eaves and slab endpoints measured from the two original buildings.
    # The historic pit faces the other way on the downhill run to Eau Rouge.
    for a, b, count, modern in (
        (Vector((2052.25, 301.0, 54.26)), Vector((1749.6, 301.0, 48.10)), 40, True),
        (Vector((1598.4, 111.4, 24.83)), Vector((1865.9, 159.55, 38.21)), 36, False),
    ):
        length = (b - a).xy.length
        width = length / count
        angle = math.atan2(b.y - a.y, b.x - a.x)
        slope = (b.z - a.z) / length
        for bay in range(count):
            center = a.lerp(b, (bay + 0.5) / count)
            team = JERSEYS[(bay // 3) % len(JERSEYS)]
            shell, glass, lamps = Batch(), Batch(), Batch()
            # Shutter, lintel, garage trim and roller door ribs.
            shell.box((0, -0.13, 2.25), (width, 0.22, 5.2), DARK)
            shell.box(
                (0, -0.265, 1.97),
                (width - 0.42, 0.09, 4.14),
                "485567" if bay % 4 == 0 else "171e2a",
            )
            shell.box((width / 2 - 0.12, -0.40, 2.18), (0.31, 0.51, 4.78), ALLOY)
            shell.box((0, -0.40, 4.14), (width, 0.40, 0.51), team)
            garage_sign(shell, bay + 1, width / 2 - 0.70)
            for j in range(1, 7):
                shell.box((0, -0.33, j * 0.54), (width - 0.58, 0.044, 0.054), STEEL)
            if bay % 4:
                for k in range(4):
                    lamps.box(
                        ((k - 1.5) * 1.46, -0.36, 3.41), (1.13, 0.12, 0.10), WHITE
                    )
                    shell.box(((k - 1.5) * 1.46, -0.55, 1.16), (1.12, 0.48, 1.88), DARK)
                    shell.box(
                        ((k - 1.5) * 1.46, -0.80, 1.74), (1.08, 0.042, 0.14), team
                    )
            # The shaded balcony has a deep reveal, individual panes, mullions
            # and a second skin of steel handrails.
            floor = 5.65 if modern else 5.08
            h = 4.45 if modern else 5.56
            shell.box((0, -1.18, floor - 0.49), (width, 2.62, 0.94), "343e4b")
            shell.box((0, -2.51, floor - 0.65), (width, 0.11, 0.16), RED)
            shell.box((0, -2.51, floor - 0.30), (width, 0.14, 0.11), WHITE)
            rails(shell, width, -2.32, floor)
            for j in range(5):
                x = (j - 2) * width / 5
                glass.box(
                    (x, -0.32, floor + h / 2),
                    (width / 5 - 0.045, 0.14, h),
                    rng.choice(["425a6c", "304555", "4c6270", "273c51"]),
                )
                shell.box(
                    (x - width / 10, -0.45, floor + h / 2), (0.085, 0.23, h), ALLOY
                )
            shell.box((0, -0.52, floor + h * 0.76), (width, 0.21, 0.097), ALLOY)
            for j in (-1, 1):
                x = j * width * 0.25
                shell.box((x, -1.67, floor + h - 0.14), (0.12, 3.12, 0.24), STEEL)
                lamps.box((x, -1.61, floor + h - 0.28), (0.13, 2.28, 0.062), WHITE)
            top = floor + h
            shell.box((0, -1.62, top + 0.19), (width, 3.69, 0.45), DARK)
            shell.box(
                (0, -3.24, top + 0.82),
                (width, 0.56, 1.22),
                RED if (bay // 5) % 2 else WHITE,
            )
            shell.box((0, -3.47, top + 1.51), (width, 0.32, 0.14), ALLOY)
            shell.box((0, -2.23, top + 1.61), (width, 2.87, 0.15), ALLOY)
            for k in range(3):
                shell.box((0, -1.73, top + 1.88 + k * 0.27), (width, 0.11, 0.12), STEEL)
            if bay % 2 == 0:
                shell.rod(
                    (width / 2 - 0.18, -2.31, floor),
                    (width / 2 - 0.18, -2.31, top),
                    0.125,
                    ALLOY,
                    8,
                )
            if bay % 3 != 0:
                across = Vector((math.cos(angle), math.sin(angle), 0))
                place_fans(
                    "bank",
                    rng.randrange(12),
                    center + across.cross(UP) * 1.53 + UP * floor,
                    angle,
                )
            if bay % 3 == 0:
                shell.rod(
                    (0, -2.95, top + 1.6), (0, -2.95, top + 5.53), 0.047, ALLOY, 6
                )
                put(
                    flag((bay // 3) % 6),
                    center
                    + Vector(
                        (math.sin(angle) * 2.95, -math.cos(angle) * 2.95, top + 3.97)
                    ),
                    angle,
                )
            for batch, mat in [
                (shell, "pit_structure"),
                (glass, "paddock_glass"),
                (lamps, "strip_lights"),
            ]:
                mesh = batch.mesh("bay", mat)
                for vertex in mesh.vertices:
                    vertex.co.z += slope * vertex.co.x
                put(mesh, center, angle)


def finish_bridge():
    # Local X runs across the road from the stands to the pit building.
    base = Vector((1901.35, 317.69, 57.29))
    angle = -math.pi / 2
    frame = Batch()
    frame.box((0, -0.09, 1), (32.3, 0.17, 2.05), "151e2b")
    for z in (0.06, 1.94):
        frame.box((0, -0.20, z), (32.3, 0.12, 0.09), ALLOY)
    for end in (-1, 1):
        for i, color in enumerate(FLAGS[0]):
            frame.box((end * 13.0 + i - 1, -0.194, 1.0), (1.0, 0.04, 1.68), color)
        for x in (2.2, 6.9, 11.3, 15.5):
            frame.box((x * end, -0.21, 2.22), (0.06, 0.07, 0.54), STEEL)
    frame.box((0, -0.21, 2.49), (31.0, 0.07, 0.079), STEEL)
    frame.box((0, -0.24, -0.52), (4.95, 0.56, 1.16), DARK)
    for i in range(5):
        lamps = Batch()
        x = (i - 2) * 0.95
        for z in (-0.25, -0.79):
            frame.rod((x, -0.52, z), (x, -0.67, z), 0.268, "080c11", 16)
            lamps.rod((x, -0.68, z), (x, -0.72, z), 0.211, "ffffff", 16)
        put(lamps.mesh(f"start_pair_{i}", f"start_pair_{i}"), base, angle)
    put(frame.mesh("gantry", "pit_structure"), base, angle)
    lettering = bpy.data.curves.new("circuit_name", "FONT")
    lettering.body = "S P A   -   F R A N C O R C H A M P S"
    lettering.align_x = "CENTER"
    lettering.align_y = "CENTER"
    lettering.size = 1.29
    lettering.extrude = 0.016
    lettering.resolution_u = 3
    title = put(lettering, base + Vector((-0.224, 0, 1)), angle)
    title.rotation_euler.x = math.pi / 2
    lettering_material = bpy.data.materials.new("gantry_lettering")
    lettering_material.diffuse_color = (1.0, 1.0, 1.0, 1.0)
    lettering_material.node_tree.nodes.get("Principled BSDF").inputs[
        "Emission Color"
    ].default_value = (1.0, 1.0, 1.0, 1.0)
    lettering_material.node_tree.nodes.get("Principled BSDF").inputs[
        "Emission Strength"
    ].default_value = 0.5
    title.data.materials.append(lettering_material)
    bpy.context.view_layer.objects.active = title
    title.select_set(True)
    bpy.ops.object.convert(target="MESH")
    title.select_set(False)

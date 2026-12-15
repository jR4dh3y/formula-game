"""Place linked Poly Haven meshes on Spa's original terrain in Blender."""

import json
import math
import random
import sys
from collections import Counter
from pathlib import Path

import bpy
import numpy as np
from mathutils import Quaternion, Vector
from mathutils.bvhtree import BVHTree
from mathutils.kdtree import KDTree

rng = random.Random(7011)
up = Vector((0, 0, 1))
stats = Counter()


def direction(theta):
    return Vector((math.cos(theta), math.sin(theta), 0))


def material(name):
    mat = bpy.data.materials.new(name)
    bsdf = mat.node_tree.nodes.get("Principled BSDF")
    bsdf.inputs["Roughness"].default_value = 0.91
    tint = mat.node_tree.nodes.new("ShaderNodeVertexColor")
    tint.layer_name = "Diffuse"
    mat.node_tree.links.new(tint.outputs["Color"], bsdf.inputs["Base Color"])
    return mat


def make_mesh(name, vertices, faces, colors, mat, wood=None, count=0):
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(vertices.tolist(), [], faces.tolist())
    mesh.materials.append(mat)
    if count:
        mesh.materials.append(wood)
        mesh.polygons.foreach_set(
            "material_index", (np.arange(len(faces)) < count).astype("i")
        )
    mesh.polygons.foreach_set("use_smooth", np.ones(len(faces), dtype=bool))
    mesh.validate()
    mesh.update()
    attr = mesh.color_attributes.new(name="Diffuse", type="BYTE_COLOR", domain="POINT")
    rgba = np.ones((len(vertices), 4), dtype="f")
    rgba[:, :3] = colors
    if count:
        # Darken the interior and lower branches under the sunlit crown.
        crown = np.unique(faces[count:])
        rgba[crown, :3] *= 0.78 + 1.25 * np.clip(vertices[crown, 2:3], 0, 1)
    attr.data.foreach_set("color", rgba.ravel())
    if count:
        # Bias the surface normals towards incoming skylight in the crown.
        normals = np.empty(len(vertices) * 3, dtype="f")
        mesh.vertices.foreach_get("normal", normals)
        normals = normals.reshape(-1, 3)
        normals[np.unique(faces[count:]), 2] += 0.64
        normals /= np.maximum(np.linalg.norm(normals, axis=1)[:, None], 1e-7)
        mesh.normals_split_custom_set_from_vertices(normals)
    return mesh


def foothills(route):
    """Distant visual relief outside the circuit. No changes to collision."""
    points = np.array(route)[:, :2]
    center = (points.min(axis=0) + points.max(axis=0)) / 2
    edge = np.linalg.norm(points - center, axis=1).max()
    # Sample one continuous surface across the valley. Independent jagged
    # profiles on widely separated rings made long, dark radial triangles.
    noise = np.random.default_rng(1925)
    n = 768
    angle = np.arange(n) * (math.tau / n)
    vertices, colors, faces = [], [], []
    for row, distance in enumerate(np.arange(100, 1701, 32)):
        radius = edge + distance
        height = (
            42
            + 27 * np.sin(5 * angle + distance / 285)
            + 12 * np.sin(13 * angle - distance / 162)
            + 6 * np.sin(32 * angle + distance / 91)
            + 2 * np.sin(73 * angle - distance / 54)
            + 78 * np.exp(-(((distance - 650) / 235) ** 2))
            + 148 * np.exp(-(((distance - 1410) / 290) ** 2))
            - 230 * np.exp(-(((distance - 100) / 187) ** 2))
        )
        tint = (
            np.array([0.026, 0.068, 0.049])
            + np.array([0.024, 0.019, 0.046]) * distance / 1700
        )
        vertices.append(
            np.column_stack(
                (
                    center[0] + radius * np.cos(angle),
                    center[1] + radius * np.sin(angle),
                    height,
                )
            )
        )
        colors.append(noise.uniform(0.89, 1.08, (n, 1)) * tint)
        if row:
            for i in range(n):
                a = (row - 1) * n + i
                b = (row - 1) * n + (i + 1) % n
                faces.extend([(a, a + n, b), (b, a + n, b + n)])
    mesh = make_mesh(
        "foothills",
        np.concatenate(vertices),
        np.array(faces),
        np.concatenate(colors),
        material("foothills"),
    )
    bpy.context.collection.objects.link(bpy.data.objects.new(mesh.name, mesh))


def project_needles(mesh, v):
    # Object-space box projection keeps texel density on steep sides.
    loop_uv = mesh.uv_layers.new()
    normals = np.empty(len(mesh.polygons) * 3, dtype="f")
    mesh.polygons.foreach_get("normal", normals)
    axis = np.abs(normals.reshape(-1, 3)).argmax(axis=1).repeat(3)
    indices = np.empty(len(mesh.loops), dtype="i")
    mesh.loops.foreach_get("vertex_index", indices)
    xy = np.column_stack((v[indices, (axis + 1) % 3], v[indices, (axis + 2) % 3]))
    loop_uv.data.foreach_set("uv", (xy * 0.21).ravel())


def grove_tree(path):
    """Cluster vertices by local cell, retaining the silhouette and leaf colour."""
    with np.load(path) as source:
        points = source["v"]
        unit = points / points[:, 2].max()
        _, cell = np.unique(np.rint(unit * 11), axis=0, return_inverse=True)
        cell = cell.ravel()
        counts = np.bincount(cell)

        def mean(values):
            return np.stack([np.bincount(cell, v) / counts for v in values.T], axis=1)

        faces = cell[source["t"]]
        keys = np.sort(faces, axis=1)
        _, first = np.unique(keys, axis=0, return_index=True)
        keep = first[(np.diff(keys[first]) > 0).all(axis=1)]
        colors = source["c"] * (0.71 + unit[:, 2:3])
        return mean(unit), faces[keep], mean(colors)


def groves(root, noise):
    """Build reusable stands of simplified, textured Poly Haven trees."""
    mat = bpy.data.materials["canopy"].copy()
    mat.name = "woodland"
    sources = [
        grove_tree(root / (k + "_far.npz"))
        for k in ("fir_tree_01_0", "fir_tree_01_1", "tree_small_02_0")
    ]
    stands = []
    for i in range(9):
        vertices, faces, colors = [], [], []
        start = 0
        for j in range(12):
            key = noise.randrange(len(sources))
            v, t, c = sources[key]
            size = noise.uniform(12, 24)
            width = size * (0.79 if key == 2 else 1.65)
            offset = np.array(direction(j * 2.4)) * (4.3 * math.sqrt(j))
            rotation = np.array(Quaternion(up, noise.random() * math.tau).to_matrix())
            vertices.append((v * [width, width, size]) @ rotation.T + offset)
            colors.append(c)
            faces.append(t + start)
            start += len(v)
        points = np.concatenate(vertices)
        mesh = make_mesh(
            f"grove{i}", points, np.concatenate(faces), np.concatenate(colors), mat
        )
        project_needles(mesh, points)
        stands.append(mesh)
    return stands


def woodland(terrain, nearest, ground, library):
    noise = random.Random(1948)
    stands = groves(library / "plants", noise)
    low, high = np.min(ground, axis=0), np.max(ground, axis=0)
    for x in range(int(low[0]), int(high[0]), 28):
        for y in range(int(low[1]), int(high[1]), 28):
            p = Vector(
                (x + noise.uniform(-12, 12), y + noise.uniform(-12, 12), high[2] + 1)
            )
            if nearest(p) < 115:
                continue
            # Leave meadows between the stands of trees.
            patch = math.sin(p.x / 69 + p.y / 45) + math.sin(p.y / 71 - p.x / 51)
            if patch + noise.uniform(-0.55, 0.55) < -0.54:
                continue
            root, normal, _, _ = terrain.ray_cast(p, -up)
            if root is None or abs(normal.z) < 0.8:
                continue
            if normal.z < 0:
                normal.negate()
            mesh = noise.choice(stands)
            obj = bpy.data.objects.new(mesh.name, mesh)
            obj.location = root - up * 1.5
            obj.rotation_mode = "QUATERNION"
            obj.rotation_quaternion = up.rotation_difference(normal) @ Quaternion(
                up, noise.random() * math.tau
            )
            obj.scale = (
                noise.uniform(0.84, 1.24),
                noise.uniform(0.84, 1.24),
                noise.uniform(0.85, 1.13),
            )
            bpy.context.collection.objects.link(obj)


def models(root):
    result = {}
    mats = {k: material(k) for k in ("trunk", "canopy", "undergrowth", "verge")}
    canopy = mats["canopy"].node_tree
    texture = canopy.nodes.new("ShaderNodeTexImage")
    texture.image = bpy.data.images.load(str(root / "needle_detail.png"))
    threshold = canopy.nodes.new("ShaderNodeMath")
    threshold.operation = "GREATER_THAN"
    threshold.inputs[1].default_value = 0.49
    canopy.links.new(texture.outputs["Alpha"], threshold.inputs[0])
    canopy.links.new(
        threshold.outputs[0], canopy.nodes.get("Principled BSDF").inputs["Alpha"]
    )
    mix = canopy.nodes.new("ShaderNodeMixRGB")
    mix.blend_type = "MULTIPLY"
    mix.inputs[0].default_value = 1
    canopy.links.new(texture.outputs["Color"], mix.inputs[1])
    canopy.links.new(
        next(n for n in canopy.nodes if n.type == "VERTEX_COLOR").outputs["Color"],
        mix.inputs[2],
    )
    canopy.links.new(
        mix.outputs[0], canopy.nodes.get("Principled BSDF").inputs["Base Color"]
    )
    for key in (
        "fir_tree_01_0",
        "fir_tree_01_1",
        "tree_small_02_0",
        "fern_02_2",
        "fern_02_3",
        "shrub_02_0",
        "shrub_02_1",
        "shrub_02_2",
    ):
        tree = "tree" in key
        for suffix in ["", "_far"] if tree else [""]:
            name = key + suffix
            with np.load(root / (name + ".npz")) as src:
                v = src["v"]
                mesh = make_mesh(
                    name,
                    v / v[:, 2].max(),
                    src["t"],
                    src["c"],
                    mats["canopy" if tree else "undergrowth"],
                    mats["trunk"],
                    int(src["trunk"]),
                )
                if tree:
                    project_needles(mesh, v)
                result[name] = mesh
    # Combine actual blade models into repeatable patches. Share the mesh
    # between placements, preserving the surface orientation on banked verges.
    grass = [np.load(root / f"grass_medium_01_{k}.npz") for k in (11, 12, 13, 14, 15)]
    grass.append(np.load(root / "grass_medium_02_0.npz"))
    for k in range(7):
        verts, faces, colors = [], [], []
        offset = 0
        for j in range(52):
            src = grass[-1] if j == 0 and k % 2 == 0 else rng.choice(grass[:-1])
            a = rng.random() * math.tau
            c, s = math.cos(a), math.sin(a)
            v = (
                src["v"]
                @ np.array([[c, s, 0], [-s, c, 0], [0, 0, 1]])
                * rng.uniform(1.4, 2.8)
            )
            v += np.array([rng.uniform(-0.60, 0.60), rng.uniform(-0.39, 0.39), -0.006])
            verts.append(v)
            faces.append(src["t"] + offset)
            colors.append(src["c"] * rng.uniform(0.7, 1.5))
            offset += len(v)
        result[f"meadow{k}"] = make_mesh(
            f"meadow{k}",
            np.concatenate(verts),
            np.concatenate(faces),
            np.concatenate(colors),
            mats["verge"],
        )
    return result


def place(mesh, root, height, width, normal=up):
    obj = bpy.data.objects.new(mesh.name, mesh)
    obj.location = root
    obj.scale = (width, width, height)
    obj.rotation_mode = "QUATERNION"
    obj.rotation_quaternion = up.rotation_difference(normal) @ Quaternion(
        up, rng.random() * math.tau
    )
    bpy.context.collection.objects.link(obj)
    stats[mesh.name] += 1


def dry_surfaces():
    """Bake dry aggregate and painted kerb roughness into the original UVs."""
    for mat in bpy.data.materials:
        name = mat.name.lower()
        kerb = name.startswith("ground:spa-curb")
        if not kerb and not name.startswith(
            ("ground:spa-asphalt", "ground:spa-asph-start", "ground:spa-road-pit")
        ):
            continue
        nodes = mat.node_tree.nodes
        bsdf = nodes.get("Principled BSDF")
        source = next(n.image for n in nodes if n.type == "TEX_IMAGE")
        width, height = source.size
        pixels = np.empty((height, width, 4), dtype="f")
        source.pixels.foreach_get(pixels.ravel())
        stride = max(1, max(width, height) // 1024)
        rgba = pixels[::stride, ::stride].copy()
        value = rgba[:, :, :3].mean(axis=2)
        # Slightly smoother paint, with no mirror-like patches on white stripes.
        roughness = (0.86 if kerb else 0.94) - 0.05 * np.sqrt(value)
        rgba[:, :, :3] = roughness[:, :, None]
        rgba[:, :, 3] = 1
        image = bpy.data.images.new(
            mat.name + "_roughness", rgba.shape[1], rgba.shape[0], alpha=False
        )
        image.colorspace_settings.name = "Non-Color"
        image.pixels.foreach_set(rgba.ravel())
        image.pack()
        texture = nodes.new("ShaderNodeTexImage")
        texture.image = image
        texture.location = (-650, -450)
        mat.node_tree.links.new(texture.outputs["Color"], bsdf.inputs["Roughness"])
        bsdf.inputs["Metallic"].default_value = 0
        bsdf.inputs["Specular IOR Level"].default_value = 0.14 if kerb else 0.10


def build(library, track):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    bpy.ops.import_scene.gltf(filepath=str(library / "source.glb"))
    for name in ("spa-asphalt", "spa-asphalt-l", "spa-asph-start"):
        material = bpy.data.materials["ground:" + name]
        node = next(n for n in material.node_tree.nodes if n.type == "TEX_IMAGE")
        node.image = bpy.data.images.load(str(library / (name + ".jpg")))
    for name in ("spa-wall-reles_L", "spa-wall-emigrated_L"):
        mat = bpy.data.materials["ground:" + name]
        node = next(n for n in mat.node_tree.nodes if n.type == "TEX_IMAGE")
        node.image = bpy.data.images.load(str(library / (name + ".jpg")))
        for mesh in bpy.data.meshes:
            if mat.name in mesh.materials:
                for point in mesh.uv_layers.active.data:
                    point.uv.x *= 0.5
    dry_surfaces()
    board = bpy.data.materials["LOGO-Foda-phone"]
    node = next(n for n in board.node_tree.nodes if n.type == "TEX_IMAGE")
    node.image = bpy.data.images.load(str(library / "board.jpg"))
    data = json.loads((track / "track.json").read_text())
    route = [Vector((x, -z, y)) for x, y, z in data["centerline"]]
    foothills(route)
    index = KDTree(len(route))
    for i, p in enumerate(route):
        index.insert((p.x, p.y, 0), i)
    index.balance()
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    from spa_event import populate

    populate(index)

    def nearest(p):
        return index.find((p.x, p.y, 0))[2]

    ground = []
    faces = []
    for obj in bpy.context.scene.objects:
        if obj.name.startswith("ground:spa-grass@"):
            start = len(ground)
            ground.extend(v.co.copy() for v in obj.data.vertices)
            faces.extend(
                tuple(start + k for k in f.vertices) for f in obj.data.polygons
            )
    terrain = BVHTree.FromPolygons(ground, faces, all_triangles=True)

    def hit(p):
        point, normal, _, _ = terrain.ray_cast(p + up * 5, -up, 11)
        if point is None or abs(normal.z) < 0.68:
            return None
        return point, normal if normal.z > 0 else -normal

    # The circuit's crossing tree cards supply locations only.
    plants = {}
    for obj in list(bpy.context.scene.objects):
        if not obj.name.startswith("tree"):
            continue
        mesh = obj.data
        uv = mesh.uv_layers.active.data
        for face in mesh.polygons:
            foot = [
                mesh.vertices[mesh.loops[i].vertex_index].co
                for i in face.loop_indices
                if uv[i].uv.y < 0.1
            ]
            if len(foot) != 2:
                continue
            p = (foot[0] + foot[1]) * 0.5
            h = max(mesh.vertices[i].co.z for i in face.vertices) - p.z
            plants[round(p.x), round(p.y)] = (p, h, obj.name.startswith("tree01"))
        bpy.data.objects.remove(obj, do_unlink=True)
    library_meshes = models(library / "plants")
    woodland(terrain, nearest, ground, library)
    occupied = set()
    for p, h, pine in plants.values():
        distance = nearest(p)
        key = (round(p.x / 3.1), round(p.y / 3.1))
        if key in occupied or distance < 13:
            continue
        occupied.add(key)
        ground_hit = hit(p)
        root = ground_hit[0] if ground_hit else p
        fir = pine or rng.random() < 0.55
        name = (
            rng.choice(["fir_tree_01_0", "fir_tree_01_1"]) if fir else "tree_small_02_0"
        )
        if distance > 39:
            name += "_far"
        height = max(7, min(30, h * rng.uniform(0.70, 1.18)))
        if not fir:
            height *= 0.79
        width = (
            height * rng.uniform(1.05, 1.39)
            if fir
            else min(height * 0.72, distance - 10)
        )
        place(library_meshes[name], root - up * 0.19, height, width)
        # Fill the gaps beneath the tall firs along the forest edge.
        if distance > 18 and rng.random() < (0.95 if distance < 76 else 0.50):
            loc = root + direction(rng.random() * math.tau) * rng.uniform(2, 4.5)
            low = hit(loc)
            if low:
                size = height * rng.uniform(0.32, 0.60)
                place(
                    library_meshes["fir_tree_01_1_far"],
                    low[0] - up * 0.13,
                    size,
                    size * 1.75,
                )
        if 24 < distance < 65:
            # A second, staggered row on the far side of the trees. Follow
            # the ground and leave clearings at crossings and paved areas.
            _, i, _ = index.find((root.x, root.y, 0))
            radial = root - route[i]
            radial.z = 0
            behind = root + radial.normalized() * rng.uniform(5, 10)
            behind += direction(rng.random() * math.tau) * 3
            back = hit(behind)
            if back and nearest(back[0]) > 23:
                size = rng.uniform(9, 18)
                place(
                    library_meshes["fir_tree_01_0_far"],
                    back[0] - up * 0.20,
                    size,
                    size * 1.52,
                )
        if distance < 61:
            for j in range(4):
                q = hit(root + direction(rng.random() * math.tau) * rng.uniform(1.2, 5))
                if q and nearest(q[0]) > 12:
                    shrub = j % 2 == 0
                    name = (
                        "shrub_02_" + str(rng.randrange(3))
                        if shrub
                        else "fern_02_" + str(rng.randrange(2, 4))
                    )
                    size = rng.uniform(1.25, 2.75) if shrub else rng.uniform(0.48, 0.93)
                    place(
                        library_meshes[name],
                        q[0] - up * 0.045,
                        size,
                        size * rng.uniform(0.84, 1.24),
                    )
    print("FOREST", dict(stats), flush=True)
    for i, p in enumerate(route):
        delta = route[(i + 1) % len(route)] - p
        side = delta.cross(up).normalized()
        for sign in (-1, 1):
            for _ in range(7):
                offset = rng.uniform(0.86, 10)
                sample = (
                    p
                    + delta * rng.random()
                    + side * sign * (data["half_width"][i] + offset)
                )
                q = hit(sample)
                if not q or abs(q[0].z - sample.z) > 1.65:
                    continue
                size = rng.uniform(0.8, 1.55)
                place(
                    library_meshes[f"meadow{rng.randrange(7)}"],
                    q[0],
                    rng.uniform(0.9, 1.65),
                    min(offset, size),
                    q[1],
                )
    print("SCATTER", dict(stats), flush=True)
    assert (
        len(occupied) > 500
        and sum(n for key, n in stats.items() if key.startswith("meadow")) > 1000
    )
    bpy.context.preferences.filepaths.save_version = 0
    bpy.ops.file.pack_all()
    bpy.ops.wm.save_as_mainfile(filepath=str(library / "spa.blend"), compress=True)
    bpy.ops.export_scene.gltf(
        filepath=str(library / "landscape.glb"),
        export_format="GLB",
        export_yup=True,
        export_vertex_color="ACTIVE",
        export_animations=False,
        export_image_format="AUTO",
    )


if __name__ == "__main__":
    build(*(Path(s).resolve() for s in sys.argv[sys.argv.index("--") + 1 :]))

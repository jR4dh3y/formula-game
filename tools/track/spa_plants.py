"""Fetch CC0 glTF source meshes and texture maps from Poly Haven."""

import hashlib
import json
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from subprocess import run

import fast_simplification
import numpy as np
from PIL import Image
from scipy.ndimage import gaussian_filter
from scipy.sparse import coo_matrix, csgraph
from scipy.spatial import cKDTree
from scipy.spatial.transform import Rotation
from skimage.measure import marching_cubes

ASSETS = (
    "grass_medium_01",
    "grass_medium_02",
    "fern_02",
    "shrub_02",
    "fir_tree_01",
    "tree_small_02",
)


MANIFEST_SHA256 = {
    "fern_02": "a3e43a1dad9a175defdc5816daed6ab1192d4dcd4c8f8a5becd44e63616ba0b3",
    "fir_tree_01": "54bab67d466adc9dd2cef2ba69c4d0f1afab843a4faac68fd3d0f373cb08bcff",
    "grass_medium_01": "01d57da17d6f29a175593c9ea2c3b16797ff94bb6c05c789daf4437d681f86a5",
    "grass_medium_02": "c2ff47378c9cd2c86e54176d79fea6a7f586447212e2961e19af112a8df2cd75",
    "shrub_02": "5b9ad5b93dddf1b439ab55c911fa33d365ce83e2b98308e67e257d3dfb74a9fa",
    "tree_small_02": "e9f8de7e9aa66602ad559c0786e8bc05ea8ee60ab692f5dfb8e8a554d8c8911a"
}


def fetch(item):
    path, url, digest = item
    if not url.startswith(("https://dl.polyhaven.org/", "https://api.polyhaven.com/")):
        raise ValueError(url)

    def valid(file):
        algorithm = "sha256" if len(digest) == 64 else "md5"
        with file.open("rb") as f:
            return hashlib.file_digest(f, algorithm).hexdigest() == digest

    if path.exists() and valid(path):
        return
    path.parent.mkdir(exist_ok=True, parents=True)
    tmp = path.with_suffix(path.suffix + ".partial")
    run(
        [
            "curl",
            "-fsSL",
            "--retry",
            "3",
            "--user-agent",
            "Racecraft Spa asset converter",
            url,
            "-o",
            tmp,
        ],
        check=True,
    )
    if not valid(tmp):
        raise ValueError(f"Corrupt source: {path}")
    tmp.replace(path)


def download(root):
    files = []
    for name in ASSETS:
        manifest = root / (name + ".json")
        fetch((manifest, "https://api.polyhaven.com/files/" + name, MANIFEST_SHA256[name]))
        gltf = json.loads(manifest.read_text())["gltf"]["1k"]["gltf"]
        for key, entry in {name + ".gltf": gltf, **gltf["include"]}.items():
            path = root / key
            if not path.resolve().is_relative_to(root.resolve()):
                raise ValueError(key)
            files.append((path, entry["url"], entry["md5"]))
    with ThreadPoolExecutor(5) as pool:
        list(pool.map(fetch, files))


def crown(points, height):
    # Fuse needles within a few cm into closed, irregular branch volumes.
    # Preserve the negative space between the scanned branch whorls.
    step = height / 325
    low = points.min(axis=0) - 5 * step
    cell = np.rint((points - low) / step).astype("i")
    shape = tuple(cell.max(axis=0) + 6)
    density = (
        np.bincount(np.ravel_multi_index(cell.T, shape), minlength=np.prod(shape))
        .reshape(shape)
        .astype("f")
    )
    field = gaussian_filter(np.minimum(density, 25), 0.82)
    v, t, _, _ = marching_cubes(field, 1.07, gradient_direction="ascent")
    return (v * step + low).astype("f"), t.copy()


def needles(points, faces, seed):
    # Retain a subset of the original curved needles outside the dense core.
    graph = coo_matrix(
        (np.ones(faces.size, "B"), (faces.ravel(), faces[:, [1, 2, 0]].ravel())),
        shape=(len(points), len(points)),
    )
    _, components = csgraph.connected_components(graph, directed=False)
    ids = components[faces[:, 0]]
    candidates = np.flatnonzero(np.bincount(ids) == 4)
    random = np.random.default_rng(seed)
    choose = random.choice(candidates, 3100, replace=False)
    selected = faces[np.isin(ids, choose)]
    idx, local = np.unique(selected, return_inverse=True)
    v = points[idx]
    _, group = np.unique(components[idx], return_inverse=True)
    centers = np.array(
        [np.bincount(group, weights=axis) / np.bincount(group) for axis in v.T]
    ).T
    # Widen the remaining needles to hold their silhouette at playing distance.
    v = (
        centers[group]
        + (v - centers[group]) * random.uniform(4, 7, (len(choose), 1))[group]
    )
    colors = random.uniform(0.65, 1.55, (len(choose), 1))[group] * [0.055, 0.102, 0.035]
    return v[:, [0, 2, 1]] * [1, -1, 1], local.reshape(-1, 3), colors, True


def detail_texture(points, root):
    # Project actual twig density to a tile, retaining fine contrast on distant crowns.
    coords = (points[:, [0, 1]] * 256).astype("i") % 1024
    bins = np.bincount(coords[:, 0] + 1024 * coords[:, 1], minlength=1024**2).reshape(
        1024, 1024
    )
    density = gaussian_filter(bins.astype("f"), 1.1, mode="wrap")
    detail = (density - gaussian_filter(density, 7, mode="wrap")) / np.sqrt(1 + density)
    # Perforate the solid branch volumes at the spaces between needle sprays.
    coverage = detail + 0.13 * (density - gaussian_filter(density, 30, mode="wrap"))
    alpha = np.clip(175 + coverage * 160, 0, 255).astype("B")
    tile = Image.fromarray(np.clip(196 + detail * 65, 90, 255).astype("B")).convert(
        "RGB"
    )
    tile.putalpha(Image.fromarray(alpha))
    tile.save(root / "needle_detail.png")


def optimize(name, root, far=False):
    doc = json.loads((root / (name + ".gltf")).read_text())

    def read(i):
        acc = doc["accessors"][i]
        view = doc["bufferViews"][acc["bufferView"]]
        assert "byteStride" not in view
        return np.memmap(
            root / (name + ".bin"),
            dtype={5125: "<u4", 5123: "<u2", 5126: "<f4"}[acc["componentType"]],
            offset=view.get("byteOffset", 0) + acc.get("byteOffset", 0),
            mode="r",
            shape=(acc["count"], {"SCALAR": 1, "VEC3": 3, "VEC2": 2}[acc["type"]]),
        )

    tree = name in ("fir_tree_01", "tree_small_02")
    for idx, node in enumerate(doc["nodes"]):
        if name == "grass_medium_01" and idx not in (0, 4, 6, 11, 12, 13, 14, 15, 16):
            continue
        if name == "grass_medium_02" and idx != 0:
            continue
        if name == "fir_tree_01" and idx == 2:
            continue
        parts = []
        for prim in doc["meshes"][node["mesh"]]["primitives"]:
            material = doc["materials"][prim["material"]]
            tex = material["pbrMetallicRoughness"]["baseColorTexture"]["index"]
            path = doc["images"][doc["textures"][tex]["source"]]["uri"]
            image = np.asarray(Image.open(root / path).convert("RGB"))
            attrs = prim["attributes"]
            p = read(attrs["POSITION"])
            uv = read(attrs["TEXCOORD_0"])
            faces = read(prim["indices"]).reshape(-1, 3)
            leaves = material["name"].endswith(("_twig", "_leaves"))
            if "dead_branches" in material["name"]:
                continue
            if tree and leaves:
                if not far and name == "fir_tree_01":
                    parts.append(needles(p, faces, idx))
                    if idx == 0:
                        detail_texture(p, root)
                v, t = crown(p, p[:, 1].max())
                target = 1650 if far else 10500
            else:
                v, t = p, faces
                target = (
                    (350 if far else 1500)
                    if tree
                    else 1800
                    if name == "shrub_02"
                    else 10000
                )
                if tree:
                    if far and material["name"].endswith(("branches", "bark")):
                        continue
                    v, ix = np.unique(v, axis=0, return_inverse=True)
                    t = ix[faces]
            if len(t) > target:
                v, t = fast_simplification.simplify(
                    v.astype("d"), t.astype("i"), target_count=target, agg=7
                )
                stride = max(1, len(p) // 350000)
                nearest = cKDTree(p[::stride]).query(v)[1] * stride
                uv = uv[nearest]
            if "rotation" in node:
                v = Rotation.from_quat(node["rotation"]).apply(v)
            pixels = ((uv % 1) * image.shape[1::-1]).astype(int)
            color = (
                image[pixels[:, 1] % image.shape[0], pixels[:, 0] % image.shape[1]]
                / 255.0
            ) ** 2.2
            if leaves:
                # Needle maps also contain wood. Keep the crown green in the distance.
                color = np.clip(color, [0.023, 0.043, 0.012], [0.16, 0.24, 0.09])
                color *= np.clip(0.45 + 0.68 * (v[:, 1] / v[:, 1].max()), 0.45, 1.1)[
                    :, None
                ]
            elif not tree:
                color *= np.clip(0.42 + 0.80 * (v[:, 1] / v[:, 1].max()), 0.34, 1.12)[
                    :, None
                ]
            if leaves:
                color = color.mean(axis=1)[:, None] * np.array(
                    [0.49, 0.85, 0.38] if name == "fir_tree_01" else [0.68, 1, 0.41]
                )
            if name.startswith("grass"):
                color = (0.065 + np.clip(color.mean(axis=1), 0, 0.11))[
                    :, None
                ] * np.array([1.18, 1.48, 0.68])
            if name == "shrub_02":
                color *= np.array([0.58, 1.18, 0.65])
            parts.append((v[:, [0, 2, 1]] * [1, -1, 1], t, color, leaves))
        parts.sort(key=lambda x: x[3])
        offsets = np.cumsum([0] + [len(p) for p, _, _, _ in parts])
        verts = np.concatenate([p for p, _, _, _ in parts]).astype("f")
        tris = np.concatenate(
            [t + o for (_, t, _, _), o in zip(parts, offsets)]
        ).astype("i")
        colors = np.concatenate([c for _, _, c, _ in parts]).astype("f")
        print(
            name, idx, len(tris), verts.min(0), verts.max(0), colors.mean(0), flush=True
        )
        suffix = "_far" if far else ""
        np.savez(
            root / f"{name}_{idx}{suffix}.npz",
            v=verts,
            t=tris,
            c=colors,
            trunk=0 if not tree else sum(len(t) for _, t, _, leaf in parts if not leaf),
        )


if __name__ == "__main__":
    root = Path(sys.argv[1])
    download(root)
    for asset in ASSETS:
        optimize(asset, root)
        if asset in ("fir_tree_01", "tree_small_02"):
            optimize(asset, root, True)

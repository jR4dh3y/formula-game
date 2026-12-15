"""Validate installed Spa meshes when the converted assets are available."""

import os
import unittest
from collections import Counter
from pathlib import Path

import numpy as np
from read_glb import Glb

ROOT = Path(
    os.environ.get("F1_TEST_ASSETS", Path(__file__).resolve().parents[2] / "assets")
)
SPA = ROOT / "tracks/spa/visual.glb"


@unittest.skipUnless(SPA.exists(), "requires converted Spa")
class LandscapeTest(unittest.TestCase):
    def test_road_maps_retain_full_resolution(self):
        asset = Glb(SPA)
        materials = {m["name"]: m for m in asset.json["materials"]}
        for name in (
            "ground:spa-asphalt",
            "ground:spa-asphalt-l",
            "ground:spa-asph-start",
        ):
            with self.subTest(name=name):
                # Glb.image defaults to a 1024-pixel inspection thumbnail.
                image = asset.image(materials[name], cap=8192)
                self.assertEqual(image.size, (4096, 1024))

    def test_race_day_sections_and_crowd_levels(self):
        doc = Glb(SPA).json
        materials = [m["name"] for m in doc["materials"]]
        count = Counter()
        rows = Counter()
        for obj in doc["nodes"]:
            if "mesh" not in obj:
                continue
            for primitive in doc["meshes"][obj["mesh"]]["primitives"]:
                name = materials[primitive["material"]]
                count[name] += 1
                if name in {"fans_far", "fans_seat", "fans_static"}:
                    key = tuple(obj["translation"]), tuple(obj.get("rotation", ()))
                    rows[key] += -1 if name == "fans_far" else 1
        self.assertEqual(count["terrace"], 48)
        self.assertEqual(count["paddock_glass"], 76)
        self.assertEqual([count[f"start_pair_{i}"] for i in range(5)], [1] * 5)
        self.assertGreater(count["race_flag"], 100)
        self.assertGreater(count["fans_seat"], 500)
        self.assertGreater(len(rows), 3000)
        self.assertTrue(all(delta == 0 for delta in rows.values()))
        for old in [
            "treeUGLIES01_n",
            "hk-people_arbor",
            "people_n",
            "people5_n",
            "marshalls",
        ]:
            self.assertEqual(count[old], 0)

    def test_horizon_has_smooth_relief_and_coloured_groves(self):
        asset = Glb(SPA)
        doc = asset.json
        instances = Counter(n.get("mesh") for n in doc["nodes"])
        hills = trees = 0
        for i, mesh in enumerate(doc["meshes"]):
            for primitive in mesh["primitives"]:
                mat = doc["materials"][primitive["material"]]["name"]
                attributes = primitive["attributes"]
                if mat == "foothills":
                    hills += 1
                    points = asset.accessor(attributes["POSITION"])
                    faces = asset.accessor(primitive["indices"]).reshape(-1, 3)
                    # Sparse radial rings used to stretch single triangles
                    # hundreds of metres across the horizon.
                    edges = np.diff(points[faces[:, [0, 1, 2, 0]]], axis=1)
                    self.assertLess(np.linalg.norm(edges, axis=2).max(), 65)
                elif mat == "woodland":
                    trees += instances[i]
                    self.assertGreater(instances[i], 1)
                    self.assertIn("TEXCOORD_0", attributes)
                    rgb = asset.accessor(attributes["COLOR_0"])[:, :3]
                    self.assertGreater(rgb[:, 1].mean(), rgb[:, 0].mean())
                    self.assertLess(rgb.mean(), 0.2)
                    self.assertLess(len(asset.accessor(primitive["indices"])), 12000)
        self.assertEqual(hills, 1)
        self.assertGreater(trees, 1000)

    def test_plants_are_shared_volumetric_meshes(self):
        asset = Glb(SPA)
        doc = asset.json
        instances = Counter(n.get("mesh") for n in doc["nodes"])
        counts = Counter()
        for i, mesh in enumerate(doc["meshes"]):
            for primitive in mesh["primitives"]:
                mat = doc["materials"][primitive["material"]]["name"]
                self.assertFalse(mat.startswith("tree") and mat.endswith("_n"), mat)
                if mat not in ("trunk", "canopy", "verge", "undergrowth"):
                    continue
                positions = asset.accessor(primitive["attributes"]["POSITION"])
                self.assertTrue(np.isfinite(positions).all())
                self.assertEqual(
                    np.linalg.matrix_rank(positions - positions.mean(axis=0)), 3
                )
                self.assertGreater(len(asset.accessor(primitive["indices"])), 300)
                self.assertGreater(instances[i], 1)
                counts[mat] += instances[i]
        self.assertEqual(counts["trunk"], counts["canopy"])
        for mat in ("trunk", "canopy", "verge", "undergrowth"):
            self.assertGreater(counts[mat], 1000, mat)

import tempfile
import unittest
from pathlib import Path

from private_assets import refuse_private, standard_tracks


class PrivateAssetTest(unittest.TestCase):
    def test_marked_track_and_its_files_are_refused(self):
        with tempfile.TemporaryDirectory() as tmp:
            track = Path(tmp) / "assets" / "tracks" / "monza_f1ce"
            track.mkdir(parents=True)
            (track / "PRIVATE").write_text("")
            with self.assertRaises(ValueError):
                refuse_private(track)
            with self.assertRaises(ValueError):
                refuse_private(track / "track.json")

    def test_local_track_conversions_are_excluded_from_public_packages(self):
        with tempfile.TemporaryDirectory() as tmp:
            assets = Path(tmp)
            for name in ["silverstone", "monza", "montreal", "interlagos", "baku"]:
                folder = assets / "tracks" / name
                folder.mkdir(parents=True)
                (folder / "track.json").touch()
            self.assertEqual(standard_tracks(assets), ["spa"])
            (assets / "tracks" / "spa").mkdir()
            (assets / "tracks" / "spa" / "PRIVATE").touch()
            with self.assertRaises(ValueError):
                standard_tracks(assets)

    def test_nested_team_blocks_recursive_copy(self):
        with tempfile.TemporaryDirectory() as tmp:
            car = Path(tmp) / "assets/cars/gen26"
            team = car / "teams/ferrari"
            team.mkdir(parents=True)
            (team / "PRIVATE").touch()
            with self.assertRaises(ValueError):
                refuse_private(car)

    def test_unmarked_track_is_allowed(self):
        with tempfile.TemporaryDirectory() as tmp:
            track = Path(tmp) / "assets" / "tracks" / "spa"
            track.mkdir(parents=True)
            refuse_private(track / "track.json")


if __name__ == "__main__":
    unittest.main()

"""Guard against packaging assets converted for private use only.

Converters for material the user may keep but not redistribute write a
`PRIVATE` marker into each converted asset directory. Package builders call
`refuse_private` on every asset directory they copy.
"""
from pathlib import Path

MARKER = "PRIVATE"


def refuse_private(path: Path) -> None:
    """Raise if `path`, or the asset directory containing it, is private."""
    path = Path(path)
    if path.is_dir() and any(marker.is_file() for marker in path.rglob(MARKER)):
        raise ValueError(f"{path}: contains private assets, not for distribution")
    for directory in [path, *path.parents]:
        if (directory / MARKER).is_file():
            raise ValueError(f"{path}: private asset, not for distribution")
        if directory.name in ("tracks", "cars", "assets"):
            return


def standard_tracks(assets: Path) -> list[str]:
    """Only Spa is part of the active build."""
    refuse_private(assets / "tracks/spa")
    return ["spa"]

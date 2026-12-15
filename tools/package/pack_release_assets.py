"""Create the reproducible, SHA-256 pinned Spa and GEN26 release ZIP."""

import argparse
import hashlib
from pathlib import Path
import zipfile

from private_assets import refuse_private


def pack(assets: Path, output: Path) -> str:
    roots = [assets / "cars/gen26", assets / "tracks/spa"]
    for root in roots:
        if not root.is_dir():
            raise FileNotFoundError(root)
        refuse_private(root)
        if any(path.is_symlink() for path in root.rglob("*")):
            raise ValueError(f"Unexpected symlink in {root}")
    with zipfile.ZipFile(output, "x") as archive:
        for root in roots:
            for path in sorted(root.rglob("*")):
                if path.is_file():
                    # Fixed metadata and stored bytes keep the digest portable.
                    entry = zipfile.ZipInfo("assets/" + path.relative_to(assets).as_posix())
                    entry.create_system = 3
                    entry.external_attr = 0o100644 << 16
                    archive.writestr(entry, path.read_bytes())
    with output.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("assets", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    print(pack(args.assets, args.output))

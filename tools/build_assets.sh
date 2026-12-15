#!/usr/bin/env bash
# Regenerate local assets from data archives; never execute archive contents.
set -euo pipefail
repo=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
zip_dir=${ZIP_DIR:-$repo}
output=${ASSET_DIR:-$repo/assets}
python=${PYTHON:-python3}
blender=${BLENDER:-blender}
export BLENDER="$blender"
selection=${1:-all}
export OPENBLAS_NUM_THREADS=${OPENBLAS_NUM_THREADS:-1}
temporary=()
cleanup() { for directory in "${temporary[@]}"; do rm -rf -- "$directory"; done; }
trap cleanup EXIT
extract() {
    extracted=$("$python" "$repo/tools/track/extract_zip.py" "$zip_dir/$1")
    temporary+=("$extracted")
}
if [[ $selection == all || $selection == spa || $selection == tracks ]]; then
    if [[ -n ${SPA_SOURCE:-} ]]; then
        spa=$SPA_SOURCE
    else
        spa=$(mktemp -d /tmp/racecraft-spa-XXXXXX)
        temporary+=("$spa")
        git clone --depth 1 --branch v0.9.2 https://codeberg.org/leillo1975/ardennen-spa "$spa"
    fi
    "$python" "$repo/tools/track/convert_spa.py" "$spa" "$output/tracks/spa"
fi
if [[ $selection == all || $selection == cars ]]; then
    # 2026 car: optional, built when its archive is present.
    if [[ -f "$zip_dir/2026-redbull-rb22.zip" ]]; then
        extract '2026-redbull-rb22.zip'
        ln -s "$(realpath "$extracted/source/untitled.glb")" "$extracted/redbull.glb"
        "$repo/tools/car/build_gen26.sh" "$extracted" "$output"
    fi
    # Team cars: GEN26_SOURCES holds <team>.glb files (tools/car/gen26_teams.json).
    if [[ -n ${GEN26_SOURCES:-} ]]; then
        "$repo/tools/car/build_gen26.sh" "$GEN26_SOURCES" "$output"
    fi
fi
if [[ $selection == all || $selection == spa || $selection == tracks || $selection == foliage ]]; then
    library="$repo/raw/spa"
    mkdir -p "$library"
    if [[ $selection != foliage ]]; then
        cp "$output/tracks/spa/visual.glb" "$library/source.glb"
    fi
    "$python" "$repo/tools/track/spa_surface.py" "$library"
    "$python" "$repo/tools/track/spa_plants.py" "$library/plants"
    "$blender" -b --disable-autoexec --factory-startup --python-exit-code 1 \
        -P "$repo/tools/track/spa_landscape.py" -- "$library" "$output/tracks/spa"
    cp "$library/landscape.glb" "$output/tracks/spa/visual.glb"
elif [[ $selection != cars ]]; then
    echo "unknown asset selection: $selection (use all, spa, cars or foliage)" >&2
    exit 2
fi

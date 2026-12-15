# Build racing assets

The asset archives are data inputs. Never run scripts or executables from them.
`extract_zip.py` extracts into a fresh `/tmp/racecraft-assets-*` directory, rejects
traversal, links, duplicate files and archives exceeding 4 GiB, and does not restore
executable permissions. `build_assets.sh` removes only its own temporary directories.
Generated assets are ignored by Git. Keep each upstream archive's attribution and
licence with your original download; the build does not grant redistribution rights.

## Rebuild everything

Install the Python tools in a virtual environment, then run the build from any directory:

```sh
python3 -m venv .venv-assets
.venv-assets/bin/pip install -r tools/track/requirements.txt
ZIP_DIR=/home/radhey/code/f1-the-game \
PYTHON="$PWD/.venv-assets/bin/python" tools/build_assets.sh
```

The Spa workflow was tested with Blender 5.3.1. `BLENDER` overrides its executable.
`ZIP_DIR` defaults to the repository root. `ASSET_DIR` defaults to `<repo>/assets`.
`PYTHON` defaults to `python3`. With an existing Spa v0.9.2 checkout, use:

```sh
ZIP_DIR=/home/radhey/code/f1-the-game \
SPA_SOURCE=/tmp/f1src/ardennen-spa tools/build_assets.sh all
```

Without `SPA_SOURCE`, the script clones the upstream `v0.9.2` tag from
<https://codeberg.org/leillo1975/ardennen-spa>. The checked tag for this conversion
is `4cd1486edd58de13f6c3975a27d479b658e70539`.

## Spa and GEN26

Run `tools/build_assets.sh spa` to convert the circuit, preserve the original visual as `raw/spa/source.glb` and generate the landscape. Open `raw/spa/spa.blend` to inspect the packed scene. Use `tools/build_assets.sh foliage` to regenerate the scene from the preserved source after changing the plant conversion or scatter scripts. This overwrites the generated Blender project, so save manual changes separately. Only the visual GLB is installed on a foliage rebuild.

The first foliage build uses curl to fetch about 600 MB of [CC0 assets from Poly Haven](https://polyhaven.com/license). The converter checks each glTF, buffer and texture against the provider's MD5 in the local manifest and reuses verified files in `raw/spa/plants`. The meshes come from [Fir Tree 01](https://polyhaven.com/a/fir_tree_01), [Tree Small 02](https://polyhaven.com/a/tree_small_02), [Shrub 02](https://polyhaven.com/a/shrub_02), [Fern 02](https://polyhaven.com/a/fern_02), [Grass Medium 01](https://polyhaven.com/a/grass_medium_01) and [Grass Medium 02](https://polyhaven.com/a/grass_medium_02).

The same build samples grain from [Asphalt Pit Lane](https://polyhaven.com/a/asphalt_pit_lane) (Poly Haven, CC0). `spa_surface.py` uses the original Spa road maps as paint masks, preserving lane markings and the start stripe. It caches the verified 2K source in `raw/spa` and generates three 4096 × 1024 road textures before Blender packs the scene. In Blender, `spa_landscape.py` bakes non-color roughness maps for the asphalt, pit lanes and painted kerbs using the original texture coordinates. The game keeps these maps when surface detail is toggled.

The converter simplifies wood and reconstructs crown volumes from the source leaf density. Near firs keep a subset of the original curved needles. Distant trees use lower triangle counts based on distance from the track. Blender replaces the original tree planes with linked meshes, aligns grass patches with the ground normal and exports the visual GLB. The game fades grass, undergrowth and trees by camera distance. The hills beyond the forest are procedural scenery, separate from the original circuit. The simulation still uses the original collision mesh.

### Race-day scene

The foliage build also runs `spa_event.py` inside Blender. It fits the seating rows to the 48 original sloping terraces, removes the old spectator cards and builds two pit façades and the start gantry. The front edge of each terrace locates the crowd in the audio mix. The converter bakes original wall and billboard graphics using the bundled Titillium Web font.

Each seated group has two linked 3D meshes. The high-detail and distant groups share an origin and fade between 72 and 105 metres in Bevy. The start gantry uses five materials driven by the same countdown as the HUD. The game embeds the [stadium recording](../../game/audio/STANDS.md) independently of the track build.

After rebuilding, run `python -m unittest discover tools/track` to check the installed GLB, including paired seats, flags and start lights. Set `F1_TEST_ASSETS` to test a different asset directory.

Run `tools/track/verify_maps.sh assets /tmp/spa-lap-proof` with a fresh output path to check a complete lap under Weston.

Run `GEN26_SOURCES=/path/to/team-glbs tools/build_assets.sh cars` to build the team field. Filenames match the keys in `tools/car/gen26_teams.json`. The base car can also come from `2026-redbull-rb22.zip`. Both paths require the isolated driver libraries `car_driver.blend` and `car_lod1_driver.blend` in `raw/gen26/blend` or `GEN26_BLEND_DIR`. Keep the upstream model credits and the Spa licence with any distributed build.

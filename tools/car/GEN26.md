# GEN26 car assets

The team meshes come from the GLBs listed in [gen26_teams.json](gen26_teams.json).
The conversion uses the driver and helmet from the local GEN22 conversion.
Keep the source permissions and credits with any redistributed assets.

## Build

Run from the repository root with Blender on PATH. The team input directory
holds original files named redbull.glb, ferrari.glb and so on. The GEN22
conversion must be present under the same asset root.

```sh
tools/car/build_gen22.sh assets/cars/gen22
tools/car/build_gen26.sh /path/to/team-glbs assets
```

The normal cars build also runs this conversion when GEN26_SOURCES is set.
The first pass normalises the static model and builds an opponent mesh.
The Blender pass separates the remaining parts, fits the driver, verifies
the exported GLB nodes and writes both detail levels to assets/cars/gen26.
The livery overlays are separate from the Blender source materials.

The generated Blender projects go in raw/gen26/blend. Set GEN26_BLEND_DIR
to change this location. Save manual edits under a new name before rebuilding
because generated projects are replaced.

## Check the rig in Blender

Open a team project, select **Rig controls** in the Outliner and expand
**Object Properties → Custom Properties**. The four controls are independent.

- **spin** rotates the tyres, rims, hubs and brake discs in radians.
- **steer** turns the front wheels, their uprights, the steering wheel and the driver's hands.
- **travel** moves all four assemblies vertically in metres for inspection.
- **aero** moves the front and rear flaps from 0 to 1.

Hide the wheel_fl object to inspect upright_fl from the outside. Its duct
and brake hardware should follow steering and travel while spin has no
effect. In Bevy each wheel has its own spin and road height. Suspension
links are part of the chassis and have no joint animation. The opponent
driver uses a static pose.

## Reference and limits

The [FIA overview](https://www.fia.com/news/new-era-competition-fia-showcases-future-focused-formula-1-regulations-2026-and-beyond)
provides the 3.4 m wheelbase limit and 1.9 m width target. The converter
uses that wheelbase across all teams and estimates nose and tail lengths
from the [Formula 1 team profiles](https://www.formula1.com/en/teams).
The wing travel is a visual approximation. Material names and connected
wing surfaces are specific to these donors. Check them again if the source
models change. Alpine and Racing Bulls use the Red Bull geometry.

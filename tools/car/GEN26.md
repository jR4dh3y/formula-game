# GEN26 car assets

The team meshes come from the GLBs listed in [gen26_teams.json](gen26_teams.json).
The conversion uses the driver and helmet from the retained driver libraries.
Keep the source permissions and credits with any redistributed assets.

## Build

Run from the repository root with Blender on PATH. The team input directory
holds original files named redbull.glb, ferrari.glb and so on. Keep car_driver.blend and car_lod1_driver.blend in raw/gen26/blend.

```sh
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
- **travel** moves all four uprights and the outer ends of the suspension links vertically in metres for inspection. The inner pickups stay on the chassis.
- **aero** moves the front and rear flaps from 0 to 1.

The suspension mesh has four signed shape keys in FL, FR, RL, RR order. Each key raises its outer pickup by 100 mm at weight 1. The game sets each weight from that wheel’s vertical travel, independently of steering and spin. Both car detail levels use the same convention.

Before export the rig fits a common axle to both sidewalls of each
full-detail tyre. It removes the tilt baked into the static mesh and
applies the same rotation to the matching upright and opponent mesh.
The crown rings share a radius and a smooth normal across each UV seam.
Ferrari reuses the full front wheels at both detail levels because
decimation flattened part of each sidewall.

To inspect a front wheel, look along the car from the front, set **steer**
and **travel** to zero, then sweep **spin** from 0 to 6.283 radians.
Both edges of the tyre should stay fixed against the chassis.

The front wheel and upright origins meet at the inboard steering pivot.
The tyre rolls on local X through that pivot. The separate wheel centre in
`car.json` still sets the track width and Ackermann angles. Recentring
the Blender objects on their geometry will break this relationship.

Hide `wheel_fl` to inspect `upright_fl`. Its stub axle, bearing, brake duct
and housing follow steering and travel. Spin moves the rim, tyre and disc.
The separate suspension mesh interpolates vertical movement along the links.
This visual approximation leaves the simulation and steering geometry unchanged.

Run the Blender clearance check on the exported cars from the repository root.
Append one or more donor names after the asset directory for a subset.

```sh
blender -b --factory-startup --python-exit-code 1 -P tools/car/check_gen26_wheels.py -- assets/cars/gen26
```

The check reads the GLB triangles at both detail levels. It measures tread
runout and tests the rotating surfaces against the housing at six spin angles.
It also checks wheel clearance and carrier contact with the moving links at sampled
steering angles and at neutral, 40 mm bump and 40 mm droop.

## Body and active wings

The first pass groups rear wing faces by a bounding box. The Blender rig
rejoins that cut, groups the skin and decal islands along their seams and
separates the moving blades from the mainplane and endplates. The aft
hinges lift the leading edges as **aero** increases. Keep the rear shaft
coordinates in `REAR_WING` in millimetres after the wheelbase adjustment.

[wing_travel.json](../../game/src/wing_travel.json) stores the front and rear
opening angles in degrees for each chassis. The game applies negative local X
rotation to the neutral meshes. Rebuild the Blender previews after changing
these values. The GLBs can stay neutral. The body check reports vertical travel
at the leading edge of each blade, measured 200–430 mm from the centreline.
That distance measures blade movement. The air gap also depends on blade overlap.

The lower-body fit uses 46 mm as a visual floor clearance target for the
seven high donors. Haas and Williams keep their lower floors. The helmet
and collar move together to clear the headrest. Rear lens tint and the
smoked visor are baked into the assets. The lens tint is static.

Check both exported detail levels from the repository root.

```sh
blender -b --factory-startup --python-exit-code 1 -P tools/car/check_gen26_body.py -- assets/cars/gen26
```

This checks minimum body height, helmet clearance, the rear hinge and
the bounds of both flaps at five positions. It allows 5 mm of variation
between detail levels. Inspect the moving joints visually in Blender as
the bounds test cannot detect every intersection with a bracket.

## Reference and limits

The [FIA overview](https://www.fia.com/news/new-era-competition-fia-showcases-future-focused-formula-1-regulations-2026-and-beyond)
provides the 3.4 m wheelbase limit and 1.9 m width target. The converter
uses that wheelbase across all teams and estimates nose and tail lengths
from the [Formula 1 team profiles](https://www.formula1.com/en/teams).
The wing travel is a visual approximation. Material names and connected
wing surfaces are specific to these donors. Check them again if the source
models change. Alpine and Racing Bulls use the Red Bull geometry.

## Grip alignment and cockpit checks

The team table in `rig_gen26.py` records the hub envelope and grip positions
in millimetres. The converter moves whole wheel islands, including carbon
backs, display bezels, fasteners and legends that share chassis materials.
The Mercedes steering column and mounting plate stay on the tub. The two
Haas and Williams eye positions clear the modelled headrests.

The driver uses four poses for the elbows and a pair of quarter-turn
displacements for the gloves. The game combines those displacements using
the sine and cosine of the actual wheel angle. Opponents use the same
two grip displacements with a simpler forearm blend. Rebuild the base car,
its metadata and every team together when changing the target order.

Check both levels of detail with `python tools/car/check_gen26_grips.py assets/cars/gen26`.
On a Vulkan display, choose each roster team for the lock review. It checks
the live morph weights and captures straight, intermediate, left lock, right
lock, return and chase views.

```sh
F1_TEST_ASSETS="$PWD/assets" F1_TEST_OUTPUT="$PWD/target/lock-astonmartin" \
 F1_TEST_CAR=gen26 F1_TEST_TEAM=astonmartin \
 cargo test -p f1-the-game --bin f1-the-game rendered_cockpit_lock_review -- --ignored
```

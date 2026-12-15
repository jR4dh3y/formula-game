# Gen26 Blender lighting references

These 30 lossless PNGs preserve the lighting and materials from the Blender review.
Each file is the original render behind its **After** preview. Side views
retain the full frame, including the margins cropped in the preview.
Alpine and Racing Bulls share the Red Bull chassis.

| Model | Front three-quarter | Rear | Driver | Floor |
| --- | --- | --- | --- | --- |
| Aston Martin AMR26 | [Full car](astonmartin/full-car.png) | [Rear wing](astonmartin/rear-wing.png) | [Cockpit](astonmartin/cockpit.png) | — |
| Audi R26 | [Full car](audi/full-car.png) | [Rear wing](audi/rear-wing.png) | [Cockpit](audi/cockpit.png) | [Side](audi/side.png) |
| Cadillac MAC-26 | [Full car](cadillac/full-car.png) | [Rear wing](cadillac/rear-wing.png) | [Cockpit](cadillac/cockpit.png) | — |
| Ferrari SF-26 | [Full car](ferrari/full-car.png) | [Rear wing](ferrari/rear-wing.png) | [Cockpit](ferrari/cockpit.png) | [Side](ferrari/side.png) |
| Haas VF-26 | [Full car](haas/full-car.png) | [Rear wing](haas/rear-wing.png) | [Cockpit](haas/cockpit.png) | — |
| McLaren MCL40 | [Full car](mclaren/full-car.png) | [Rear wing](mclaren/rear-wing.png) | [Cockpit](mclaren/cockpit.png) | — |
| Mercedes W17 | [Full car](mercedes/full-car.png) | [Rear wing](mercedes/rear-wing.png) | [Cockpit](mercedes/cockpit.png) | — |
| Redbull RB22 | [Full car](redbull/full-car.png) | [Rear wing](redbull/rear-wing.png) | [Cockpit](redbull/cockpit.png) | [Side](redbull/side.png) |
| Williams FW48 | [Full car](williams/full-car.png) | [Rear wing](williams/rear-wing.png) | [Cockpit](williams/cockpit.png) | — |

## Matching a capture

Use the full-detail car with HUD, motion blur and depth of field disabled.
Start with a static studio capture and save game images separately. Align the
wheel centres, silhouette and wing edges before comparing the paint highlights,
dark carbon, tyre sheen, visor reflections and shadows beneath the floor.
These images were captured during the rigging pass. Small mesh differences
can remain around the flap fittings. A different sky or camera on track will
also change the reflections.

All coordinates are in metres in Blender space. The nose points along −Y
and +Z is up. Map (x, y, z) to (x, z, −y) for the exported glTF. Aim the
camera at the target with no roll. The sensor is 36 mm wide, horizontal fit
for these landscape frames. Steering, spin and suspension travel are zero.

| View | Frame | Camera | Target | Lens | Aero |
| --- | --- | --- | --- | --- | --- |
| Full car | 930 × 502 | (6.45, −5.80, 2.45) | (0, −0.30, 0.47) | 55 mm | Open |
| Rear wing | 930 × 623 | (0.90, 4.43, 1.32) | (0, 2, 0.65) | 55 mm | Open |
| Cockpit | 930 × 623 | (1.57, −1.14, 1.42) | (0, −0.32, 0.68) | 60 mm | Open |
| Side | 1040 × 561 | (10, −0.26, 0.65) | (0, −0.18, 0.54) | 60 mm | Closed |

## Studio

Blender 5.3.1 Cycles on CUDA, 12 samples, denoising enabled, two bounces,
1024 px texture limit. AgX with no additional look, exposure 0, gamma 1,
sRGB output. World RGB (0.32, 0.37, 0.46). The 100 m ground plane sits at
Z = −0.001 with material diffuse RGB (0.105, 0.12, 0.13).

All three white square area lights point at (0, 0, 0.30).

| Position | Blender power | Size |
| --- | --- | --- |
| (2.5, −4, 3) | 310 W | 2 m |
| (−2.2, −3, 1.8) | 135 W | 1.7 m |
| (0, 3, 3) | 410 W | 2.4 m |

Run `sha256sum -c SHA256SUMS` in this directory to verify the original files.
The hashes protect the reference set. Compare new game captures visually.

## Credits

Team models by Dave Love (Tyler_Dave), [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).
The [source list](../../../tools/car/gen26_teams.json) links each original.
The [conversion notes](../../../tools/car/GEN26.md) cover the changes to
geometry, drivers, rigs and materials. See [third-party notices](../../../LICENSING.md).

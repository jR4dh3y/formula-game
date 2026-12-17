# Formula Game — F1 Racecraft

A Rust and Bevy racing game focused on GEN26 cars at Spa-Francorchamps, with configurable driving aids, AI opponents and three camera views.

![Previous modern-car build at Spa-Francorchamps in chase view](docs/screenshots/spa-chase.png)

## Download and play

Download the [latest release](https://github.com/jR4dh3y/formula-game/releases/latest) for Linux or Windows. Version 2.1.0 includes Spa-Francorchamps and the GEN26 field.

Linux builds require a desktop on kernel 6.1 or newer and a Vulkan-capable GPU
with a working system driver. The Windows build requires 64-bit Windows 10/11,
a Vulkan-capable GPU with its current driver, and 1.5 GB of temporary space.
See [the Windows build guide](tools/package/WINDOWS.md) for launcher details.

Pushing a version tag such as `v2.1.0` after updating the workspace version in
`Cargo.toml` automatically builds these packages and publishes them to a GitHub
Release. The build workflow can also be run manually to produce downloadable
workflow artifacts without publishing a release.

Replace `VERSION` with the version in the downloaded filename.

```sh
chmod +x F1-Racecraft-VERSION-linux-x86_64.AppImage
./F1-Racecraft-VERSION-linux-x86_64.AppImage
```

The AppImages fall back to extraction if FUSE mounting is unavailable. Verify a
download with `sha256sum --check --ignore-missing SHA256SUMS`.

## What you can do

- Race GEN26 at Spa against up to 15 AI opponents.
- Set race length, grid position, tyres, and front/rear wings.
- Choose Beginner, Balanced, or Unassisted driving, with separate steering, braking, traction, and stability aids.
- Switch between cockpit, TV pod, and chase cameras, and save camera positions per car.
- Choose digital or analog instruments, full-circuit or nearby minimaps, and graphics presets.
- Preview and select a V6 turbo hybrid, V8, V10 or V12 engine sound and adjust the mix.

Choose **Garage**, leave Beginner assists enabled, and
select Start race. Hold **W** to accelerate, use **A/D** to steer and **S** to brake.
**F** (gamepad **B**) requests overtake or boost. **H** (D-pad down) toggles harvest.
**Esc** opens the pause menu. **C** cycles cameras and **R** recovers the car.

![Race home with Spa, driver and current race settings](docs/screenshots/race-home.jpg)

## Earlier builds

RB6 cockpit at Spa, captured from the normal AppImage:

![RB6 cockpit and steering-wheel dashboard at Spa](docs/screenshots/spa-cockpit.png)

Race setup in an earlier Spa-only build:

![Race setup with Spa and both car choices](docs/screenshots/race-setup.png)

HUD and minimap settings:

![Digital and analog HUD and minimap settings](docs/screenshots/hud-settings.png)

These are captures from the game, not concept renders.

## Multiplayer

Multiplayer supports 16-driver host/join rooms, owner-controlled rules,
AI takeover, local prediction and a headless UDP/WebSocket server.
[Host on Render](docs/render.md) and join with `wss://your-service.onrender.com`. See
[setup, platform packages and verification limits](docs/multiplayer.md).

```sh
cargo run --release -p f1-the-game -- --assets ./assets --car gen26 --host 7777 --name Alice
cargo run --release -p f1-the-game -- --assets ./assets --car gen26 --join 192.168.1.20:7777 --name Bob
```

## Development

The Bevy 0.20 client runs a deterministic 360 Hz simulation.

### Run from source

Install Rust 1.97.1 or newer and your platform's Bevy build dependencies. On Linux this includes a Vulkan driver, development libraries for Wayland/X11, ALSA and udev, and a linker.

```sh
cargo run --release -p f1-the-game -- --assets /path/to/assets --auto-gears
```

The active asset tree is generated separately. Use [the Blender workflow](tools/track/README.md) to build Spa and GEN26. The release workflow takes a single assets ZIP from the repository variable `SPA_GEN26_ARCHIVE_URL`. Create it with `python tools/package/pack_release_assets.py assets spa-gen26.zip`. Commit the printed SHA-256 as `ASSET_ARCHIVE_SHA256` in `.github/workflows/release.yml` when updating the assets. The ZIP contains these paths.

```text
assets/
  tracks/spa/{track.json,collision.bin,visual.glb}
  cars/gen26/{car.json,car.glb,car_lod1.glb,teams.json}
  cars/gen26/teams/<team>/{car.json,car.glb,car_lod1.glb}
```

The game loads glTF directly through Bevy. Simulation coordinates are +Z forward, +Y up and +X left, in metres.

From **Race**, start immediately or select **Edit race** to change weather, laps, opponents and grid position. In **Garage**, select **Team & driver** to choose your entry and **Tyres & wings** to tune the car. **Driving** groups assists, controls and cameras. **Settings** contains the HUD, sound, graphics, image effects and benchmark. Use Page Up and Page Down or the gamepad bumpers to change pages. Use `--quick-race --team ferrari --driver leclerc` to skip the menu.

### GEN26 energy

In **Garage → Power unit**, select **Engine only** to give the whole offline GEN26 grid a sustained 500 kW V6 and taller upper gears at the next race start. Active aero stays automatic with a smaller drag reduction in straight mode. The radial gauge shows the moving wing in both power modes. The digital display keeps its aero text. Select **Hybrid** to restore the 390 kW engine and 350 kW MGU-K. The command-line equivalent is `--engine-only`. Online races use the shared hybrid rules.

| Mode | How it works |
| --- | --- |
| Normal | Charge and speed determine deployment. REGEN shows actual recovery under braking or on lift. CLIP means the generator is taking power from the engine at full throttle. FULL and LIMIT explain why braking cannot add charge. |
| Boost | Press F or B to request more power from the battery. Braking or pressing again ends Boost. It can spend the reserve and override automatic clipping. |
| Overtake | At Spa, cross detection at 6,745 m less than one second behind another car. At 6,885 m, READY means F or B can select the higher-speed map. Auto overtake selects it on acceleration. Eligibility lasts until the next activation check. Press F or B again for Boost while using that map. |
| Harvest | H or D-pad down stops deployment and trades engine power for charge above 120 km/h at full throttle. Toggle again to exit. Charging stops at the battery or lap limit. |

**Overtake anywhere** bypasses detection offline. The 4 MJ battery and lap limits still apply. Both AI styles operate the same battery and switches. Drivers vary how much charge they save and how readily they attack. New offline races vary driver traits and braking errors. Benchmarks and deterministic captures keep their seed.

The [Belgian GP power unit sheet](https://www.fia.com/system/files/decision-document/2026_belgian_grand_prix_-_power_unit_information.pdf#page=2) sets 8.5 MJ of race recovery per lap, rising to 9 MJ with Overtake. Drivers must recover that extra energy. The game uses the [FIA speed curves](https://www.fia.com/system/files/documents/fia_2026_f1_regulations_-_section_c_technical_-_iss_21_-_2026-10-19.pdf#page=64) and [detection rules](https://www.fia.com/system/files/documents/fia_2026_f1_regulations_-_section_b_sporting_-_iss_09_-_2026-10-01.pdf#page=66). Normal deployment ends at 345 km/h and Overtake at 355 km/h. Both use the reduced curve between 2,400 and 4,900 m. The game approximates power-limited periods, [Boost demand](https://www.fia.com/news/refinements-2026-fia-formula-1-regulations-agreed-all-stakeholders) and charging strategy. It does not simulate the complete FIA ECU.

Sun shadows cover 120 m on Low, 240 m on Medium, 320 m on High and 480 m on Ultra. Use `--shadow-distance 600` for maximum range on any preset. Medium and above use four overlapping cascades.

High keeps temporal anti-aliasing, four sun-shadow cascades,
contact shadows, medium ambient occlusion, speed-scaled motion blur, runtime asphalt grain/roughness,
paired, broken rubber tracks that darken near braking zones, and wheel smoke, grass/gravel dust, skid marks and
compression sparks. Bloom is opt-in. Medium reduces motion blur and uses smaller effect
budgets. Low disables the new material and surface effects. Ultra uses high SSAO, 4096
shadow maps and four shadow cascades. Full-resolution textures are a separate
Texture detail choice: they add about 800 MB of video memory and exhaust a 4 GB
card that a desktop is also using. Motion blur stops at depth boundaries to keep
tyres and suspension separate from passing kerbs and grass. It scales with speed and
remains individually adjustable on every preset.

Graphics → Asphalt detail, Light & reflections, Camera motion and Smoke & sparks can
be toggled separately. Camera → Chase dynamics controls speed pullback, FOV expansion,
load sway and corner lead, saved per car. Vibration stays separately adjustable.
Sparks use high-speed kerb load or suspension/ground lag as a compression proxy;
the sim does not expose physical plank clearance. Effects use race time and bounded
budgets, including nearby AI. Source assets are not rewritten.

**Graphics** groups settings under Image, Shadows and Track. **Image effects** contains Lens and Colour. Use the arrows on a row to cycle through its values. Quick changes are grouped before rendering. The first live change freezes the old frame on the left. Texture detail applies at the next race start. Drag the divider to compare, or select 2× or 4× and drag the image away from the divider to pan. Undo restores the row's original settings. Selecting a different row starts a fresh comparison.

**Full screen** expands the same view in offline play. Choose another setting directly in the bottom bar. Keep saves the changes, and Cancel or Esc restores the settings from the moment you opened the expanded view. The preview uses the current scene. For example, pause in the cockpit to inspect the mirrors. Motion and particle effects depend on what is happening on track. Texture resolution changes may need a new race to finish applying. The command-line preset flag is `--graphics low|medium|high|ultra` (High by default).

Leaving the window during a race opens the pause menu, and rendering is throttled while the window is unfocused.

Both HUD layouts and wheel dashboards average telemetry on physics ticks. Speed and RPM use a 100 ms window, gaps and tyre/aero readouts use 250 ms, and the best-lap delta uses 200 ms. Numbers refresh at 20 Hz; gears, pedals and warning lights stay immediate. Running clocks show tenths, while completed lap and sector times retain milliseconds. The timing strip keeps all three sector splits, marking old splits LAST until replaced. Position-change notices require 300 ms of continuous change with at least one metre clearance.

**Driver assists** has Beginner, Balanced and Unassisted presets. Beginner is the default, including automatic gears. Steering assistance works in two stages. Up to 50% it steadies the wheel and limits steering lock with speed, and you do all the steering; Balanced sits at 50%. Above 50% it also guides the car along the racing line when you release steering; strong manual steering overrides it. Corner braking anticipates bends and reduces a held accelerator only while adding brake pressure. It preserves your throttle input when it is not braking, including when pulling alongside another car. ABS, traction and stability are separate controls. When steering and stability are both at least 50%, a grip-based turn-in limit also prevents yaw overshoot; this limit switches on fully rather than blending with the slider. Beginner and Balanced engage it; Unassisted does not. Opposite lock remains available to catch slides. Above 50% stability, near-limit steering on racing surfaces builds low-speed yaw more gradually while retaining full steady cornering grip. At those settings, aided steering returns and countersteers faster than it turns in, reducing the delay when releasing the wheel or catching a slide. A centred gamepad stick releases its command immediately; keyboard steering retains its return ramp. You still control acceleration. The coloured racing line previews corner speed, and STEER / BRAKE indicators light up during interventions. Pause-menu changes apply immediately. Unassisted disables all aids and automatic shifting.

Aids and per-car camera positions persist in `$XDG_CONFIG_HOME/f1-racecraft/preferences.json` (or `~/.config/f1-racecraft/preferences.json`). `F1_SETTINGS` overrides the file. Explicit CLI aid settings override saved aids; `--quick-race` and capture runs use their CLI configuration without reading or writing preferences. Restart race replaces the current session; Resume race keeps it.

## Performance

For uncapped play at 1080p with High effects and the maximum shadow range, run

```sh
cargo run --release -p f1-the-game -- --quick-race --size 1920x1080 --graphics high --shadow-distance 600 --no-vsync
```

To measure the same settings, replace `--quick-race` with `--benchmark target/high-600`
and choose a fresh output directory for each run. The report includes the effective
video settings. Smoke and sparks depend on driving conditions.

On Linux with the NVIDIA driver under Wayland, the game presents through XWayland: NVIDIA's native Wayland presentation waits for each frame to finish before returning, which serialized CPU and GPU work (set `F1_WAYLAND=1` to keep native Wayland). Sky lighting is cached between weather and reflection region changes. The historical 115-to-236 fps comparison predates the current GEN22 graphics settings; it is not a current performance guarantee. Vertical sync is on by default; turn it off in Graphics or with `--no-vsync`.

- `--benchmark DIR` runs the comparison workload: the selected field, including an automated player,
  already moving and separated on the racing line, for 20 seconds. It checks the
  complete drive before opening the window and rejects contact or recovery.
  The measured drive must match that preflight exactly. Loading and warm-up
  are excluded, and VSync is disabled.
- Use the same `--benchmark-seed N` (default 24301), `--benchmark-start M`,
  track, car, camera, resolution and graphics preset for comparisons. Six
  seeded random sample times cover the run. Their exact states are rendered
  after timing, so PNG readback does not inflate frame times.
- Each fresh output directory contains `benchmark.json`, `frames.csv` and six
  PNGs. The report includes frame-time percentiles, 1% low FPS, workload state
  hashes and asset fingerprints. Changed asset fingerprints are expected when
  comparing visual changes; keep them equal when measuring code alone.
- `--benchmark-grid --benchmark DIR` measures the stationary default grid for
  20 seconds, retaining all cars and the player camera. Use it separately from
  the moving workload to check the packed field. Reports record physical render
  resolution, window size, field size and the selected asset fingerprints.
- `--frames N --capture FILE` remains a capture utility. Its old FPS log is
  diagnostic, not the repeatable moving benchmark.
- `F1_DETERMINISTIC=1` with a capture run advances exactly 1/60 s per frame and restarts temporal jitter with the race, so captures from different builds can be compared pixel by pixel.
- Settings → Graphics has presets plus detailed video settings (anti-aliasing, sharpening, shadows, ambient occlusion, sky, haze, texture detail, AI car detail and Bevy post-processing). Texture detail applies from the next race. Imported textures use BC7 on supported GPUs. The first load encodes and caches blocks in `$XDG_CACHE_HOME/f1-racecraft/bc7-v1`, or `~/.cache/f1-racecraft/bc7-v1`; later loads reuse them. `F1_VIDEO` takes a JSON `graphics::Video` and overrides the settings, including for `--frames` captures and benchmarks.
- `F1_PROFILE=1` logs per-pass CPU and GPU timings; `--features profile` writes a Chrome trace for ui.perfetto.dev.
- F3 shows frame rate and frame times in game.

The **Benchmark** tab in the main or pause menu launches this same workload in
a separate window, preserving your current race. It uses the selected circuit,
car, camera, graphics preset and current window resolution. When it finishes,
the tab shows average FPS, 1% low FPS, p95 frame time and a selectable output
folder under `$XDG_CACHE_HOME/f1-racecraft/benchmarks` (or
`~/.cache/f1-racecraft/benchmarks`). Sound is muted during the test.

```sh
cargo run --release -p f1-the-game -- --assets ./assets --track spa --car gen26 \
  --camera chase --size 1920x1080 --graphics high --mute \
  --benchmark "$HOME/.cache/racecraft-baseline" --benchmark-seed 24301
```

`tools/verify_benchmark.sh ASSETS NEW_OUTPUT_DIRECTORY` runs two identical
native Vulkan benchmarks on an isolated Weston display and verifies the
reports, screenshot files and repeated drive hashes. It requires Weston and
a Vulkan-capable GPU. Frame times can differ with GPU load and clock speed;
the repeatability check compares the workload, not a performance threshold.

`tools/verify_visuals.py perf OUTPUT` compares explicit `F1_VIDEO` effects-off and
preset settings at High and Low, twice each. Run it inside a 1920×1080 Weston
XWayland session, using the same options as `tools/verify_benchmark.sh`; the script
waits for other builds/game processes, records process/GPU evidence and video JSON,
and rejects a run if another build/game starts during measurement. `profile` adds
per-pass timing and pipeline/image-event traces; `ultra` checks the full preset.
`captures OUTPUT --replay-binary PATH` uses the compiled ignored
`visual_review::scripted_captures` test to save matched grid, 320 km/h, corner,
cockpit, braking, lock-up, grass excursion, compression-spark and storm scenes.
Build that test with `cargo test --release -p f1-the-game --no-run` and use the
printed `f1_the_game-*` executable. The replay uses real `Race::step` inputs and
writes wheel telemetry, effect kinds and camera bounds beside the PNGs.

`tools/verify_settings.sh ASSETS NEW_OUTPUT_DIRECTORY` checks all thirteen solo menu
pages, pause and camera-editor layouts at 1920×1080, 958×1078 and 640×600. It
clicks the Benchmark button on the wide layout, waits for the real child
process and report, and checks that the original race stays paused and intact.

## Portable Linux build

`CARGO_BUILD_JOBS=3 python3 tools/package/build_appimage.py` builds a single
`dist/F1-Racecraft-2.1.0-linux-x86_64.AppImage` containing the game, GEN26,
Spa, sound, fonts and runtime libraries. Send that file;
players do not need Rust, the repository, separate assets or FUSE installed.
They need an x86-64 Linux desktop (kernel 6.1+) and a working Vulkan GPU driver. The image
automatically extracts and runs when mounting is unavailable. See
[packaging notes](tools/package/README.md) for controls, rebuilding and provenance.

## Controls

| Action | Keyboard | Gamepad |
| --- | --- | --- |
| Throttle / brake | W / S | RT / LT |
| Steer | A / D | Left stick |
| Shift up / down | E or Shift / Q or Ctrl | RB or A / LB or X |
| Boost or overtake | F | B |
| Toggle harvest | H | D-pad down |
| Cycle camera | C | Y |
| Look around | Arrows: left / right pan all the way round, up / down tilt | Right stick points the view; pull back to look behind |
| Look back | B (hold) | Right stick back |
| Adjust camera against live scene | F4; F4 / Esc to resume | — |
| Cockpit / TV pod / third person | 1 / 2 / 3, or on-screen buttons | Cycle with Y |
| Recover to track | R | Back / Select |
| Pause menu / resume | Escape or P | Start |
| Mute / unmute | M | — |
| Frame-rate readout | F3 | — |
| Quit | Quit game in menu, or window close | Window close |

There are exactly three camera modes: seated cockpit, TV pod above the driver's head, and third-person chase. Use 1 / 2 / 3, C, or the Camera page. Free look works in all three and eases back ahead when released: the chase camera swings round the car, and the cockpit view turns the driver's head, leans out to the side and, turned right round, rises over the roll hoop to see behind. F4 pauses the race with a live camera preview: adjust height, forward position, pitch, field of view, vibration and horizon stabilization. Camera adjustments persist between sessions. **Driving → Camera → Reset chase view** restores just the third-person framing for the selected car. GEN26 uses a 2.4 m camera height, 6.55 m setback, 10.6° downward pitch and 47.5° field of view. Camera cuts reset temporal history; chase smoothing accounts for car velocity to avoid trailing farther behind at speed. `--manual-gears` disables automatic shifting. Keyboard steering and brake pressure are smoothed; gamepad steering has a deadzone and response curve.

The steering wheel turns with the interpolated steering angle. The player car uses a detailed cockpit and opponents use lighter models.

The HUD includes the timing tower, lap times, countdown lights, race messages, shift lights, speed, pedals, tyre temperatures/wear, lock-up/sliding indicators, aero effects, minimap and results.

Open **Settings → HUD** from the menu or the pause menu to choose between **Digital cockpit**, with illuminated segments and a neutral gear aperture, and **Analog telemetry**, with separate metal-rimmed RPM, speed, pedal and G-force instruments. Tyre temperatures and live tow/wake effects use needle gauges in both layouts. The unboxed minimap supports Full circuit and Nearby track modes. Driving-aid buttons, camera shortcut strips and map headings are omitted while racing; their settings and keyboard shortcuts remain available. The G-force plot uses one G per ring. Lap timing follows the selected instrument finish. Digital tyre wear sits beside each axle label; analog tyre temperatures appear only on the two-needle scale, with Front/Rear keys and wear below. Both layouts use live simulation data and leave the physical cockpit wheel visible.

The minimap setting is independent: **Full circuit** shows the whole field; **Nearby track** magnifies the road around the car with the road ahead pointing up, while compressing distant sections to keep the complete circuit visible. Neither mode uses a rectangular background or crops the track. Both choices apply immediately, survive new races, and are saved with your other preferences. Automated capture runs use the defaults and never write your preferences.

## Engine sound

GEN26 synthesizes a 1.6-litre turbo V6 from six firing pulses per two crank revolutions. Each bank feeds the exhaust and chassis resonances. Boost, turbine damping and intake noise change with load. The electric motor follows the car's simulated MGU-K power, including energy recovery at full throttle. In engine-only mode the motor is silent. Choose a sound in **Settings → Sound**, unmute, then press **Listen to engine** for a five-second run through three gears and a lift. Selecting a voice changes only the sound.

**Engine detail** adjusts your exhaust, air intake, gearbox and shifts, and V6 turbo and motor. Each slider covers 0–150%. Reset returns these layers to 100% and leaves the rest of the mix alone. Changes also apply during the preview.

The engine combines live cylinder pulses with short, overlapping waveforms synchronised to the crank. The generator measures spectra at six speeds under acceleration and lift, then synthesizes eight variations for each. Source recordings are the [2026 Ferrari V6 test lap](https://www.youtube.com/watch?v=9xUfxpFn2ro), [2013 V8 onboard](https://www.youtube.com/watch?v=CeKNb8IFzTM), [Ferrari F2004 V10](https://www.youtube.com/watch?v=VrQrlzN_Teo) and [Ferrari 412 T2 V12](https://www.youtube.com/watch?v=fKw7K3d1o7Q). To regenerate the embedded banks in `game/audio/engines`, run `python3 tools/audio/build_engine_grains.py REFERENCES` with NumPy and FFmpeg installed. The directory must contain the full audio tracks named `v6.webm`, `v8.webm`, `v10.webm` and `v12.webm`. Add `--cylinders 12` to rebuild only the V12 from `v12.webm`.

Upshifts briefly cut combustion. Downshifts blip the throttle. A selector click precedes the knock as torque returns. The cockpit mix brings out the intake, gearbox and tyre contact. Kerb strikes follow the side of the car that touches the kerb. The nearest three rival engines use stereo placement, distance filtering and Doppler shift. Press M to mute, or start with `--mute`.

**Settings → Sound → Proximity chat** switches nearby driver clips, music and team-coloured captions on or off. **Chat volume** is saved separately. Up to four rivals talk over one another at lights out. Cars within 24 metres can trade lines when they are within 16 metres of one another. Each spoken line is restricted to the recorded driver. Changing drivers cancels active speech and queued replies, and cars without a suitable recording stay quiet. Music and commentary follow their subject, including Lawson’s song. When a rival leaves range, its queued reply is dropped. A pass, dive, contact or spin can interrupt small talk. Sainz can sing as he passes, Verstappen brings the bass-boosted Dutch anthem and a Mercedes dive or impact triggers the team anthem. Incident reactions start within 30 metres and have a 12-second cooldown per driver. Voices pan with the camera, lose treble behind you, shift pitch with relative speed and fade out by 55 metres. Only visible sources get floating text. Playback is local in multiplayer.

The 17 personal MP3 clips can be rebuilt with `python tools/audio/prepare_radio.py /path/to/mp3s`. The 24 dialogue cuts use `python tools/audio/prepare_chatter.py /path/to/stems` with mono vocal WAVs named by video ID, aligned to the start of each Short. Additional driver recordings use `python tools/audio/prepare_drivers.py /path/to/videos` with local WebM files named by video ID. Only clips listed in `game/src/audio/radio.rs` are included in the game. All three tools use FFmpeg. Check recording rights before distributing a build.

No external audio assets are needed by the active sound system. The previous sampled voices remain under `game/audio/reference` and `game/audio/v8` with their existing credits, but are not played. Their conversion script remains under `tools/audio/`.

Export four 16-second listening demos covering idle, throttle blips, acceleration, shifts and braking.

```sh
cargo test -p f1-the-game export_engine_demos -- --ignored --nocapture
```

This writes `f1-engine-v6-hybrid.wav`, `f1-engine-v8.wav`, `f1-engine-v10.wav` and `f1-engine-v12.wav` to the system temporary directory (usually `/tmp`).

Track and car PNG textures receive linear-light mipmaps and 16× anisotropic filtering at load time. The loader uses the glTF normal map strength and adjusts distant mipmaps to keep thin cutouts such as fences and leaves visible. Trees, seated crowds and opponent cars fade between detail levels. Temporal antialiasing stabilizes fine detail. Camera changes reset its history to avoid carrying the old view into the new one.

GEN26 cars retain the metallic, roughness and clearcoat settings from their [Blender references](docs/verification/gen26-blender/README.md) in races and the setup preview. Tyres stay matte. Car contact shadows, short-range ambient occlusion, higher-resolution shadow maps and additional daylight fill help the cars sit on the track. Chase and onboard views use tighter framing.

## Verify

```sh
cargo test --workspace --lib --bins
# Both HUDs and both map modes, menu radio input, wide/tall captures and saved preferences:
XDG_RUNTIME_DIR=/run/user/$(id -u) tools/verify_hud.sh
F1_TEST_ASSETS=/path/to/assets cargo test -p f1-the-game spa_guidance -- --ignored --nocapture
F1_TEST_ASSETS=/path/to/assets cargo test -p racecraft-sim --test spa -- --nocapture
cargo run -p f1-the-game -- --assets /path/to/assets --frames 180 --capture /tmp/f1-bevy.png
# Full renderer check with injected controls, camera editor and twelve screenshots:
F1_TEST_ASSETS=/path/to/assets cargo test -p f1-the-game rendered_game_flows -- --ignored --nocapture
# Render one full Spa lap and test recovery on a Vulkan display
F1_TEST_ASSETS=/path/to/assets F1_TEST_TRACK=spa F1_TEST_OUTPUT=/tmp/spa-proof cargo test -p f1-the-game rendered_track_lap -- --ignored --nocapture
# Check menu input, live aids and Spa race launches
F1_TEST_ASSETS=/path/to/full/original/assets cargo test -p f1-the-game rendered_menu_and_track_selection -- --ignored --nocapture
F1_TEST_ASSETS=/path/to/assets cargo test -p f1-the-game --test cli_exit -- --ignored --nocapture

# Audio device check (plays a brief engine sound):
cargo test -p f1-the-game live_engine_playback -- --ignored --nocapture
```

Capture counts frames after scene loading and exits after writing the image. Missing assets and screenshot-write errors return a failing exit code. Spa integration tests print a skip notice when no generated assets are available; use `F1_TEST_ASSETS` to run them against an external tree.

The ignored renderer tests need a Vulkan-capable display and converted assets.

The CLI exit test launches separate game processes, quits after 1 and 12 frames, captures the first frame, and checks a failed screenshot write. Pipeline compilation runs on Bevy's render thread to prevent early shutdown racing a background GPU compiler worker. First-use pipeline compilation can block a frame; this avoids the reproduced NVIDIA teardown crash.

## Code

Bevy is the sole active game engine. Keep game rendering, input, UI, audio and cameras
in `game/`, physics and race rules in `sim/`, and asset tools in `tools/`.
The independent `archive/custom-engine/` workspace is frozen and excluded from normal builds.

- `game/`: Bevy app, glTF entities, input, three camera modes, daylight, menus and HUD through `bevy_egui`.
- `sim/`: renderer-independent physics, AI and race rules. Post-migration polish fixes reverse engine braking, repeated shifts during a torque cut, and stale crash dynamics after recovery while preserving tyre condition and timing.
- `tools/`: asset converters.
- `archive/custom-engine/`: complete frozen custom-engine workspace, excluded from the active build. Includes the legacy engine, client, simulation, lockfile and asset tools from the last custom-engine `main` revision.

See [MIGRATION.md](MIGRATION.md) for migration coverage and recorded verification limits. The historical gameplay design in [the archived handoff](archive/custom-engine/handoff.md) also describes future features; those are not all implemented.

## License

The project's original code is licensed under **GPL-3.0-or-later**. See
[LICENSE](LICENSE) for the full terms and [LICENSING.md](LICENSING.md) for scope
and separate third-party asset terms.

## Credits

Track and car assets retain their upstream ownership and attribution; see the
[asset conversion notes](tools/track/README.md). The repository's historical audio
sources have [reference credits](game/audio/reference/CREDITS.md) and
[V8 source credits](game/audio/v8/CREDITS_LICENSE.md); the active voices are procedural.
The 2026 team cars (`assets/cars/gen26`) are Dave Love's 2026 grid models
([Sketchfab: Tyler_Dave](https://sketchfab.com/Tyler_Dave/models)): RB22,
SF-26, W17, MCL40, AMR26, FW48, VF-26, R26 and MAC-26, each licensed
[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) and listed in
[tools/car/gen26_teams.json](tools/car/gen26_teams.json). They are converted
for the game: wheels and the rear-wing flap split into their own nodes, and
opponent copies decimated with textures capped at 2048 px. The bundled font uses the [SIL Open Font License](game/fonts/OFL.txt).
AppImages include runtime package metadata and applicable license texts; see the
[packaging notes](tools/package/README.md).

### Dry weather skies

**Grid** opens from the race details and offers **Clear sky** and **Storm**. Storm darkens the sky and
scene, with occasional lightning and delayed thunder. Both modes keep the
track dry and leave tyre grip unchanged. Thunder uses the Sound effects and
Master controls, follows mute, and stops while paused.

Use `--weather clear` or `--weather storm` for quick races, captures and
benchmarks. Interactive launches remember the selected weather; an explicit
CLI choice overrides it. The CC0 Poly Haven cubemaps are embedded in the
executable, including packaged builds. Sources, credit and conversion steps
are in [game/sky/CREDITS.md](game/sky/CREDITS.md).

### Offline driver progression

Clean driving builds a points chain up to ×5. Passes use the HUD's confirmed
position changes; tow, close racing, speed marks, clean sectors/laps and personal
bests also score. Four quiet seconds bank the chain. Contact, recovery and leaving
the track lose the pending chain. Finished races add to your career score and record finishes, wins against opponents,
and personal best laps. Existing saves retain their points and times. Driver records live beside preferences in
`progress.json`; quick races, captures, benchmarks and `F1_SETTINGS` overrides
never read or write records.

Press Z or click the right stick to return to a recent snapshot, losing the chain,
then wait for the two-second resume pause. You can disable rewind under **Driver assists**.
Hold T or the left stick for 1.5 seconds to restart. In the pause menu,
**Restart race** keeps the current grid and **Race with changes** uses the new setup.
The results screen shows provisional standings until the field finishes or the
grace period expires. Use left/right or LB/RB to review points, Enter or A to
race again, or Esc or B to return to race setup. You can also race one more lap
on the same grid, up to 30 laps. These controls and rewards are offline only. Rewind is disabled for capture and benchmark runs.

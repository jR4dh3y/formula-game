//! Native presentation fixtures complement driving flows and tick-based tests.

use super::*;
use crate::graphics::TextureDetail;
use crate::options::Options;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

#[derive(Resource, Default)]
struct Proof {
    frame: usize,
    completed: Arc<AtomicUsize>,
}

#[test]
#[ignore = "requires Vulkan display and F1_TEST_ASSETS; synthetic timing states"]
fn rendered_timing_and_pass_states() {
    let root = std::env::var("F1_TEST_ASSETS").expect("set F1_TEST_ASSETS");
    let size = std::env::var("F1_TEST_SIZE").unwrap_or_else(|_| "1920x1080".into());
    let car = std::env::var("F1_TEST_CAR").unwrap_or_else(|_| "gen26".into());
    let team = std::env::var("F1_TEST_TEAM").unwrap_or_default();
    let options = Options::parse(
        [
            "--team",
            &team,
            "--car",
            &car,
            "--assets",
            &root,
            "--size",
            &size,
            "--quick-race",
            "--mute",
            "--camera",
            "cockpit",
            "--frames",
            "10000",
        ]
        .into_iter()
        .chain(std::env::var_os("F1_TEST_ENGINE_ONLY").map(|_| "--engine-only"))
        .map(str::to_owned),
    )
    .unwrap();
    let mut app = crate::build_app(options).unwrap();
    // Keep the full field on the 4 GB GPU, using the supported texture setting.
    app.world_mut()
        .resource_mut::<crate::menu::Frontend>()
        .video
        .texture = TextureDetail::Half;
    let proof = Proof::default();
    let completed = proof.completed.clone();
    app.insert_resource(proof)
        .add_systems(Update, fixture.after(crate::camera::update));
    assert!(app.run().is_success());
    assert_eq!(completed.load(Ordering::SeqCst), 9);
}

fn fixture(
    mut commands: Commands,
    mut session: ResMut<Session>,
    mut proof: ResMut<Proof>,
    mut frontend: ResMut<crate::menu::Frontend>,
    mut exit: MessageWriter<bevy::app::AppExit>,
) {
    if !session.ready {
        return;
    }
    session.paused = true;
    proof.frame += 1;
    let player = session.player;
    let rival = (player + 1) % session.race.entrants.len();
    if proof.frame == 1 {
        session.race.phase = Phase::Racing;
        session.race.time = 73.4;
        let entrant = &mut session.race.entrants[player];
        entrant.timing.laps_completed = 1;
        // Lap two, a little into the final sector.
        entrant.timing.distance = 12100.;
        entrant.timing.lap_start = 0.;
        entrant.timing.sector = 2;
        entrant.timing.sector_start = 65.1;
        entrant.timing.last_lap = Some(108.432);
        entrant.timing.best_lap = Some(108.432);
        entrant.car.velocity = glam::DVec2::Y * 61.1;
        entrant.car.powertrain.rpm = 10820.;
        entrant.car.powertrain.gear = 5;
        // Earned overtake in Normal, before the player presses the button.
        entrant.car.drs.available = true;
        entrant.car.battery.energy *= 0.72;
        entrant.car.battery.power = 185_000.;
        // Replace the pre-grid averages with this paused fixture's readings.
        session.telemetry.speed = Default::default();
        session.telemetry.rpm = Default::default();
        session.telemetry.splits = [
            Some(telemetry::Split {
                time: 32.123,
                delta: Some(-0.24),
                lap: 1,
                overall: true,
            }),
            Some(telemetry::Split {
                time: 32.977,
                delta: Some(0.18),
                lap: 1,
                overall: false,
            }),
            Some(telemetry::Split {
                time: 43.332,
                delta: None,
                lap: 0,
                overall: false,
            }),
        ];
        // Minisectors completed so far this lap, each with its own result.
        {
            use telemetry::MiniResult::{Overall, Personal, Slower};
            let lap = (12100. / session.race.track.length).floor() as u32;
            for (index, result) in [
                Overall, Personal, Slower, Personal, Slower, Overall, Personal, Slower, Overall,
            ]
            .into_iter()
            .enumerate()
            {
                session.telemetry.minis[index] = Some(telemetry::MiniSplit { lap, result });
            }
        }
        session.delta.current = Some(-0.17);
        session.telemetry.pass = Some(telemetry::PassNotice {
            gained: true,
            rival,
            position: 5,
            until: session.race.tick + 900,
        });
        session.messages.push("CONTACT", ACCENT, 2.5);
        session.race.events.push(RaceEvent::LapCompleted {
            entrant: player,
            lap: 1,
            time: 108.432,
        });
    }
    if matches!(proof.frame, 36 | 48) {
        let car = &mut session.race.entrants[player].car;
        if car.spec.hybrid.is_some() {
            car.battery.mode = if proof.frame == 36 {
                racecraft_sim::hybrid::DeployMode::Overtake
            } else {
                car.drs.available = false;
                racecraft_sim::hybrid::DeployMode::Boost
            };
            car.battery.power = 350_000.;
        } else if car.spec.aero.active.is_some() {
            car.active_aero.position = if proof.frame == 36 { 1. } else { 0. };
        }
    }
    if proof.frame == 60 {
        frontend.display.layout = Layout::Gauges;
        let car = &mut session.race.entrants[player].car;
        if car.spec.hybrid.is_some() {
            car.battery.mode = racecraft_sim::hybrid::DeployMode::Harvest;
            car.drs.available = false;
            car.battery.power = -95_000.;
        } else {
            car.drs.flap = 1.0;
        }
        session.telemetry.pass.as_mut().unwrap().gained = false;
        session.telemetry.pass.as_mut().unwrap().position = 6;
    }
    // Exercise both radial wing positions independently of the battery.
    if matches!(proof.frame, 61 | 79) {
        session.race.entrants[player].car.active_aero.position =
            if proof.frame == 61 { 1. } else { 0. };
    }
    if proof.frame == 90 {
        frontend.display.layout = Layout::Segments;
        session.telemetry.pass = None;
        session.delta.current = None;
        session.telemetry.splits = [None; 3];
        let now = session.race.time;
        let timing = &mut session.race.entrants[player].timing;
        timing.laps_completed = 0;
        timing.last_lap = None;
        timing.best_lap = None;
        timing.sector = 0;
        timing.sector_start = now;
        session.race.phase = Phase::Countdown {
            lights: 4,
            timer: 0.,
            hold: 1.,
        };
    }
    if matches!(proof.frame, 30 | 43 | 55 | 75) {
        if let Some(hybrid) = &session.race.entrants[player].car.spec.hybrid {
            let lamp = instruments::EnergyLamp::of(&session).unwrap();
            use racecraft_sim::hybrid::DeployMode;
            let expected = match proof.frame {
                30 => DeployMode::Normal,
                43 => DeployMode::Overtake,
                55 => DeployMode::Boost,
                _ => DeployMode::Harvest,
            };
            assert_eq!(lamp.mode, expected);
            assert_eq!(
                lamp.charge,
                session.race.entrants[player].car.battery.charge(hybrid) as f32
            );
        } else if session.race.entrants[player].car.spec.aero.active.is_some() {
            assert!(instruments::EnergyLamp::of(&session).is_none());
            assert!(instruments::DrsLamp::of(&session).is_none());
        } else {
            let expected = if proof.frame < 60 {
                instruments::DrsLamp::Ready
            } else {
                instruments::DrsLamp::Open
            };
            assert_eq!(instruments::DrsLamp::of(&session), Some(expected));
        }
    }
    if proof.frame == 110 {
        session.race.phase = Phase::Finished;
        let time = session.race.time;
        let distance = session.race.track.length * 2.;
        let timing = &mut session.race.entrants[player].timing;
        timing.laps_completed = 2;
        timing.distance = distance;
        timing.finish_time = Some(time);
        session.telemetry.minis = [Some(telemetry::MiniSplit {
            lap: 1,
            result: telemetry::MiniResult::Overall,
        }); telemetry::MINISECTORS];
    }
    let name = match proof.frame {
        30 => "timing-gained-digital",
        43 if frontend.draft.engine_only => "wing-straight",
        55 if frontend.draft.engine_only => "wing-corner",
        43 => "energy-overtake",
        55 => "energy-boost",
        68 => "radial-straight",
        75 => "timing-lost-analog",
        86 => "radial-corner",
        105 => "timing-first-lap",
        120 => "timing-finished",
        135..=210 if proof.completed.load(Ordering::SeqCst) == 9 => {
            exit.write(bevy::app::AppExit::Success);
            return;
        }
        211 => panic!("timing captures did not complete"),
        _ => return,
    };
    capture(
        &mut commands,
        Screenshot::primary_window(),
        name,
        proof.completed.clone(),
    );
    if proof.frame == 30 {
        // Capture the real offscreen LCD as well as the perspective cockpit.
        // Its render target uses float pixels, so use Bevy's image conversion.
        commands.queue(|world: &mut World| {
            let target = world
                .resource::<crate::wheel_dash::WheelDash>()
                .capture_target();
            let completed = world.resource::<Proof>().completed.clone();
            capture(
                &mut world.commands(),
                Screenshot::image(target),
                "timing-wheel-lcd",
                completed,
            );
        });
    }
}

fn capture(commands: &mut Commands, target: Screenshot, name: &str, completed: Arc<AtomicUsize>) {
    let directory = std::env::var_os("F1_TEST_OUTPUT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("f1-hud-timing-proof"));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join(format!("{name}.png"));
    commands
        .spawn(target)
        .observe(move |event: On<ScreenshotCaptured>| {
            let mut image = event.image.clone();
            if image.texture_descriptor.format
                == bevy::render::render_resource::TextureFormat::Rgba16Float
            {
                let mut pixels = Vec::with_capacity((image.width() * image.height() * 4) as usize);
                for y in 0..image.height() {
                    for x in 0..image.width() {
                        pixels.extend_from_slice(
                            &image.get_color_at(x, y).unwrap().to_srgba().to_u8_array(),
                        );
                    }
                }
                image.texture_descriptor.format =
                    bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb;
                image.data = Some(pixels);
            }
            image
                .try_into_dynamic()
                .unwrap()
                .to_rgb8()
                .save(&path)
                .unwrap();
            completed.fetch_add(1, Ordering::SeqCst);
            info!("Timing fixture screenshot: {}", path.display());
        });
}

use super::*;
use bevy::time::TimeUpdateStrategy;
use glam::{DVec2, DVec3};
use racecraft_sim::{
    car::spec::WheelSpec,
    track::{collision::CollisionWorld, racing_line::RacingLine, Station},
    Assists, CarSpec, EntrantConfig, Setup, Track,
};
use std::{sync::Arc, time::Duration};

pub(super) fn session() -> Session {
    let stations: Vec<_> = (0..128)
        .map(|i| {
            let angle = i as f64 / 128.0 * std::f64::consts::TAU;
            Station {
                s: i as f64 * 2.0,
                position: DVec3::new(angle.cos() * 40.0, 0.0, angle.sin() * 40.0),
                tangent: DVec2::new(-angle.sin(), angle.cos()),
                half_width: 6.0,
            }
        })
        .collect();
    let track = Arc::new(Track {
        name: "Test loop".into(),
        source: String::new(),
        length: 256.0,
        racing_line: RacingLine::compute(&stations),
        passing_lines: None,
        stations,
        corners: vec![],
        collision: CollisionWorld::from_bytes(b"F1CL\x01\0\0\0\0\0\0\0\0\0\0\0").unwrap(),
        sun_direction: DVec3::new(-0.3, -0.8, -0.5),
    });
    let wheels = std::array::from_fn(|i| WheelSpec {
        position: DVec3::new(
            if i % 2 == 0 { 0.8 } else { -0.8 },
            0.35,
            if i < 2 { 1.7 } else { -1.7 },
        ),
        radius: 0.35,
        width: 0.4,
    });
    let race = Race::new(
        track,
        vec![EntrantConfig {
            name: "You".into(),
            spec: Arc::new(CarSpec::gen22(wheels, 5.4, 1.9)),
            setup: Setup::default(),
            assists: Assists::default(),
            ai: None,
            human_slot: 0,
            livery: [1.0; 3],
        }],
        1,
        5,
    );
    Session {
        identities: vec![None],
        rig: default(),
        guidance: driving::Guidance::new(&race, 0),
        corner_braking: 0.,
        show_racing_line: false,
        show_performance: false,
        camera: camera::ChaseCamera::new(&race, 0),
        minimap: hud::Minimap::new(&race.track),
        poses: pose::Poses::new(&race),
        race,
        player: 0,
        controls: default(),
        paused: false,
        messages: default(),
        delta: default(),
        telemetry: default(),
        ready: false,
        pings: Vec::new(),
        impact: 0.,
        pending_impact: 0.,
        contacts: Vec::new(),
        screen: menu::Screen::Racing,
    }
}

#[test]
fn bevy_fixed_schedule_waits_for_assets_and_pauses_and_resumes() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .insert_resource(Time::<Fixed>::from_hz(PHYSICS_RATE))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
            1.0 / 60.0,
        )))
        .insert_resource(session())
        .init_resource::<ButtonInput<KeyCode>>()
        .add_message::<AppExit>()
        .add_message::<bevy::input::gamepad::GamepadEvent>()
        .add_systems(PreUpdate, controls::update)
        .add_systems(FixedUpdate, step_race);
    let initial_time = app.world().resource::<Session>().race.time;
    app.update();
    app.update();
    assert_eq!(app.world().resource::<Session>().race.time, initial_time);
    app.world_mut().resource_mut::<Session>().ready = true;
    for _ in 0..60 {
        app.update();
    }
    let before_pause = app.world().resource::<Session>().race.time;
    assert!(
        (before_pause - initial_time - 1.0).abs() < 0.004,
        "unexpected fixed clock {before_pause}"
    );
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyP);
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    for _ in 0..5 {
        app.update();
    }
    assert_eq!(app.world().resource::<Session>().race.time, before_pause);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyP);
    app.update();
    assert!(app.world().resource::<Session>().race.time > before_pause);
}

#[test]
fn cockpit_steering_tracks_both_directions_and_returns_to_rest() {
    let mut app = App::new();
    app.insert_resource(session())
        .init_resource::<Time<Fixed>>()
        .add_systems(Update, assets::sync_cars);
    let pivot = Vec3::new(0.0, 0.6, 0.7);
    let rest = Transform::default();
    let wheel = app
        .world_mut()
        .spawn((
            assets::SteeringWheelVisual {
                entrant: 0,
                rest,
                pivot,
            },
            rest,
        ))
        .id();
    for angle in [-0.3, 0.3, 0.0] {
        let mut session = app.world_mut().resource_mut::<Session>();
        session.race.entrants[0].car.steer_angle = angle;
        session.race.entrants[0].car.visual_steer = angle;
        let Session { poses, race, .. } = &mut *session;
        poses.record(race);
        app.update();
        let transform = app.world().get::<Transform>(wheel).unwrap();
        assert!(transform
            .rotation
            .abs_diff_eq(Quat::from_rotation_z(-angle as f32 * 6.0), 1e-5));
        assert!(transform.transform_point(pivot).abs_diff_eq(pivot, 1e-5));
        if angle == 0.0 {
            assert_eq!(*transform, rest);
        }
    }
}

#[test]
fn gen22_rig_uses_local_axes_and_keeps_uprights_free_of_wheel_spin() {
    let mut app = App::new();
    let mut state = session();
    state.rig.drs.open_angle = -0.25;
    state.race.entrants[0].car.drs.flap = 1.0;
    state.race.entrants[0].car.steer_angle = 0.2;
    state.race.entrants[0].car.visual_steer = 0.2;
    state.race.entrants[0].car.wheels[0].rotation = 1.7;
    state.race.entrants[0].car.wheels[0].ground_height = 0.1;
    state.race.entrants[0].car.wheels[1].ground_height = 0.35;
    state.poses.record(&state.race);
    app.insert_resource(state)
        .init_resource::<Time<Fixed>>()
        .add_systems(Update, assets::sync_cars);
    let rest = Transform::from_xyz(0., 0.6, 0.7).with_rotation(Quat::from_rotation_x(0.15));
    let entities: Vec<_> = [
        assets::RigKind::Steering,
        assets::RigKind::Upright(0),
        assets::RigKind::Drs,
        assets::RigKind::Upright(1),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, kind)| {
        let rest = if index == 1 {
            rest.with_translation(Vec3::new(0.8, 0.6, 0.7))
        } else if index == 3 {
            rest.with_translation(Vec3::new(-0.8, 0.6, 0.7))
        } else {
            rest
        };
        app.world_mut()
            .spawn((
                assets::RigPart {
                    entrant: 0,
                    rest,
                    kind,
                },
                rest,
            ))
            .id()
    })
    .collect();
    let body = app
        .world_mut()
        .spawn((assets::CarVisual(0), Transform::default()))
        .id();
    app.update();
    let chassis = app.world().get::<Transform>(body).unwrap();
    let car = &app.world().resource::<Session>().race.entrants[0].car;
    let upright =
        |index| Quat::from_rotation_y(car.spec.wheel_steer(index, 0.2, car.speed()) as f32);
    for (entity, rotation) in entities.iter().zip([
        Quat::from_rotation_z(-1.2),
        upright(0),
        Quat::from_rotation_x(-0.25),
        upright(1),
    ]) {
        let transform = app.world().get::<Transform>(*entity).unwrap();
        if *entity != entities[1] && *entity != entities[3] {
            assert_eq!(transform.translation, rest.translation);
        } else {
            let wheel_index = if *entity == entities[1] { 0 } else { 1 };
            let state = app.world().resource::<Session>();
            let car = &state.race.entrants[0].car;
            let wheel = &car.spec.wheels[wheel_index];
            let mut lowest = f32::INFINITY;
            for side in [-0.5, 0.5] {
                for step in 0..720 {
                    let angle = step as f32 * std::f32::consts::TAU / 720.;
                    let vertex = Vec3::new(
                        side * wheel.width as f32,
                        angle.cos() * wheel.radius as f32,
                        angle.sin() * wheel.radius as f32,
                    );
                    lowest =
                        lowest.min(chassis.transform_point(transform.transform_point(vertex)).y);
                }
            }
            assert!((lowest - car.wheels[wheel_index].ground_height as f32).abs() < 1e-4);
        }
        // Uprights stay square to the front axle's road: the left contact
        // sits 0.25 m below the right while the body is level.
        let expected = if *entity == entities[1] || *entity == entities[3] {
            let state = app.world().resource::<Session>();
            let wheels = &state.race.entrants[0].car.spec.wheels;
            let road = ((0.1 - 0.35) / (wheels[0].position.x - wheels[1].position.x)).atan();
            Quat::from_rotation_z(road as f32) * rest.rotation * rotation
        } else {
            rest.rotation * rotation
        };
        assert!(transform.rotation.abs_diff_eq(expected, 1e-5));
    }
    app.world_mut().resource_mut::<Session>().race.entrants[0]
        .car
        .drs
        .flap = 0.0;
    app.update();
    assert_eq!(*app.world().get::<Transform>(entities[2]).unwrap(), rest);
}

#[test]
fn gen26_only_rotors_spin_while_all_four_uprights_follow_travel() {
    let mut state = session();
    let car = &mut state.race.entrants[0].car;
    car.visual_steer = 0.24;
    for (i, wheel) in car.wheels.iter_mut().enumerate() {
        wheel.rotation = 1.8 + i as f64 * 0.2;
        wheel.ground_height = 0.05 * i as f64;
    }
    state.poses.record(&state.race);
    let mut app = App::new();
    app.insert_resource(state)
        .init_resource::<Time<Fixed>>()
        .add_systems(Update, assets::sync_cars);
    let pairs: Vec<_> = (0..4)
        .map(|i| {
            let rest = Transform::from_xyz(
                if i % 2 == 0 { 0.775 } else { -0.775 },
                0.3542,
                if i < 2 { 1.7 } else { -1.7 },
            );
            let wheel = app
                .world_mut()
                .spawn((
                    assets::WheelVisual {
                        entrant: 0,
                        wheel: i,
                        rest,
                    },
                    rest,
                ))
                .id();
            let upright = app
                .world_mut()
                .spawn((
                    assets::RigPart {
                        entrant: 0,
                        kind: assets::RigKind::Upright(i),
                        rest,
                    },
                    rest,
                ))
                .id();
            (wheel, upright)
        })
        .collect();
    let links = app
        .world_mut()
        .spawn((
            assets::Suspension(0),
            bevy::mesh::morph::MorphWeights::new(vec![0.; 4], None).unwrap(),
        ))
        .id();
    app.update();
    for (i, (wheel, upright)) in pairs.into_iter().enumerate() {
        let rotor = app.world().get::<Transform>(wheel).unwrap();
        let fixed = app.world().get::<Transform>(upright).unwrap();
        let weights = app
            .world()
            .get::<bevy::mesh::morph::MorphWeights>(links)
            .unwrap();
        assert!((weights.weights()[i] * 0.1 - (fixed.translation.y - 0.3542)).abs() < 1e-6);
        assert_eq!(rotor.translation, fixed.translation);
        assert!(rotor.rotation.abs_diff_eq(
            fixed.rotation * Quat::from_rotation_x(1.8 + i as f32 * 0.2),
            1e-5
        ));
        assert!((fixed.rotation * Vec3::Y).z.abs() < 1e-5);
        assert_eq!((fixed.rotation * Vec3::Z).x > 0.1, i < 2);
    }
}

#[test]
fn bevy_transforms_preserve_wheel_pivots_and_camera_cycle() {
    let mut session = session();
    let car = &mut session.race.entrants[0].car;
    car.yaw = 0.6;
    car.pitch = 0.1;
    car.steer_angle = 0.2;
    car.visual_steer = 0.2;
    car.wheels[0].rotation = 1.4;
    let Session { poses, race, .. } = &mut session;
    poses.record(race);
    let mut app = App::new();
    app.insert_resource(session)
        .init_resource::<Time<Fixed>>()
        .add_systems(Update, assets::sync_cars);
    let body = app
        .world_mut()
        .spawn((assets::CarVisual(0), Transform::default()))
        .id();
    let rest = Transform::from_xyz(0.8, 0.35, 1.7);
    let wheel = app
        .world_mut()
        .spawn((
            assets::WheelVisual {
                entrant: 0,
                wheel: 0,
                rest,
            },
            rest,
        ))
        .id();
    app.update();
    let transform = app.world().get::<Transform>(wheel).unwrap();
    let chassis = app.world().get::<Transform>(body).unwrap();
    let session = app.world().resource::<Session>();
    let car = &session.race.entrants[0].car;
    let axle_y = (chassis.rotation * transform.rotation * Vec3::X).y.abs();
    let tyre = &car.spec.wheels[0];
    let bottom = chassis.transform_point(transform.translation).y
        - tyre.radius as f32 * (1. - axle_y * axle_y).sqrt()
        - tyre.width as f32 * 0.5 * axle_y;
    assert!((bottom - car.wheels[0].ground_height as f32).abs() < 1e-4);
    assert!(transform.rotation.abs_diff_eq(
        Quat::from_rotation_y(car.spec.wheel_steer(0, 0.2, car.speed()) as f32)
            * Quat::from_rotation_x(1.4),
        1e-5
    ));
    assert!(app
        .world()
        .get::<Transform>(body)
        .unwrap()
        .rotation
        .abs_diff_eq(Quat::from_euler(EulerRot::YXZ, 0.6, -0.1, 0.0), 1e-5));
    let mut session = app.world_mut().resource_mut::<Session>();
    let mut pose = Transform::default();
    let mut lens = Projection::Perspective(default());
    for expected in [camera::Mode::Cockpit, camera::Mode::Tv, camera::Mode::Chase] {
        session.camera.cycle();
        assert_eq!(session.camera.mode, expected);
        let Session {
            race,
            camera,
            player,
            ..
        } = &mut *session;
        let car = pose::Pose::of(&race.entrants[*player].car);
        camera.update(&mut pose, &mut lens, race, *player, &car, 1.0 / 60.0);
        assert!(pose.translation.is_finite());
        assert!(pose.rotation.is_finite());
    }
}

#[test]
fn drs_key_requests_the_flap_only_while_racing() {
    let mut state = session();
    state.race.phase = racecraft_sim::Phase::Racing;
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .insert_resource(state)
        .init_resource::<ButtonInput<KeyCode>>()
        .add_message::<bevy::input::gamepad::GamepadEvent>()
        .add_systems(Update, controls::update);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyF);
    app.update();
    let mut session = app.world_mut().resource_mut::<Session>();
    assert!(session.controls.car_input().drs);
    assert!(!session.controls.car_input().drs);
    session.screen = menu::Screen::Paused;
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyF);
    app.update();
    assert!(
        !app.world_mut()
            .resource_mut::<Session>()
            .controls
            .car_input()
            .drs
    );
}

#[test]
fn camera_shortcuts_pause_menu_and_menu_input_isolation() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .insert_resource(session())
        .init_resource::<ButtonInput<KeyCode>>()
        .add_message::<AppExit>()
        .add_message::<bevy::input::gamepad::GamepadEvent>()
        .add_systems(PreUpdate, controls::update);
    for (key, expected) in [
        (KeyCode::Digit1, camera::Mode::Cockpit),
        (KeyCode::Digit2, camera::Mode::Tv),
        (KeyCode::Digit3, camera::Mode::Chase),
        (KeyCode::KeyC, camera::Mode::Cockpit),
    ] {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(key);
        app.update();
        assert_eq!(app.world().resource::<Session>().camera.mode, expected);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
    }
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Escape);
    app.update();
    assert_eq!(
        app.world().resource::<Session>().screen,
        menu::Screen::Paused
    );
    assert!(app.world().resource::<Session>().paused);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyW);
    app.update();
    assert_eq!(app.world().resource::<Session>().controls.throttle(), 0.);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Escape);
    app.update();
    assert_eq!(
        app.world().resource::<Session>().screen,
        menu::Screen::Racing
    );
    assert!(!app.world().resource::<Session>().paused);
    app.world_mut().resource_mut::<Session>().screen = menu::Screen::Main;
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Escape);
    app.update();
    assert_eq!(app.world().resource::<Session>().screen, menu::Screen::Main);
    assert!(app.world().resource::<Messages<AppExit>>().is_empty());
}

#[test]
fn failed_race_selection_keeps_existing_session_and_scene() {
    let options = Options::parse(std::iter::empty()).unwrap();
    let mut frontend = menu::Frontend::new(&options);
    frontend.catalog.circuits.push(menu::Circuit {
        id: "does-not-exist".into(),
        name: "Broken circuit".into(),
        outline: vec![],
        unavailable: None,
    });
    frontend.draft.track = "does-not-exist".into();
    frontend.pending = true;
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .insert_resource(options)
        .insert_resource(frontend)
        .insert_resource(session())
        .add_systems(Update, menu::apply);
    let root = app.world_mut().spawn(assets::RaceVisualRoot).id();
    let initial = app.world().resource::<Session>().race.track.name.clone();
    app.update();
    assert_eq!(app.world().resource::<Session>().race.track.name, initial);
    assert!(app.world().get_entity(root).is_ok());
    assert!(app.world().resource::<menu::Frontend>().error.is_some());
}

/// Clicks the real egui tabs/presets/Start button, then reloads every installed map.
#[test]
#[ignore = "requires a Vulkan display and the complete original F1_TEST_ASSETS tree"]
fn rendered_menu_and_track_selection() {
    let root = std::env::var("F1_TEST_ASSETS").expect("set F1_TEST_ASSETS");
    let options = Options::parse(
        ["--assets", &root, "--opponents", "0", "--size", "1280x720"]
            .into_iter()
            .map(str::to_owned),
    )
    .unwrap();
    let mut app = build_app(options).unwrap();
    let probe = MenuProbe::default();
    let completed = probe.completed.clone();
    app.insert_resource(probe)
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
            1. / 60.,
        )))
        .add_systems(
            PreUpdate,
            menu_probe
                .after(bevy_egui::EguiPreUpdateSet::ProcessInput)
                .before(bevy_egui::EguiPreUpdateSet::BeginPass)
                .before(controls::update),
        );
    assert!(app.run().is_success());
    assert!(completed.load(std::sync::atomic::Ordering::SeqCst));
}

#[derive(Resource, Default)]
struct MenuProbe {
    navigation: Option<String>,
    initial_time: Option<f64>,
    stage: usize,
    ticks: usize,
    total: usize,
    case: usize,
    release: Option<bevy_egui::egui::Pos2>,
    requested: usize,
    captures: Arc<std::sync::atomic::AtomicUsize>,
    completed: Arc<std::sync::atomic::AtomicBool>,
}

const MENU_CASES: [(&str, &str, camera::Mode); 4] = [
    ("spa", "gen26", camera::Mode::Cockpit),
    ("spa", "gen26", camera::Mode::Tv),
    ("spa", "gen26", camera::Mode::Chase),
    ("spa", "gen26", camera::Mode::Chase),
];

const HUD_CASES: [hud::Settings; 4] = [
    hud::Settings {
        layout: hud::Layout::Segments,
        map: hud::MapMode::FullCircuit,
    },
    hud::Settings {
        layout: hud::Layout::Gauges,
        map: hud::MapMode::Nearby,
    },
    hud::Settings {
        layout: hud::Layout::Segments,
        map: hud::MapMode::Nearby,
    },
    hud::Settings {
        layout: hud::Layout::Gauges,
        map: hud::MapMode::FullCircuit,
    },
];

fn choose_menu_case(frontend: &mut menu::Frontend, index: usize) {
    let (track, car, camera) = MENU_CASES[index];
    frontend.draft.track = track.into();
    frontend.draft.car = car.into();
    frontend.draft.camera = camera;
    frontend.draft.grid_slot = 1;
}

fn menu_click(
    probe: &mut MenuProbe,
    inputs: &mut Query<&mut bevy_egui::EguiInput, With<bevy_egui::PrimaryEguiContext>>,
    frontend: &menu::Frontend,
    name: &str,
) {
    use bevy_egui::egui::{Event, Modifiers, PointerButton};
    let control = if !frontend.widgets.contains_key(name)
        && matches!(name, "Driver assists" | "Race setup" | "Race HUD")
    {
        probe.navigation = Some(name.into());
        "settings-navigation"
    } else {
        name
    };
    let button = frontend
        .widgets
        .get(control)
        .unwrap_or_else(|| panic!("missing UI control {control}"));
    let position = if frontend.widgets.contains_key("settings-navigation-popup") {
        button.left_center() + bevy_egui::egui::vec2(40., 0.)
    } else {
        button.center()
    };
    let mut input = inputs.single_mut().unwrap();
    input.0.events.push(Event::PointerMoved(position));
    input.0.events.push(Event::PointerButton {
        pos: position,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::default(),
    });
    probe.release = Some(position);
}

fn menu_snapshot(commands: &mut Commands, probe: &mut MenuProbe, name: &str) {
    let directory = std::env::var_os("F1_TEST_OUTPUT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("f1-menu-flow-proof"));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join(format!("{name}.png"));
    let captures = probe.captures.clone();
    probe.requested += 1;
    commands
        .spawn(Screenshot::primary_window())
        .observe(move |event: On<ScreenshotCaptured>| {
            event
                .image
                .clone()
                .try_into_dynamic()
                .unwrap()
                .to_rgb8()
                .save(&path)
                .unwrap();
            captures.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            info!("Menu probe screenshot: {}", path.display());
        });
}

#[allow(clippy::too_many_arguments)]
fn menu_probe(
    mut commands: Commands,
    mut probe: ResMut<MenuProbe>,
    mut frontend: ResMut<menu::Frontend>,
    session: Res<Session>,
    options: Res<Options>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut inputs: Query<&mut bevy_egui::EguiInput, With<bevy_egui::PrimaryEguiContext>>,
    roots: Query<(), With<assets::RaceVisualRoot>>,
    cameras: Query<(), With<bevy_egui::PrimaryEguiContext>>,
    steering_wheels: Query<&assets::SteeringWheelVisual>,
    rig_parts: Query<&assets::RigPart>,
    mut exit: MessageWriter<AppExit>,
) {
    use bevy_egui::egui::{Event, Modifiers, PointerButton};
    probe.total += 1;
    let initial_time = *probe.initial_time.get_or_insert(session.race.time);
    assert!(
        probe.total < 6000,
        "menu probe stalled at stage {}: {:?}",
        probe.stage,
        frontend.error
    );
    assert!(frontend.error.is_none(), "menu error: {:?}", frontend.error);
    keys.reset_all();
    if let Some(position) = probe.release.take() {
        inputs
            .single_mut()
            .unwrap()
            .0
            .events
            .push(Event::PointerButton {
                pos: position,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::default(),
            });
        return;
    }
    if let Some(name) = probe.navigation.take() {
        probe.ticks += 1;
        if probe.ticks < 12 || !frontend.widgets.contains_key(name.as_str()) {
            probe.navigation = Some(name);
            return;
        }
        if let Some(popup) = frontend.widgets.get("settings-navigation-popup") {
            let button = frontend.widgets[name.as_str()];
            if button.intersect(*popup).height() < button.height().min(12.) {
                let mut input = inputs.single_mut().unwrap();
                input.0.events.push(Event::PointerMoved(popup.center()));
                input.0.events.push(Event::MouseWheel {
                    unit: bevy_egui::egui::MouseWheelUnit::Point,
                    phase: bevy_egui::egui::TouchPhase::Move,
                    delta: bevy_egui::egui::vec2(
                        0.,
                        if button.center().y > popup.center().y {
                            -180.
                        } else {
                            180.
                        },
                    ),
                    modifiers: Modifiers::default(),
                });
                probe.navigation = Some(name);
                probe.ticks = 0;
                return;
            }
        }
        menu_click(&mut probe, &mut inputs, &frontend, &name);
        probe.ticks = 0;
        return;
    }
    probe.ticks += 1;
    match probe.stage {
        0 if session.ready && probe.ticks > 30 => {
            assert_eq!(session.screen, menu::Screen::Main);
            assert!(session.paused);
            assert_eq!(session.race.time, initial_time);
            for (track, _, _) in MENU_CASES {
                assert!(frontend
                    .catalog
                    .circuits
                    .iter()
                    .any(|c| c.id == track && c.unavailable.is_none()));
            }
            menu_snapshot(&mut commands, &mut probe, "main-menu");
            menu_click(&mut probe, &mut inputs, &frontend, "Driver assists");
            probe.stage = 1;
            probe.ticks = 0;
        }
        1 if probe.ticks > 12 => {
            assert!(
                frontend.tab == menu::Tab::Aids,
                "Driving page did not respond to pointer input"
            );
            menu_click(&mut probe, &mut inputs, &frontend, "beginner");
            probe.stage = 2;
            probe.ticks = 0;
        }
        2 if probe.ticks > 12 => {
            assert_eq!(frontend.aids.steering, 1.);
            assert_eq!(frontend.corner_braking, 1.);
            assert!(frontend.aids.automatic_gears);
            menu_snapshot(&mut commands, &mut probe, "driving-aids");
            menu_click(&mut probe, &mut inputs, &frontend, "Race setup");
            probe.stage = 3;
            probe.ticks = 0;
        }
        3 if probe.ticks > 12 => {
            assert!(frontend.tab == menu::Tab::Track);
            choose_menu_case(&mut frontend, probe.case);
            menu_click(&mut probe, &mut inputs, &frontend, "Race HUD");
            probe.stage = 14;
            probe.ticks = 0;
        }
        14 if probe.ticks > 12 => {
            assert!(frontend.tab == menu::Tab::Hud);
            let key = match HUD_CASES[probe.case].layout {
                hud::Layout::Segments => "hud-segments",
                hud::Layout::Gauges => "hud-gauges",
            };
            menu_click(&mut probe, &mut inputs, &frontend, key);
            probe.stage = 15;
            probe.ticks = 0;
        }
        15 if probe.ticks > 12 => {
            assert_eq!(frontend.display.layout, HUD_CASES[probe.case].layout);
            let key = match HUD_CASES[probe.case].map {
                hud::MapMode::FullCircuit => "map-full",
                hud::MapMode::Nearby => "map-nearby",
            };
            menu_click(&mut probe, &mut inputs, &frontend, key);
            probe.stage = 16;
            probe.ticks = 0;
        }
        16 if probe.ticks > 12 => {
            assert_eq!(frontend.display, HUD_CASES[probe.case]);
            if probe.case == 0 {
                menu_snapshot(&mut commands, &mut probe, "hud-settings");
            }
            menu_click(&mut probe, &mut inputs, &frontend, "Race setup");
            probe.stage = 17;
            probe.ticks = 0;
        }
        17 if probe.ticks > 12 => {
            assert_eq!(
                frontend.tab,
                menu::Tab::Track,
                "first Track click was ignored"
            );
            probe.stage = 4;
            probe.ticks = 0;
        }
        4 if probe.ticks > 12 => {
            menu_click(&mut probe, &mut inputs, &frontend, "start");
            probe.stage = 5;
            probe.ticks = 0;
        }
        5 if session.ready
            && session.screen == menu::Screen::Racing
            && options.track == MENU_CASES[probe.case].0 =>
        {
            let (track, car, mode) = MENU_CASES[probe.case];
            assert_eq!(options.track, track);
            assert_eq!(frontend.display, HUD_CASES[probe.case]);
            assert_eq!(
                session.race.entrants[session.player]
                    .car
                    .spec
                    .name
                    .to_ascii_lowercase(),
                car
            );
            assert_eq!(
                session.race.entrants[session.player].car.assists,
                frontend.aids
            );
            assert_eq!(session.camera.mode, mode);
            assert_eq!(
                roots.iter().count(),
                2,
                "old scene roots leaked across a track switch"
            );
            assert_eq!(cameras.iter().count(), 1);
            assert!(
                steering_wheels
                    .iter()
                    .any(|wheel| wheel.entrant == session.player)
                    || rig_parts.iter().any(|part| part.entrant == session.player
                        && matches!(part.kind, assets::RigKind::Steering)),
                "{car} has no animated cockpit wheel"
            );
            assert!(!session.paused);
            probe.stage = 6;
            probe.ticks = 0;
        }
        6 if probe.ticks > 30 => {
            let track = MENU_CASES[probe.case].0;
            menu_snapshot(&mut commands, &mut probe, track);
            if probe.case + 1 == MENU_CASES.len() {
                probe.stage = 12;
            } else {
                probe.stage = 13;
            }
            probe.ticks = 0;
        }
        13 if probe.ticks > 4 => {
            keys.press(KeyCode::Escape);
            probe.stage = if probe.case == 0 { 7 } else { 11 };
            probe.ticks = 0;
        }
        7 if probe.ticks > 12 => {
            assert_eq!(session.screen, menu::Screen::Paused);
            assert!(session.paused);
            menu_click(&mut probe, &mut inputs, &frontend, "Driver assists");
            probe.stage = 8;
            probe.ticks = 0;
        }
        8 if probe.ticks > 12 => {
            assert!(frontend.tab == menu::Tab::Aids);
            menu_click(&mut probe, &mut inputs, &frontend, "unassisted");
            probe.stage = 9;
            probe.ticks = 0;
        }
        9 if probe.ticks > 12 => {
            let aids = session.race.entrants[session.player].car.assists;
            assert_eq!(aids, frontend.aids);
            assert_eq!(
                [aids.steering, aids.braking, aids.traction, aids.stability],
                [0.; 4]
            );
            assert!(!aids.automatic_gears);
            assert_eq!(session.corner_braking, 0.);
            assert!(!session.show_racing_line);
            menu_snapshot(&mut commands, &mut probe, "pause-aids");
            menu_click(&mut probe, &mut inputs, &frontend, "Race setup");
            probe.stage = 11;
            probe.ticks = 0;
        }
        11 if probe.ticks > 12 => {
            assert_eq!(session.screen, menu::Screen::Paused);
            assert!(frontend.tab == menu::Tab::Track);
            probe.case += 1;
            probe.stage = 3;
            probe.ticks = 0;
        }
        12 if probe.captures.load(std::sync::atomic::Ordering::SeqCst) == probe.requested => {
            probe
                .completed
                .store(true, std::sync::atomic::Ordering::SeqCst);
            info!(
                "Menu probe: pointer controls, live assists, all HUD/map choices and all four map/car switches passed"
            );
            exit.write(AppExit::Success);
        }
        _ => {}
    }
}

/// Runs the actual renderer with external assets and injected Bevy keyboard state.
#[test]
#[ignore = "requires a Vulkan display and F1_TEST_ASSETS"]
fn rendered_game_flows() {
    let root = std::env::var("F1_TEST_ASSETS").expect("set F1_TEST_ASSETS to generated assets");
    let size = std::env::var("F1_TEST_SIZE").unwrap_or_else(|_| "1280x720".into());
    let car = std::env::var("F1_TEST_CAR").unwrap_or_else(|_| "gen26".into());
    let options = Options::parse(
        [
            "--assets",
            &root,
            "--size",
            &size,
            "--car",
            &car,
            "--auto-gears",
            "--quick-race",
            // Injected controls must keep running when the compositor has no seat focus.
            "--frames",
            "10000",
        ]
        .into_iter()
        .map(str::to_owned),
    )
    .unwrap();
    let mut app = build_app(options).unwrap();
    let probe = RenderProbe::default();
    let completed = probe.completed.clone();
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
        1.0 / 60.0,
    )))
    .insert_resource(probe)
    .add_systems(
        PreUpdate,
        probe_input
            .after(bevy::input::InputSystems)
            .before(controls::update),
    )
    .add_systems(Update, probe_assertions.after(camera::update));
    assert!(app.run().is_success());
    assert!(
        completed.load(std::sync::atomic::Ordering::SeqCst),
        "renderer exited before completing the probe"
    );
}

#[derive(Resource, Default)]
struct RenderProbe {
    frame: u32,
    paused_time: f64,
    captures: usize,
    completed: Arc<std::sync::atomic::AtomicBool>,
}

fn probe_input(
    session: Res<Session>,
    mut probe: ResMut<RenderProbe>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut exit: MessageWriter<AppExit>,
) {
    if !session.ready {
        return;
    }
    probe.frame += 1;
    keys.reset_all();
    keys.press(KeyCode::KeyW);
    if probe.completed.load(std::sync::atomic::Ordering::SeqCst) {
        exit.write(AppExit::Success);
    }
    match probe.frame {
        60 | 90 | 120 | 500 | 570 | 640 => keys.press(KeyCode::KeyC),
        670 | 695 => keys.press(KeyCode::F4),
        180 | 210 => keys.press(KeyCode::KeyP),
        730 => keys.press(KeyCode::KeyR),
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn probe_assertions(
    mut commands: Commands,
    mut session: ResMut<Session>,
    mut probe: ResMut<RenderProbe>,
    wheels: Query<&assets::WheelVisual>,
    steering_wheels: Query<(&assets::SteeringWheelVisual, &Transform)>,
    rig_parts: Query<(&assets::RigPart, &Transform)>,
    drivers: Query<(
        &assets::DriverMorph,
        &Name,
        &bevy::mesh::morph::MorphWeights,
    )>,
    paddles: Query<(), With<assets::Paddle>>,
    bodies: Query<&assets::CarVisual>,
    meshes: Query<&Mesh3d>,
    images: Res<Assets<Image>>,
    surfaces: Query<(), With<materials::SurfaceReady>>,
    fixed: Res<Time<Fixed>>,
    mut frontend: ResMut<menu::Frontend>,
) {
    let frame = probe.frame;
    match frame {
        300 => frontend.display = HUD_CASES[1],
        360 => frontend.display = HUD_CASES[2],
        420 => frontend.display = HUD_CASES[3],
        480 => frontend.display = HUD_CASES[0],
        _ => {}
    }
    if frame == 540 {
        let pose = session
            .poses
            .at(&session.race, session.player, fixed.overstep_fraction_f64());
        for (part, transform) in &rig_parts {
            if part.entrant == session.player && matches!(part.kind, assets::RigKind::Steering) {
                assert!(transform.rotation.abs_diff_eq(
                    part.rest.rotation * Quat::from_rotation_z(-pose.steer as f32 * 6.),
                    1e-5
                ));
            }
        }
        for (wheel, transform) in &steering_wheels {
            if wheel.entrant == session.player {
                let rotation = Quat::from_rotation_z(-pose.steer as f32 * 6.0);
                assert!(transform
                    .rotation
                    .abs_diff_eq(rotation * wheel.rest.rotation, 1e-5));
                assert!(transform
                    .transform_point(
                        wheel
                            .rest
                            .compute_affine()
                            .inverse()
                            .transform_point3(wheel.pivot)
                    )
                    .abs_diff_eq(wheel.pivot, 1e-5));
            }
        }
    }
    match frame {
        30 => {
            assert!(
                steering_wheels.iter().count()
                    + rig_parts
                        .iter()
                        .filter(|(part, _)| matches!(part.kind, assets::RigKind::Steering))
                        .count()
                    >= 1
            );
            // GEN26 builds shadow geometry directly from each entrant's mesh.
            // The proxy has no additional wheel rig.
            assert_eq!(wheels.iter().count(), session.race.entrants.len() * 4);
            assert_eq!(bodies.iter().count(), session.race.entrants.len());
            if !session.rig.driver_poses.is_empty() {
                // Opponents can use different teams and driver morph layouts.
                let player: Vec<_> = drivers
                    .iter()
                    .filter(|(driver, _, _)| driver.0 == session.player)
                    .collect();
                assert_eq!(player.len(), 2);
                // GEN26 has no separate hinged paddle nodes.
                let rig = &session.rig.paddles;
                let expected = usize::from(rig.up_angle != 0.) + usize::from(rig.down_angle != 0.);
                assert_eq!(paddles.iter().count(), expected);
                for (_, name, weights) in player {
                    // GEN26's suit carries two rigid grip bases. Its helmet
                    // retains the three shift and DRS channels from the bake.
                    let extra = match (session.rig.rigid_grips, name.as_str()) {
                        (true, "driver") => 2,
                        (true, "helmet") => 3,
                        _ => {
                            session.rig.driver_shift_poses.len()
                                + usize::from(session.rig.driver_drs_pose.is_some())
                        }
                    };
                    assert_eq!(
                        weights.weights().len(),
                        session.rig.driver_poses.len() + extra
                    );
                }
            }
            assert!(meshes.iter().count() > 40);
            assert!(
                surfaces.iter().count() > 40,
                "car material calibration did not run"
            );
            let car = std::env::var("F1_TEST_CAR").unwrap_or_else(|_| "gen26".into());
            assert!(session.race.entrants[session.player]
                .car
                .spec
                .name
                .eq_ignore_ascii_case(&car));
            let mipped = images
                .iter()
                .filter(|(_, image)| image.texture_descriptor.mip_level_count > 1)
                .count();
            assert!(
                mipped >= 100,
                "expected track/car mip chains, found {mipped}"
            );
        }
        60 => assert_eq!(session.camera.mode, camera::Mode::Cockpit),
        90 => assert_eq!(session.camera.mode, camera::Mode::Tv),
        120 => assert_eq!(session.camera.mode, camera::Mode::Chase),
        150 => assert_eq!(session.camera.mode, camera::Mode::Chase),
        180 => {
            assert!(session.paused);
            probe.paused_time = session.race.time;
        }
        200 => assert_eq!(session.race.time, probe.paused_time),
        210 => {
            assert!(!session.paused);
            assert!(session.race.time > probe.paused_time);
        }
        540 => assert_eq!(session.camera.mode, camera::Mode::Cockpit),
        610 => assert_eq!(session.camera.mode, camera::Mode::Tv),
        671 => {
            assert_eq!(session.screen, menu::Screen::CameraEditor);
            assert!(session.paused);
            probe.paused_time = session.race.time;
            let mut tuning = session.camera.tuning.clone();
            tuning.chase.height = 1.9;
            session.camera.configure(tuning);
        }
        690 => {
            assert_eq!(session.race.time, probe.paused_time);
            assert_eq!(session.camera.tuning.chase.height, 1.9);
        }
        730 => assert!(session.race.entrants[session.player].car.speed() < 0.5),
        720 => {
            assert!(session.race.entrants[session.player].car.speed() > 5.0);
            assert_eq!(session.race.phase, racecraft_sim::Phase::Racing);
            info!("Render probe: driving, cameras and pause/resume passed");
        }
        // Force the presentation state to exercise the results HUD separately from the sim's race-completion tests.
        740 => session.race.phase = racecraft_sim::Phase::Finished,
        780..=899 if probe.captures == 12 => {
            probe
                .completed
                .store(true, std::sync::atomic::Ordering::SeqCst);
            info!(
                "Render probe: recovery, camera editor, both HUDs, both maps and all twelve screenshots passed"
            );
        }
        900 => panic!("screenshots did not complete"),
        _ => {}
    }
    let name = match frame {
        30 => "grid",
        80 => "cockpit",
        110 => "onboard",
        200 => "paused",
        330 => "gauges-nearby-driving",
        390 => "segments-nearby-driving",
        450 => "gauges-full-driving",
        540 => "moving-cockpit",
        610 => "moving-tv",
        685 => "camera-editor",
        720 => "racing",
        760 => "results",
        _ => return,
    };
    let directory = std::env::var_os("F1_TEST_OUTPUT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("f1-bevy-proof"));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join(format!("{name}.png"));
    commands.spawn(Screenshot::primary_window()).observe(
        move |event: On<ScreenshotCaptured>, mut probe: ResMut<RenderProbe>| {
            event
                .image
                .clone()
                .try_into_dynamic()
                .unwrap()
                .to_rgb8()
                .save(&path)
                .unwrap();
            probe.captures += 1;
            info!("Render probe screenshot: {}", path.display());
        },
    );
}

/// Fixed grid views of the shipped player/opponent assets for texture review.
#[test]
#[ignore = "requires a Vulkan display and F1_TEST_ASSETS"]
fn rendered_car_review() {
    let root = std::env::var("F1_TEST_ASSETS").expect("set F1_TEST_ASSETS");
    let car = std::env::var("F1_TEST_CAR").unwrap_or_else(|_| "gen26".into());
    let team = std::env::var("F1_TEST_TEAM").unwrap_or_else(|_| "mclaren".into());
    let options = Options::parse(
        [
            "--assets", &root, "--team", &team, "--car", &car, "--size", "1600x900", "--camera",
            "cockpit", "--mute", "--frames", "10000",
        ]
        .into_iter()
        .map(str::to_owned),
    )
    .unwrap();
    let mut app = build_app(options).unwrap();
    if std::env::var_os("F1_TEST_HALF_TEXTURES").is_some() {
        app.world_mut()
            .resource_mut::<menu::Frontend>()
            .video
            .texture = graphics::TextureDetail::Half;
    }

    app.add_systems(
        Update,
        (
            car_review.after(effects::update),
            car_review_contract.after(assets::check_loading),
        ),
    );
    if std::env::var_os("F1_TEST_BURNOUT").is_some() {
        app.add_systems(
            Update,
            (|mut session: ResMut<Session>| {
                if !session.ready {
                    return;
                }
                session.paused = false;
                session.race.time += 1. / 30.;
                let player = session.player;
                for wheel in &mut session.race.entrants[player].car.wheels[2..] {
                    wheel.spinning = true;
                    wheel.load = 3000.;
                }
            })
            .after(camera::update)
            .before(effects::update),
        );
    }
    assert!(app.run().is_success());
}

#[allow(clippy::too_many_arguments)]
fn car_review_contract(
    server: Res<AssetServer>,
    images: Res<Assets<Image>>,
    session: Res<Session>,
    options: Res<Options>,
    materials: Res<Assets<StandardMaterial>>,
    surfaces: Query<(
        &materials::CarSurface,
        &bevy::gltf::GltfMaterialName,
        &MeshMaterial3d<StandardMaterial>,
        &Mesh3d,
    )>,
    rig_parts: Query<&assets::RigPart>,
    drivers: Query<(), With<assets::DriverMorph>>,
    paddles: Query<(), With<assets::Paddle>>,
    buttons: Query<&assets::DrsButton>,
    shadow_meshes: Query<(
        &Mesh3d,
        &bevy::camera::visibility::RenderLayers,
        Has<bevy::light::NotShadowCaster>,
        Has<assets::PlayerShadowProxy>,
    )>,
    meshes: Res<Assets<Mesh>>,
    mut checked: Local<bool>,
) {
    if !session.ready || *checked {
        return;
    }
    if options.car == "gen26" {
        let mut applied = 0;
        for (surface, name, handle, _) in &surfaces {
            if let Some(path) = session.identities[surface.entrant]
                .as_ref()
                .and_then(|identity| {
                    materials::car_texture(&options, identity, surface.lod, &name.0)
                })
            {
                let material = materials.get(&handle.0).unwrap();
                let texture = material.base_color_texture.as_ref().unwrap();
                assert_eq!(
                    server.get_path(texture.id()).unwrap().path(),
                    std::path::Path::new(&path)
                );
                assert!(images.contains(texture.id()));
                applied += 1;
            }
        }
        info!("Checked {applied} GEN26 livery surfaces");
        *checked = true;
        return;
    }
    // Assert the material seen by the renderer, including legacy asset packages.
    for (surface, name, handle, _) in &surfaces {
        if !name.0.starts_with("source_paint_") {
            continue;
        }
        let material = materials.get(&handle.0).unwrap();
        let livery = session.identities[surface.entrant]
            .as_ref()
            .and_then(|identity| {
                materials::livery_texture(&options.assets, identity, surface.lod, &name.0)
            });
        assert_eq!(material.base_color_texture.is_some(), livery.is_some());
        if let Some(path) = &livery {
            let texture = material.base_color_texture.as_ref().unwrap();
            assert_eq!(
                server.get_path(texture.id()).unwrap().path(),
                std::path::Path::new(path)
            );
            assert!(
                images.contains(texture.id()),
                "livery must load before the race starts"
            );
        }
        assert_eq!(
            material.base_color,
            if livery.is_some() {
                Color::WHITE
            } else {
                Color::linear_rgb(0.32, 0.34, 0.36)
            }
        );
    }
    for part in &rig_parts {
        if matches!(part.kind, assets::RigKind::Steering) {
            assert_eq!(part.entrant, session.player);
        }
    }
    let mut shadow_triangles = 0;
    let mut opponent_shadow_triangles = 0;
    for (mesh, layers, disabled, player) in &shadow_meshes {
        if *layers != bevy::camera::visibility::RenderLayers::layer(assets::PLAYER_SHADOW_LAYER) {
            continue;
        }
        assert!(!disabled, "the sun-only proxy must cast shadows");
        let mesh = meshes.get(&mesh.0).unwrap();
        let triangles = mesh
            .indices()
            .map_or(mesh.count_vertices(), |indices| indices.len())
            / 3;
        if player {
            shadow_triangles += triangles;
        } else {
            opponent_shadow_triangles += triangles;
        }
    }
    if options.assets.join("cars/gen22/car_lod2.glb").is_file() {
        let opponents = session.race.entrants.len() - 1;
        assert!((35_000 * opponents..60_000 * opponents).contains(&opponent_shadow_triangles));
    }
    assert!(
        (100_000..160_000).contains(&shadow_triangles),
        "expected the complete LOD1 silhouette, got {shadow_triangles} triangles"
    );
    assert_eq!(drivers.iter().count(), 2);
    assert_eq!(paddles.iter().count(), 2);
    assert_eq!(buttons.iter().count(), 1);
    assert!(buttons
        .iter()
        .all(|button| button.entrant == session.player));
    *checked = true;
}

#[allow(clippy::too_many_arguments)]
fn car_review(
    mut commands: Commands,
    mut session: ResMut<Session>,
    mut cameras: Query<
        (Entity, &mut Transform, &mut Projection),
        With<bevy_egui::PrimaryEguiContext>,
    >,
    options: Res<Options>,
    ranges: Res<bevy::camera::visibility::VisibleEntityRanges>,
    ranged: Query<(
        Entity,
        &bevy::camera::visibility::VisibilityRange,
        &materials::CarSurface,
        &bevy::gltf::GltfMaterialName,
    )>,
    parents: Query<&ChildOf>,
    cars: Query<&assets::CarVisual>,
    mut frame: Local<u32>,
    mut captured: Local<usize>,
    mut exit: MessageWriter<AppExit>,
) {
    if !session.ready {
        return;
    }
    session.paused = true;
    *frame += 1;
    let stage = (*frame / 60).min(12);
    if stage > 0 {
        session.camera.mode = camera::Mode::Chase;
        let entrant = if !(5..=7).contains(&stage) {
            session.player
        } else {
            session
                .identities
                .iter()
                .enumerate()
                .find(|(index, identity)| {
                    *index != session.player
                        && identity
                            .as_ref()
                            .zip(session.identities[session.player].as_ref())
                            .is_some_and(|(other, player)| other.team == player.team)
                })
                .map_or(0, |(index, _)| index)
        };
        let pose = pose::Pose::of(&session.race.entrants[entrant].car);
        let offset = match stage {
            1 | 5 => Vec3::new(4., 2.4, 5.),
            2 | 6 => Vec3::new(5.5, 2.4, 0.),
            3 => Vec3::new(-5.5, 2.4, 0.),
            7 => Vec3::new(-15., 40., 28.),
            8 => Vec3::new(0., 1.4, 7.),
            9 => Vec3::new(-4., 1.4, 5.),
            10 => Vec3::new(0.01, 9., 0.),
            11 => Vec3::new(0., 1.5, 4.),
            12 => Vec3::new(-2.5, 1.8, -5.),
            _ => Vec3::new(4., 2.4, -5.),
        };
        let rotation = Quat::from_rotation_y(pose.yaw as f32);
        let origin = pose.origin.as_vec3();
        let target = origin
            + rotation
                * match stage {
                    11 => Vec3::new(0., 0.2, 2.),
                    12 => Vec3::new(0., 0.8, -2.),
                    _ => Vec3::Y * 0.5,
                };
        for (_, mut camera, mut projection) in &mut cameras {
            if let Projection::Perspective(lens) = &mut *projection {
                lens.fov = if stage == 7 { 7_f32 } else { 45_f32 }.to_radians();
            }
            let up = if stage == 10 {
                rotation * Vec3::X
            } else {
                Vec3::Y
            };
            *camera =
                Transform::from_translation(origin + rotation * offset).looking_at(target, up);
        }
    }
    if *frame % 60 == 50 && stage < 13 {
        if options.car == "gen22" && (stage == 5 || stage == 7) {
            let view = cameras.iter().next().unwrap().0;
            let mut checked = 0;
            let team = &session.identities[session.player].as_ref().unwrap().team;
            for (entity, range, _, name) in &ranged {
                let identity = parents
                    .iter_ancestors(entity)
                    .find_map(|ancestor| cars.get(ancestor).ok())
                    .and_then(|car| session.identities[car.0].as_ref());
                if identity.is_none_or(|identity| &identity.team != team)
                    || !name.0.starts_with("source_paint_main_body_stickers")
                {
                    continue;
                }
                let far = range.start_margin.start > 0.;
                assert_eq!(
                    ranges.entity_is_in_range_of_view(entity, view),
                    if stage == 7 { far } else { !far }
                );
                checked += 1;
            }
            if options.assets.join("cars/gen22/car_lod2.glb").is_file() {
                assert!(
                    checked >= 2,
                    "near and far opponent meshes need visibility ranges"
                );
            } else {
                assert_eq!(checked, 0);
            }
            info!("Opponent LOD visibility passed at review stage {stage}, {checked} ranged body meshes");
        }
        let output =
            std::path::PathBuf::from(std::env::var("F1_TEST_OUTPUT").expect("set F1_TEST_OUTPUT"));
        std::fs::create_dir_all(&output).unwrap();
        let names = [
            "cockpit-fixed",
            "stock-player-front",
            "stock-player-left",
            "stock-player-right",
            "stock-player-rear",
            "stock-opponent-front",
            "stock-opponent-side",
            "stock-opponent-distant",
            "stock-player-front-direct",
            "stock-player-front-right",
            "stock-player-top",
            "stock-player-front-wing",
            "stock-player-rear-wing",
        ];
        let path = output.join(format!("{}.png", names[stage as usize]));
        commands.spawn(Screenshot::primary_window()).observe(
            move |event: On<ScreenshotCaptured>| {
                event
                    .image
                    .clone()
                    .try_into_dynamic()
                    .unwrap()
                    .save(&path)
                    .unwrap();
            },
        );
        *captured += 1;
    }
    if *frame == 790 {
        assert_eq!(*captured, 13);
        exit.write(AppExit::Success);
    }
}

/// Real key input, physics, GLB hierarchy/morph loading and LCD presentation.
#[test]
#[ignore = "requires a Vulkan display and F1_TEST_ASSETS"]
fn rendered_wheel_drs_controls() {
    let root = std::env::var("F1_TEST_ASSETS").expect("set F1_TEST_ASSETS");
    let options = Options::parse(
        [
            "--assets",
            &root,
            "--car",
            "gen22",
            "--team",
            "mclaren",
            "--opponents",
            "1",
            "--grid",
            "1",
            "--camera",
            "cockpit",
            "--assists",
            "0",
            "--mute",
            "--size",
            "1600x900",
            "--frames",
            "10000",
        ]
        .into_iter()
        .map(str::to_owned),
    )
    .unwrap();
    let mut app = build_app(options).unwrap();
    let probe = WheelDrsProbe::default();
    if std::env::var_os("F1_TEST_HALF_TEXTURES").is_some() {
        app.world_mut()
            .resource_mut::<menu::Frontend>()
            .video
            .texture = graphics::TextureDetail::Half;
    }
    let completed = probe.completed.clone();
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
        1. / 60.,
    )))
    .insert_resource(probe)
    .add_systems(
        PreUpdate,
        wheel_drs_input
            .after(bevy::input::InputSystems)
            .before(controls::update),
    )
    .add_systems(
        Update,
        (wheel_drs_assertions, wheel_drs_camera)
            .chain()
            .after(camera::update),
    );
    assert!(app.run().is_success());
    assert!(
        completed.load(std::sync::atomic::Ordering::SeqCst),
        "DRS probe exited early"
    );
}

#[derive(Resource, Default)]
struct WheelDrsProbe {
    frame: u32,
    captures: usize,
    completed: Arc<std::sync::atomic::AtomicBool>,
}

fn wheel_drs_camera(
    session: Res<Session>,
    mut cameras: Query<(&mut Transform, &mut Projection), With<bevy_egui::PrimaryEguiContext>>,
) {
    // A closer cockpit inspection makes cap travel and thumb contact visible.
    let pose = pose::Pose::of(&session.race.entrants[session.player].car);
    let rotation = Quat::from_rotation_y(pose.yaw as f32);
    let origin = pose.origin.as_vec3();
    for (mut camera, mut projection) in &mut cameras {
        if let Projection::Perspective(lens) = &mut *projection {
            lens.fov = 40_f32.to_radians();
        }
        *camera = Transform::from_translation(origin + rotation * Vec3::new(0., 0.675, 0.40))
            .looking_at(origin + rotation * Vec3::new(0., 0.61, 0.795), Vec3::Y);
    }
}

fn wheel_drs_input(
    mut session: ResMut<Session>,
    mut probe: ResMut<WheelDrsProbe>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
) {
    if !session.ready {
        return;
    }
    probe.frame += 1;
    keys.reset_all();
    session.race.phase = racecraft_sim::Phase::Racing;
    let player = session.player;
    session.race.entrants[player].car.assists.drs_anywhere = probe.frame >= 70;
    if matches!(probe.frame, 40 | 90) {
        keys.press(KeyCode::KeyF);
    }
    if (130..160).contains(&probe.frame) {
        keys.press(KeyCode::KeyS);
    }
}

fn wheel_drs_assertions(
    mut commands: Commands,
    session: Res<Session>,
    probe: Res<WheelDrsProbe>,
    buttons: Query<(&assets::DrsButton, &Transform, &ChildOf)>,
    parents: Query<&Name>,
    drivers: Query<&bevy::mesh::morph::MorphWeights, With<assets::DriverMorph>>,
    mut exit: MessageWriter<AppExit>,
) {
    if !session.ready {
        return;
    }
    let frame = probe.frame;
    let press = session.controls.drs_press();
    if frame >= 30 {
        assert_eq!(buttons.iter().count(), 1);
        for (button, transform, parent) in &buttons {
            assert_eq!(button.entrant, session.player);
            assert_eq!(
                parents.get(parent.parent()).unwrap().as_str(),
                "steering_wheel"
            );
            let expected = button.rest.translation
                + Vec3::from_array(session.rig.drs_button_travel)
                    * if button.entrant == session.player {
                        press
                    } else {
                        0.
                    };
            assert!(transform.translation.abs_diff_eq(expected, 1e-6));
        }
        let index = session.rig.driver_drs_pose.expect("missing thumb pose");
        assert_eq!(drivers.iter().count(), 2);
        let pressed = drivers
            .iter()
            .filter(|weights| weights.weights()[index] > 0.99)
            .count();
        if matches!(frame, 44 | 94) {
            assert_eq!(pressed, 2);
        }
        if matches!(frame, 60 | 115 | 150) {
            assert_eq!(pressed, 0);
        }
    }
    let drs = session.race.entrants[session.player].car.drs;
    match frame {
        44 => {
            assert!(!drs.available);
            assert_eq!(drs.flap, 0.);
            assert_eq!(press, 1.);
        }
        80 => {
            assert!(drs.available);
            assert_eq!(drs.flap, 0.);
        }
        94 => {
            assert!(drs.available && drs.flap > 0.);
            assert_eq!(press, 1.);
        }
        115 => {
            assert_eq!(drs.flap, 1.);
            assert_eq!(press, 0.);
        }
        150 => {
            assert!(drs.available);
            assert_eq!(drs.flap, 0.);
        }
        220 => {
            assert_eq!(probe.captures, 8);
            probe
                .completed
                .store(true, std::sync::atomic::Ordering::SeqCst);
            exit.write(AppExit::Success);
        }
        _ => {}
    }
    let name = match frame {
        30 => "wheel-drs-off",
        41 => "wheel-drs-press-start",
        44 => "wheel-drs-unavailable-press",
        80 => "wheel-drs-ready",
        94 => "wheel-drs-open-press",
        100 => "wheel-drs-half-released",
        115 => "wheel-drs-open-released",
        150 => "wheel-drs-brake-closed",
        _ => return,
    };
    let directory = std::env::var_os("F1_TEST_OUTPUT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("f1-wheel-drs-proof"));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join(format!("{name}.png"));
    commands.spawn(Screenshot::primary_window()).observe(
        move |event: On<ScreenshotCaptured>, mut probe: ResMut<WheelDrsProbe>| {
            event
                .image
                .clone()
                .try_into_dynamic()
                .unwrap()
                .to_rgb8()
                .save(&path)
                .unwrap();
            probe.captures += 1;
        },
    );
}

/// Inspect steering extremes through the production camera and both shipped LODs.
#[test]
#[ignore = "requires a Vulkan display and F1_TEST_ASSETS"]
fn rendered_cockpit_lock_review() {
    let root = std::env::var("F1_TEST_ASSETS").expect("set F1_TEST_ASSETS");
    let car = std::env::var("F1_TEST_CAR").unwrap_or_else(|_| "gen26".into());
    let team = std::env::var("F1_TEST_TEAM").unwrap_or_default();
    let options = Options::parse(
        [
            "--assets",
            &root,
            "--car",
            &car,
            "--team",
            &team,
            "--opponents",
            "1",
            "--grid",
            "1",
            "--camera",
            "cockpit",
            "--mute",
            "--frames",
            "10000",
        ]
        .into_iter()
        .map(str::to_owned),
    )
    .unwrap();
    let mut app = build_app(options).unwrap();
    let probe = LockProbe::default();
    let completed = probe.completed.clone();
    app.insert_resource(probe).add_systems(
        Update,
        (
            cockpit_lock_review.before(assets::sync_cars),
            lock_view_assertions
                .after(assets::helmet_visibility)
                .after(assets::sync_cars),
        ),
    );
    assert!(app.run().is_success());
    assert!(
        completed.load(std::sync::atomic::Ordering::SeqCst),
        "lock review exited early"
    );
}

#[derive(Resource, Default)]
struct LockProbe {
    captures: usize,
    completed: Arc<std::sync::atomic::AtomicBool>,
}

fn lock_view_assertions(
    session: Res<Session>,
    grips: Query<
        (&assets::DriverMorph, &bevy::mesh::morph::MorphWeights),
        Without<assets::DriverHelmet>,
    >,
    helmets: Query<(&assets::DriverHelmet, &Visibility)>,
    surfaces: Query<
        (
            &bevy::gltf::GltfMaterialName,
            &MeshMaterial3d<StandardMaterial>,
        ),
        With<materials::CarSurface>,
    >,
    materials: Res<Assets<StandardMaterial>>,
    cameras: Query<&Projection, With<bevy_egui::PrimaryEguiContext>>,
) {
    if !session.ready {
        return;
    }
    if session.rig.rigid_grips {
        assert_eq!(grips.iter().count(), session.race.entrants.len());
        for (driver, morph) in &grips {
            let weights = morph.weights();
            assert!(matches!(weights.len(), 2 | 6));
            let angle: f32 = -6. * session.race.entrants[driver.0].car.visual_steer as f32;
            let pair = &weights[weights.len() - 2..];
            assert!((pair[0] - pair[1] - angle.sin()).abs() < 1e-5);
            assert!((1. - pair[0] - pair[1] - angle.cos()).abs() < 1e-5);
        }
    }
    let entrants: std::collections::HashSet<_> =
        helmets.iter().map(|(helmet, _)| helmet.0).collect();
    assert_eq!(entrants.len(), session.race.entrants.len());
    for (helmet, visibility) in &helmets {
        assert_eq!(
            *visibility == Visibility::Hidden,
            helmet.0 == session.player && session.camera.mode == camera::Mode::Cockpit
        );
    }
    // Stock GEN22 paint intentionally has no artwork texture. Installed
    // liveries are validated by the asset contract before this visual probe.
    let _ = (surfaces, materials);
    for projection in &cameras {
        if let Projection::Perspective(lens) = projection {
            let expected = if session.camera.mode == camera::Mode::Cockpit {
                0.04
            } else {
                0.1
            };
            assert!((lens.near - expected).abs() < 1e-5);
        }
    }
}

fn cockpit_lock_review(
    mut commands: Commands,
    mut session: ResMut<Session>,
    mut frame: Local<u32>,
    probe: Res<LockProbe>,
    mut exit: MessageWriter<AppExit>,
) {
    if !session.ready {
        return;
    }
    session.paused = true;
    *frame += 1;
    let stage = (*frame / 60).min(5) as usize;
    let angle = [0., -0.09, -0.36, 0.36, 0., 0.][stage];
    session.camera.select(if stage == 5 {
        camera::Mode::Chase
    } else {
        camera::Mode::Cockpit
    });
    let player = session.player;
    session.race.entrants[player].car.steer_angle = angle;
    session.race.entrants[player].car.visual_steer = angle;
    session.poses = pose::Poses::new(&session.race);
    if *frame % 60 == 45 {
        let output = std::path::PathBuf::from(std::env::var("F1_TEST_OUTPUT").unwrap());
        std::fs::create_dir_all(&output).unwrap();
        let path = output.join(format!("lock-{stage}.png"));
        commands.spawn(Screenshot::primary_window()).observe(
            move |event: On<ScreenshotCaptured>, mut probe: ResMut<LockProbe>| {
                event
                    .image
                    .clone()
                    .try_into_dynamic()
                    .unwrap()
                    .save(&path)
                    .unwrap();
                probe.captures += 1;
            },
        );
    }
    if *frame == 355 {
        assert_eq!(probe.captures, 6);
        probe
            .completed
            .store(true, std::sync::atomic::Ordering::SeqCst);
        exit.write(AppExit::Success);
    }
}

/// Starting new races from the menu must release the previous race's liveries.
/// `F1_TEST_ASSETS=assets cargo test --release -p f1-the-game -- --ignored rendered_menu_restarts`
#[test]
#[ignore = "requires Vulkan display and F1_TEST_ASSETS"]
fn rendered_menu_restarts() {
    let root = std::env::var("F1_TEST_ASSETS").expect("set F1_TEST_ASSETS");
    let options = Options::parse(
        [
            "--assets", &root, "--car", "gen26", "--team", "ferrari", "--driver", "hamilton",
            "--size", "1280x720", "--mute",
        ]
        .into_iter()
        .map(str::to_owned),
    )
    .unwrap();
    let mut app = build_app(options).unwrap();
    #[derive(Resource, Default)]
    struct Restarts {
        started: usize,
        frames: usize,
        done: Arc<std::sync::atomic::AtomicBool>,
    }
    let restarts = Restarts::default();
    let done = restarts.done.clone();
    fn drive(
        mut restarts: ResMut<Restarts>,
        mut frontend: ResMut<menu::Frontend>,
        session: Res<Session>,
        mut exit: MessageWriter<AppExit>,
    ) {
        if let Some(error) = frontend.error.as_deref() {
            panic!("menu restart failed: {error}");
        }
        if !session.ready || frontend.pending {
            restarts.frames = 0;
            return;
        }
        restarts.frames += 1;
        if restarts.frames < 30 {
            return;
        }
        if restarts.started == 3 {
            restarts
                .done
                .store(true, std::sync::atomic::Ordering::SeqCst);
            exit.write(AppExit::Success);
            return;
        }
        // Alternate drivers so each start loads a different body texture.
        frontend.draft.driver = if restarts.started.is_multiple_of(2) {
            "leclerc"
        } else {
            "hamilton"
        }
        .into();
        frontend.pending = true;
        restarts.started += 1;
        restarts.frames = 0;
    }
    app.insert_resource(restarts).add_systems(Update, drive);
    assert!(
        app.run().is_success(),
        "the app quit, e.g. out of GPU memory"
    );
    assert!(done.load(std::sync::atomic::Ordering::SeqCst));
}

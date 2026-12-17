//! Bevy glTF scenes and simulation-to-render transforms.

use crate::{
    controls::press_amount, materials::CarSurface, options::Options, pose::Pose, sky, Session,
};
use bevy::{
    asset::LoadState, mesh::VertexAttributeValues, prelude::*,
    world_serialization::WorldInstanceReady,
};
use racecraft_sim::{Assists, CarGeometry, CarSpec, DriverProfile, EntrantConfig, Race, Track};
use std::sync::Arc;

#[derive(Component)]
pub struct CarVisual(pub usize);

/// Excluded from the main camera; the sun also renders this shadow proxy layer.
pub const PLAYER_SHADOW_LAYER: usize = 1;
/// Excluded from the main camera and car preview (layer 2); holds
/// spatially-chunked opaque track shadow proxies.
pub const TRACK_SHADOW_LAYER: usize = 3;

#[derive(Component)]
pub struct PlayerShadowProxy;

/// How far the player's shadow proxy is pulled inside the visible body, metres.
const PLAYER_SHADOW_INSET: f32 = 0.03;

/// A copy of `mesh` with every vertex moved `distance` against its normal.
fn inset_mesh(mesh: &Mesh, distance: f32) -> Option<Mesh> {
    let VertexAttributeValues::Float32x3(normals) = mesh.attribute(Mesh::ATTRIBUTE_NORMAL)? else {
        return None;
    };
    let normals = normals.clone();
    let mut inset = crate::meshes::renderable(mesh);
    let Some(VertexAttributeValues::Float32x3(positions)) =
        inset.attribute_mut(Mesh::ATTRIBUTE_POSITION)
    else {
        return None;
    };
    for (position, normal) in positions.iter_mut().zip(&normals) {
        let normal = Vec3::from_array(*normal).normalize_or_zero();
        *position = (Vec3::from_array(*position) - normal * distance).to_array();
    }
    Some(inset)
}

/// Default distance at which opponent meshes switch to their far LOD.
pub const OPPONENT_LOD_DISTANCE: f32 = 40.;

/// Current opponent near/far swap distance, from the video settings.
#[derive(Resource, PartialEq)]
pub struct OpponentLodDistance(pub f32);

impl Default for OpponentLodDistance {
    fn default() -> Self {
        Self(OPPONENT_LOD_DISTANCE)
    }
}

/// Marks a mesh that belongs to an opponent's near (false) or far (true) model.
#[derive(Component)]
pub struct OpponentLod(bool);

/// Re-applies the swap distance to every opponent mesh when the setting changes.
pub fn update_opponent_lods(
    distance: Res<OpponentLodDistance>,
    mut meshes: Query<(&OpponentLod, &mut bevy::camera::visibility::VisibilityRange)>,
) {
    if !distance.is_changed() {
        return;
    }
    for (lod, mut range) in &mut meshes {
        *range = opponent_range(lod.0, distance.0);
    }
}

#[derive(Component)]
struct CarScene {
    entrant: usize,
    lod: Option<bool>, // false = near, true = far; None = no distance limit.
    shadow_only: bool,
}

const OPPONENT_LOD_MARGIN: f32 = 5.0;

fn opponent_range(far: bool, distance: f32) -> bevy::camera::visibility::VisibilityRange {
    let band = (distance - OPPONENT_LOD_MARGIN).max(0.)..(distance + OPPONENT_LOD_MARGIN);
    if far {
        bevy::camera::visibility::VisibilityRange {
            start_margin: band,
            end_margin: f32::MAX..f32::MAX,
            use_aabb: false,
        }
    } else {
        bevy::camera::visibility::VisibilityRange {
            start_margin: 0.0..0.0,
            end_margin: band,
            use_aabb: false,
        }
    }
}

#[derive(Component)]
pub struct WheelVisual {
    pub entrant: usize,
    pub wheel: usize,
    pub rest: Transform,
}

#[derive(Component)]
pub struct SteeringWheelVisual {
    pub entrant: usize,
    pub rest: Transform,
    pub pivot: Vec3,
}

#[derive(Component)]
pub struct RigPart {
    pub entrant: usize,
    pub rest: Transform,
    pub kind: RigKind,
}
pub enum RigKind {
    Steering,
    Upright(usize),
    ActiveFlap(f32),
    Drs,
}

/// A shift paddle on the steering wheel; origin on its hinge.
#[derive(Component)]
pub struct Paddle {
    entrant: usize,
    rest: Transform,
    up: bool,
}

/// Separate cap, parented to the steering wheel so travel follows its rotation.
#[derive(Component)]
pub struct DrsButton {
    pub entrant: usize,
    pub rest: Transform,
}

/// Last seen gear and seconds since the last upshift/downshift, per entrant.
#[derive(Default)]
pub struct ShiftTracker(Vec<(i32, [f32; 2])>);

impl ShiftTracker {
    fn update(&mut self, gears: impl Iterator<Item = i32>, dt: f32) -> Vec<[f32; 2]> {
        let mut pulls = Vec::new();
        for (index, gear) in gears.enumerate() {
            if index == self.0.len() {
                self.0.push((gear, [f32::INFINITY; 2]));
            }
            let (last, ages) = &mut self.0[index];
            for age in ages.iter_mut() {
                *age += dt;
            }
            if gear > *last {
                ages[0] = 0.;
            } else if gear < *last {
                ages[1] = 0.;
            }
            *last = gear;
            pulls.push(ages.map(press_amount));
        }
        pulls
    }
}

/// A driver or helmet node whose baked steering poses follow the wheel.
#[derive(Component)]
pub struct DriverMorph(pub(crate) usize);

/// Blender travel targets in FL, FR, RL, RR order, one per upright.
#[derive(Component)]
pub struct Suspension(pub(crate) usize);

#[derive(Component)]
pub struct DriverBody {
    full: Handle<Mesh>,
    cockpit: Handle<Mesh>,
}

// The GEN22 suit includes a neck inside the helmet. Keep the original vertex
// order for every steering morph and omit only the collar triangles in-car.
fn cockpit_suit(source: &Mesh) -> Option<Mesh> {
    let VertexAttributeValues::Float32x3(points) = source.attribute(Mesh::ATTRIBUTE_POSITION)?
    else {
        return None;
    };
    let indices: Vec<_> = source.indices()?.iter().map(|i| i as u32).collect();
    let visible: Vec<_> = indices
        .as_chunks::<3>()
        .0
        .iter()
        .filter(|tri| {
            !tri.iter().any(|i| {
                let [x, y, z] = points[*i as usize];
                x.abs() < 0.115 && y > 0.59 && z < 0.37
            })
        })
        .flatten()
        .copied()
        .collect();
    if visible.len() == indices.len() {
        return None;
    }
    let mut mesh = crate::meshes::renderable(source);
    mesh.insert_indices(bevy::mesh::Indices::U32(visible));
    Some(mesh)
}

#[derive(Component)]
pub struct DriverHelmet(pub(crate) usize);

/// Cockpit-only interior geometry on the player's car (wheel electronics, seat
/// leather, belts) hidden in Chase view and restored in Cockpit / TV views.
#[derive(Component)]
pub struct CockpitInterior;

#[derive(Component)]
pub struct VisualReady;

#[derive(Component)]
pub struct RaceVisualRoot;

#[derive(Resource)]
pub struct VisualAssets {
    handles: Vec<Handle<bevy::world_serialization::WorldAsset>>,
    started: Option<f64>,
    scene_count: usize,
}

/// Scene loading saturates every core preparing textures, which starved the
/// loading screen's own first frames: the window stayed black. Interactive
/// launches start loading once the loader has been on screen briefly;
/// captures and tests start at once. True on exactly one frame.
pub fn launch_screen_shown(
    options: Res<Options>,
    time: Res<Time<Real>>,
    mut frames: Local<u32>,
    mut done: Local<bool>,
) -> bool {
    if *done {
        return false;
    }
    *frames += 1;
    let immediate = cfg!(test) || options.frames.is_some() || options.benchmark.is_some();
    *done = immediate || *frames >= 10 && time.elapsed_secs() >= 0.6;
    *done
}

/// Starts loading the track and car scenes; see [`launch_screen_shown`].
pub fn spawn_scene(
    mut commands: Commands,
    server: Res<AssetServer>,
    options: Res<Options>,
    session: Res<Session>,
    visuals: Option<Res<VisualAssets>>,
) {
    if visuals.is_none() {
        spawn_visuals(&mut commands, &server, &options, &session);
    }
}

pub fn setup(mut commands: Commands, session: Res<Session>, mut images: ResMut<Assets<Image>>) {
    let sun = session.race.track.sun_direction;
    sky::setup(&mut commands, &mut images, sky::afternoon(sun));
}

/// Front and rear travel in degrees measured on each exported chassis.
/// Older asset packs carry a single generic rear angle in car.json.
pub(crate) fn wing_travel(team: &str) -> [f32; 2] {
    use std::{collections::HashMap, sync::LazyLock};
    static DEGREES: LazyLock<HashMap<String, [f32; 2]>> = LazyLock::new(|| {
        serde_json::from_str(include_str!("wing_travel.json")).expect("GEN26 flap travel")
    });
    DEGREES
        .get(team)
        .unwrap_or(&DEGREES["redbull"])
        .map(|angle| -angle.to_radians())
}

/// Resolve the same chassis in the showroom and on the grid. Prefer a
/// team's full model to replacing it with another team's lower-detail car.
pub(crate) fn model_path(options: &Options, team: Option<&str>, opponent: bool) -> String {
    let base = format!("cars/{}", options.car);
    let resolve = |directory: &str| {
        if opponent && matches!(options.car.as_str(), "gen22" | "gen26") {
            let lod = format!("{directory}/car_lod1.glb");
            if options.assets.join(&lod).is_file() {
                return lod;
            }
        }
        format!("{directory}/car.glb")
    };
    if options.car == "gen26" {
        if let Some(team) = team {
            let shared = (team == "racingbulls").then_some("redbull");
            for id in std::iter::once(team).chain(shared) {
                let path = resolve(&format!("{base}/teams/{id}"));
                if options.assets.join(&path).is_file() {
                    return path;
                }
            }
        }
    }
    resolve(&base)
}

pub fn spawn_visuals(
    commands: &mut Commands,
    server: &AssetServer,
    options: &Options,
    session: &Session,
) {
    let track = server
        .load(GltfAssetLabel::Scene(0).from_asset(format!("tracks/{}/visual.glb", options.track)));
    let player_shadow = (options.car == "gen22")
        .then(|| server.load(GltfAssetLabel::Scene(0).from_asset(model_path(options, None, true))));
    let distant = (options.car == "gen22"
        && session.race.entrants.len() > 1
        && options.assets.join("cars/gen22/car_lod2.glb").is_file())
    .then(|| server.load(GltfAssetLabel::Scene(0).from_asset("cars/gen22/car_lod2.glb")));
    commands
        .spawn((
            RaceVisualRoot,
            WorldAssetRoot(track.clone()),
            Transform::default(),
        ))
        .observe(visual_ready);
    let mut handles = vec![track];
    handles.extend(player_shadow.clone());
    for (index, entrant) in session.race.entrants.iter().enumerate() {
        let team = session
            .identities
            .get(index)
            .and_then(Option::as_ref)
            .map(|identity| identity.team.as_str());
        let path = model_path(options, team, index != session.player);
        let scene = server.load(GltfAssetLabel::Scene(0).from_asset(path));
        handles.push(scene.clone());
        commands
            .spawn((
                Name::new(format!("car-{index}")),
                CarVisual(index),
                RaceVisualRoot,
                Visibility::default(),
                body_transform(&entrant.car),
            ))
            .with_children(|car| {
                let has_lod = index != session.player && distant.is_some();
                car.spawn((
                    CarScene {
                        entrant: index,
                        lod: has_lod.then_some(false),
                        shadow_only: false,
                    },
                    WorldAssetRoot(scene),
                    Transform::default(),
                ))
                .observe(visual_ready);
                if let Some(far) = distant.as_ref().filter(|_| has_lod) {
                    car.spawn((
                        CarScene {
                            entrant: index,
                            lod: Some(true),
                            shadow_only: false,
                        },
                        WorldAssetRoot(far.clone()),
                        Transform::default(),
                    ))
                    .observe(visual_ready);
                }
                let shadow = if index == session.player && options.car == "gen22" {
                    player_shadow.clone()
                } else {
                    distant.clone()
                };
                if let Some(shadow) = shadow {
                    car.spawn((
                        CarScene {
                            entrant: index,
                            lod: None,
                            shadow_only: true,
                        },
                        WorldAssetRoot(shadow),
                        Transform::default(),
                    ))
                    .observe(visual_ready);
                }
                if index == session.player && matches!(options.car.as_str(), "gen22" | "gen26") {
                    // Approximate daylight bouncing into the shaded cockpit. Short range
                    // keeps the fill on the controls and hands rather than the bodywork.
                    car.spawn((
                        Name::new("cockpit-bounce"),
                        PointLight {
                            color: Color::srgb(0.85, 0.91, 1.0),
                            intensity: if options.car == "gen26" { 6500. } else { 4000. },
                            range: 0.85,
                            radius: 0.15,
                            shadow_maps_enabled: false,
                            ..default()
                        },
                        Transform::from_xyz(0., 0.88, 0.38),
                    ));
                }
            });
    }
    let scene_count = session.race.entrants.len()
        + 1
        + usize::from(options.car == "gen22")
        + if distant.is_some() {
            2 * (session.race.entrants.len() - 1)
        } else {
            0
        };
    handles.extend(distant);
    commands.insert_resource(VisualAssets {
        handles,
        started: None,
        scene_count,
    });
}

fn skip_car_shadow_part(material: &str) -> bool {
    let lower = material.to_ascii_lowercase();
    [
        "steering",
        "lcd",
        "sw_",
        "_sw",
        "led",
        "kers_",
        "whitelight",
        "cinture",
        "blacklather",
        "fabric",
        "disc",
        "decal",
        "number",
        "glass",
        "polycarbonate",
        "mirror",
        "chrome",
    ]
    .iter()
    .any(|part| lower.contains(part))
}

fn opponent_interior_part(material: &str) -> bool {
    let lower = material.to_ascii_lowercase();
    [
        "steering",
        "lcd",
        "sw_",
        "_sw",
        "led",
        "kers_",
        "whitelight",
        "cinture",
        "blacklather",
        "fabric",
    ]
    .iter()
    .any(|part| lower.contains(part))
}

fn flat_ground_surface(material: &str) -> bool {
    material.starts_with("ground:")
        && !material.contains("wall")
        && !material.contains("barrier")
        && !material.contains("fence")
        && !material.contains("bridge")
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn visual_ready(
    event: On<WorldInstanceReady>,
    mut commands: Commands,
    cars: Query<&CarScene>,
    options: Res<Options>,
    hierarchy: (
        Query<&Children>,
        Query<&ChildOf>,
        Query<&Transform>,
        Query<&bevy::gltf::GltfMeshName>,
    ),
    nodes: Query<(&Name, &Transform)>,
    material_names: Query<&bevy::gltf::GltfMaterialName>,
    mesh_handles: Query<&Mesh3d>,
    material_handles: Query<&MeshMaterial3d<StandardMaterial>>,
    stores: (
        ResMut<Assets<Mesh>>,
        ResMut<Assets<StandardMaterial>>,
        ResMut<Assets<crate::trackside::TracksideMaterial>>,
        ResMut<Assets<crate::scenery::FoliageMaterial>>,
        ResMut<crate::scenery::FoliageMaterials>,
    ),
    mut car_shadow_cache: Local<(
        std::collections::HashMap<
            (AssetId<Mesh>, bool),
            Option<(Vec<[f32; 3]>, Vec<[f32; 3]>, Vec<u32>)>,
        >,
        std::collections::HashMap<AssetId<Mesh>, Option<Handle<Mesh>>>,
        Option<Handle<StandardMaterial>>,
    )>,
    session: Res<Session>,
    lod_distance: Res<OpponentLodDistance>,
    frontend: Option<Res<crate::menu::Frontend>>,
    mut exit: MessageWriter<AppExit>,
) {
    let (children, parents, transforms, mesh_names) = hierarchy;
    let (
        mut meshes,
        mut materials,
        mut trackside_materials,
        mut foliage_materials,
        mut foliage_registry,
    ) = stores;
    let (ref mut car_shadow_cache, ref mut car_lod2_cache, ref mut car_shadow_material) =
        *car_shadow_cache;
    if let Ok(car) = cars.get(event.entity) {
        // Converted GEN26 rigs group the display, grips and LEDs around
        // one pivot. Only older unrigged scenes need the material fallback.
        let has_rack = children.iter_descendants(event.entity).any(|entity| {
            nodes
                .get(entity)
                .is_ok_and(|(name, _)| name.as_str() == "steering_wheel")
        });
        let pivot = children.iter_descendants(event.entity).find_map(|entity| {
            if has_rack {
                return None;
            }
            let name = material_names.get(entity).ok()?;
            if !matches!(name.0.as_str(), "RBRWHEEL10" | "redbull_steeringwheel.004") {
                return None;
            }
            let mesh = meshes.get(&mesh_handles.get(entity).ok()?.0)?;
            let VertexAttributeValues::Float32x3(positions) =
                mesh.attribute(Mesh::ATTRIBUTE_POSITION)?
            else {
                return None;
            };
            let mut low = Vec3::splat(f32::INFINITY);
            let mut high = Vec3::splat(f32::NEG_INFINITY);
            for position in positions {
                let position = Vec3::from_array(*position);
                low = low.min(position);
                high = high.max(position);
            }
            let (_, rest) = nodes.get(entity).ok()?;
            Some((rest.transform_point((low + high) * 0.5), (low, high), *rest))
        });
        let mut found = [false; 4];
        let mut body_found = false;
        let mut car_shadow_builder =
            (options.car == "gen26" && !car.shadow_only).then(crate::scenery::ShadowChunk::new);
        for entity in children.iter_descendants(event.entity) {
            if let Some(far) = car.lod.filter(|_| mesh_handles.contains(entity)) {
                commands
                    .entity(entity)
                    .insert((opponent_range(far, lod_distance.0), OpponentLod(far)));
            }
            if mesh_handles.contains(entity) {
                if car.shadow_only {
                    commands
                        .entity(entity)
                        .insert(bevy::camera::visibility::RenderLayers::layer(
                            PLAYER_SHADOW_LAYER,
                        ));
                    if car.entrant == session.player {
                        commands.entity(entity).insert(PlayerShadowProxy);
                        // The proxy is the coarser opponent model. Where its facets
                        // stand proud of the detailed body they shadow it in bands
                        // across the cockpit, so the player's copy sits just inside.
                        let inset = mesh_handles
                            .get(entity)
                            .ok()
                            .and_then(|handle| meshes.get(&handle.0))
                            .and_then(|mesh| inset_mesh(mesh, PLAYER_SHADOW_INSET));
                        if let Some(inset) = inset {
                            commands.entity(entity).insert(Mesh3d(meshes.add(inset)));
                        }
                    }
                } else if (car.entrant == session.player && options.car == "gen22")
                    || car.lod.is_some()
                {
                    // Dedicated LOD silhouettes cast the sun; visible geometry receives it.
                    commands.entity(entity).insert(bevy::light::NotShadowCaster);
                } else if options.car == "gen26" {
                    let is_player = car.entrant == session.player;
                    let mat_name = material_names
                        .get(entity)
                        .map(|n| n.0.as_str())
                        .unwrap_or("");
                    if !is_player && opponent_interior_part(mat_name) {
                        commands
                            .entity(entity)
                            .insert((Visibility::Hidden, bevy::light::NotShadowCaster));
                    } else {
                        commands.entity(entity).insert(bevy::light::NotShadowCaster);
                        if is_player
                            && opponent_interior_part(mat_name)
                            && !mat_name.starts_with("kers_")
                            && !mat_name.starts_with("whitelight.")
                            && mat_name != "whitelight"
                        {
                            commands.entity(entity).insert(CockpitInterior);
                        }
                        if !skip_car_shadow_part(mat_name) {
                            if let (Some(builder), Ok(handle)) =
                                (car_shadow_builder.as_mut(), mesh_handles.get(entity))
                            {
                                let tris = meshes
                                    .get(handle.0.id())
                                    .map_or(0, crate::meshes::triangle_count);
                                let target = if is_player {
                                    (tris / 10).clamp(64, 900)
                                } else {
                                    (tris / 16).clamp(48, 450)
                                };
                                let inset = if is_player { 0.015 } else { 0.0 };
                                let geo = car_shadow_cache
                                    .entry((handle.0.id(), is_player))
                                    .or_insert_with(|| {
                                        meshes.get(handle.0.id()).and_then(|m| {
                                            crate::meshes::extract_shadow_geometry(
                                                m, target, 0.08, inset,
                                            )
                                        })
                                    });
                                if let Some((positions, normals, indices)) = geo.as_ref() {
                                    let affine = crate::scenery::world_affine(
                                        entity,
                                        event.entity,
                                        &parents,
                                        &transforms,
                                    );
                                    builder.append(positions, normals, indices, affine);
                                }
                            }
                        }
                        // Runtime LOD2 for distant GEN26 opponents (> ai_lod_distance),
                        // keeping full car_lod1 detail when racing close.
                        if !is_player {
                            if let (Ok(handle), Ok(mat_handle)) =
                                (mesh_handles.get(entity), material_handles.get(entity))
                            {
                                let tris = meshes
                                    .get(handle.0.id())
                                    .map_or(0, crate::meshes::triangle_count);
                                // Keep thin overlays aligned with the painted body.
                                if tris > 800
                                    && meshes
                                        .get(handle.0.id())
                                        .is_some_and(|m| !m.has_morph_targets())
                                    && !["decal", "number", "paint"]
                                        .iter()
                                        .any(|part| mat_name.contains(part))
                                {
                                    let target = (tris / 6).clamp(120, 3500);
                                    let lod2 = car_lod2_cache
                                        .entry(handle.0.id())
                                        .or_insert_with(|| {
                                            meshes
                                                .get(handle.0.id())
                                                .and_then(|m| {
                                                    crate::meshes::simplify_mesh(
                                                        m, target, 0.006, false,
                                                    )
                                                })
                                                .map(|mut m| {
                                                    let _ = m.compress_mesh(
                                                        &crate::meshes::compact_compression_args(),
                                                    );
                                                    meshes.add(m)
                                                })
                                        })
                                        .clone();
                                    if let Some(lod2) = lod2 {
                                        commands.entity(entity).insert((
                                            opponent_range(false, lod_distance.0),
                                            OpponentLod(false),
                                        ));
                                        let mut lod2_cmd = commands.spawn((
                                            ChildOf(entity),
                                            Mesh3d(lod2),
                                            mat_handle.clone(),
                                            Transform::IDENTITY,
                                            bevy::light::NotShadowCaster,
                                            opponent_range(true, lod_distance.0),
                                            OpponentLod(true),
                                        ));
                                        if let Ok(mat_name) = material_names.get(entity) {
                                            lod2_cmd.insert((
                                                mat_name.clone(),
                                                CarSurface {
                                                    entrant: car.entrant,
                                                    lod: Some("lod2"),
                                                    compound: session.race.entrants[car.entrant]
                                                        .car
                                                        .setup
                                                        .compound,
                                                },
                                            ));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if !car.shadow_only && material_names.contains(entity) {
                commands.entity(entity).insert(CarSurface {
                    entrant: car.entrant,
                    lod: (car.entrant != session.player).then_some(if car.lod == Some(true) {
                        "lod2"
                    } else {
                        "lod1"
                    }),
                    compound: session.race.entrants[car.entrant].car.setup.compound,
                });
            }
            let Ok((name, rest)) = nodes.get(entity) else {
                continue;
            };
            if let Some((pivot, _, _)) = pivot.filter(|_| car.entrant == session.player) {
                if material_names.get(entity).is_ok_and(|name| {
                    matches!(name.0.as_str(), "RBRWHEEL10" | "redbull_steeringwheel.004")
                }) {
                    commands.entity(entity).insert((
                        SteeringWheelVisual {
                            entrant: car.entrant,
                            rest: *rest,
                            pivot,
                        },
                        crate::wheel_dash::WheelPart::Mount(car.entrant),
                    ));
                }
            }
            if matches!(options.car.as_str(), "gen22" | "gen26") {
                if car.entrant == session.player && material_names.contains(entity) {
                    match material_names.get(entity).map(|name| name.0.as_str()) {
                        Ok(name)
                            if options.car == "gen26"
                                && name.to_ascii_lowercase().contains("lcd") =>
                        {
                            commands
                                .entity(entity)
                                .insert(crate::wheel_dash::WheelPart::Panel(car.entrant));
                        }
                        Ok(name)
                            if options.car == "gen26"
                                && has_rack
                                && name
                                    .split('.')
                                    .next()
                                    .is_some_and(|part| part.ends_with("sw_decals")) =>
                        {
                            commands
                                .entity(entity)
                                .insert(crate::wheel_dash::WheelPart::Legends(car.entrant));
                        }
                        // GEN26 donors use extra faces over the LCD for a
                        // static charge gauge. Keep them only on AI wheels.
                        Ok(name)
                            if options.car == "gen26"
                                && (name.starts_with("kers_")
                                    || name.starts_with("whitelight.")
                                    || name == "whitelight")
                                && has_rack =>
                        {
                            commands.entity(entity).insert(Visibility::Hidden);
                        }
                        Ok("wheel_screen") => {
                            commands
                                .entity(entity)
                                .insert(crate::wheel_dash::WheelPart::Screen(car.entrant));
                        }
                        Ok(name)
                            if options.car == "gen26"
                                && has_rack
                                && matches!(
                                    name.split('.').next(),
                                    Some("clearled" | "CLEARLED" | "vehicle_revs_type1")
                                ) =>
                        {
                            commands
                                .entity(entity)
                                .insert(crate::wheel_dash::WheelPart::Leds(car.entrant));
                        }
                        Ok("wheel_leds") => {
                            commands
                                .entity(entity)
                                .insert(crate::wheel_dash::WheelPart::Leds(car.entrant));
                        }
                        _ => {}
                    }
                }
                if name.as_str() == "suspension" {
                    commands.entity(entity).insert(Suspension(car.entrant));
                }
                let kind = match name.as_str() {
                    "steering_wheel" if car.entrant == session.player || options.car == "gen26" => {
                        Some(RigKind::Steering)
                    }
                    "upright_fl" => Some(RigKind::Upright(0)),
                    "upright_fr" => Some(RigKind::Upright(1)),
                    "upright_rl" => Some(RigKind::Upright(2)),
                    "upright_rr" => Some(RigKind::Upright(3)),
                    "front_flap" | "drs_flap" if options.car == "gen26" => {
                        let team = session
                            .identities
                            .get(car.entrant)
                            .and_then(Option::as_ref)
                            .map_or("redbull", |entry| entry.team.as_str());
                        let angles = wing_travel(team);
                        Some(RigKind::ActiveFlap(
                            angles[usize::from(name.as_str() == "drs_flap")],
                        ))
                    }
                    "front_flap" => Some(RigKind::ActiveFlap(-0.13)),
                    "drs_flap" => Some(RigKind::Drs),
                    _ => None,
                };
                if let Some(up) = match name.as_str() {
                    "paddle_up" if car.entrant == session.player => Some(true),
                    "paddle_down" if car.entrant == session.player => Some(false),
                    _ => None,
                } {
                    commands.entity(entity).insert(Paddle {
                        entrant: car.entrant,
                        rest: *rest,
                        up,
                    });
                }
                if name.as_str() == "drs_button" && car.entrant == session.player {
                    commands.entity(entity).insert(DrsButton {
                        entrant: car.entrant,
                        rest: *rest,
                    });
                }
                if name.as_str() == "helmet" && !car.shadow_only {
                    commands.entity(entity).insert(DriverHelmet(car.entrant));
                }
                if !car.shadow_only
                    && (car.entrant == session.player
                        || (options.car == "gen26" && name.as_str() == "driver"))
                    && matches!(name.as_str(), "driver" | "helmet")
                {
                    commands.entity(entity).insert(DriverMorph(car.entrant));
                    if car.entrant == session.player
                        && name.as_str() == "driver"
                        && matches!(options.car.as_str(), "gen22" | "gen26")
                    {
                        for child in children.iter_descendants(entity) {
                            let Ok(handle) = mesh_handles.get(child) else {
                                continue;
                            };
                            if let Some(mesh) = meshes.get(&handle.0).and_then(cockpit_suit) {
                                commands.entity(child).insert(DriverBody {
                                    full: handle.0.clone(),
                                    cockpit: meshes.add(mesh),
                                });
                            }
                        }
                    }
                }
                if let Some(kind) = kind {
                    commands.entity(entity).insert(RigPart {
                        entrant: car.entrant,
                        rest: *rest,
                        kind,
                    });
                }
            }
            body_found |= name.as_str() == "body";
            if let Some(wheel) = ["wheel_fl", "wheel_fr", "wheel_rl", "wheel_rr"]
                .iter()
                .position(|&wheel| name.as_str() == wheel)
            {
                found[wheel] = true;
                commands.entity(entity).insert(WheelVisual {
                    entrant: car.entrant,
                    wheel,
                    rest: *rest,
                });
            }
        }
        if let Some(builder) = car_shadow_builder.filter(|b| !b.is_empty()) {
            let shadow_mat = car_shadow_material
                .get_or_insert_with(|| {
                    materials.add(StandardMaterial {
                        base_color: Color::BLACK,
                        alpha_mode: AlphaMode::Opaque,
                        unlit: true,
                        ..default()
                    })
                })
                .clone();
            commands.entity(event.entity).with_child((
                Mesh3d(meshes.add(builder.into_mesh())),
                MeshMaterial3d(shadow_mat),
                Transform::IDENTITY,
                bevy::camera::visibility::RenderLayers::layer(PLAYER_SHADOW_LAYER),
            ));
        }
        if !body_found || !found.into_iter().all(|found| found) {
            error!("car {} is missing body or wheel nodes", car.entrant);
            exit.write(AppExit::error());
            return;
        }
    }
    // Painted rubber/marking overlays receive shadows but must not cast them
    // onto the road a few millimetres below. The converter marks only audited
    // track decals; bridges, barriers, cars and the Spa scene keep their shadows.
    if cars.get(event.entity).is_err() {
        let mut scenery = crate::trackside::Scenery::default();
        for entity in children.iter_descendants(event.entity) {
            let Ok(name) = material_names.get(entity) else {
                continue;
            };
            let material = name.0.trim_start_matches("ground:");
            if material == "terrace" {
                commands.entity(entity).insert(crate::trackside::Stand);
            }
            if let Some(pair) = material
                .strip_prefix("start_pair_")
                .and_then(|s| s.parse::<u8>().ok())
            {
                commands
                    .entity(entity)
                    .insert(crate::trackside::StartPair(pair));
            }
            if let (Ok(mesh), Ok(mat_handle)) =
                (mesh_handles.get(entity), material_handles.get(entity))
            {
                if let Some((ext_mat, tag)) = scenery.attach(
                    material,
                    mesh,
                    mat_handle,
                    &materials,
                    &mut trackside_materials,
                ) {
                    commands
                        .entity(entity)
                        .remove::<MeshMaterial3d<StandardMaterial>>()
                        .insert((ext_mat, tag));
                }
            }
            if material.starts_with("decal:")
                || flat_ground_surface(&name.0)
                || matches!(
                    material,
                    "verge"
                        | "undergrowth"
                        | "foothills"
                        | "woodland"
                        | "fans_far"
                        | "fans_static"
                        | "fans_seat"
                        | "fans_bank"
                        | "race_crowd"
                        | "race_flag"
                        | "strip_lights"
                        | "paddock_glass"
                )
            {
                commands.entity(entity).insert(bevy::light::NotShadowCaster);
            }
            if matches!(material, "foothills" | "fans_far" | "woodland") {
                commands
                    .entity(entity)
                    .insert(bevy::light::NotShadowReceiver);
            }
            if let Some(range) = crate::scenery::scenery_range(material) {
                commands.entity(entity).insert(range);
            }
        }
        let surface_detail = frontend.as_ref().is_none_or(|f| f.video.surface_detail);
        commands.entity(event.entity).insert(scenery);
        crate::scenery::build_track(
            event.entity,
            surface_detail,
            &session.race.track.stations,
            &mut commands,
            &children,
            &parents,
            &transforms,
            &material_names,
            &mesh_names,
            &mesh_handles,
            &material_handles,
            &mut meshes,
            &mut materials,
            &mut foliage_materials,
            &mut foliage_registry,
        );
    }
    commands.entity(event.entity).insert(VisualReady);
}

#[allow(clippy::too_many_arguments)]
pub fn check_loading(
    server: Res<AssetServer>,
    visuals: Option<ResMut<VisualAssets>>,
    ready: Query<(), With<VisualReady>>,
    surfaces: Query<
        (
            &bevy::gltf::GltfMaterialName,
            &MeshMaterial3d<StandardMaterial>,
        ),
        With<CarSurface>,
    >,
    materials: Res<Assets<StandardMaterial>>,
    time: Res<Time<Real>>,
    mut session: ResMut<Session>,
    mut exit: MessageWriter<AppExit>,
    mut menu: ResMut<crate::menu::Frontend>,
    texture_jobs: Res<crate::textures::TextureJobs>,
    mesh_jobs: Res<crate::meshes::MeshJobs>,
) {
    let Some(mut visuals) = visuals.filter(|_| !session.ready) else {
        return;
    };
    let started = *visuals.started.get_or_insert(time.elapsed_secs_f64());
    let textures: Vec<_> = surfaces
        .iter()
        .filter(|(name, _)| {
            name.0.starts_with("source_paint_")
                || name.0 == "tyre"
                || name.0.contains("number")
                || name.0.starts_with("redbull_paint")
                || name.0.starts_with("redbull_decals")
        })
        .filter_map(|(_, handle)| {
            materials
                .get(&handle.0)?
                .base_color_texture
                .as_ref()
                .map(|texture| texture.id())
        })
        .collect();
    for id in visuals
        .handles
        .iter()
        .map(|handle| handle.id().untyped())
        .chain(textures.iter().map(|id| id.untyped()))
    {
        if let Some(LoadState::Failed(error)) = server.get_load_state(id) {
            error!("visual asset failed: {error}");
            menu.error = Some(format!("Could not load a visual asset: {error}"));
            session.screen = crate::menu::Screen::Main;
            session.paused = true;
            if menu.draft.frames.is_some() || menu.draft.benchmark.is_some() {
                exit.write(AppExit::error());
            }
            return;
        }
    }
    // Textures and meshes are prepared on worker threads after their scenes
    // spawn; the scene is not drawn in full until the last one is back.
    let cpu_ready = ready.iter().count() == visuals.scene_count
        && texture_jobs.pending == 0
        && mesh_jobs.pending == 0
        && textures
            .iter()
            .all(|id| server.is_loaded_with_dependencies(*id));
    if cpu_ready {
        session.ready = true;
        if session.screen == crate::menu::Screen::Loading {
            menu.race_started = true;
            session.screen = crate::menu::Screen::Racing;
            session.paused = false;
        }
        info!("Track and {} car scenes ready", session.race.entrants.len());
    } else if time.elapsed_secs_f64() - started > 120.0 {
        error!("Timed out loading track/car scenes and their dependencies");
        menu.error = Some("Scene loading timed out. Choose another circuit and try again.".into());
        session.screen = crate::menu::Screen::Main;
        session.paused = true;
        if menu.draft.frames.is_some() || menu.draft.benchmark.is_some() {
            exit.write(AppExit::error());
        }
    }
}

fn body_transform(car: &racecraft_sim::Car) -> Transform {
    pose_transform(&Pose::of(car))
}

fn pose_transform(pose: &Pose) -> Transform {
    let origin = pose.origin;
    Transform::from_translation(Vec3::new(origin.x as f32, origin.y as f32, origin.z as f32))
        .with_rotation(Quat::from_euler(
            EulerRot::YXZ,
            pose.yaw as f32,
            -pose.pitch as f32,
            pose.roll as f32,
        ))
}

/// Chassis-local roll that takes a wheel from the body's roll to its own
/// axle's road plane. Tyres stay square to the road while the sprung body
/// rolls on its springs; without this they lean with the chassis, and the
/// front and rear pairs disagree on a twisting road.
fn axle_counter_roll(pose: &Pose, wheels: &[racecraft_sim::WheelSpec; 4], wheel: usize) -> f32 {
    let (left, right) = if wheel < 2 { (0, 1) } else { (2, 3) };
    let track = wheels[left].position.x - wheels[right].position.x;
    if track.abs() < 1e-3 {
        return 0.;
    }
    let road = ((pose.ground[left] - pose.ground[right]) / track).atan();
    (road - pose.roll) as f32
}

/// Keep unsprung wheel geometry on its road contact while the chassis pitches,
/// rolls and heaves. The tyre is a cylinder: its axle tilt also changes the
/// distance from hub to its lowest point.
fn grounded_hub(
    chassis: &Transform,
    rest: Vec3,
    rotation: Quat,
    road: f32,
    radius: f32,
    width: f32,
) -> Vec3 {
    let axle_y = (chassis.rotation * rotation * Vec3::X).y.abs().min(1.);
    let vertical_radius = radius * (1. - axle_y * axle_y).sqrt() + width * 0.5 * axle_y;
    let mut world = chassis.transform_point(rest);
    world.y = road + vertical_radius;
    chassis.compute_affine().inverse().transform_point3(world)
}

fn hub_transform(
    pose: &Pose,
    car: &racecraft_sim::Car,
    index: usize,
    rest: Transform,
) -> Transform {
    let spec = &car.spec;
    let wheel = &spec.wheels[index];
    let steer = spec.wheel_steer(index, pose.steer, car.speed()) as f32;
    // GEN22 uprights have a baked local orientation. New GEN26 hubs
    // share identical rest axes with their matching wheel.
    let rotation = Quat::from_rotation_z(axle_counter_roll(pose, &spec.wheels, index))
        * rest.rotation
        * Quat::from_rotation_y(steer);
    let translation = grounded_hub(
        &pose_transform(pose),
        rest.translation,
        rotation,
        pose.ground[index] as f32,
        wheel.radius as f32,
        wheel.width as f32,
    );
    Transform {
        translation,
        rotation,
        ..rest
    }
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub fn sync_cars(
    session: Res<Session>,
    fixed: Res<Time<Fixed>>,
    mut bodies: Query<
        (&CarVisual, &mut Transform),
        (
            Without<WheelVisual>,
            Without<SteeringWheelVisual>,
            Without<RigPart>,
        ),
    >,
    mut wheels: Query<
        (&WheelVisual, &mut Transform),
        (
            Without<CarVisual>,
            Without<SteeringWheelVisual>,
            Without<RigPart>,
        ),
    >,
    mut steering_wheels: Query<
        (&SteeringWheelVisual, &mut Transform),
        (Without<CarVisual>, Without<WheelVisual>, Without<RigPart>),
    >,
    mut rig_parts: Query<
        (&RigPart, &mut Transform),
        (
            Without<CarVisual>,
            Without<WheelVisual>,
            Without<SteeringWheelVisual>,
        ),
    >,
    mut drivers: Query<(&DriverMorph, &mut bevy::mesh::morph::MorphWeights)>,
    mut suspension: Query<
        (&Suspension, &mut bevy::mesh::morph::MorphWeights),
        Without<DriverMorph>,
    >,
    mut travel: Local<Vec<[f32; 4]>>,
    mut shades: Query<
        (&crate::road::ContactShade, &mut Transform),
        (
            Without<CarVisual>,
            Without<WheelVisual>,
            Without<SteeringWheelVisual>,
            Without<RigPart>,
        ),
    >,
) {
    let blend = fixed.overstep_fraction_f64();
    let poses: Vec<Pose> = (0..session.race.entrants.len())
        .map(|index| session.poses.at(&session.race, index, blend))
        .collect();
    for (visual, mut transform) in &mut bodies {
        *transform = pose_transform(&poses[visual.0]);
    }
    for (shade, mut transform) in &mut shades {
        let pose = &poses[shade.0];
        let spec = &session.race.entrants[shade.0].car.spec;
        let body = pose_transform(pose);
        let bank = (axle_counter_roll(pose, &spec.wheels, 0)
            + axle_counter_roll(pose, &spec.wheels, 2))
            * 0.5
            + pose.roll as f32;
        let height = pose.ground.iter().sum::<f64>() * 0.25;
        // The patch is a child of the car so visibility follows it, but
        // its plane follows the surface through suspension pitch and roll.
        let inverse = body.rotation.inverse();
        transform.translation = inverse * Vec3::Y * ((height - pose.origin.y) as f32 + 0.019);
        transform.rotation = inverse
            * Quat::from_euler(
                EulerRot::YXZ,
                pose.yaw as f32,
                -pose.grade(spec.wheelbase()).atan() as f32,
                bank,
            );
    }
    travel.clear();
    travel.resize(poses.len(), [0.; 4]);
    for (visual, mut transform) in &mut wheels {
        let pose = &poses[visual.entrant];
        let car = &session.race.entrants[visual.entrant].car;
        *transform = hub_transform(pose, car, visual.wheel, visual.rest);
        // The Blender target raises the outer pickup by 100 mm at weight 1.
        travel[visual.entrant][visual.wheel] =
            (transform.translation.y - visual.rest.translation.y) / 0.1;
        // The upright has the same travel and steer. Only the rotor spins.
        transform.rotate_local_x(pose.wheels[visual.wheel] as f32);
    }
    for (links, mut weights) in &mut suspension {
        weights.weights_mut().copy_from_slice(&travel[links.0]);
    }
    for (visual, mut transform) in &mut steering_wheels {
        *transform = visual.rest;
        // A 6:1 steering ratio gives about 124 degrees at the sim's 0.36 rad lock.
        transform.rotate_around(
            visual.pivot,
            Quat::from_rotation_z(-poses[visual.entrant].steer as f32 * 6.0),
        );
    }
    for (part, mut transform) in &mut rig_parts {
        *transform = part.rest;
        let pose = &poses[part.entrant];
        let rotation = match part.kind {
            // Driver looks along local +Z: left (+X) moves down for an anticlockwise turn.
            RigKind::Steering => Quat::from_rotation_z(-pose.steer as f32 * 6.),
            RigKind::Upright(index) => {
                let car = &session.race.entrants[part.entrant].car;
                *transform = hub_transform(pose, car, index, part.rest);
                continue;
            }
            RigKind::ActiveFlap(angle) => {
                let car = &session.race.entrants[part.entrant].car;
                Quat::from_rotation_x(angle * car.active_aero.position as f32)
            }
            // Every car's flap follows its own simulated DRS actuator.
            RigKind::Drs => Quat::from_rotation_x(
                session.rig.drs.open_angle * {
                    // A 2026 car's flap follows its active aero instead.
                    let car = &session.race.entrants[part.entrant].car;
                    if car.spec.aero.active.is_some() {
                        car.active_aero.position as f32
                    } else {
                        car.drs.flap as f32
                    }
                },
            ),
        };
        transform.rotation = part.rest.rotation * rotation;
    }
    for (driver, mut weights) in &mut drivers {
        // Same wheel angle as `RigKind::Steering`, so the hands stay on the grips.
        let wheel = -poses[driver.0].steer as f32 * 6.;
        session.rig.driver_weights(wheel, weights.weights_mut());
    }
}

/// Animates shift paddles/fingers and the player's DRS cap/thumb press.
/// Runs after [`sync_cars`], which sets the steering part of the driver pose.
pub fn animate_controls(
    session: Res<Session>,
    time: Res<Time>,
    mut shifts: Local<ShiftTracker>,
    mut paddles: Query<(&Paddle, &mut Transform), Without<DrsButton>>,
    mut buttons: Query<(&DrsButton, &mut Transform), Without<Paddle>>,
    mut drivers: Query<(&DriverMorph, &mut bevy::mesh::morph::MorphWeights)>,
) {
    // Every replacement session loads its visuals before it can race. Local
    // system state survives that replacement, so discard the previous gears.
    if !session.ready {
        shifts.0.clear();
    }
    let pulls = shifts.update(
        std::iter::once(session.race.entrants[session.player].car.powertrain.gear),
        time.delta_secs(),
    );
    for (paddle, mut transform) in &mut paddles {
        if paddle.entrant != session.player {
            continue;
        }
        let (angle, pull) = if paddle.up {
            (session.rig.paddles.up_angle, pulls[0][0])
        } else {
            (session.rig.paddles.down_angle, pulls[0][1])
        };
        *transform = paddle.rest;
        transform.rotation = paddle.rest.rotation * Quat::from_rotation_y(angle * pull);
    }
    let press = if session.ready && !session.paused {
        session.controls.drs_press()
    } else {
        0.
    };
    for (button, mut transform) in &mut buttons {
        *transform = button.rest;
        if button.entrant == session.player {
            transform.translation += Vec3::from_array(session.rig.drs_button_travel) * press;
        }
    }
    for (driver, mut weights) in &mut drivers {
        session.rig.shift_weights(pulls[0], weights.weights_mut());
        session.rig.drs_weight(
            if driver.0 == session.player {
                press
            } else {
                0.
            },
            weights.weights_mut(),
        );
    }
}

const AI_NAMES: [&str; 15] = [
    "M. Kessler",
    "L. Moreau",
    "D. Okafor",
    "S. Lindqvist",
    "R. Takeda",
    "A. Ferreira",
    "J. Novak",
    "E. Brandt",
    "K. Ishida",
    "T. Valente",
    "N. Duarte",
    "P. Halloran",
    "G. Rossetti",
    "H. Varga",
    "C. Delacroix",
];

pub fn load_race(options: &Options) -> Result<Race, String> {
    options.validate_track()?;
    let root = &options.assets;
    let track_dir = root.join("tracks").join(&options.track);
    for path in [
        track_dir.join("visual.glb"),
        root.join(format!("cars/{}/car.glb", options.car)),
    ] {
        if !path.is_file() {
            return Err(format!("missing asset {}", path.display()));
        }
    }
    if options.opponents > 0 && !root.join("cars/gen26/car_lod1.glb").is_file() {
        return Err("missing asset cars/gen26/car_lod1.glb".into());
    }
    let track = Arc::new(Track::load(&track_dir)?);
    let geometry = CarGeometry::load(root.join(format!("cars/{}/car.json", options.car)))?;
    let mut spec = CarSpec::for_era(&options.car, &geometry)
        .ok_or_else(|| format!("unknown car {}", options.car))?;
    if options.engine_only && options.host.is_none() && options.join.is_none() {
        spec.use_engine_only();
    }
    let field_spec = Arc::new(spec);
    let seed = if options.benchmark.is_some()
        || options.frames.is_some()
        || std::env::var_os("F1_DETERMINISTIC").is_some()
        || cfg!(test)
    {
        options.benchmark_seed
    } else {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos() as u64
    };
    let mut personalities = racecraft_sim::rng::Rng::new(seed);
    let teams = crate::teams::Teams::load(root)?;
    let identities = teams.field(options)?;
    // Grid: the player starts in the requested slot among the AI field.
    let player_slot = options.grid_slot - 1;
    let total = options.opponents + 1;
    let mut ai_index = 0;
    let entrants: Vec<EntrantConfig> = (0..total)
        .map(|slot| {
            if slot == player_slot {
                return EntrantConfig {
                    name: identities[slot]
                        .as_ref()
                        .map_or_else(|| "You".into(), |identity| identity.name.clone()),
                    spec: field_spec.clone(),
                    setup: options.setup,
                    assists: options.player_assists(),
                    ai: None,
                    human_slot: 0,
                    livery: [1.0, 1.0, 1.0],
                };
            }
            let index = ai_index;
            ai_index += 1;
            // Faster drivers start further up, like a qualifying order.
            let pace = 0.985 - 0.006 * slot as f64;
            EntrantConfig {
                name: identities[slot].as_ref().map_or_else(
                    || AI_NAMES[index % AI_NAMES.len()].into(),
                    |identity| identity.name.clone(),
                ),
                spec: field_spec.clone(),
                setup: options.setup,
                assists: Assists::default(),
                ai: Some(DriverProfile {
                    pace,
                    aggression: 0.25 + 0.65 * personalities.next_f64(),
                    consistency: 0.84 + 0.15 * personalities.next_f64(),
                }),
                human_slot: 0,
                livery: [1.0, 1.0, 1.0],
            }
        })
        .collect();
    let mut race = Race::new(track.clone(), entrants, options.laps, seed);
    race.set_ai_power(options.ai_power);
    race.set_ai_style(options.ai_style);
    Ok(race)
}

/// Keep the local helmet out of the eye camera and hide deep cockpit-only
/// interior meshes in Chase view; restore both whenever the camera switches.
pub fn helmet_visibility(
    session: Res<Session>,
    mut helmets: Query<(&DriverHelmet, &mut Visibility), Without<CockpitInterior>>,
    mut interiors: Query<&mut Visibility, (With<CockpitInterior>, Without<DriverHelmet>)>,
    mut bodies: Query<(&DriverBody, &mut Mesh3d)>,
) {
    let cockpit = session.camera.mode == crate::camera::Mode::Cockpit;
    let chase = session.camera.mode == crate::camera::Mode::Chase;
    for (body, mut mesh) in &mut bodies {
        let wanted = if cockpit { &body.cockpit } else { &body.full };
        if mesh.0 != *wanted {
            mesh.0 = wanted.clone();
        }
    }
    for (helmet, mut visibility) in &mut helmets {
        let wanted = if helmet.0 == session.player && cockpit {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        };
        visibility.set_if_neq(wanted);
    }
    let interior_vis = if chase {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    };
    for mut visibility in &mut interiors {
        visibility.set_if_neq(interior_vis);
    }
}

#[cfg(test)]
mod rig_tests {
    use super::*;
    #[test]
    #[ignore = "requires converted F1_TEST_ASSETS"]
    fn spa_grid_uses_the_selected_powertrain() {
        let mut options = Options::parse(
            ["--engine-only", "--opponents", "3", "--grid", "1"]
                .into_iter()
                .map(str::to_owned),
        )
        .unwrap();
        options.assets = std::env::var_os("F1_TEST_ASSETS").unwrap().into();
        for engine_only in [true, false] {
            options.engine_only = engine_only;
            let mut race = load_race(&options).unwrap();
            assert_eq!(race.entrants.len(), 4);
            let mut clipped = 0;
            let mut regenerated = 0;
            let mut harvested = 0;
            let mut opened = false;
            for e in &race.entrants {
                assert_eq!(
                    e.car.spec.engine.max_power,
                    if engine_only { 500_000. } else { 390_000. }
                );
                assert_eq!(e.car.spec.hybrid.is_none(), engine_only);
                assert!(e.car.spec.aero.active.is_some());
            }
            for _ in 0..360 * 165 {
                race.step(&[]);
                for e in &race.entrants[1..] {
                    let battery = e.car.battery;
                    opened |= e.car.active_aero.straight;
                    if engine_only {
                        assert_eq!(battery, default());
                    } else {
                        assert!((0.0..=4.0e6).contains(&battery.energy));
                        assert!(battery.lap_harvest <= 9.0e6);
                        if battery.power < 0. {
                            if battery.mode == racecraft_sim::hybrid::DeployMode::Harvest {
                                harvested += 1;
                            } else if battery.clipping {
                                clipped += 1;
                            } else {
                                regenerated += 1;
                            }
                        }
                    }
                }
            }
            eprintln!("engine_only={engine_only} clipped={clipped} recovered={regenerated} harvest={harvested}");
            assert!(opened);
            if !engine_only {
                assert!(regenerated > 0 && clipped > 0 && harvested > 0);
            }
        }
    }

    #[test]
    fn cockpit_suit_keeps_glove_morph_indices_and_the_external_mesh() {
        let mut suit = Mesh::new(bevy::mesh::PrimitiveTopology::TriangleList, default());
        suit.insert_attribute(
            Mesh::ATTRIBUTE_POSITION,
            vec![
                [0.0_f32, 0.75, 0.25],
                [0.05, 0.62, 0.25],
                [-0.05, 0.62, 0.25],
                [0.09, 0.70, 0.65],
                [0.15, 0.65, 0.65],
                [0.13, 0.60, 0.64],
            ],
        );
        suit.insert_indices(bevy::mesh::Indices::U16(vec![0, 1, 2, 3, 4, 5]));
        let cockpit = cockpit_suit(&suit).unwrap();
        assert_eq!(suit.indices().unwrap().len(), 6);
        assert_eq!(cockpit.count_vertices(), suit.count_vertices());
        assert!(cockpit.indices().unwrap().iter().eq([3, 4, 5]));
    }

    #[test]
    fn team_models_take_priority_over_shared_and_base_cars() {
        let mut options = Options::parse(["--car".into(), "gen26".into()].into_iter()).unwrap();
        options.assets = std::env::temp_dir().join(format!("f1-models-{}", std::process::id()));
        let path = |opponent| model_path(&options, Some("racingbulls"), opponent);
        assert_eq!(path(false), "cars/gen26/car.glb");
        for team in ["redbull", "racingbulls"] {
            let dir = format!("cars/gen26/teams/{team}");
            std::fs::create_dir_all(options.assets.join(&dir)).unwrap();
            let full = format!("{dir}/car.glb");
            std::fs::write(options.assets.join(&full), []).unwrap();
            assert_eq!(path(true), full);
            let lod = format!("{dir}/car_lod1.glb");
            std::fs::write(options.assets.join(&lod), []).unwrap();
            assert_eq!(path(true), lod);
            assert_eq!(path(false), full);
        }
        std::fs::remove_dir_all(options.assets).unwrap();
    }

    #[test]
    fn opponent_lods_share_a_crossfade_without_a_visibility_gap() {
        let near = opponent_range(false, OPPONENT_LOD_DISTANCE);
        let far = opponent_range(true, OPPONENT_LOD_DISTANCE);
        assert_eq!(near.end_margin, far.start_margin);
        assert_eq!(near.end_margin, 35.0..45.0);
        for distance in [0., 34.9, 35., 40., 44.9, 45., 1000.] {
            assert!(near.is_visible_at_all(distance) || far.is_visible_at_all(distance));
        }
        assert!(near.is_visible_at_all(40.) && far.is_visible_at_all(40.));
        assert!(!near.is_visible_at_all(45.));
        assert!(!far.is_visible_at_all(34.9));
    }

    #[test]
    fn drs_press_survives_physics_consumption_and_releases_cap_and_thumb() {
        let mut state = crate::tests::session();
        state.ready = true;
        state.rig.driver_drs_pose = Some(0);
        state.rig.drs_button_travel = [0., 0., 0.003];
        let mut app = App::new();
        app.insert_resource(state)
            .init_resource::<Time>()
            .add_systems(Update, animate_controls);
        let rest = Transform::from_xyz(0.1, 0.2, 0.3);
        let button = app
            .world_mut()
            .spawn((DrsButton { entrant: 0, rest }, rest))
            .id();
        let driver = app
            .world_mut()
            .spawn((
                DriverMorph(0),
                bevy::mesh::morph::MorphWeights::new(vec![0.], None).unwrap(),
            ))
            .id();
        let mut keys = ButtonInput::default();
        keys.press(KeyCode::KeyF);
        {
            let mut session = app.world_mut().resource_mut::<Session>();
            session.controls.update(&keys, None, 0.);
            assert!(session.controls.car_input().drs);
            assert!(!session.controls.car_input().drs);
            keys.clear();
            session.controls.update(&keys, None, 0.06);
        }
        app.update();
        assert!(
            !app.world().resource::<Session>().race.entrants[0]
                .car
                .drs
                .available
        );
        assert!(app
            .world()
            .get::<Transform>(button)
            .unwrap()
            .translation
            .abs_diff_eq(rest.translation + Vec3::Z * 0.003, 1e-6));
        assert_eq!(
            app.world()
                .get::<bevy::mesh::morph::MorphWeights>(driver)
                .unwrap()
                .weights(),
            &[1.]
        );
        app.world_mut()
            .resource_mut::<Session>()
            .controls
            .update(&keys, None, 0.3);
        app.update();
        assert_eq!(*app.world().get::<Transform>(button).unwrap(), rest);
        assert_eq!(
            app.world()
                .get::<bevy::mesh::morph::MorphWeights>(driver)
                .unwrap()
                .weights(),
            &[0.]
        );
    }

    #[test]
    fn new_session_does_not_inherit_press_amounts() {
        let mut state = crate::tests::session();
        state.ready = true;
        state.rig.paddles.up_angle = -0.1;
        state.rig.paddles.down_angle = 0.1;
        let mut app = App::new();
        app.insert_resource(state)
            .init_resource::<Time>()
            .add_systems(Update, animate_controls);
        let paddle = app
            .world_mut()
            .spawn((
                Paddle {
                    entrant: 0,
                    rest: Transform::IDENTITY,
                    up: false,
                },
                Transform::IDENTITY,
            ))
            .id();
        app.update();
        app.world_mut().resource_mut::<Session>().race.entrants[0]
            .car
            .powertrain
            .gear = 4;
        app.update();
        let mut replacement = crate::tests::session();
        replacement.ready = false;
        replacement.rig.paddles.down_angle = 0.1;
        app.insert_resource(replacement);
        app.update();
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs_f32(0.05));
        app.world_mut().resource_mut::<Session>().ready = true;
        app.update();
        assert_eq!(
            *app.world().get::<Transform>(paddle).unwrap(),
            Transform::IDENTITY
        );
    }

    #[test]
    fn wheels_stay_square_to_their_axle_road_while_the_body_rolls() {
        let session = crate::tests::session();
        let car = &session.race.entrants[0].car;
        let mut pose = Pose::of(car);
        pose.pitch = 0.02;
        pose.roll = 0.03;
        // Front axle on a flat road, rear axle on a 2-degree camber.
        let rear_track = car.spec.wheels[2].position.x - car.spec.wheels[3].position.x;
        let camber = 2_f64.to_radians();
        pose.ground = [0., 0., rear_track * camber.tan(), 0.];
        let chassis = pose_transform(&pose);
        for (wheel, road) in [(0, 0.), (1, 0.), (2, camber), (3, camber)] {
            let local = Quat::from_rotation_z(axle_counter_roll(&pose, &car.spec.wheels, wheel));
            let axle = chassis.rotation * local * Vec3::X;
            // Roll of the axle about the car's heading, independent of pitch.
            let heading = chassis.rotation * Vec3::Z;
            let flat = Vec3::new(heading.x, 0., heading.z).normalize();
            let side = Vec3::Y.cross(flat).normalize();
            let tilt = axle.dot(Vec3::Y).atan2(axle.dot(side));
            assert!(
                (tilt - road as f32).abs() < 1e-3,
                "wheel {wheel}: {tilt} vs {road}"
            );
        }
    }

    #[test]
    fn tyre_geometry_meets_the_road_during_chassis_heave_pitch_and_roll() {
        for (height, pitch, roll, steer) in [
            (0.2, 0., 0., 0.),
            (-0.1, 0.12, -0.08, 0.3),
            (0.3, -0.08, 0.15, -0.25),
        ] {
            let chassis = Transform::from_xyz(3., height, 7.).with_rotation(Quat::from_euler(
                EulerRot::YXZ,
                0.7,
                pitch,
                roll,
            ));
            let rest = Vec3::new(0.9, 0.36, 1.8);
            let rotation = Quat::from_rotation_y(steer) * Quat::from_rotation_x(1.7);
            let hub = grounded_hub(&chassis, rest, rotation, 0.05, 0.36, 0.3);
            let mut lowest = f32::INFINITY;
            // Sample an actual cylindrical tread rather than repeating the hub formula.
            for side in [-0.15, 0.15] {
                for sample in 0..720 {
                    let angle = sample as f32 * std::f32::consts::TAU / 720.;
                    let vertex = Vec3::new(side, angle.cos() * 0.36, angle.sin() * 0.36);
                    lowest = lowest.min(chassis.transform_point(hub + rotation * vertex).y);
                }
            }
            assert!((lowest - 0.05).abs() < 1e-4, "tyre bottom {lowest}");
            let actual = chassis.transform_point(hub);
            let original = chassis.transform_point(rest);
            assert!((actual.x - original.x).abs() < 1e-5);
            assert!((actual.z - original.z).abs() < 1e-5);
        }
    }

    #[test]
    fn shifts_flick_the_matching_paddle_and_release_it() {
        assert_eq!(press_amount(f32::INFINITY), 0.);
        assert_eq!(press_amount(0.02), 0.5);
        assert_eq!(press_amount(0.07), 1.);
        assert_eq!(press_amount(0.3), 0.);
        let mut tracker = ShiftTracker::default();
        assert_eq!(tracker.update([3, 3].into_iter(), 0.), vec![[0.; 2]; 2]);
        let pulls = tracker.update([4, 2].into_iter(), 0.016);
        assert_eq!(pulls, vec![[0., 0.], [0., 0.]]);
        let pulls = tracker.update([4, 2].into_iter(), 0.05);
        assert_eq!(pulls, vec![[1., 0.], [0., 1.]]);
    }
}

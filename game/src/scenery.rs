//! Tight spatially-chunked, vertex-compressed scenery LODs, hardware Early-Z
//! for prepassed alpha-masked foliage, static-scenery frozen AABBs, and
//! spatially-chunked opaque tree shadow proxies.

use crate::{
    assets::{RaceVisualRoot, TRACK_SHADOW_LAYER},
    menu::Frontend,
    meshes::SurfaceGeometry,
    trackside::TracksideMaterial,
    Session,
};
use bevy::{
    asset::RenderAssetUsages,
    camera::{
        primitives::{Aabb, MeshAabb},
        visibility::{NoAutoAabb, NoFrustumCulling, RenderLayers, VisibilityRange},
    },
    gltf::GltfMaterialName,
    math::Vec3A,
    mesh::{Indices, MeshTag, MeshVertexBufferLayoutRef, PrimitiveTopology},
    pbr::{
        ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline,
        MeshPipelineKey,
    },
    prelude::*,
    render::render_resource::{
        AsBindGroup, CompareFunction, Face, RenderPipelineDescriptor, SpecializedMeshPipelineError,
    },
};
use std::collections::{HashMap, HashSet};

const SHADOW_CHUNK_SIZE: f32 = 80.0;
/// Cap vertices per spatial tile below `u16::MAX` so every merged tile uses
/// compact 16-bit indices.
const MAX_TILE_VERTS: usize = 60_000;
const FANS_TILE_SIZE: f32 = 32.0;
const CANOPY_NEAR_END: f32 = 85.0;
const CANOPY_MID_END: f32 = 210.0;
const WOODLAND_NEAR_END: f32 = 320.0;
const HERO_LOD_SWITCH: f32 = 75.0;

/// Extension for alpha-masked foliage (`canopy` & `woodland`) whose cutout
/// silhouettes are already resolved by `early prepass` / `late prepass`.
///
/// In `main_opaque_pass_3d` (whenever `DEPTH_PREPASS` is active), we switch
/// depth testing to `CompareFunction::Equal` (depth writes off) and strip
/// `MAY_DISCARD` so the GPU keeps hardware Early-Z enabled and skips shading
/// occluded tree layers with bit-identical pixels. Cameras without a depth
/// prepass (e.g. rearview mirrors) keep full `MAY_DISCARD` alpha testing.
#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
pub struct PrepassedFoliage {}

impl MaterialExtension for PrepassedFoliage {
    fn specialize(
        _pipeline: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        key: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        let is_prepass = descriptor.vertex.shader_defs.iter().any(|d| {
            matches!(d, bevy::shader::ShaderDefVal::Bool(name, _) if name == "PREPASS_PIPELINE")
        });
        if !is_prepass && key.mesh_key.contains(MeshPipelineKey::DEPTH_PREPASS) {
            if let Some(ds) = descriptor.depth_stencil.as_mut() {
                ds.depth_compare = Some(CompareFunction::Equal);
                ds.depth_write_enabled = Some(false);
            }
            if let Some(frag) = descriptor.fragment.as_mut() {
                frag.shader_defs.retain(|d| {
                    !matches!(d, bevy::shader::ShaderDefVal::Bool(name, _) if name == "MAY_DISCARD")
                });
            }
        }
        Ok(())
    }
}

pub type FoliageMaterial = ExtendedMaterial<StandardMaterial, PrepassedFoliage>;

/// Tracks created canopy `FoliageMaterial` handles so toggling `surface_detail`
/// updates `diffuse_transmission` live.
#[derive(Resource, Default)]
pub struct FoliageMaterials {
    canopy: Vec<Handle<FoliageMaterial>>,
}

#[derive(Component, Clone, Copy, PartialEq, Eq, Hash)]
struct CompressedScenery(u8);

fn layout_bits(has_uvs: bool, has_colors: bool, has_tangents: bool) -> u8 {
    u8::from(has_uvs) | (u8::from(has_colors) << 1) | (u8::from(has_tangents) << 2)
}

fn mesh_layout_bits(mesh: &Mesh) -> u8 {
    layout_bits(
        mesh.contains_attribute(Mesh::ATTRIBUTE_UV_0),
        mesh.contains_attribute(Mesh::ATTRIBUTE_COLOR),
        mesh.contains_attribute(Mesh::ATTRIBUTE_TANGENT),
    )
}

#[derive(Component)]
struct SceneryWarmup;

#[derive(Resource, Default)]
struct SceneryWarmupState {
    spawned: bool,
    frames: u32,
}

pub struct SceneryPlugin;

impl Plugin for SceneryPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<FoliageMaterials>()
            .init_resource::<SceneryWarmupState>()
            .add_systems(
                PostUpdate,
                select_crowns
                    .after(TransformSystems::Propagate)
                    .before(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate),
            )
            .add_plugins(MaterialPlugin::<FoliageMaterial>::default())
            .add_systems(
                Update,
                (
                    sync_foliage_detail.after(crate::road::prepare),
                    warm_scenery_pipelines,
                ),
            );
    }
}

/// All levels share a pivot and the bounds of their original model. Keep
/// just one mesh in Bevy's per-view visibility and extraction queries.
struct CrownLevel {
    mesh: Handle<Mesh>,
    end_squared: f32,
    layout: Option<u8>,
}

struct Crown {
    entity: Entity,
    position: Vec3A,
    model: usize,
    active: usize,
}

#[derive(Component, Default)]
struct Forest {
    trees: Vec<Crown>,
    models: Vec<(Handle<FoliageMaterial>, Vec<CrownLevel>)>,
}

fn select_crowns(
    views: Query<(&Camera, &GlobalTransform, Option<&RenderLayers>), With<Camera3d>>,
    mut forests: Query<&mut Forest>,
    mut trees: Query<(&mut Mesh3d, &mut Visibility)>,
) {
    let eyes: Vec<_> = views
        .iter()
        .filter(|(camera, _, layers)| {
            camera.is_active && layers.is_none_or(|l| l.intersects(&RenderLayers::default()))
        })
        .map(|(_, transform, _)| transform.translation_vec3a())
        .collect();
    for mut forest in &mut forests {
        let Forest {
            trees: entries,
            models,
        } = &mut *forest;
        for tree in entries {
            // Use the most detailed mesh needed by any active view, including
            // rear-view mirrors. Do not let an inactive camera pin a near LOD.
            let distance = eyes
                .iter()
                .map(|eye| tree.position.distance_squared(*eye))
                .fold(f32::INFINITY, f32::min);
            let levels = &models[tree.model].1;
            let next = levels.partition_point(|level| level.end_squared <= distance);
            if tree.active == next {
                continue;
            }
            if let Ok((mut mesh, mut visibility)) = trees.get_mut(tree.entity) {
                if let Some(level) = levels.get(next) {
                    mesh.0 = level.mesh.clone();
                    visibility.set_if_neq(Visibility::Inherited);
                } else {
                    *visibility = Visibility::Hidden;
                }
                tree.active = next;
            }
        }
    }
}

/// Draw subpixel warmup samples of every distinct scenery pipeline
/// (`FoliageMaterial`, `TracksideMaterial`, and compressed `StandardMaterial`
/// meshes) right after scene load so no Vulkan shader compiles mid-race.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn warm_scenery_pipelines(
    mut commands: Commands,
    session: Res<Session>,
    mut state: ResMut<SceneryWarmupState>,
    forests: Query<&Forest>,
    trackside: Query<(
        &Mesh3d,
        &MeshMaterial3d<TracksideMaterial>,
        Option<&CompressedScenery>,
    )>,
    standard: Query<
        (
            &Mesh3d,
            &MeshMaterial3d<StandardMaterial>,
            Option<&CompressedScenery>,
        ),
        Without<RenderLayers>,
    >,
    mut warmup: Query<(Entity, &mut Transform), With<SceneryWarmup>>,
) {
    if !session.ready {
        state.spawned = false;
        state.frames = 0;
        for (entity, _) in &warmup {
            commands.entity(entity).despawn();
        }
        return;
    }
    const WARMUP_FRAMES: u32 = 16;
    if state.frames >= WARMUP_FRAMES {
        for (entity, _) in &warmup {
            commands.entity(entity).despawn();
        }
        return;
    }
    let (eye, target) = session.camera.listener();
    let point = (eye + (target - eye).normalize_or_zero() * 2.0).as_vec3();
    if !state.spawned {
        state.spawned = true;
        let sample = || {
            (
                SceneryWarmup,
                Transform::from_translation(point).with_scale(Vec3::splat(0.0001)),
                NoFrustumCulling,
            )
        };
        let mut seen_foliage = HashSet::new();
        for forest in &forests {
            for (material, levels) in &forest.models {
                for level in levels {
                    if seen_foliage.insert((material.id(), level.layout)) {
                        commands.spawn((
                            sample(),
                            Mesh3d(level.mesh.clone()),
                            MeshMaterial3d(material.clone()),
                        ));
                    }
                }
            }
        }
        let mut seen_trackside = HashSet::new();
        for (mesh, mat, layout) in &trackside {
            if seen_trackside.insert((mat.0.id(), layout.copied())) {
                commands.spawn((sample(), mesh.clone(), mat.clone(), MeshTag::new(0)));
            }
        }
        let mut seen_std = HashSet::new();
        for (mesh, mat, layout) in &standard {
            if seen_std.insert((mat.0.id(), layout.copied())) {
                commands.spawn((sample(), mesh.clone(), mat.clone()));
            }
        }
    }
    for (_, mut transform) in &mut warmup {
        transform.translation = point;
    }
    state.frames += 1;
}

fn sync_foliage_detail(
    frontend: Res<Frontend>,
    mut registry: ResMut<FoliageMaterials>,
    mut materials: ResMut<Assets<FoliageMaterial>>,
    mut applied: Local<Option<bool>>,
) {
    registry.canopy.retain(|h| materials.contains(h));
    let enabled = frontend.video.surface_detail;
    if *applied == Some(enabled) {
        return;
    }
    *applied = Some(enabled);
    let transmission = if enabled { 0.13 } else { 0.0 };
    for handle in &registry.canopy {
        if let Some(mut mat) = materials.get_mut(handle) {
            mat.base.diffuse_transmission = transmission;
        }
    }
}

fn calibrate_foliage(
    original: &StandardMaterial,
    is_canopy: bool,
    surface_detail: bool,
) -> StandardMaterial {
    let mut m = original.clone();
    m.double_sided = false;
    m.cull_mode = Some(Face::Back);
    m.perceptual_roughness = 0.94;
    m.diffuse_transmission = if is_canopy && surface_detail {
        0.13
    } else {
        0.0
    };
    m.reflectance = 0.14;
    m.base_color = Color::linear_rgb(0.83, 0.82, 0.67);
    m.alpha_mode = AlphaMode::Mask(0.49);
    m
}

pub(crate) struct ShadowChunk {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    indices: Vec<u32>,
}

impl ShadowChunk {
    pub(crate) fn new() -> Self {
        Self {
            positions: Vec::new(),
            normals: Vec::new(),
            indices: Vec::new(),
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    pub(crate) fn append(
        &mut self,
        positions: &[[f32; 3]],
        normals: &[[f32; 3]],
        indices: &[u32],
        affine: bevy::math::Affine3A,
    ) {
        let base = self.positions.len() as u32;
        let mat3 = Mat3::from(affine.matrix3);
        let det = mat3.determinant();
        let normal_mat = if det.abs() > 1e-8 {
            mat3.inverse().transpose()
        } else {
            mat3
        };
        let flip = det < 0.0;
        for (&pos, &nrm) in positions.iter().zip(normals) {
            let wp = affine.transform_point3(Vec3::from_array(pos));
            let wn = (normal_mat * Vec3::from_array(nrm)).normalize_or(Vec3::Y);
            self.positions.push(wp.to_array());
            self.normals.push(wn.to_array());
        }
        for tri in indices.chunks_exact(3) {
            if flip {
                self.indices
                    .extend_from_slice(&[base + tri[0], base + tri[2], base + tri[1]]);
            } else {
                self.indices
                    .extend_from_slice(&[base + tri[0], base + tri[1], base + tri[2]]);
            }
        }
    }

    pub(crate) fn into_mesh(mut self) -> Mesh {
        let count = self.positions.len();
        if !self.indices.is_empty() {
            meshopt::optimize_vertex_cache_in_place(&mut self.indices, count);
        }
        let indices = if count <= u16::MAX as usize {
            Indices::U16(self.indices.into_iter().map(|i| i as u16).collect())
        } else {
            Indices::U32(self.indices)
        };
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
        .with_inserted_indices(indices);
        let _ = mesh.compress_mesh(&crate::meshes::compact_compression_args());
        mesh
    }
}

struct SceneryTile {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uvs: Option<Vec<[f32; 2]>>,
    colors: Option<Vec<[f32; 4]>>,
    indices: Vec<u32>,
}

impl SceneryTile {
    fn new(has_uvs: bool, has_colors: bool) -> Self {
        Self {
            positions: Vec::new(),
            normals: Vec::new(),
            uvs: has_uvs.then(Vec::new),
            colors: has_colors.then(Vec::new),
            indices: Vec::new(),
        }
    }

    fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    fn append(&mut self, geo: &SurfaceGeometry, affine: bevy::math::Affine3A, origin: Vec3) {
        let base = self.positions.len() as u32;
        let mat3 = Mat3::from(affine.matrix3);
        let det = mat3.determinant();
        let normal_mat = if det.abs() > 1e-8 {
            mat3.inverse().transpose()
        } else {
            mat3
        };
        let flip = det < 0.0;
        let count = geo.positions.len();
        self.positions.reserve(count);
        self.normals.reserve(count);
        for (&pos, &nrm) in geo.positions.iter().zip(&geo.normals) {
            let wp = affine.transform_point3(Vec3::from_array(pos)) - origin;
            let wn = (normal_mat * Vec3::from_array(nrm)).normalize_or(Vec3::Y);
            self.positions.push(wp.to_array());
            self.normals.push(wn.to_array());
        }
        if let Some(dst) = self.uvs.as_mut() {
            if let Some(src) = geo.uvs.as_ref() {
                dst.extend_from_slice(src);
            } else {
                dst.resize(dst.len() + count, [0.0, 0.0]);
            }
        }
        if let Some(dst) = self.colors.as_mut() {
            if let Some(src) = geo.colors.as_ref() {
                dst.extend_from_slice(src);
            } else {
                dst.resize(dst.len() + count, [1.0, 1.0, 1.0, 1.0]);
            }
        }
        self.indices.reserve(geo.indices.len());
        for tri in geo.indices.chunks_exact(3) {
            if flip {
                self.indices
                    .extend_from_slice(&[base + tri[0], base + tri[2], base + tri[1]]);
            } else {
                self.indices
                    .extend_from_slice(&[base + tri[0], base + tri[1], base + tri[2]]);
            }
        }
    }

    fn into_mesh(mut self) -> Mesh {
        let count = self.positions.len();
        if !self.indices.is_empty() {
            meshopt::optimize_vertex_cache_in_place(&mut self.indices, count);
        }
        let indices = if count <= u16::MAX as usize {
            Indices::U16(self.indices.into_iter().map(|i| i as u16).collect())
        } else {
            Indices::U32(self.indices)
        };
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
        .with_inserted_indices(indices);
        if let Some(uvs) = self.uvs {
            mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
        }
        if let Some(colors) = self.colors {
            mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
        }
        let _ = mesh.compress_mesh(&crate::meshes::compact_compression_args());
        mesh
    }
}

struct TileBucket {
    material_name: &'static str,
    material: Handle<StandardMaterial>,
    range: VisibilityRange,
    no_shadow_receiver: bool,
    origin: Vec3,
    chunks: Vec<SceneryTile>,
}

impl TileBucket {
    fn append(&mut self, geo: &SurfaceGeometry, affine: bevy::math::Affine3A) {
        let need_new = self
            .chunks
            .last()
            .is_none_or(|c| c.positions.len() + geo.positions.len() > MAX_TILE_VERTS);
        if need_new {
            self.chunks
                .push(SceneryTile::new(geo.uvs.is_some(), geo.colors.is_some()));
        }
        self.chunks
            .last_mut()
            .unwrap()
            .append(geo, affine, self.origin);
    }
}

pub(crate) fn world_affine(
    entity: Entity,
    root: Entity,
    parents: &Query<&ChildOf>,
    transforms: &Query<&Transform>,
) -> bevy::math::Affine3A {
    let mut chain = Vec::new();
    let mut cur = entity;
    loop {
        if let Ok(transform) = transforms.get(cur) {
            chain.push(*transform);
        }
        if cur == root {
            break;
        }
        let Ok(parent) = parents.get(cur) else {
            break;
        };
        cur = parent.parent();
    }
    let mut affine = bevy::math::Affine3A::IDENTITY;
    for transform in chain.into_iter().rev() {
        affine *= transform.compute_affine();
    }
    affine
}

fn cached_aabb(
    mesh_id: AssetId<Mesh>,
    meshes: &Assets<Mesh>,
    cache: &mut HashMap<AssetId<Mesh>, Option<Aabb>>,
) -> Option<Aabb> {
    *cache
        .entry(mesh_id)
        .or_insert_with(|| meshes.get(mesh_id).and_then(MeshAabb::get_aabb))
}

fn freeze_bounds(entity_commands: &mut EntityCommands, aabb: Option<Aabb>, pad: Vec3A) {
    if let Some(mut aabb) = aabb {
        aabb.half_extents += pad;
        entity_commands.insert((aabb, NoAutoAabb));
    }
}

fn quantize_pos(pos: Vec3) -> (i32, i32, i32) {
    (
        (pos.x * 100.0).round() as i32,
        (pos.y * 100.0).round() as i32,
        (pos.z * 100.0).round() as i32,
    )
}

#[derive(Clone)]
struct MergeSpec {
    material: &'static str,
    target_tris: usize,
    error: f32,
    sloppy: bool,
    tile_size: f32,
    range: VisibilityRange,
    no_shadow_receiver: bool,
}

fn merge_spec(material: &str) -> Option<MergeSpec> {
    match material {
        "verge" => Some(MergeSpec {
            material: "verge",
            target_tris: 120,
            error: 0.18,
            sloppy: true,
            tile_size: 40.0,
            range: VisibilityRange {
                start_margin: 0.0..0.0,
                end_margin: 122.0..122.0,
                use_aabb: true,
            },
            no_shadow_receiver: false,
        }),
        "undergrowth" => Some(MergeSpec {
            material: "undergrowth",
            target_tris: 160,
            error: 0.14,
            sloppy: true,
            tile_size: 48.0,
            range: VisibilityRange {
                start_margin: 0.0..0.0,
                end_margin: 260.0..260.0,
                use_aabb: true,
            },
            no_shadow_receiver: false,
        }),
        "trunk" => Some(MergeSpec {
            material: "trunk",
            target_tris: 72,
            error: 0.14,
            sloppy: true,
            tile_size: 56.0,
            range: VisibilityRange {
                start_margin: 0.0..0.0,
                end_margin: 760.0..760.0,
                use_aabb: true,
            },
            no_shadow_receiver: false,
        }),
        "fans_static" => Some(MergeSpec {
            material: "fans_static",
            target_tris: 420,
            error: 0.04,
            sloppy: false,
            tile_size: FANS_TILE_SIZE,
            range: VisibilityRange::abrupt(0.0, 98.0),
            no_shadow_receiver: false,
        }),
        "fans_far" => Some(MergeSpec {
            material: "fans_far",
            target_tris: usize::MAX,
            error: 0.0,
            sloppy: false,
            tile_size: FANS_TILE_SIZE,
            range: VisibilityRange::abrupt(98.0, 440.0),
            no_shadow_receiver: true,
        }),
        _ => None,
    }
}

fn within_track_margin(
    pos: Vec3,
    track_grid: &HashMap<(i32, i32), Vec<(f32, f32)>>,
    margin: f32,
) -> bool {
    if track_grid.is_empty() {
        return true;
    }
    const CELL: f32 = 60.0;
    let gx = (pos.x / CELL).floor() as i32;
    let gz = (pos.z / CELL).floor() as i32;
    let radius = (margin / CELL).ceil() as i32 + 1;
    let limit_sq = margin * margin;
    for dz in -radius..=radius {
        for dx in -radius..=radius {
            let Some(pts) = track_grid.get(&(gx + dx, gz + dz)) else {
                continue;
            };
            for &(px, pz) in pts {
                let ddx = pos.x - px;
                let ddz = pos.z - pz;
                if ddx * ddx + ddz * ddz <= limit_sq {
                    return true;
                }
            }
        }
    }
    false
}

/// Build tight spatially-chunked, vertex-compressed scenery LODs, upgrade
/// alpha-masked foliage to hardware Early-Z `FoliageMaterial`, freeze static
/// track AABBs, and create spatially-chunked opaque tree shadow proxies on
/// `TRACK_SHADOW_LAYER`.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn build_track(
    root: Entity,
    surface_detail: bool,
    stations: &[racecraft_sim::track::Station],
    commands: &mut Commands,
    children: &Query<&Children>,
    parents: &Query<&ChildOf>,
    transforms: &Query<&Transform>,
    material_names: &Query<&GltfMaterialName>,
    mesh_names: &Query<&bevy::gltf::GltfMeshName>,
    mesh_handles: &Query<&Mesh3d>,
    material_handles: &Query<&MeshMaterial3d<StandardMaterial>>,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    foliage_materials: &mut Assets<FoliageMaterial>,
    foliage_registry: &mut FoliageMaterials,
) {
    let mut simplified_cache: HashMap<(AssetId<Mesh>, usize), Option<(Handle<Mesh>, u8)>> =
        HashMap::new();
    let mut surface_geo_cache: HashMap<(AssetId<Mesh>, usize), Option<SurfaceGeometry>> =
        HashMap::new();
    let mut aabb_cache: HashMap<AssetId<Mesh>, Option<Aabb>> = HashMap::new();
    let mut shadow_geo_cache: HashMap<
        (AssetId<Mesh>, bool),
        Option<(Vec<[f32; 3]>, Vec<[f32; 3]>, Vec<u32>)>,
    > = HashMap::new();
    let mut foliage_mat_cache: HashMap<(AssetId<StandardMaterial>, bool), Handle<FoliageMaterial>> =
        HashMap::new();
    let mut shadow_chunks: HashMap<(i32, i32), ShadowChunk> = HashMap::new();
    let mut tile_buckets: HashMap<(&'static str, AssetId<StandardMaterial>, i32, i32), TileBucket> =
        HashMap::new();
    let mut track_grid: HashMap<(i32, i32), Vec<(f32, f32)>> = HashMap::new();
    for station in stations.iter().step_by(4) {
        let px = station.position.x as f32;
        let pz = station.position.z as f32;
        let cell = ((px / 60.0).floor() as i32, (pz / 60.0).floor() as i32);
        track_grid.entry(cell).or_default().push((px, pz));
    }

    // Match the original tree models to the authored distant variants.
    // Also collect static spectator positions and compute the shared
    // per-cell anchor Y so paired `fans_static` (0..98 m) and `fans_far` (98..440 m)
    // tiles share the exact same world origin and switch atomically at 98 m.
    let mut distant_crowns = HashMap::new();
    let mut fans_static_positions: HashSet<(i32, i32, i32)> = HashSet::new();
    let mut fans_cell_y: HashMap<(i32, i32), (f32, u32)> = HashMap::new();
    for entity in children.iter_descendants(root) {
        let Ok(mesh) = mesh_handles.get(entity) else {
            continue;
        };
        let Ok(name) = material_names.get(entity) else {
            continue;
        };
        if name.0 == "canopy" {
            if let Ok(mesh_name) = mesh_names.get(entity) {
                if let Some(base) = mesh_name.0.strip_suffix("_far") {
                    distant_crowns.insert(base, mesh.0.clone());
                }
            }
        }
        if name.0.trim_start_matches("ground:") == "fans_static"
            && !children.get(entity).is_ok_and(|c| !c.is_empty())
        {
            let pos = Vec3::from(world_affine(entity, root, parents, transforms).translation);
            fans_static_positions.insert(quantize_pos(pos));
            let cell = (
                (pos.x / FANS_TILE_SIZE).floor() as i32,
                (pos.z / FANS_TILE_SIZE).floor() as i32,
            );
            let entry = fans_cell_y.entry(cell).or_insert((0.0, 0));
            entry.0 += pos.y;
            entry.1 += 1;
        }
    }

    let mut get_foliage_mat = |mat_handle: &Handle<StandardMaterial>,
                               is_canopy: bool,
                               materials: &Assets<StandardMaterial>,
                               foliage_materials: &mut Assets<FoliageMaterial>,
                               foliage_registry: &mut FoliageMaterials|
     -> Option<Handle<FoliageMaterial>> {
        let key = (mat_handle.id(), is_canopy);
        if let Some(existing) = foliage_mat_cache.get(&key) {
            return Some(existing.clone());
        }
        let original = materials.get(mat_handle)?;
        let base = calibrate_foliage(original, is_canopy, surface_detail);
        let handle = foliage_materials.add(ExtendedMaterial {
            base,
            extension: PrepassedFoliage {},
        });
        if is_canopy {
            foliage_registry.canopy.push(handle.clone());
        }
        foliage_mat_cache.insert(key, handle.clone());
        Some(handle)
    };

    let mut forest = Forest::default();
    let mut models = HashMap::new();
    let mut merged_entities = 0usize;

    for entity in children.iter_descendants(root) {
        let Ok(mesh_handle) = mesh_handles.get(entity) else {
            continue;
        };
        let mesh_id = mesh_handle.0.id();
        let Ok(name) = material_names.get(entity) else {
            let aabb = cached_aabb(mesh_id, meshes, &mut aabb_cache);
            freeze_bounds(&mut commands.entity(entity), aabb, Vec3A::ZERO);
            continue;
        };
        let material = name.0.trim_start_matches("ground:");
        let tris = meshes.get(mesh_id).map_or(0, crate::meshes::triangle_count);
        let is_leaf = !children.get(entity).is_ok_and(|c| !c.is_empty());

        // Animated trackside props displace vertices in a GPU vertex shader;
        // pad their static AABB so frustum/occlusion culling stays conservative.
        let anim_pad = match material {
            "fans_seat" | "fans_bank" => Vec3A::new(0.25, 0.30, 0.35),
            "race_flag" => Vec3A::new(0.30, 0.45, 0.55),
            _ => Vec3A::ZERO,
        };

        // Upgrade alpha-masked `canopy` and `woodland` materials to hardware
        // Early-Z `FoliageMaterial`.
        let foliage_mat = if matches!(material, "canopy" | "woodland") {
            material_handles.get(entity).ok().and_then(|mat_handle| {
                get_foliage_mat(
                    &mat_handle.0,
                    material == "canopy",
                    materials,
                    foliage_materials,
                    foliage_registry,
                )
            })
        } else {
            None
        };

        // Replace expensive alpha-masked high-poly tree shadow casters with
        // spatially-chunked opaque shadow proxies on TRACK_SHADOW_LAYER.
        let mut cached_affine = None;
        if matches!(material, "canopy" | "trunk") {
            let is_canopy = material == "canopy";
            let affine = world_affine(entity, root, parents, transforms);
            cached_affine = Some(affine);
            let pos = affine.translation;
            let geo = shadow_geo_cache
                .entry((mesh_id, is_canopy))
                .or_insert_with(|| {
                    let source = meshes.get(mesh_id)?;
                    let (target, error) = if is_canopy { (36, 1.0) } else { (12, 1.0) };
                    crate::meshes::extract_shadow_geometry(source, target, error, 0.0)
                });
            if let Some((positions, normals, indices)) = geo.as_ref() {
                commands.entity(entity).insert(bevy::light::NotShadowCaster);
                let cx = (pos.x / SHADOW_CHUNK_SIZE).floor() as i32;
                let cz = (pos.z / SHADOW_CHUNK_SIZE).floor() as i32;
                shadow_chunks
                    .entry((cx, cz))
                    .or_insert_with(ShadowChunk::new)
                    .append(positions, normals, indices, affine);
            }
        }

        // Trees share only a handful of meshes. Keep the geometry instanced
        // and give every level the *same* pivot. Measuring distance to a
        // merged tile's centre can leave holes at its edges as the camera moves.
        if let Some(fmat) = &foliage_mat {
            let affine =
                cached_affine.unwrap_or_else(|| world_affine(entity, root, parents, transforms));
            let pos = Vec3::from(affine.translation);
            let woodland = material == "woodland";
            let hero = !woodland && tris > 4000;
            let authored = mesh_names
                .get(entity)
                .ok()
                .and_then(|name| distant_crowns.get(name.0.as_str()));
            let source = authored.unwrap_or(&mesh_handle.0);
            let near =
                hero || (!woodland && within_track_margin(pos, &track_grid, CANOPY_NEAR_END + 25.));
            let mid_end = if woodland {
                WOODLAND_NEAR_END
            } else {
                CANOPY_MID_END
            };
            let mid = within_track_margin(pos, &track_grid, mid_end + 25.);
            let model = *models
                .entry((mesh_id, fmat.id(), near, mid))
                .or_insert_with(|| {
                    let mut levels = Vec::with_capacity(3);
                    if near {
                        let distance = if hero {
                            HERO_LOD_SWITCH
                        } else {
                            CANOPY_NEAR_END
                        };
                        levels.push(CrownLevel {
                            mesh: mesh_handle.0.clone(),
                            layout: None,
                            end_squared: distance * distance,
                        });
                    }
                    let mut crown = |budget| {
                        let lod = simplified_cache
                            .entry((source.id(), budget))
                            .or_insert_with(|| {
                                let mut mesh =
                                    crate::meshes::simplify_crown(meshes.get(source)?, budget)?;
                                let bits = mesh_layout_bits(&mesh);
                                let _ =
                                    mesh.compress_mesh(&crate::meshes::compact_compression_args());
                                Some((meshes.add(mesh), bits))
                            });
                        lod.clone().map_or_else(
                            || (source.clone(), None),
                            |(mesh, bits)| (mesh, Some(bits)),
                        )
                    };
                    if mid {
                        let (mesh, layout) = if hero {
                            (source.clone(), None)
                        } else {
                            crown(if woodland { 1050 } else { 450 })
                        };
                        levels.push(CrownLevel {
                            mesh,
                            layout,
                            end_squared: mid_end * mid_end,
                        });
                    }
                    let (mesh, layout) = crown(if woodland { 560 } else { 175 });
                    let end = if woodland { 1250. } else { 760. };
                    levels.push(CrownLevel {
                        mesh,
                        layout,
                        end_squared: end * end,
                    });
                    forest.models.push((fmat.clone(), levels));
                    forest.models.len() - 1
                });
            let mut tree = commands.entity(entity);
            tree.remove::<(MeshMaterial3d<StandardMaterial>, VisibilityRange)>()
                .insert((MeshMaterial3d(fmat.clone()), bevy::light::NotShadowCaster));
            freeze_bounds(
                &mut tree,
                cached_aabb(mesh_id, meshes, &mut aabb_cache),
                Vec3A::ZERO,
            );
            forest.trees.push(Crown {
                entity,
                position: affine.translation,
                model,
                active: usize::MAX,
            });
            continue;
        }

        // Spatially merge high-entity-count static scenery into tight, compressed
        // U16-indexed tiles and despawn the individual leaf entities.
        if is_leaf && !(material == "trunk" && tris > 1000) {
            if let (Some(spec), Ok(mat_handle)) =
                (merge_spec(material), material_handles.get(entity))
            {
                let affine = cached_affine
                    .unwrap_or_else(|| world_affine(entity, root, parents, transforms));
                let pos = Vec3::from(affine.translation);
                let can_merge = if material == "fans_far" {
                    fans_static_positions.contains(&quantize_pos(pos))
                } else {
                    true
                };
                if can_merge {
                    let geo = surface_geo_cache
                        .entry((mesh_id, spec.target_tris))
                        .or_insert_with(|| {
                            let source = meshes.get(mesh_id)?;
                            crate::meshes::extract_surface_geometry(
                                source,
                                spec.target_tris,
                                spec.error,
                                spec.sloppy,
                            )
                        });
                    if let Some(geo) = geo.as_ref() {
                        let cx = (pos.x / spec.tile_size).floor() as i32;
                        let cz = (pos.z / spec.tile_size).floor() as i32;
                        let origin = if matches!(material, "fans_static" | "fans_far") {
                            let y = fans_cell_y
                                .get(&(cx, cz))
                                .map_or(pos.y, |&(sum, count)| sum / count.max(1) as f32);
                            Vec3::new(
                                (cx as f32 + 0.5) * spec.tile_size,
                                y,
                                (cz as f32 + 0.5) * spec.tile_size,
                            )
                        } else {
                            Vec3::new(
                                (cx as f32 + 0.5) * spec.tile_size,
                                0.0,
                                (cz as f32 + 0.5) * spec.tile_size,
                            )
                        };
                        let key = (spec.material, mat_handle.0.id(), cx, cz);
                        let bucket = tile_buckets.entry(key).or_insert_with(|| TileBucket {
                            material_name: spec.material,
                            material: mat_handle.0.clone(),
                            range: spec.range.clone(),
                            no_shadow_receiver: spec.no_shadow_receiver,
                            origin,
                            chunks: Vec::new(),
                        });
                        bucket.append(geo, affine);
                        commands.entity(entity).despawn();
                        merged_entities += 1;
                        continue;
                    }
                }
            }
        }

        // Remaining scenery (animated fans_seat / fans_bank / race_flag,
        // fans_seat-paired fans_far, race_crowd, and unique track structures):
        // keep instanced with compressed runtime LODs and frozen AABBs.
        let target_spec = match material {
            "trunk" if tris > 1000 => Some((350, 0.03, true)),
            "fans_seat" | "fans_bank" | "race_crowd" if tris > 460 => Some((420, 0.04, false)),
            _ => None,
        };
        let mut final_mesh_id = mesh_id;
        if let Some((target_tris, error, sloppy)) = target_spec {
            let simplified = simplified_cache
                .entry((mesh_id, target_tris))
                .or_insert_with(|| {
                    meshes
                        .get(mesh_id)
                        .and_then(|m| crate::meshes::simplify_mesh(m, target_tris, error, sloppy))
                        .map(|mut m| {
                            let bits = mesh_layout_bits(&m);
                            let _ = m.compress_mesh(&crate::meshes::compact_compression_args());
                            (meshes.add(m), bits)
                        })
                })
                .clone();
            if let Some((simplified, bits)) = simplified {
                final_mesh_id = simplified.id();
                commands
                    .entity(entity)
                    .insert((Mesh3d(simplified), CompressedScenery(bits)));
            }
        }
        let aabb = cached_aabb(final_mesh_id, meshes, &mut aabb_cache)
            .or_else(|| cached_aabb(mesh_id, meshes, &mut aabb_cache));
        freeze_bounds(&mut commands.entity(entity), aabb, anim_pad);
    }

    let mut spawned_tiles = 0usize;
    commands.entity(root).insert(forest);
    let mut tile_verts = 0usize;
    for (_, bucket) in tile_buckets {
        for chunk in bucket.chunks {
            if chunk.is_empty() {
                continue;
            }
            tile_verts += chunk.positions.len();
            let bits = layout_bits(chunk.uvs.is_some(), chunk.colors.is_some(), false);
            let mesh = chunk.into_mesh();
            let aabb = mesh.get_aabb();
            let mut tile = commands.spawn((
                RaceVisualRoot,
                CompressedScenery(bits),
                GltfMaterialName(bucket.material_name.to_owned()),
                Mesh3d(meshes.add(mesh)),
                Transform::from_translation(bucket.origin),
                bevy::light::NotShadowCaster,
                bucket.range.clone(),
            ));
            tile.insert(MeshMaterial3d(bucket.material.clone()));
            if bucket.no_shadow_receiver {
                tile.insert(bevy::light::NotShadowReceiver);
            }
            freeze_bounds(&mut tile, aabb, Vec3A::ZERO);
            spawned_tiles += 1;
        }
    }
    debug!(
        "Scenery tiles: merged {merged_entities} entities -> {spawned_tiles} tiles ({tile_verts} verts)"
    );

    if !shadow_chunks.is_empty() {
        let shadow_material = materials.add(StandardMaterial {
            base_color: Color::BLACK,
            alpha_mode: AlphaMode::Opaque,
            cull_mode: Some(Face::Back),
            double_sided: false,
            unlit: true,
            ..default()
        });
        let chunk_count = shadow_chunks.len();
        let mut shadow_tris = 0usize;
        for (_, builder) in shadow_chunks {
            if builder.is_empty() {
                continue;
            }
            shadow_tris += builder.indices.len() / 3;
            let mesh = builder.into_mesh();
            let aabb = mesh.get_aabb();
            let mut chunk = commands.spawn((
                RaceVisualRoot,
                Mesh3d(meshes.add(mesh)),
                MeshMaterial3d(shadow_material.clone()),
                Transform::IDENTITY,
                RenderLayers::layer(TRACK_SHADOW_LAYER),
            ));
            freeze_bounds(&mut chunk, aabb, Vec3A::ZERO);
        }
        debug!("Scenery shadow chunks: {chunk_count} ({SHADOW_CHUNK_SIZE} m, {shadow_tris} tris)");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crowns_switch_without_gaps_and_reappear_after_camera_cuts() {
        let mut app = App::new();
        app.add_systems(Update, select_crowns);
        let mut meshes = Assets::<Mesh>::default();
        let near = meshes.add(Cuboid::default());
        let far = meshes.add(Cuboid::default());
        let tree = app
            .world_mut()
            .spawn((Mesh3d(near.clone()), Visibility::Inherited))
            .id();
        app.world_mut().spawn(Forest {
            trees: vec![Crown {
                entity: tree,
                position: Vec3A::ZERO,
                model: 0,
                active: usize::MAX,
            }],
            models: vec![(
                Handle::default(),
                vec![
                    CrownLevel {
                        mesh: near.clone(),
                        end_squared: 100.,
                        layout: None,
                    },
                    CrownLevel {
                        mesh: far.clone(),
                        end_squared: 400.,
                        layout: None,
                    },
                ],
            )],
        });
        let view = app
            .world_mut()
            .spawn((
                Camera3d::default(),
                Camera::default(),
                GlobalTransform::from_xyz(10., 0., 0.),
            ))
            .id();
        let mirror = app
            .world_mut()
            .spawn((
                Camera3d::default(),
                Camera::default(),
                GlobalTransform::IDENTITY,
            ))
            .id();
        app.update();
        assert_eq!(app.world().get::<Mesh3d>(tree).unwrap().0, near);
        app.world_mut().get_mut::<Camera>(mirror).unwrap().is_active = false;
        app.update();
        assert_eq!(app.world().get::<Mesh3d>(tree).unwrap().0, far);
        app.world_mut()
            .entity_mut(view)
            .insert(GlobalTransform::from_xyz(20., 0., 0.));
        app.update();
        assert_eq!(
            app.world().get::<Visibility>(tree),
            Some(&Visibility::Hidden)
        );
        app.world_mut()
            .entity_mut(view)
            .insert(GlobalTransform::IDENTITY);
        app.update();
        assert_eq!(
            app.world().get::<Visibility>(tree),
            Some(&Visibility::Inherited)
        );
        assert_eq!(app.world().get::<Mesh3d>(tree).unwrap().0, near);
    }
}

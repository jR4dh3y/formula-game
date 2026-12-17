//! Runtime asphalt grain, surface calibration and rubber deposits; source GLBs stay untouched.
use crate::{menu::Frontend, Session};
use bevy::{
    asset::RenderAssetUsages,
    gltf::GltfMaterialName,
    image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor},
    mesh::{Indices, UvChannel},
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use std::collections::HashMap;

#[derive(Resource)]
pub struct Detail {
    normal: Handle<Image>,
}
#[derive(Component)]
pub struct Ready;
#[derive(Component)]
pub struct RubberLine;

fn grain(x: u32, y: u32) -> f32 {
    // Two avalanche rounds: a single linear mix leaves diagonal lattice lines.
    let mut v = x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA77).rotate_left(15);
    v = (v ^ (v >> 16)).wrapping_mul(0x7FEB_352D);
    v = (v ^ (v >> 15)).wrapping_mul(0x846C_A68B);
    ((v ^ (v >> 16)) & 65535) as f32 / 65535.
}

/// Tiling aggregate height field: white noise box-blurred at two radii, so
/// there are neither per-texel sparkles nor a cell lattice to alias into lines.
fn heights(size: u32) -> Vec<f32> {
    let n = size as usize;
    let blur = |source: &[f32], radius: usize| {
        let pass = |source: &[f32], horizontal: bool| {
            let mut out = vec![0.; n * n];
            for y in 0..n {
                for x in 0..n {
                    let mut sum = 0.;
                    for d in 0..=2 * radius {
                        let (sx, sy) = if horizontal {
                            ((x + n + d - radius) % n, y)
                        } else {
                            (x, (y + n + d - radius) % n)
                        };
                        sum += source[sy * n + sx];
                    }
                    out[y * n + x] = sum / (2 * radius + 1) as f32;
                }
            }
            out
        };
        // Two box passes per axis approximate a Gaussian.
        let once = pass(&pass(source, true), false);
        let mut twice = pass(&pass(&once, true), false);
        let (lo, hi) = twice
            .iter()
            .fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
        for v in &mut twice {
            *v = (*v - lo) / (hi - lo).max(1e-6);
        }
        twice
    };
    let white = |seed: u32| -> Vec<f32> {
        (0..size * size)
            .map(|i| grain(i % size + seed * 7919, i / size + seed * 104_729))
            .collect()
    };
    let fine = blur(&white(1), 1);
    let coarse = blur(&white(2), 9);
    fine.iter()
        .zip(&coarse)
        .map(|(fine, coarse)| fine * 0.6 + coarse * 0.4)
        .collect()
}

fn braking_board(name: &str) -> bool {
    matches!(
        name,
        "back-sign" | "turn50l" | "turn50r" | "turn100l" | "turn100r" | "turn150l" | "turn150r"
    )
}

// Spa uses intersecting cutouts for each tree. Light the crown consistently
// from either side so the crossing planes don't appear as dark vertical seams.
fn shade_verge(mesh: &mut Mesh, tree: bool) {
    let Some(points) = mesh
        .attribute(Mesh::ATTRIBUTE_POSITION)
        .and_then(|v| v.as_float3())
    else {
        return;
    };
    let colours: Vec<[f32; 4]> = if tree {
        let Some(bevy::mesh::VertexAttributeValues::Float32x2(uv)) =
            mesh.attribute(Mesh::ATTRIBUTE_UV_0)
        else {
            return;
        };
        uv.iter()
            .map(|[_, v]| {
                let light = 1. - 0.62 * v.clamp(0., 1.);
                [light * 0.84, light, light * 0.91, 1.]
            })
            .collect()
    } else {
        points
            .iter()
            .map(|[x, _, z]| {
                let patch = (x * 0.14 + z * 0.06).sin() * (z * 0.22 - x * 0.08).cos();
                let light = 0.76 + 0.15 * patch + 0.065 * (x * 0.55 + z * 0.37).sin();
                [light * 0.82, light, light * 0.91, 1.]
            })
            .collect()
    };
    if tree {
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0_f32, 1., 0.]; colours.len()]);
    }
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colours);
}

/// Match the collision ribbon, including when asphalt detail is disabled.
/// Retain the original boundary vertices and interpolate all the glTF channels.
fn refine_asphalt(mesh: &mut Mesh) {
    use bevy::mesh::VertexAttributeValues::{Float32x2, Float32x3, Float32x4};
    use racecraft_sim::track::collision::asphalt_strips;
    let Some(Float32x3(points)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION) else {
        return;
    };
    let Some(indices) = mesh.indices() else {
        return;
    };
    if mesh.primitive_topology() != bevy::mesh::PrimitiveTopology::TriangleList
        || mesh
            .attributes()
            .any(|(_, v)| !matches!(v, Float32x2(_) | Float32x3(_) | Float32x4(_)))
    {
        return;
    }
    let triangles: Vec<_> = indices.iter().map(|i| i as u32).collect();
    let mut out = Vec::with_capacity(triangles.len());
    let mut added = Vec::new();
    let mut rest = triangles.as_slice();
    while let &[a, b, c, e, f, d, ..] = rest {
        let count = asphalt_strips(
            [a, b, c, e, f, d].map(|i| Vec3::from_array(points[i as usize]).as_dvec3()),
        );
        if count == 1 {
            out.extend([a, b, c]);
            rest = &rest[3..];
            continue;
        }
        let (mut left, mut end) = (a, c);
        for i in 1..count {
            let t = i as f32 / count as f32;
            let right = (points.len() + added.len()) as u32;
            added.extend([(a, b, t), (c, d, t)]);
            out.extend([left, right, end, end, right, right + 1]);
            (left, end) = (right, right + 1);
        }
        out.extend([left, b, end, end, b, d]);
        rest = &rest[6..];
    }
    if added.is_empty() {
        return;
    }
    out.extend_from_slice(rest);
    fn extend<const N: usize>(values: &mut Vec<[f32; N]>, added: &[(u32, u32, f32)]) {
        values.reserve(added.len());
        for &(a, b, t) in added {
            let (start, end) = (values[a as usize], values[b as usize]);
            values.push(std::array::from_fn(|i| start[i] + t * (end[i] - start[i])));
        }
    }
    for (_, channel) in mesh.attributes_mut() {
        match channel {
            Float32x2(v) => extend(v, &added),
            Float32x3(v) => extend(v, &added),
            Float32x4(v) => extend(v, &added),
            _ => unreachable!(),
        }
    }
    mesh.insert_indices(Indices::U32(out));
}

fn asphalt(name: &str) -> bool {
    (name.contains("road") || name.contains("asph") || name.contains("tarmac"))
        && !name.contains("grass")
        && !name.contains("wall")
}

pub fn setup(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let size = 256_u32;
    let mut normal = Vec::new();
    let field = heights(size);
    let height = |x: u32, y: u32, size: u32| field[(y % size * size + x % size) as usize];
    for y in 0..size {
        for x in 0..size {
            let h = height(x, y, size);
            let n = Vec3::new(
                (h - height((x + 1) % size, y, size)) * 0.9,
                (h - height(x, (y + 1) % size, size)) * 0.9,
                1.,
            )
            .normalize();
            normal.extend_from_slice(&[
                ((n.x * 0.5 + 0.5) * 255.) as u8,
                ((n.y * 0.5 + 0.5) * 255.) as u8,
                (n.z * 255.) as u8,
                255,
            ]);
        }
    }
    let mut make = |pixels| {
        let mut image = Image::new(
            Extent3d {
                width: size,
                height: size,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            pixels,
            TextureFormat::Rgba8Unorm,
            RenderAssetUsages::default(),
        );
        crate::textures::generate_mips(&mut image);
        let mut sampler = ImageSamplerDescriptor {
            address_mode_u: ImageAddressMode::Repeat,
            address_mode_v: ImageAddressMode::Repeat,
            ..ImageSamplerDescriptor::linear()
        };
        sampler.set_anisotropic_filter(16);
        image.sampler = ImageSampler::Descriptor(sampler);
        images.add(image)
    };
    commands.insert_resource(Detail {
        normal: make(normal),
    });
}

type Pending<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static GltfMaterialName,
        &'static MeshMaterial3d<StandardMaterial>,
        &'static Mesh3d,
    ),
    Without<Ready>,
>;
#[allow(clippy::too_many_arguments)]
pub fn prepare(
    mut commands: Commands,
    surfaces: Pending,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    detail: Res<Detail>,
    frontend: Res<Frontend>,
    mut originals: Local<HashMap<AssetId<StandardMaterial>, (String, StandardMaterial)>>,
    mut applied: Local<Option<bool>>,
    ready: Query<Entity, With<Ready>>,
) {
    originals.retain(|id, _| materials.contains(*id));
    let enabled = frontend.video.surface_detail;
    let changed = *applied != Some(enabled);
    *applied = Some(enabled);
    let mut calibrated = std::collections::HashSet::new();
    for (entity, name, handle, mesh_handle) in &surfaces {
        let name = name.0.to_ascii_lowercase();
        let tree = name.starts_with("tree") && name.ends_with("_n");
        if tree || name == "ground:spa-grass" {
            let Some(mut mesh) = meshes.get_mut(&mesh_handle.0) else {
                continue;
            };
            shade_verge(&mut mesh, tree);
        }
        if !name.starts_with("ground:")
            && !name.starts_with("kerb:")
            && !tree
            && !matches!(
                name.as_str(),
                "canopy" | "woodland" | "undergrowth" | "verge" | "foothills" | "race_flag"
            )
            && crate::trackside::crowd_range(&name).is_none()
            && !braking_board(&name)
            && !name.starts_with("logo-")
            && !handle
                .0
                .path()
                .is_some_and(|p| p.path().starts_with("tracks"))
        {
            commands.entity(entity).insert(Ready);
            continue;
        }
        let Some(material) = materials.get(&handle.0) else {
            continue;
        };
        originals
            .entry(handle.0.id())
            .or_insert_with(|| (name.clone(), material.clone()));
        if asphalt(&name) {
            let Some(mut mesh) = meshes.get_mut(&mesh_handle.0) else {
                continue;
            };
            refine_asphalt(&mut mesh);
            if enabled && !mesh.contains_attribute(Mesh::ATTRIBUTE_UV_1) {
                let Some(points) = mesh
                    .attribute(Mesh::ATTRIBUTE_POSITION)
                    .and_then(|v| v.as_float3())
                else {
                    continue;
                };
                let uv: Vec<[f32; 2]> = points.iter().map(|p| [p[0] * 0.37, p[2] * 0.37]).collect();
                let tangents = vec![[1., 0., 0., -1.]; uv.len()];
                mesh.insert_attribute(Mesh::ATTRIBUTE_UV_1, uv);
                // The generated isotropic aggregate normals use world-X/world-Z UVs.
                mesh.insert_attribute(Mesh::ATTRIBUTE_TANGENT, tangents);
            }
        }
        // Thousands of stand rows can point at the same fabric material.
        if calibrated.insert(handle.0.id()) {
            let (name, original) = &originals[&handle.0.id()];
            if let Some(mut material) = materials.get_mut(&handle.0) {
                *material = calibrate(name, original, &detail, enabled);
            }
        }
        commands.entity(entity).insert(Ready);
    }
    if changed {
        for entity in &ready {
            commands.entity(entity).remove::<Ready>();
        }
        for (id, (name, original)) in originals.iter() {
            if let Some(mut material) = materials.get_mut(*id) {
                *material = calibrate(name, original, &detail, enabled);
            }
        }
    }
}

fn calibrate(
    name: &str,
    original: &StandardMaterial,
    detail: &Detail,
    enabled: bool,
) -> StandardMaterial {
    let mut m = original.clone();
    // The track exporter uses one generic finish for many scenery atlases.
    if !name.contains("glass")
        && !name.contains("window")
        && !name.contains("metal")
        && !name.contains("steel")
        && !name.contains("light")
        && !name.starts_with("start_pair")
        && m.metallic == 0.
        && m.reflectance >= 0.49
    {
        let rubber = name.starts_with("spa-tirewall");
        m.perceptual_roughness = m.perceptual_roughness.max(if rubber { 0.94 } else { 0.83 });
        m.reflectance = if rubber { 0.12 } else { 0.2 };
    }
    if braking_board(name) {
        // Front and back are coincident quads with opposite winding.
        m.cull_mode = Some(bevy::render::render_resource::Face::Back);
        m.double_sided = false;
        m.perceptual_roughness = 0.88;
        m.reflectance = 0.22;
        return m;
    }
    if crate::trackside::crowd_range(name).is_some() {
        // Matte fabric and skin. Hard white glints on the coarse heads
        // otherwise flash as the specular vector traverses each facet.
        m.cull_mode = Some(bevy::render::render_resource::Face::Back);
        m.double_sided = false;
        m.perceptual_roughness = 0.97;
        m.reflectance = 0.12;
        m.metallic = 0.;
        return m;
    }
    if name == "race_flag" {
        m.double_sided = true;
        m.cull_mode = None;
        m.perceptual_roughness = 0.91;
        return m;
    }
    if name == "foothills" {
        // The distant forest, hills and the circuit share a single haze curve.
        m.fog_enabled = true;
        m.reflectance = 0.1;
        return m;
    }
    if matches!(name, "canopy" | "woodland" | "undergrowth" | "verge") {
        // The crown is a closed volume. Leaves and blades have two visible faces.
        let crown = matches!(name, "canopy" | "woodland");
        m.double_sided = !crown;
        m.cull_mode = crown.then_some(bevy::render::render_resource::Face::Back);
        m.perceptual_roughness = 0.94;
        // Let low afternoon sun reach the backs of leaves and grass.
        // The distant woodland uses baked crown colours instead.
        m.diffuse_transmission = match name {
            "canopy" if enabled => 0.13,
            "undergrowth" | "verge" if enabled => 0.29,
            _ => 0.,
        };
        m.reflectance = 0.14;
        m.base_color = Color::linear_rgb(0.83, 0.82, 0.67);
        m.alpha_mode = if crown {
            AlphaMode::Mask(0.49)
        } else {
            AlphaMode::Opaque
        };
        return m;
    }
    if name.starts_with("tree") {
        m.double_sided = false;
        m.cull_mode = None;
        m.perceptual_roughness = 1.;
        m.reflectance = 0.15;
        m.alpha_mode = AlphaMode::Mask(0.38);
        return m;
    }
    if name.starts_with("logo-") {
        m.perceptual_roughness = 0.82;
        m.reflectance = 0.24;
        m.base_color = m.base_color.darker(0.12);
    }
    // Preserve Blender's roughness maps even with surface detail disabled.
    if asphalt(name) {
        m.reflectance = 0.16;
        m.metallic = 0.;
        if !enabled {
            return m;
        }
        m.normal_map_texture = Some(detail.normal.clone());
        m.normal_map_channel = UvChannel::Uv1;
        m.base_color = Color::linear_rgb(0.91, 0.87, 0.81);
    } else if name.contains("kerb") || name.contains("curb") {
        m.metallic = 0.;
        m.reflectance = 0.20;
    } else if enabled && name.contains("grass") {
        m.base_color = Color::linear_rgb(0.61, 0.75, 0.55);
        m.perceptual_roughness = 0.95;
        m.reflectance = 0.15;
    }
    m
}

/// A feathered occlusion patch under the floor and each tyre. Build once
/// per car and align to interpolated road contacts in sync_cars.
#[derive(Component)]
pub struct ContactShade(pub usize);

fn footprint(spec: &racecraft_sim::CarSpec) -> Mesh {
    let mut positions = Vec::new();
    let mut colors = Vec::new();
    let mut indices = Vec::new();
    let mut patch = |x: f32, z: f32, width: f32, length: f32, strength: f32| {
        let profile = [
            (-1., 0.),
            (-0.65, 0.54),
            (-0.32, 0.92),
            (0., 1.),
            (0.32, 0.92),
            (0.65, 0.54),
            (1., 0.),
        ];
        let stride = profile.len() as u32;
        for (row, (dz, v)) in profile.into_iter().enumerate() {
            for (col, (dx, u)) in profile.into_iter().enumerate() {
                let i = positions.len() as u32;
                positions.push([x + dx * width, 0., z + dz * length]);
                colors.push([1., 1., 1., strength * u * v]);
                if row > 0 && col > 0 {
                    indices.extend_from_slice(&[
                        i - stride - 1,
                        i - 1,
                        i,
                        i,
                        i - stride,
                        i - stride - 1,
                    ]);
                }
            }
        }
    };
    patch(
        0.,
        -0.18,
        spec.width as f32 * 0.59,
        spec.length as f32 * 0.55,
        0.86,
    );
    for wheel in &spec.wheels {
        patch(
            wheel.position.x as f32,
            wheel.position.z as f32,
            wheel.width as f32 * 0.88,
            wheel.radius as f32 * 1.24,
            0.92,
        );
    }
    let normals = vec![[0., 1., 0.]; positions.len()];
    Mesh::new(
        bevy::mesh::PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_indices(Indices::U32(indices))
}

pub fn attach_shade(
    mut commands: Commands,
    session: Res<Session>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    cars: Query<(Entity, &crate::assets::CarVisual), Added<crate::assets::CarVisual>>,
) {
    if cars.is_empty() {
        return;
    }
    let material = materials.add(StandardMaterial {
        base_color: Color::BLACK,
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        depth_bias: 2.,
        ..default()
    });
    for (entity, car) in &cars {
        let spec = &session.race.entrants[car.0].car.spec;
        commands.entity(entity).with_child((
            ContactShade(car.0),
            Mesh3d(meshes.add(footprint(spec))),
            MeshMaterial3d(material.clone()),
            bevy::light::NotShadowCaster,
            bevy::camera::visibility::VisibilityRange {
                start_margin: 0.0..0.0,
                end_margin: 50.0..85.0,
                use_aabb: false,
            },
        ));
    }
}

/// A single draw for box outlines, axle markers and faded launch streaks.
/// Sample each corner separately so paint follows the slope at Spa.
fn grid_paint(track: &racecraft_sim::Track) -> Mesh {
    let mut positions = Vec::new();
    let mut colors = Vec::new();
    let mut indices = Vec::new();
    for slot in 0..22 {
        let (origin, yaw) = track.grid_slot(slot);
        let forward = glam::DVec3::new(yaw.sin(), 0., yaw.cos());
        let left = glam::DVec3::Y.cross(forward);
        let mut strip =
            |x: f64, width: f64, start: f64, end: f64, rgb: [f32; 3], fade: [f32; 2]| {
                let base = positions.len() as u32;
                for (side, along, alpha) in [
                    (-0.5, start, fade[0]),
                    (-0.5, end, fade[1]),
                    (0.5, end, fade[1]),
                    (0.5, start, fade[0]),
                ] {
                    let mut p = origin + forward * along + left * (x + side * width);
                    if let Some(hit) = track.collision.ground(p + glam::DVec3::Y) {
                        p.y = hit.height + 0.009;
                    }
                    positions.push(p.as_vec3().to_array());
                    colors.push([rgb[0], rgb[1], rgb[2], alpha]);
                }
                indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
            };
        let white = [0.78, 0.77, 0.72];
        strip(0., 2.54, 2.79, 2.91, white, [0.9; 2]);
        for sign in [-1., 1.] {
            strip(sign * 1.21, 0.12, -1.85, 2.79, white, [0.87; 2]);
            strip(sign * 1.47, 0.4, 1.63, 1.74, [0.92, 0.59, 0.015], [0.95; 2]);
            for band in -2_i32..=2 {
                let alpha = if band.abs() == 2 { 0.06 } else { 0.15 };
                strip(
                    sign * 0.75 + f64::from(band) * 0.07,
                    0.07,
                    -1.8,
                    2.72,
                    [0.012; 3],
                    [alpha, 0.],
                );
            }
        }
    }
    let normals = vec![[0., 1., 0.]; positions.len()];
    Mesh::new(
        bevy::mesh::PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_indices(Indices::U32(indices))
}

// Repeated passes drift across the line. Narrower intermittent streaks
// sit on top of the two wider bands of accumulated rubber.
fn rubber_texture() -> Image {
    let (width, height) = (256, 1024);
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        let phase = std::f32::consts::TAU * y as f32 / height as f32;
        let drift = 0.10 * phase.sin() + 0.035 * (3. * phase).cos();
        for x in 0..width {
            let lateral = ((x as f32 + 0.5) / width as f32 - 0.5) * 3.7;
            let d = (lateral - drift).abs() - 0.79;
            let band = |distance: f32, radius: f32| (1. - distance.abs() / radius).max(0.);
            let pass = band(d, 0.5) + 0.45 * band(d + 0.28, 0.26);
            let skid = band(d - 0.17 - 0.08 * (phase * 2.).sin(), 0.16)
                * (phase + lateral * 1.7).cos().max(0.);
            let streak = grain(((d + 3.) * 72.) as u32, y / 128);
            let density =
                (0.14 + 0.44 * pass + 0.65 * skid) * (0.58 + 0.42 * streak + 0.28 * grain(x, y));
            pixels.extend([0, 0, 0, (255. * density) as u8]);
        }
    }
    let mut image = Image::new(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::default(),
    );
    crate::textures::generate_mips(&mut image);
    let mut sampler = ImageSamplerDescriptor {
        address_mode_v: ImageAddressMode::Repeat,
        ..ImageSamplerDescriptor::linear()
    };
    sampler.set_anisotropic_filter(16);
    image.sampler = ImageSampler::Descriptor(sampler);
    image
}

#[allow(clippy::too_many_arguments)]
pub fn rubber_line(
    mut images: ResMut<Assets<Image>>,
    mut commands: Commands,
    session: Res<Session>,
    frontend: Res<Frontend>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut installed: Local<Option<usize>>,
    mut lines: Query<&mut Visibility, With<RubberLine>>,
) {
    for mut visibility in &mut lines {
        *visibility = if frontend.video.surface_detail {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }
    if !session.ready {
        return;
    }
    let key = std::sync::Arc::as_ptr(&session.race.track) as usize;
    if *installed == Some(key) {
        return;
    }
    *installed = Some(key);
    let track = &session.race.track;
    if frontend.draft.track == "spa" {
        commands.spawn((
            crate::assets::RaceVisualRoot,
            Mesh3d(meshes.add(grid_paint(track))),
            MeshMaterial3d(materials.add(StandardMaterial {
                alpha_mode: AlphaMode::Blend,
                perceptual_roughness: 0.91,
                reflectance: 0.16,
                ..default()
            })),
            Transform::IDENTITY,
            bevy::light::NotShadowCaster,
        ));
    }
    let mut positions = Vec::new();
    let mut colors = Vec::new();
    let mut indices = Vec::new();
    let mut normals = Vec::new();
    let mut uv = Vec::new();
    let count = track.stations.len();
    let repeats = (track.length / 48.).round().max(1.);
    for i in 0..=count {
        let index = i % count;
        let station = &track.stations[index];
        let curvature = &track.racing_line.curvature;
        let ahead = (0..=6)
            .map(|j| curvature[(index + j * 10) % count].abs())
            .fold(0., f64::max);
        let opacity = 0.26 + (ahead as f32 * 13.).min(0.34);
        // Repeated passes leave two soft bands where the tyres run.
        let profile = [
            (-1.85, 0.),
            (-1.12, 0.67),
            (-0.79, 1.),
            (-0.36, 0.55),
            (0.36, 0.55),
            (0.79, 1.),
            (1.12, 0.67),
            (1.85, 0.),
        ];
        for (offset, weight) in profile {
            let lateral = track.racing_line.offsets[index] + offset;
            let edge = ((station.half_width - lateral.abs()) * 2.).clamp(0., 1.);
            let alpha = weight * opacity * edge as f32;
            uv.push([
                (offset / 3.7 + 0.5) as f32,
                (i as f64 * repeats / count as f64) as f32,
            ]);
            let mut point = station.point_at(lateral);
            if let Some(hit) = track.collision.ground(point + glam::DVec3::Y) {
                point.y = hit.height + 0.012;
            }
            positions.push(point.as_vec3().to_array());
            normals.push([0., 1., 0.]);
            colors.push([1., 1., 1., alpha]);
        }
        if i > 0 {
            let width = profile.len() as u32;
            let start = i as u32 * width;
            for j in 0..width - 1 {
                indices.extend_from_slice(&[
                    start + j - width,
                    start + j,
                    start + j + 1,
                    start + j - width,
                    start + j + 1,
                    start + j - width + 1,
                ]);
            }
        }
    }
    let mesh = Mesh::new(
        bevy::mesh::PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_indices(Indices::U32(indices));
    commands.spawn((
        RubberLine,
        crate::assets::RaceVisualRoot,
        Mesh3d(meshes.add(mesh)),
        MeshMaterial3d(materials.add(StandardMaterial {
            // Black alpha attenuates the lit asphalt without adding a second sun reflection.
            base_color_texture: Some(images.add(rubber_texture())),
            unlit: true,
            alpha_mode: AlphaMode::Blend,
            depth_bias: 1.,
            cull_mode: None,
            ..default()
        })),
        Transform::IDENTITY,
        if frontend.video.surface_detail {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        },
        bevy::light::NotShadowCaster,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asphalt_refinement_keeps_tyre_heights_and_texture_coordinates_together() {
        let mut mesh = Mesh::new(bevy::mesh::PrimitiveTopology::TriangleList, default())
            .with_inserted_attribute(
                Mesh::ATTRIBUTE_POSITION,
                vec![[0., 0., 0.], [12., 0., 0.], [0., 0., 4.], [12., 0.24, 4.]],
            )
            .with_inserted_attribute(
                Mesh::ATTRIBUTE_UV_0,
                vec![[0., 0.], [1., 0.], [0., 1.], [1., 1.]],
            )
            .with_inserted_indices(Indices::U16(vec![0, 1, 2, 2, 1, 3]));
        refine_asphalt(&mut mesh);
        let count = mesh.count_vertices();
        assert!(count > 4);
        let points = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3()
            .unwrap();
        let Some(bevy::mesh::VertexAttributeValues::Float32x2(uv)) =
            mesh.attribute(Mesh::ATTRIBUTE_UV_0)
        else {
            panic!("missing UVs")
        };
        assert_eq!(points.len(), uv.len());
        for (p, t) in points.iter().zip(uv) {
            assert!((p[0] - t[0] * 12.).abs() < 1e-5 && (p[1] - 0.24 * t[0] * t[1]).abs() < 1e-5);
        }
        refine_asphalt(&mut mesh);
        assert_eq!(mesh.count_vertices(), count);
    }

    #[test]
    fn rubber_texture_has_broken_dark_tracks_and_filtered_distance_levels() {
        let image = rubber_texture();
        assert!(image.texture_descriptor.mip_level_count > 1);
        let data = image.data.unwrap();
        let column = |x: usize| {
            (0..1024)
                .map(|y| data[4 * (y * 256 + x) + 3] as u32)
                .sum::<u32>()
        };
        assert!(column(73) > 2 * column(128) && column(182) > 2 * column(128));
        assert!(data
            .as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| pixel[..3] == [0; 3]));
    }

    #[test]
    fn trackside_atlases_lose_glare_without_dulling_glass() {
        let detail = Detail { normal: default() };
        for enabled in [false, true] {
            for name in [
                "spa-tirewall",
                "spectator",
                "ground:spa-grass",
                "tent2",
                "spa-barrier",
            ] {
                let m = calibrate(name, &default(), &detail, enabled);
                assert!(m.reflectance <= 0.2 && m.perceptual_roughness >= 0.83);
            }
            let glass = calibrate("paddock_glass", &default(), &detail, enabled);
            assert_eq!(glass.reflectance, StandardMaterial::default().reflectance);
        }
    }

    #[test]
    fn spa_start_gets_aggregate_without_painting_grass_or_walls() {
        for name in [
            "ground:spa-asph-start",
            "ground:spa-road-pit",
            "ground:spa-asphalt-l",
        ] {
            assert!(asphalt(name));
        }
        for name in [
            "ground:spa-asph-grass",
            "ground:spa-curb-r",
            "tarmac-wall-2-g2",
        ] {
            assert!(!asphalt(name));
        }
    }
}

#[cfg(test)]
mod spa_tests {
    use super::*;

    #[test]
    fn dry_surfaces_keep_the_exported_roughness_at_both_detail_levels() {
        let source = StandardMaterial {
            perceptual_roughness: 0.94,
            metallic_roughness_texture: Some(Handle::default()),
            ..default()
        };
        let detail = Detail { normal: default() };
        for name in [
            "ground:spa-asphalt",
            "ground:spa-curb-r",
            "ground:spa-road-pit",
        ] {
            for enabled in [false, true] {
                let m = calibrate(name, &source, &detail, enabled);
                assert_eq!(
                    m.metallic_roughness_texture,
                    source.metallic_roughness_texture
                );
                assert_eq!(m.metallic_roughness_channel, UvChannel::Uv0);
                assert_eq!(m.perceptual_roughness, source.perceptual_roughness);
                assert!(m.reflectance <= 0.2);
            }
        }
    }

    #[test]
    fn only_the_canopy_has_gaps_between_needles() {
        let detail = Detail { normal: default() };
        for enabled in [false, true] {
            for name in ["canopy", "woodland", "undergrowth", "verge"] {
                let crown = matches!(name, "canopy" | "woodland");
                let material = calibrate(name, &StandardMaterial::default(), &detail, enabled);
                assert_eq!(matches!(material.alpha_mode, AlphaMode::Mask(_)), crown);
                assert_eq!(material.cull_mode.is_some(), crown);
                assert_eq!(
                    material.diffuse_transmission > 0.,
                    enabled && name != "woodland"
                );
            }
        }
    }

    #[test]
    fn only_the_viewer_facing_board_surface_renders_at_every_quality() {
        let detail = Detail { normal: default() };
        let source = StandardMaterial {
            double_sided: true,
            cull_mode: None,
            ..default()
        };
        for enabled in [false, true] {
            for name in ["pit_structure", "terrace", "foothills", "trunk"] {
                let panel = calibrate(name, &source, &detail, enabled);
                assert!(panel.double_sided && panel.cull_mode.is_none());
            }
            for name in ["turn50l", "turn100r", "turn150l", "back-sign"] {
                let board = calibrate(name, &source, &detail, enabled);
                assert_eq!(
                    board.cull_mode,
                    Some(bevy::render::render_resource::Face::Back)
                );
                assert!(!board.double_sided);
            }
            assert!(calibrate("tree01_n", &source, &detail, enabled)
                .cull_mode
                .is_none());
        }
    }
}

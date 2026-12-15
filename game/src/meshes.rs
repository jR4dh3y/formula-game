//! Preserve full scene geometry while reusing transformed vertices between triangles
//! and generating compact runtime LOD / shadow-proxy meshes.

use bevy::{
    asset::RenderAssetUsages,
    mesh::{
        AttributeQuantization, Indices, MeshAttributeCompressionFlags, MeshCompressionArgs,
        PrimitiveTopology, VertexAttributeValues,
    },
    prelude::*,
};

/// Metadata-free vertex compression: octahedral `Snorm16x2` normals (12 -> 4 B),
/// `Unorm8x4` vertex colours (16 -> 4 B), and `U16` indices. Deliberately avoids
/// `COMPRESS_POSITION` / `COMPRESS_UV0` so vertices never depend on Bevy's
/// `MeshMetadata` slab (which races with throttled `RenderAssetBytesPerFrame`).
pub fn compact_compression_args() -> MeshCompressionArgs {
    MeshCompressionArgs {
        compress_indices: true,
        quantize_attributes: (&[(Mesh::ATTRIBUTE_COLOR.id, AttributeQuantization::Unorm8)]).into(),
        compress_attributes: MeshAttributeCompressionFlags::COMPRESS_NORMAL,
    }
}

/// Mesh bytes released to the renderer per frame. A whole car's meshes
/// extracted and packed into vertex slabs together held a frame for 200 ms.
const RELEASED_BYTES_PER_FRAME: usize = 8 << 20;

/// Car and track meshes whose index order is still being optimised, or that wait
/// their turn to be drawn.
#[derive(Resource, Default)]
pub struct MeshJobs {
    pub pending: usize,
    running: Vec<(AssetId<Mesh>, RenderAssetUsages, bevy::tasks::Task<Indices>)>,
}

/// Reorders newly loaded glTF meshes on worker threads; in the frame they
/// arrived in, this held the window for over half a second.
///
/// The mesh stays in place meanwhile, because scene setup reads and copies
/// its vertices, but is marked main-world-only so the renderer does not take
/// the unordered copy. Its indices return together with its real usage, a few
/// meshes per frame, and that is its only upload. A copy made in the meantime
/// must set its own usage: see [`renderable`].
pub fn prepare(
    mut events: MessageReader<AssetEvent<Mesh>>,
    mut meshes: ResMut<Assets<Mesh>>,
    server: Res<AssetServer>,
    mut jobs: ResMut<MeshJobs>,
) {
    for event in events.read() {
        let AssetEvent::Added { id } = event else {
            continue;
        };
        if !server.get_path(*id).is_some_and(|path| {
            path.path()
                .extension()
                .is_some_and(|extension| extension == "glb")
                && (path.path().starts_with("cars/") || path.path().starts_with("tracks/"))
        }) {
            continue;
        }
        // Untracked: withholding the mesh must not announce itself as a change.
        let Some(mesh) = meshes.get_mut_untracked(*id) else {
            continue;
        };
        if mesh.primitive_topology() != PrimitiveTopology::TriangleList {
            continue;
        }
        let Some(mut indices) = mesh.indices().cloned() else {
            continue;
        };
        let usage = std::mem::replace(&mut mesh.asset_usage, RenderAssetUsages::MAIN_WORLD);
        let vertices = mesh.count_vertices();
        let task = crate::textures::workers().spawn(async move {
            optimize(&mut indices, vertices);
            indices
        });
        jobs.running.push((*id, usage, task));
    }
    let mut running = std::mem::take(&mut jobs.running);
    let mut released = 0;
    running.retain_mut(|(id, usage, task)| {
        if released >= RELEASED_BYTES_PER_FRAME {
            return true;
        }
        let Some(indices) = bevy::tasks::futures::check_ready(task) else {
            return true;
        };
        // Tracked, so this change is what first extracts the mesh. A scene
        // dropped meanwhile no longer has it.
        if let Some(mut mesh) = meshes.get_mut(*id) {
            mesh.insert_indices(indices);
            mesh.asset_usage = *usage;
            let vertex_bytes: usize = mesh
                .attributes()
                .map(|(attribute, _)| attribute.format.size() as usize)
                .sum();
            released += vertex_bytes * mesh.count_vertices()
                + mesh.get_index_buffer_bytes().map_or(0, <[u8]>::len);
        }
        false
    });
    jobs.running = running;
    jobs.pending = jobs.running.len();
}

/// A copy of a scene mesh that draws whether or not the original has been
/// released to the renderer yet.
pub fn renderable(mesh: &Mesh) -> Mesh {
    let mut mesh = mesh.clone();
    mesh.asset_usage = RenderAssetUsages::default();
    mesh
}

pub fn triangle_count(mesh: &Mesh) -> usize {
    mesh.indices()
        .map_or_else(|| mesh.count_vertices(), Indices::len)
        / 3
}

fn read_indices_u32(mesh: &Mesh) -> Option<Vec<u32>> {
    if mesh.primitive_topology() != PrimitiveTopology::TriangleList {
        return None;
    }
    Some(match mesh.indices() {
        Some(Indices::U32(indices)) => indices.clone(),
        Some(Indices::U16(indices)) => indices.iter().map(|&i| u32::from(i)).collect(),
        None => (0..mesh.count_vertices() as u32).collect(),
    })
}

fn simplify_indices(
    indices: &[u32],
    positions: &[[f32; 3]],
    target_triangles: usize,
    target_error: f32,
    allow_sloppy: bool,
) -> Vec<u32> {
    let target_indices = target_triangles.max(4) * 3;
    if indices.len() <= target_indices || positions.is_empty() {
        return indices.to_vec();
    }
    let bytes = meshopt::typed_to_bytes(positions);
    let Ok(adapter) = meshopt::VertexDataAdapter::new(bytes, std::mem::size_of::<[f32; 3]>(), 0)
    else {
        return indices.to_vec();
    };
    let mut simplified = meshopt::simplify(
        indices,
        &adapter,
        target_indices,
        target_error,
        meshopt::SimplifyOptions::None,
        None,
    );
    // Disconnected foliage meshes (individual grass blades / needles) resist
    // topology-preserving edge collapse; fall back to sloppy simplification
    // only where requested (e.g. shadow proxies or dense grass tufts). Step
    // error down if a coarse grid collapses a small mesh below 4 triangles.
    if allow_sloppy && simplified.len() > target_indices.saturating_mul(3) / 2 {
        for scale in [1.0_f32, 0.7, 0.5, 0.35, 0.25, 0.15, 0.08] {
            let err = (target_error * scale).max(0.02);
            let sloppy = meshopt::simplify_sloppy(indices, &adapter, target_indices, err, None);
            if sloppy.len() >= 12 && sloppy.len() < simplified.len() {
                simplified = sloppy;
                break;
            }
        }
    }
    if simplified.len() < 3 {
        indices.to_vec()
    } else {
        simplified
    }
}

/// Spa crowns are textured closed volumes. Reapply the converter's box
/// projection after edge collapse so new triangles never interpolate UVs
/// from different faces of the box. Blender exports (x,y,z) as (x,z,-y).
fn crown_uv([x, y, z]: [f32; 3], axis: usize, scale: f32) -> [f32; 2] {
    let (u, v) = match axis {
        0 => (-z, y),
        1 => (x, -z),
        _ => (y, x),
    };
    [u * scale, 1. - v * scale]
}

fn projection_axis(a: Vec3, b: Vec3, c: Vec3) -> usize {
    (b - a).cross(c - a).abs().max_position()
}

pub fn simplify_crown(source: &Mesh, triangles: usize) -> Option<Mesh> {
    let positions = source.attribute(Mesh::ATTRIBUTE_POSITION)?.as_float3()?;
    let VertexAttributeValues::Float32x2(uvs) = source.attribute(Mesh::ATTRIBUTE_UV_0)? else {
        return None;
    };
    // Recover the source texel density before simplifying. Individual species
    // are normalised by height, while the grove meshes are already in metres.
    let mut scales: Vec<f32> = positions
        .iter()
        .zip(uvs)
        .filter_map(|(&p, &uv)| {
            let r = Vec2::new(uv[0], 1. - uv[1]);
            (0..3).find_map(|axis| {
                let t = crown_uv(p, axis, 1.);
                let q = Vec2::new(t[0], 1. - t[1]);
                let scale = r.dot(q) / q.length_squared();
                (scale > 0. && (r - q * scale).length_squared() < 1e-8).then_some(scale)
            })
        })
        .collect();
    if scales.len() < positions.len() / 2 || scales.is_empty() {
        return None;
    }
    let mid = scales.len() / 2;
    let scale = *scales.select_nth_unstable_by(mid, f32::total_cmp).1;
    let geo = extract_surface_geometry(source, triangles, 0.2, true)?;
    let mut vertices = Vec::new();
    let mut normals = Vec::new();
    let mut colors = Vec::new();
    let mut uvs = Vec::new();
    let mut indices = Vec::with_capacity(geo.indices.len());
    let mut remap = vec![[u32::MAX; 3]; geo.positions.len()];
    for &[a, b, c] in geo.indices.as_chunks::<3>().0 {
        let [pa, pb, pc] = [a, b, c].map(|i| Vec3::from_array(geo.positions[i as usize]));
        let axis = projection_axis(pa, pb, pc);
        for i in [a, b, c].map(|i| i as usize) {
            let slot = &mut remap[i][axis];
            if *slot == u32::MAX {
                *slot = vertices.len() as u32;
                vertices.push(geo.positions[i]);
                normals.push(geo.normals[i]);
                if let Some(src) = &geo.colors {
                    colors.push(src[i]);
                }
                uvs.push(crown_uv(geo.positions[i], axis, scale));
            }
            indices.push(*slot);
        }
    }
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vertices)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_indices(Indices::U32(indices));
    if !colors.is_empty() {
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    }
    Some(mesh)
}

fn remap_attribute(
    values: &VertexAttributeValues,
    remap: &[u32],
    count: usize,
) -> VertexAttributeValues {
    fn remap_slice<T: Copy + Default>(src: &[T], remap: &[u32], count: usize) -> Vec<T> {
        let mut out = vec![T::default(); count];
        for (&dst, &val) in remap.iter().zip(src) {
            if (dst as usize) < count {
                out[dst as usize] = val;
            }
        }
        out
    }
    use VertexAttributeValues as V;
    match values {
        V::Uint8(v) => V::Uint8(remap_slice(v, remap, count)),
        V::Uint8x2(v) => V::Uint8x2(remap_slice(v, remap, count)),
        V::Uint8x4(v) => V::Uint8x4(remap_slice(v, remap, count)),
        V::Sint8(v) => V::Sint8(remap_slice(v, remap, count)),
        V::Sint8x2(v) => V::Sint8x2(remap_slice(v, remap, count)),
        V::Sint8x4(v) => V::Sint8x4(remap_slice(v, remap, count)),
        V::Unorm8(v) => V::Unorm8(remap_slice(v, remap, count)),
        V::Unorm8x2(v) => V::Unorm8x2(remap_slice(v, remap, count)),
        V::Unorm8x4(v) => V::Unorm8x4(remap_slice(v, remap, count)),
        V::Snorm8(v) => V::Snorm8(remap_slice(v, remap, count)),
        V::Snorm8x2(v) => V::Snorm8x2(remap_slice(v, remap, count)),
        V::Snorm8x4(v) => V::Snorm8x4(remap_slice(v, remap, count)),
        V::Uint16(v) => V::Uint16(remap_slice(v, remap, count)),
        V::Uint16x2(v) => V::Uint16x2(remap_slice(v, remap, count)),
        V::Uint16x4(v) => V::Uint16x4(remap_slice(v, remap, count)),
        V::Sint16(v) => V::Sint16(remap_slice(v, remap, count)),
        V::Sint16x2(v) => V::Sint16x2(remap_slice(v, remap, count)),
        V::Sint16x4(v) => V::Sint16x4(remap_slice(v, remap, count)),
        V::Unorm16(v) => V::Unorm16(remap_slice(v, remap, count)),
        V::Unorm16x2(v) => V::Unorm16x2(remap_slice(v, remap, count)),
        V::Unorm16x4(v) => V::Unorm16x4(remap_slice(v, remap, count)),
        V::Snorm16(v) => V::Snorm16(remap_slice(v, remap, count)),
        V::Snorm16x2(v) => V::Snorm16x2(remap_slice(v, remap, count)),
        V::Snorm16x4(v) => V::Snorm16x4(remap_slice(v, remap, count)),
        V::Float16(v) => V::Float16(remap_slice(v, remap, count)),
        V::Float16x2(v) => V::Float16x2(remap_slice(v, remap, count)),
        V::Float16x4(v) => V::Float16x4(remap_slice(v, remap, count)),
        V::Float32(v) => V::Float32(remap_slice(v, remap, count)),
        V::Float32x2(v) => V::Float32x2(remap_slice(v, remap, count)),
        V::Float32x3(v) => V::Float32x3(remap_slice(v, remap, count)),
        V::Float32x4(v) => V::Float32x4(remap_slice(v, remap, count)),
        V::Uint32(v) => V::Uint32(remap_slice(v, remap, count)),
        V::Uint32x2(v) => V::Uint32x2(remap_slice(v, remap, count)),
        V::Uint32x3(v) => V::Uint32x3(remap_slice(v, remap, count)),
        V::Uint32x4(v) => V::Uint32x4(remap_slice(v, remap, count)),
        V::Sint32(v) => V::Sint32(remap_slice(v, remap, count)),
        V::Sint32x2(v) => V::Sint32x2(remap_slice(v, remap, count)),
        V::Sint32x3(v) => V::Sint32x3(remap_slice(v, remap, count)),
        V::Sint32x4(v) => V::Sint32x4(remap_slice(v, remap, count)),
        V::Float64(v) => V::Float64(remap_slice(v, remap, count)),
        V::Float64x2(v) => V::Float64x2(remap_slice(v, remap, count)),
        V::Float64x3(v) => V::Float64x3(remap_slice(v, remap, count)),
        V::Float64x4(v) => V::Float64x4(remap_slice(v, remap, count)),
        V::Unorm10_10_10_2(v) => V::Unorm10_10_10_2(remap_slice(v, remap, count)),
        V::Unorm8x4Bgra(v) => V::Unorm8x4Bgra(remap_slice(v, remap, count)),
    }
}

/// Build a vertex-cache-optimized, vertex-compacted simplified LOD preserving
/// every vertex attribute (positions, normals, UVs, vertex colours, tangents).
pub fn simplify_mesh(
    mesh: &Mesh,
    target_triangles: usize,
    target_error: f32,
    allow_sloppy: bool,
) -> Option<Mesh> {
    let positions = mesh.attribute(Mesh::ATTRIBUTE_POSITION)?.as_float3()?;
    let indices = read_indices_u32(mesh)?;
    if indices.len() / 3 <= target_triangles {
        return None;
    }
    let mut simplified = simplify_indices(
        &indices,
        positions,
        target_triangles,
        target_error,
        allow_sloppy,
    );
    if simplified.len() >= indices.len() {
        return None;
    }
    meshopt::optimize_vertex_cache_in_place(&mut simplified, positions.len());
    let mut remap = vec![u32::MAX; positions.len()];
    let mut next = 0u32;
    for index in &mut simplified {
        let slot = &mut remap[*index as usize];
        if *slot == u32::MAX {
            *slot = next;
            next += 1;
        }
        *index = *slot;
    }
    let count = next as usize;
    let mut out = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    );
    for (attribute, values) in mesh.attributes() {
        out.insert_attribute(*attribute, remap_attribute(values, &remap, count));
    }
    let indices = if count <= u16::MAX as usize {
        Indices::U16(simplified.into_iter().map(|i| i as u16).collect())
    } else {
        Indices::U32(simplified)
    };
    out.insert_indices(indices);
    Some(out)
}

/// Simplified vertex attributes extracted once per unique mesh for tight
/// spatial tile merging.
pub struct SurfaceGeometry {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Option<Vec<[f32; 2]>>,
    pub colors: Option<Vec<[f32; 4]>>,
    pub indices: Vec<u32>,
}

/// Extract simplified position + normal + optional UV0 + optional vertex color
/// geometry, vertex-cache optimized and compacted.
pub fn extract_surface_geometry(
    mesh: &Mesh,
    target_triangles: usize,
    target_error: f32,
    allow_sloppy: bool,
) -> Option<SurfaceGeometry> {
    let positions = mesh.attribute(Mesh::ATTRIBUTE_POSITION)?.as_float3()?;
    let normals = mesh
        .attribute(Mesh::ATTRIBUTE_NORMAL)
        .and_then(VertexAttributeValues::as_float3);
    let uvs = match mesh.attribute(Mesh::ATTRIBUTE_UV_0) {
        Some(VertexAttributeValues::Float32x2(v)) => Some(v.as_slice()),
        _ => None,
    };
    let colors = match mesh.attribute(Mesh::ATTRIBUTE_COLOR) {
        Some(VertexAttributeValues::Float32x4(v)) => Some(v.as_slice()),
        _ => None,
    };
    let indices = read_indices_u32(mesh)?;
    let mut simplified = if indices.len() / 3 > target_triangles {
        simplify_indices(
            &indices,
            positions,
            target_triangles,
            target_error,
            allow_sloppy,
        )
    } else {
        indices
    };
    meshopt::optimize_vertex_cache_in_place(&mut simplified, positions.len());
    let mut remap = vec![u32::MAX; positions.len()];
    let mut out_positions = Vec::new();
    let mut out_normals = Vec::new();
    let mut out_uvs = uvs.map(|_| Vec::new());
    let mut out_colors = colors.map(|_| Vec::new());
    for index in &mut simplified {
        let orig = *index as usize;
        let slot = &mut remap[orig];
        if *slot == u32::MAX {
            *slot = out_positions.len() as u32;
            out_positions.push(positions[orig]);
            let normal = normals.map_or([0., 1., 0.], |n| {
                Vec3::from_array(n[orig]).normalize_or(Vec3::Y).to_array()
            });
            out_normals.push(normal);
            if let (Some(src), Some(dst)) = (uvs, out_uvs.as_mut()) {
                dst.push(src[orig]);
            }
            if let (Some(src), Some(dst)) = (colors, out_colors.as_mut()) {
                dst.push(src[orig]);
            }
        }
        *index = *slot;
    }
    if simplified.len() < 3 {
        return None;
    }
    Some(SurfaceGeometry {
        positions: out_positions,
        normals: out_normals,
        uvs: out_uvs,
        colors: out_colors,
        indices: simplified,
    })
}

pub type ShadowGeometry = (Vec<[f32; 3]>, Vec<[f32; 3]>, Vec<u32>);

/// Extract simplified position + normal + index geometry for opaque shadow proxies.
pub fn extract_shadow_geometry(
    mesh: &Mesh,
    target_triangles: usize,
    target_error: f32,
    inset: f32,
) -> Option<ShadowGeometry> {
    let positions = mesh.attribute(Mesh::ATTRIBUTE_POSITION)?.as_float3()?;
    let normals = mesh
        .attribute(Mesh::ATTRIBUTE_NORMAL)
        .and_then(VertexAttributeValues::as_float3);
    let indices = read_indices_u32(mesh)?;
    let mut simplified = if indices.len() / 3 > target_triangles {
        simplify_indices(&indices, positions, target_triangles, target_error, true)
    } else {
        indices
    };
    meshopt::optimize_vertex_cache_in_place(&mut simplified, positions.len());
    let mut remap = vec![u32::MAX; positions.len()];
    let mut out_positions = Vec::new();
    let mut out_normals = Vec::new();
    for index in &mut simplified {
        let orig = *index as usize;
        let slot = &mut remap[orig];
        if *slot == u32::MAX {
            *slot = out_positions.len() as u32;
            let normal =
                normals.map_or(Vec3::Y, |n| Vec3::from_array(n[orig]).normalize_or(Vec3::Y));
            let pos = Vec3::from_array(positions[orig]) - normal * inset;
            out_positions.push(pos.to_array());
            out_normals.push(normal.to_array());
        }
        *index = *slot;
    }
    if simplified.len() < 3 {
        return None;
    }
    Some((out_positions, out_normals, simplified))
}

fn optimize(indices: &mut Indices, vertices: usize) {
    match indices {
        Indices::U32(indices) => meshopt::optimize_vertex_cache_in_place(indices, vertices),
        Indices::U16(indices) => {
            let original: Vec<_> = indices.iter().map(|&index| u32::from(index)).collect();
            *indices = meshopt::optimize_vertex_cache(&original, vertices)
                .into_iter()
                .map(|index| index as u16)
                .collect();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reordering_preserves_every_triangle_winding_and_vertex_attribute() {
        for narrow in [false, true] {
            let positions: Vec<_> = (0..40).map(|i| [i as f32, (i % 2) as f32, 0.]).collect();
            let indices: Vec<u32> = (0..36).flat_map(|i| [i, i + 1, i + 2]).collect();
            let mut mesh = Mesh::new(
                bevy::mesh::PrimitiveTopology::TriangleList,
                RenderAssetUsages::default(),
            )
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions.clone())
            .with_inserted_indices(if narrow {
                Indices::U16(indices.iter().map(|&index| index as u16).collect())
            } else {
                Indices::U32(indices.clone())
            });
            let vertices = mesh.count_vertices();
            optimize(mesh.indices_mut().unwrap(), vertices);
            let result: Vec<_> = mesh.indices().unwrap().iter().map(|i| i as u32).collect();
            let triangles = |values: &[u32]| {
                let mut triangles: Vec<_> = values
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .map(|t| [t[0], t[1], t[2]])
                    .collect();
                triangles.sort_unstable();
                triangles
            };
            assert_eq!(triangles(&indices), triangles(&result));
            assert_eq!(mesh.count_vertices(), positions.len());
            assert_eq!(
                mesh.attribute(Mesh::ATTRIBUTE_POSITION)
                    .unwrap()
                    .as_float3()
                    .unwrap(),
                positions
            );
        }
    }

    #[test]
    fn box_projection_keeps_the_needle_texture_on_each_face() {
        let p = [2., 3., -4.];
        assert_eq!(crown_uv(p, 0, 0.5), [2., -0.5]);
        assert_eq!(crown_uv(p, 1, 0.5), [1., -1.]);
        assert_eq!(crown_uv(p, 2, 0.5), [1.5, 0.]);
    }
}

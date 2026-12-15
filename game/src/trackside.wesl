// GPU vertex animation for race-day fans and waving flags.
// Matches trackside.rs math exactly without mutating CPU Mesh assets or
// triggering per-frame bounds recalculation and GPU vertex slab reallocation.

import bevy_pbr::render::{
    mesh_functions,
    forward_io::{Vertex, VertexOutput, decompress_vertex},
    view_transformations::position_world_to_clip,
};

struct TracksideMotion {
    // x: elapsed seconds, y: previous elapsed seconds, z: shoulder height (>= 0 for fans, < 0 for flags), w: unused
    params: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> motion: TracksideMotion;

fn wave(p: vec3<f32>, phase: f32) -> vec3<f32> {
    let u = p.x / 2.52;
    let billow = sin(p.x * 3.2 - phase + p.y * 0.8);
    let flutter = sin(p.x * 6.8 - phase * 1.73 - p.y * 0.9);
    return vec3<f32>(
        p.x - 0.18 * u * u,
        p.y - u * u * (0.21 + 0.065 * flutter),
        p.z + u * (0.35 * billow + 0.09 * flutter),
    );
}

fn wave_normal(p: vec3<f32>, phase: f32) -> vec3<f32> {
    let tangent = wave(p + vec3<f32>(0.01, 0.0, 0.0), phase) - wave(p - vec3<f32>(0.01, 0.0, 0.0), phase);
    let vertical = wave(p + vec3<f32>(0.0, 0.01, 0.0), phase) - wave(p - vec3<f32>(0.0, 0.01, 0.0), phase);
    let n = cross(tangent, vertical);
    let len_sq = dot(n, n);
    return select(vec3<f32>(0.0, 0.0, 0.0), n * inverseSqrt(len_sq), len_sq > 1e-12);
}

fn fan_position(p: vec3<f32>, group_phase: f32, time: f32, shoulder: f32) -> vec3<f32> {
    let seat = floor(clamp(p.x / 0.63 + 5.0, 0.0, 9.0));
    let offset = group_phase + seat * 2.45;
    let beat = sin(offset + time * (3.6 + sin(offset)))
        * (0.55 + 0.45 * sin(offset + time * 0.89));
    let upper = max(p.y - shoulder + 0.42, 0.0);
    return vec3<f32>(
        p.x + upper * beat * 0.070,
        p.y + upper * abs(beat) * 0.065,
        p.z + max(p.y - shoulder, 0.0) * 0.22 * beat,
    );
}

@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    var vertex = decompress_vertex(vertex_in, vertex_in.instance_index);

    let group_phase = bitcast<f32>(mesh_functions::get_tag(vertex_in.instance_index));
    let elapsed = motion.params.x;
    let shoulder = motion.params.z;

@if(VERTEX_POSITIONS) {
    let rest_pos = vertex.position;
    if shoulder >= 0.0 {
        vertex.position = fan_position(rest_pos, group_phase, elapsed, shoulder);
    } else {
        let phase = elapsed * 5.3 + group_phase;
        vertex.position = wave(rest_pos, phase);
@if(VERTEX_NORMALS)
        vertex.normal = wave_normal(rest_pos, phase);
    }
}

    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);

@if(VERTEX_NORMALS)
    out.world_normal = mesh_functions::mesh_normal_local_to_world(
        vertex.normal,
        vertex_in.instance_index
    );

@if(VERTEX_POSITIONS)
    out.world_position = mesh_functions::mesh_position_local_to_world(
        world_from_local,
        vec4<f32>(vertex.position, 1.0)
    );
@if(VERTEX_POSITIONS)
    out.position = position_world_to_clip(out.world_position.xyz);

@if(VERTEX_UVS_A)
    out.uv = vertex.uv;
@if(VERTEX_UVS_B)
    out.uv_b = vertex.uv_b;

@if(VERTEX_TANGENTS)
    out.world_tangent = mesh_functions::mesh_tangent_local_to_world(
        world_from_local,
        vertex.tangent,
        vertex_in.instance_index
    );

@if(VERTEX_COLORS)
    out.color = vertex.color;

@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;

@if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(
        vertex_in.instance_index, world_from_local[3]);

    return out;
}

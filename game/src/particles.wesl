// Tyre smoke, verge dust and sparks: one instanced quad per particle. The mesh
// tag carries the particle's age, seed and strength.
//
// Each airborne instance bounds a volume. Integrate the visible interval
// along the view ray using the same 3D density field for every emitter.
// Premultiplied extinction composes across overlapping volumes.

import bevy_pbr::render::{
    mesh_functions,
    mesh_view_bindings::{view, lights},
    mesh_view_types::DIRECTIONAL_LIGHT_FLAGS_SHADOWS_ENABLED_BIT,
    view_transformations::{position_world_to_clip, position_world_to_view, depth_ndc_to_view_z},
    forward_io::{Vertex, decompress_vertex},
    shadows::{get_cascade_index, world_to_directional_light_local},
    shadow_sampling::sample_shadow_map_hardware,
};

struct Particles {
    // Smoke: albedo and peak optical depth. Sparks: colour gain and peak radiance.
    tint: vec4<f32>,
    // Sky fill radiance; w selects sparks (+1), smoke (0) or dust (-1).
    ambient: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> material: Particles;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var cloud_texture: texture_3d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var cloud_sampler: sampler;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) world_position: vec3<f32>,
    // Quad coordinates, -1..1.
    @location(1) uv: vec2<f32>,
    // age 0..1, seed 0..1, strength 0..1, radius in metres.
    @location(2) @interpolate(flat) data: vec4<f32>,
    // The quad's axes in the world, and its centre's distance from the eye.
    @location(3) @interpolate(flat) axis_x: vec4<f32>,
    @location(4) @interpolate(flat) cloud: vec3<f32>,
}

@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
    let tag = mesh_functions::get_tag(vertex_in.instance_index);
    let age = f32(tag & 1023u) / 1023.0;
    let seed = f32((tag >> 10u) & 255u) / 255.0;
    let strength = f32((tag >> 18u) & 255u) / 255.0;

    let centre = world_from_local[3].xyz;
    let corner = vertex.position.xy * 2.0;
    let half = vec2(length(world_from_local[0].xyz), length(world_from_local[1].xyz)) * 0.5;
    let away = centre - view.world_position;
    let distance = max(length(away), 1e-3);
    let ahead = away / distance;

    var out: VertexOutput;
    if material.ambient.w > 0.5 {
        // A streak: long axis along the motion, width turned to the eye.
        let axis = normalize(world_from_local[1].xyz);
        let side = normalize(cross(axis, -ahead) + vec3(0.0, 1e-5, 0.0));
        // Keep the core subpixel at distance and limit the conservative
        // raster width. Attenuate energy for the extra coverage below.
        let width = max(half.x, distance * 0.00078) * 4.0;
        let reach = half.y + width;
        out.world_position = centre + axis * corner.y * reach + side * corner.x * width;
        out.axis_x = vec4(side, distance);
        out.cloud = vec3(0.0);
    } else {
        // Project the slipstream onto the image plane. Foreshorten the
        // trail when looking straight down it from the chase camera.
        let right = normalize(cross(ahead, vec3(0.0, 1.0, 0.0)) + vec3(1e-5, 0.0, 0.0));
        let flow = normalize(world_from_local[0].xyz);
        let projected = flow - ahead * dot(flow, ahead);
        let axis_x = normalize(select(right, projected, length(projected) > 0.01));
        let axis_y = cross(axis_x, ahead);
        let dust = material.ambient.w < -0.5;
        // Limit streaking across the asphalt when a puff is still small.
        let stretch = select(min(half.x, 1.55 * half.y), half.x, dust);
        let length_x = mix(half.y, stretch, length(projected));
        out.world_position = centre + axis_x * corner.x * length_x + axis_y * corner.y * half.y;
        out.axis_x = vec4(axis_x, distance);
        // Flat across the puff. Evaluate its lifetime and falloff once
        // per corner, before any overlapping smoke fragments are shaded.
        let radius = max(half.y, 0.001);
        // Keep the airborne trail visible behind the car in chase view.
        // Soften nearby smoke before it fills the view.
        let near = select(smoothstep(0.7, 1.5 + radius, distance),
                          smoothstep(0.55, 3.0 + 1.1 * radius, distance), dust);
        let life = smoothstep(0.0, select(0.041, 0.012, dust), age) * (1.0 - smoothstep(0.36, 1.0, age));
        // Projected area shrinks looking down the slipstream. Conserve
        // optical mass there without making a faint scrub into a lockup.
        let column = min(2.0, half.x / max(length_x, 0.001));
        let load = select(strength * mix(1.0, 3.1, smoothstep(0.15, 0.7, strength)) * mix(1.0, column, 0.65), 0.18 + 0.82 * strength, dust);
        let thickness = material.tint.a * load * life
            * pow(0.3 / max(radius, 0.1), select(0.72, 0.86, dust));
        let erosion = select(0.46, 0.10, dust) + 0.42 * age * age;
        out.cloud = vec3(near, thickness, erosion);
    }
    out.position = position_world_to_clip(out.world_position);
    // The front of a cloud can still be visible when the centre of its
    // bounding quad is behind a car. Move only the depth test forward.
@if(DEPTH_PREPASS) {
    if material.ambient.w < 0.5 {
        let near_face = position_world_to_clip(out.world_position - ahead * min(distance * 0.7, half.y));
        out.position.z = max(out.position.z, clamp(near_face.z / max(near_face.w, 0.001), 0.0, 1.0) * out.position.w);
    }
}
    out.uv = corner;
    let extent = select(half.y, half.x, material.ambient.w > 0.5);
    out.data = vec4(age, seed, strength, extent);
    return out;
}

fn spark(in: VertexOutput) -> vec4<f32> {
    let age = in.data.x;
    let strength = in.data.z;
    // Bright rounded head, tail thinning to nothing behind it.
    let tail = smoothstep(-1.0, 0.75, in.uv.y);
    let head = 1.0 - smoothstep(0.8, 1.0, in.uv.y);
    let width = mix(0.3, 1.0, tail);
    let offset = in.uv.x * 4.0;
    let core = exp(-offset * offset * 2.5 / (width * width));
    // A faint glow round the core, so a spark reads as hot even where the
    // frame's bloom is turned down.
    let across = core + 0.1 * exp(-in.uv.x * in.uv.x * 4.0);
    // Titanium burns white-yellow, then cools through orange to a dull red.
    let hot = vec3(1.0, 0.86, 0.6);
    let warm = vec3(1.0, 0.46, 0.1);
    let dull = vec3(0.8, 0.13, 0.02);
    var colour = mix(hot, warm, smoothstep(0.1, 0.55, age));
    colour = mix(colour, dull, smoothstep(0.55, 1.0, age));
    // The core of a young streak is hotter than its edges.
    colour = mix(colour, hot, core * tail * (1.0 - age) * 0.7);
    let coverage = clamp(in.data.w / max(0.0001, in.axis_x.w * 0.00078), 0.08, 1.0);
    let glow = pow(1.0 - age, 1.6) * (0.3 + 0.7 * strength) * coverage;
    let tip = exp(-65.0 * (in.uv.y - 0.72) * (in.uv.y - 0.72)) * core;
    colour = colour + hot * tip * (1.0 - age) * 0.9;
    let radiance = colour * material.tint.rgb * material.tint.a * glow * across * tail * tail * head;
    // Alpha 0 with premultiplied blending is purely additive.
    return vec4(radiance, 0.0);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    if material.ambient.w > 0.5 {
        return spark(in);
    }
    let age = in.data.x;
    let strength = in.data.z;
    let radius = max(in.data.w, 0.001);
    let distance = in.axis_x.w;
    let dust = material.ambient.w < -0.5;
    let fill = 1.0 - dot(in.uv, in.uv);
    if fill <= 0.0 || strength < 0.001 {
        discard;
    }
    let delta = in.world_position - view.world_position;
    let inv_distance = inverseSqrt(max(dot(delta, delta), 1e-12));
    let ray = delta * inv_distance;
    let depth = -position_world_to_view(in.world_position).z;
    let reach = sqrt(fill) * radius;
    let cosine = max(0.1, depth * min(inv_distance, 100.0));
    let front = max(-reach, (0.18 - depth) / cosine);
    var back = reach;
@if(DEPTH_PREPASS) {
    let scene = -depth_ndc_to_view_z(max(1e-7, bevy_pbr::prepass::utils::prepass_depth(in.position, 0u)));
    back = min(back, (scene - depth) / cosine);
}
    if back <= front {
        discard;
    }

    let near = in.cloud.x;
    let thickness = in.cloud.y;
    let erosion = in.cloud.z;
    // Bound alpha using the largest possible unorm density and shape.
    // Since 1-exp(-x) <= x, samples below this bound cannot survive.
    let upper_alpha = near * thickness * (back - front) / radius
        * fill * fill * (1.23 + 0.46 - erosion);
    if upper_alpha < 0.00199 {
        discard;
    }

    // Advection in metres. Neighbouring parcels share the same noise phase
    // and retain fine structure as they expand or the camera turns.
    let wind = vec3(0.45, select(0.65, 0.23, dust), 0.3);
    let frequency = select(0.62, 0.23, dust);
    let coord = (in.world_position - wind * age * 1.8) * frequency;
    let warp = textureSampleLevel(cloud_texture, cloud_sampler, coord * 0.61, 0.0);
    let shift = (warp.bga - 0.5) * 0.13;
    // Vary the edge as well as the interior. Keep the envelope bounded
    // by the same sphere used for depth clipping and early rejection.
    let edge = select(0.48 * (1.0 - warp.g) * (1.0 - fill), 0.0, dust);
    let steps = select(5, 2, distance > 26.0 || radius < 0.32);
    let spacing = (back - front) / f32(steps);
    var sum = 0.0;
    var gradient = vec2(0.0);
    for (var i = 0; i < steps; i += 1) {
        let t = front + (f32(i) + 0.5) * spacing;
        let field = textureSampleLevel(cloud_texture, cloud_sampler, coord + shift + ray * (t * frequency), 0.0);
        let shape = max(0.0, fill - edge - (t / radius) * (t / radius));
        let density = max(0.0, field.r * 1.23 + field.g * 0.46 - erosion);
        let billow = select(smoothstep(0.0, 0.54, density), 1.0, dust);
        let optical = shape * shape * density * billow;
        gradient += (field.ba - 0.5) * optical;
        sum += optical;
    }
    let depth_through = sum * spacing / radius * thickness;
    let alpha = (1.0 - exp(-depth_through)) * near;
    if alpha < 0.002 {
        discard;
    }
    let slope = gradient / max(sum, 0.001);
    let normal = normalize(vec3(-slope.x, 0.6, -slope.y) - ray * 0.55);
    var to_sun = vec3(0.0, 1.0, 0.0);
    var sunlight = vec3(0.0);
    if lights.n_directional_lights > 0u {
        let sun = lights.directional_lights[0];
        to_sun = sun.direction_to_light;
        var shadow = 1.0;
        if (sun.flags & DIRECTIONAL_LIGHT_FLAGS_SHADOWS_ENABLED_BIT) != 0u {
            // A shadow boundary crosses the plume, not a whole instance.
            let sample_point = in.world_position + ray * (0.5 * (front + back));
            let cascade = get_cascade_index(0u, position_world_to_view(sample_point).z);
            if cascade < sun.num_cascades {
                let local = world_to_directional_light_local(
                    0u,
                    cascade,
                    vec4(sample_point + to_sun * 0.18, 1.0),
                );
                if local.w != 0.0 {
                    shadow = sample_shadow_map_hardware(
                        local.xy,
                        local.z,
                        i32(sun.depth_texture_base_index + cascade),
                    );
                }
            }
        }
        sunlight = sun.color.rgb * (0.3183 * (mix(select(0.6, 0.12, dust), 1.0, shadow)));
    }
    // Sunlight wraps well round a cloud, and the thick middle shades itself.
    let facing = dot(normal, to_sun);
    let wrapped = clamp((facing + 0.55) / 1.55, 0.0, 1.0);
    let buried = exp(-depth_through * 0.55);
    // Light also scatters many times inside: the shaded side is never dark.
    let direct = (0.56 + 0.34 * wrapped * wrapped) * (0.6 + 0.4 * buried);
    // Smoke scatters forward: thin edges glow when the sun is behind them.
    let glare = pow(max(dot(ray, to_sun), 0.0), 5.0) * buried * 0.55;
    let sky = material.ambient.rgb * (0.75 + 0.35 * normal.y) * (0.7 + 0.3 * buried) * 1.5;
    // Light scattered through nearby smoke fills the sharp shadow cast by
    // the wheel. The sky term still follows the weather and camera exposure.
    let fill_light = select(0.72 + 0.18 * (1.0 - buried), 1.0, dust);
    // Rubber smoke scatters incident sunlight over a wide angle.
    let light = sunlight * (direct + glare) * select(0.10, 1.0, dust) + sky * fill_light;
    // Premultiplied: the light already carries its own coverage.
    return vec4(light * material.tint.rgb * view.exposure * alpha, alpha);
}

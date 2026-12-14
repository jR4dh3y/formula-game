//! Adjust Bevy's embedded WESL before compiling the first frame. These
//! substitutions target the pinned Bevy release. The depth prepass, TAA,
//! shadow maps and final color buffer retain their configured resolution.
//! Ambient occlusion uses temporal sampling with full-resolution depth edges.
//! Shadow filtering and motion blur adapt sample counts to distance and motion.

use bevy::{asset::io::embedded::EmbeddedAssetRegistry, prelude::*};
use std::path::{Path, PathBuf};

fn patch_embedded(
    embedded: &EmbeddedAssetRegistry,
    server: &AssetServer,
    asset_path: &str,
    replacements: &[(&str, &str)],
    reload: bool,
) -> bool {
    let path = Path::new(asset_path);
    let Some(data) = embedded.remove_asset(path) else {
        warn!("shaders: embedded asset not found: {asset_path}");
        return false;
    };
    let original = data.value().to_vec();
    let Ok(mut source) = String::from_utf8(original.clone()) else {
        embedded.insert_asset(PathBuf::new(), path, original);
        return false;
    };
    for &(from, to) in replacements {
        if !source.contains(from) {
            warn!("shaders: pattern mismatch in {asset_path}, keeping Bevy default");
            embedded.insert_asset(PathBuf::new(), path, original);
            return false;
        }
        source = source.replacen(from, to, 1);
    }
    embedded.insert_asset(PathBuf::new(), path, source.into_bytes());
    if reload {
        server.reload(format!("embedded://{asset_path}"));
    }
    true
}

/// Apply GPU shader optimizations to Bevy's embedded shaders after
/// `DefaultPlugins` has registered them and before pipelines compile.
pub fn install(app: &mut App) {
    let embedded = app.world().resource::<EmbeddedAssetRegistry>();
    let server = app.world().resource::<AssetServer>();

    // 1. Motion blur: early-exit sub-pixel exposure blur before the loop,
    //    adapt sample pairs to the actual pixel blur span, and defer
    //    `motion_vectors` reads until a foreground sample actually needs them.
    patch_embedded(
        embedded,
        server,
        "bevy_post_process/motion_blur/motion_blur.wesl",
        &[
            (
                r#"    let exposure_vector = shutter_angle * this_motion_vector;

    var accumulator: vec4<f32>;
    var weight_total = 0.0;
    let n_samples = i32(settings.samples);"#,
                r#"    let exposure_vector = shutter_angle * this_motion_vector;
    let blur_px = length(exposure_vector * texture_size);
    if blur_px < 1.0 {
        return base_color;
    }

    var accumulator: vec4<f32>;
    var weight_total = 0.0;
    let n_samples = clamp(i32(ceil(blur_px * 0.28)), 1, i32(settings.samples));"#,
            ),
            (
                r#"    @if(MULTISAMPLED)
        let sample_color = textureLoad(screen_texture, sample_coords, i32(sample_index));
    @else
        let sample_color = textureSample(screen_texture, texture_sampler, sample_uv);
    @if(MULTISAMPLED)
        let sample_motion = textureLoad(motion_vectors, sample_coords, i32(sample_index)).rg;
    @else
        let sample_motion = textureSample(motion_vectors, texture_sampler, sample_uv).rg;

    @if(MULTISAMPLED)
        let sample_depth = textureLoad(depth, sample_coords, i32(sample_index)).x;
    @else
        let sample_depth = textureLoad(depth, sample_coords, 0).x;

        var weight = 1.0;
        let is_sample_in_fg = !(sample_depth < this_depth && sample_depth > 0.0);
        // If the depth is 0.0, this fragment has no depth written to it and we assume it is in the
        // background. This ensures that things like skyboxes, which do not write to depth, are
        // correctly sampled in motion blur.
        if sample_depth != 0.0 && is_sample_in_fg {"#,
                r#"    @if(MULTISAMPLED)
        let sample_depth = textureLoad(depth, sample_coords, i32(sample_index)).x;
    @else
        let sample_depth = textureLoad(depth, sample_coords, 0).x;

        var weight = 1.0;
        let is_sample_in_fg = !(sample_depth < this_depth && sample_depth > 0.0);
        if sample_depth != 0.0 && is_sample_in_fg {
        @if(MULTISAMPLED)
            let sample_motion = textureLoad(motion_vectors, sample_coords, i32(sample_index)).rg;
        @else
            let sample_motion = textureSampleLevel(motion_vectors, texture_sampler, sample_uv, 0.0).rg;"#,
            ),
            (
                r#"        weight_total += weight;
        accumulator += weight * sample_color;"#,
                r#"        if weight > 0.0 {
        @if(MULTISAMPLED)
            let sample_color = textureLoad(screen_texture, sample_coords, i32(sample_index));
        @else
            let sample_color = textureSampleLevel(screen_texture, texture_sampler, sample_uv, 0.0);
            weight_total += weight;
            accumulator += weight * sample_color;
        }"#,
            ),
        ],
        false,
    );

    // 2. SSAO: zero-divergence half-res temporally-interleaved VBAO (75% of
    //    workgroups return at instruction 0) with 4-gather shared 4x4 depth
    //    edge detection (2.25x fewer gathers) and sky/horizon early-outs.
    patch_embedded(
        embedded,
        server,
        "bevy_pbr/ssao/ssao.wesl",
        &[
            (
                "fn calculate_neighboring_depth_differences(pixel_coordinates: vec2<i32>) -> f32 {",
                r#"fn store_depth_edges(pixel_coordinates: vec2<i32>, depth_center: f32, depth_left: f32, depth_right: f32, depth_top: f32, depth_bottom: f32) {
    if depth_center <= 1e-6 {
        textureStore(depth_differences, pixel_coordinates, vec4<u32>(0u));
        return;
    }
    var edge_info = vec4<f32>(depth_left, depth_right, depth_top, depth_bottom) - depth_center;
    let slope_left_right = (edge_info.y - edge_info.x) * 0.5;
    let slope_top_bottom = (edge_info.w - edge_info.z) * 0.5;
    let edge_info_slope_adjusted = edge_info + vec4<f32>(slope_left_right, -slope_left_right, slope_top_bottom, -slope_top_bottom);
    edge_info = min(abs(edge_info), abs(edge_info_slope_adjusted));
    let scale = depth_center * 0.011;
    edge_info = saturate(1.25 - edge_info / scale);
    textureStore(depth_differences, pixel_coordinates, vec4<u32>(pack4x8unorm(edge_info), 0u, 0u, 0u));
}

fn calculate_neighboring_depth_differences(pixel_coordinates: vec2<i32>) -> f32 {"#,
            ),
            (
                r#"    let pixel_coordinates = vec2<i32>(global_id.xy);
    let uv = (vec2<f32>(pixel_coordinates) + 0.5) / view.viewport.zw;

    var pixel_depth = calculate_neighboring_depth_differences(pixel_coordinates);
    pixel_depth += 0.00001; // Avoid depth precision issues"#,
                r#"    let vp_size = vec2<i32>(view.viewport.zw);
    var pixel_coordinates = vec2<i32>(global_id.xy);
    var pixel_depth = 0.0;
    @if(TEMPORAL_JITTER) {
        let half_size = (vp_size + vec2<i32>(1, 1)) / 2;
        let half_coord = vec2<i32>(global_id.xy);
        if half_coord.x >= half_size.x || half_coord.y >= half_size.y {
            return;
        }
        let base_px = half_coord * 2;
        let inv_vp = 1.0 / view.viewport.zw;
        let g00 = textureGather(0, preprocessed_depth, point_clamp_sampler, vec2<f32>(base_px) * inv_vp);
        let g10 = textureGather(0, preprocessed_depth, point_clamp_sampler, vec2<f32>(base_px + vec2<i32>(2, 0)) * inv_vp);
        let g01 = textureGather(0, preprocessed_depth, point_clamp_sampler, vec2<f32>(base_px + vec2<i32>(0, 2)) * inv_vp);
        let g11 = textureGather(0, preprocessed_depth, point_clamp_sampler, vec2<f32>(base_px + vec2<i32>(2, 2)) * inv_vp);
        let d00 = g00.y;
        let d10 = g10.x;
        let d01 = g01.z;
        let d11 = g11.w;
        if max(max(d00, d10), max(d01, d11)) <= 1e-6 {
            for (var dy = 0; dy < 2; dy += 1) {
                for (var dx = 0; dx < 2; dx += 1) {
                    let p = base_px + vec2<i32>(dx, dy);
                    if p.x < vp_size.x && p.y < vp_size.y {
                        textureStore(depth_differences, p, vec4<u32>(0u));
                        textureStore(ambient_occlusion, p, vec4<f32>(1.0, 0.0, 0.0, 0.0));
                    }
                }
            }
            return;
        }
        let phase = globals.frame_count & 3u;
        let offset = vec2<i32>(i32((phase & 1u) ^ ((phase >> 1u) & 1u)), i32(phase & 1u));
        pixel_coordinates = min(base_px + offset, vp_size - vec2<i32>(1, 1));
        let p00 = base_px;
        let p10 = base_px + vec2<i32>(1, 0);
        let p01 = base_px + vec2<i32>(0, 1);
        let p11 = base_px + vec2<i32>(1, 1);
        store_depth_edges(p00, d00, g00.x, d10, g00.z, d01);
        if p10.x < vp_size.x {
            store_depth_edges(p10, d10, d00, g10.y, g10.w, d11);
        }
        if p01.y < vp_size.y {
            store_depth_edges(p01, d01, g01.w, d11, d00, g01.y);
        }
        if p11.x < vp_size.x && p11.y < vp_size.y {
            store_depth_edges(p11, d11, d01, g11.z, d10, g11.x);
        }
        if !all(p00 == pixel_coordinates) {
            textureStore(ambient_occlusion, p00, vec4<f32>(select(-1.0, 1.0, d00 <= 1e-6), 0.0, 0.0, 0.0));
        }
        if p10.x < vp_size.x && !all(p10 == pixel_coordinates) {
            textureStore(ambient_occlusion, p10, vec4<f32>(select(-1.0, 1.0, d10 <= 1e-6), 0.0, 0.0, 0.0));
        }
        if p01.y < vp_size.y && !all(p01 == pixel_coordinates) {
            textureStore(ambient_occlusion, p01, vec4<f32>(select(-1.0, 1.0, d01 <= 1e-6), 0.0, 0.0, 0.0));
        }
        if p11.x < vp_size.x && p11.y < vp_size.y && !all(p11 == pixel_coordinates) {
            textureStore(ambient_occlusion, p11, vec4<f32>(select(-1.0, 1.0, d11 <= 1e-6), 0.0, 0.0, 0.0));
        }
        pixel_depth = select(select(d00, d10, pixel_coordinates.x != base_px.x), select(d01, d11, pixel_coordinates.x != base_px.x), pixel_coordinates.y != base_px.y);
        if pixel_depth <= 1e-6 {
            textureStore(ambient_occlusion, pixel_coordinates, vec4<f32>(1.0, 0.0, 0.0, 0.0));
            return;
        }
    } @else {
        pixel_depth = calculate_neighboring_depth_differences(pixel_coordinates);
    }
    let uv = (vec2<f32>(pixel_coordinates) + 0.5) / view.viewport.zw;
    pixel_depth += 0.00001; // Avoid depth precision issues"#,
            ),
            (
                r#"    let sample_scale = (-0.5 * safe_radius * view.clip_from_view[0][0]) / pixel_position.z;
"#,
                r#"    let sample_scale = (-0.5 * safe_radius * view.clip_from_view[0][0]) / pixel_position.z;
    @if(!TEMPORAL_JITTER)
    let active_slices = slice_count;
    @if(TEMPORAL_JITTER)
    let screen_radius_px = sample_scale * view.viewport.z;
    @if(TEMPORAL_JITTER)
    if screen_radius_px < 2.0 {
        let base_px = vec2<i32>(global_id.xy) * 2;
        for (var dy = 0; dy < 2; dy += 1) {
            for (var dx = 0; dx < 2; dx += 1) {
                let p = base_px + vec2<i32>(dx, dy);
                if p.x < vp_size.x && p.y < vp_size.y {
                    textureStore(depth_differences, p, vec4<u32>(0u));
                    textureStore(ambient_occlusion, p, vec4<f32>(1.0, 0.0, 0.0, 0.0));
                }
            }
        }
        return;
    }
    @if(TEMPORAL_JITTER)
    let active_slices = select(slice_count, 1.0, screen_radius_px < 9.0 && slice_count > 1.0);
"#,
            ),
            (
                r#"    for (var slice_t = 0.0; slice_t < slice_count; slice_t += 1.0) {
        let slice = slice_t + noise.x;
        let phi = (PI / slice_count) * slice;"#,
                r#"    for (var slice_t = 0.0; slice_t < active_slices; slice_t += 1.0) {
        let slice = slice_t + noise.x;
        let phi = (PI / active_slices) * slice;"#,
            ),
            (
                "    visibility = 1.0 - f32(occluded_sample_count) / (slice_count * 2.0 * samples_per_slice_side);",
                "    visibility = 1.0 - f32(occluded_sample_count) / (active_slices * 2.0 * samples_per_slice_side);",
            ),
        ],
        false,
    );

    // 3. SSAO spatial denoise: sky early-out + full-res edge-aware bilateral
    //    reconstruction ignoring uncomputed (-1.0) sub-pixels.
    patch_embedded(
        embedded,
        server,
        "bevy_pbr/ssao/spatial_denoise.wesl",
        &[
            (
                r#"    let edges0 = textureGather(0, depth_differences, point_clamp_sampler, uv);
    let edges1 = textureGather(0, depth_differences, point_clamp_sampler, uv, vec2<i32>(2i, 0i));
    let edges2 = textureGather(0, depth_differences, point_clamp_sampler, uv, vec2<i32>(1i, 2i));
    let visibility0 = textureGather(0, ambient_occlusion_noisy, point_clamp_sampler, uv);"#,
                r#"    let edges0 = textureGather(0, depth_differences, point_clamp_sampler, uv);
    let visibility0 = textureGather(0, ambient_occlusion_noisy, point_clamp_sampler, uv);
    if edges0.y == 0u && visibility0.y > 0.999 {
        textureStore(ambient_occlusion, pixel_coordinates, vec4<f32>(1.0, 0.0, 0.0, 0.0));
        return;
    }
    let edges1 = textureGather(0, depth_differences, point_clamp_sampler, uv, vec2<i32>(2i, 0i));
    let edges2 = textureGather(0, depth_differences, point_clamp_sampler, uv, vec2<i32>(1i, 2i));"#,
            ),
            (
                r#"    var sum = center_visibility * center_weight;
    sum += left_visibility * left_weight;
    sum += right_visibility * right_weight;
    sum += top_visibility * top_weight;
    sum += bottom_visibility * bottom_weight;
    sum += top_left_visibility * top_left_weight;
    sum += top_right_visibility * top_right_weight;
    sum += bottom_left_visibility * bottom_left_weight;
    sum += bottom_right_visibility * bottom_right_weight;

    var sum_weight = center_weight;
    sum_weight += left_weight;
    sum_weight += right_weight;
    sum_weight += top_weight;
    sum_weight += bottom_weight;
    sum_weight += top_left_weight;
    sum_weight += top_right_weight;
    sum_weight += bottom_left_weight;
    sum_weight += bottom_right_weight;

    let denoised_visibility = sum / sum_weight;"#,
                r#"    let wc  = select(0.0, center_weight + 1e-4, center_visibility >= 0.0);
    let wl  = select(0.0, left_weight + 1e-4, left_visibility >= 0.0);
    let wr  = select(0.0, right_weight + 1e-4, right_visibility >= 0.0);
    let wt  = select(0.0, top_weight + 1e-4, top_visibility >= 0.0);
    let wb  = select(0.0, bottom_weight + 1e-4, bottom_visibility >= 0.0);
    let wtl = select(0.0, top_left_weight + 1e-4, top_left_visibility >= 0.0);
    let wtr = select(0.0, top_right_weight + 1e-4, top_right_visibility >= 0.0);
    let wbl = select(0.0, bottom_left_weight + 1e-4, bottom_left_visibility >= 0.0);
    let wbr = select(0.0, bottom_right_weight + 1e-4, bottom_right_visibility >= 0.0);

    let sum = center_visibility * wc
        + left_visibility * wl
        + right_visibility * wr
        + top_visibility * wt
        + bottom_visibility * wb
        + top_left_visibility * wtl
        + top_right_visibility * wtr
        + bottom_left_visibility * wbl
        + bottom_right_visibility * wbr;
    let sum_weight = wc + wl + wr + wt + wb + wtl + wtr + wbl + wbr;
    let denoised_visibility = select(1.0, sum / sum_weight, sum_weight > 0.0);"#,
            ),
        ],
        false,
    );

    // 4. PBR directional lighting: skip shadow + contact shadow + BRDF on
    //    back-lit fragments (NdotL <= 0), gate 0.3 m contact shadows to < 24 m,
    //    gate foliage transmitted shadow to < 80 m, skip front-lit diffuse
    //    transmission, and reuse the primary diffuse irradiance for diffuse-only
    //    transmissive foliage instead of sampling specular + diffuse cubemaps twice.
    patch_embedded(
        embedded,
        server,
        "bevy_pbr/render/pbr_functions.wesl",
        &[
            (
                r#"        var shadow: f32 = 1.0;
        if ((in.flags & MESH_FLAGS_SHADOW_RECEIVER_BIT) != 0u
                && (view_bindings::lights.directional_lights[i].flags & mesh_view_types::DIRECTIONAL_LIGHT_FLAGS_SHADOWS_ENABLED_BIT) != 0u) {
            shadow = shadows::fetch_directional_shadow(i, in.world_position, in.world_normal, view_z, in.frag_coord.xy);
            shadow *= in.directional_shadow_factor;
        }

        @if(CONTACT_SHADOWS && DEPTH_PREPASS)
        if contact_shadow_enabled && (in.flags & MESH_FLAGS_SHADOW_RECEIVER_BIT) != 0u && shadow > 0.0 &&
                (view_bindings::lights.directional_lights[i].flags &
                    mesh_view_types::DIRECTIONAL_LIGHT_FLAGS_CONTACT_SHADOWS_ENABLED_BIT) != 0u {
            let L = view_bindings::lights.directional_lights[i].direction_to_light;
            shadow *= calculate_contact_shadow(in.world_position.xyz, in.frag_coord.xy, L, contact_shadow_steps);
        }

        var light_contrib = lighting::directional_light(i, &lighting_input, enable_diffuse);

        @if(DIRECTIONAL_LIGHT_SHADOW_MAP_DEBUG_CASCADES)
        light_contrib = shadows::cascade_debug_visualization(light_contrib, i, view_z);
        direct_light += light_contrib * shadow;

@if(STANDARD_MATERIAL_DIFFUSE_TRANSMISSION) {
        // NOTE: We use the diffuse transmissive color, the second Lambertian lobe's calculated
        // world position, inverted normal and view vectors, and the following simplified
        // values for a fully diffuse transmitted light contribution approximation:
        //
        // roughness = 1.0;
        // NdotV = 1.0;
        // R = vec3<f32>(0.0) // doesn't really matter
        // F_ab = vec2<f32>(0.1)
        // F0 = vec3<f32>(0.0)
        var transmitted_shadow: f32 = 1.0;
        if ((in.flags & (MESH_FLAGS_SHADOW_RECEIVER_BIT | MESH_FLAGS_TRANSMITTED_SHADOW_RECEIVER_BIT)) == (MESH_FLAGS_SHADOW_RECEIVER_BIT | MESH_FLAGS_TRANSMITTED_SHADOW_RECEIVER_BIT)
                && (view_bindings::lights.directional_lights[i].flags & mesh_view_types::DIRECTIONAL_LIGHT_FLAGS_SHADOWS_ENABLED_BIT) != 0u) {
            transmitted_shadow = shadows::fetch_directional_shadow(i, diffuse_transmissive_lobe_world_position, -in.world_normal, view_z, in.frag_coord.xy);
        }

        let transmitted_light_contrib =
            lighting::directional_light(i, &transmissive_lighting_input, enable_diffuse);
        transmitted_light += transmitted_light_contrib * transmitted_shadow;
}"#,
                r#"        let dir_L = (*light).direction_to_light.xyz;
        var dir_lit = dot(lighting_input.layers[lighting::LAYER_BASE].N, dir_L) > 0.0;
        @if(STANDARD_MATERIAL_CLEARCOAT)
        {
            dir_lit = dir_lit || dot(lighting_input.layers[lighting::LAYER_CLEARCOAT].N, dir_L) > 0.0;
        }
        if dir_lit {
            var shadow: f32 = 1.0;
            if ((in.flags & MESH_FLAGS_SHADOW_RECEIVER_BIT) != 0u
                    && (view_bindings::lights.directional_lights[i].flags & mesh_view_types::DIRECTIONAL_LIGHT_FLAGS_SHADOWS_ENABLED_BIT) != 0u) {
                shadow = shadows::fetch_directional_shadow(i, in.world_position, in.world_normal, view_z, in.frag_coord.xy);
                shadow *= in.directional_shadow_factor;
            }

            @if(CONTACT_SHADOWS && DEPTH_PREPASS)
            if contact_shadow_enabled && -view_z < 24.0 && (in.flags & MESH_FLAGS_SHADOW_RECEIVER_BIT) != 0u && shadow > 0.0 &&
                    (view_bindings::lights.directional_lights[i].flags &
                        mesh_view_types::DIRECTIONAL_LIGHT_FLAGS_CONTACT_SHADOWS_ENABLED_BIT) != 0u {
                let cs_steps = select(min(contact_shadow_steps, 4u), contact_shadow_steps, -view_z < 12.0);
                shadow *= calculate_contact_shadow(in.world_position.xyz, in.frag_coord.xy, dir_L, cs_steps);
            }

            var light_contrib = lighting::directional_light(i, &lighting_input, enable_diffuse);

            @if(DIRECTIONAL_LIGHT_SHADOW_MAP_DEBUG_CASCADES)
            light_contrib = shadows::cascade_debug_visualization(light_contrib, i, view_z);
            direct_light += light_contrib * shadow;
        }

@if(STANDARD_MATERIAL_DIFFUSE_TRANSMISSION) {
        if diffuse_transmission > 0.0 && dot(-in.world_normal, dir_L) > 0.0 {
            var transmitted_shadow: f32 = 1.0;
            if (-view_z < 80.0
                    && (in.flags & (MESH_FLAGS_SHADOW_RECEIVER_BIT | MESH_FLAGS_TRANSMITTED_SHADOW_RECEIVER_BIT)) == (MESH_FLAGS_SHADOW_RECEIVER_BIT | MESH_FLAGS_TRANSMITTED_SHADOW_RECEIVER_BIT)
                    && (view_bindings::lights.directional_lights[i].flags & mesh_view_types::DIRECTIONAL_LIGHT_FLAGS_SHADOWS_ENABLED_BIT) != 0u) {
                transmitted_shadow = shadows::fetch_directional_shadow(i, diffuse_transmissive_lobe_world_position, -in.world_normal, view_z, in.frag_coord.xy);
            }

            let transmitted_light_contrib =
                lighting::directional_light(i, &transmissive_lighting_input, enable_diffuse);
            transmitted_light += transmitted_light_contrib * transmitted_shadow;
        }
}"#,
            ),
            (
                r#"    // Environment map light (indirect)
@if(ENVIRONMENT_MAP) {"#,
                r#"    var primary_env_diffuse = vec3<f32>(0.0);
    // Environment map light (indirect)
@if(ENVIRONMENT_MAP) {"#,
            ),
            (
                "    indirect_light += environment_light.diffuse * diffuse_occlusion;",
                r#"    primary_env_diffuse = environment_light.diffuse;
    indirect_light += environment_light.diffuse * diffuse_occlusion;"#,
            ),
            (
                r#"@if(STANDARD_MATERIAL_DIFFUSE_OR_SPECULAR_TRANSMISSION) {
    // NOTE: We use the diffuse transmissive color, inverted normal and view vectors,
    // and the following simplified values for the transmitted environment light contribution
    // approximation:
    //
    // diffuse_color = vec3<f32>(1.0) // later we use `diffuse_transmissive_color` and `specular_transmissive_color`
    // NdotV = 1.0;
    // R = T // see definition below
    // F0 = vec3<f32>(1.0) (using F0_dielectric = 1, F0_metallic = 0 and metallic = 0)
    // diffuse_occlusion = 1.0
    //
    // (This one is slightly different from the other light types above, because the environment
    // map light returns both diffuse and specular components separately, and we want to use both)

    let T = -normalize(
        in.V + // start with view vector at entry point
        refract(in.V, -in.N, 1.0 / ior) * thickness // add refracted vector scaled by thickness, towards exit point
    ); // normalize to find exit point view vector

    var transmissive_environment_light_input: lighting::LightingInput;
    transmissive_environment_light_input.diffuse_color = vec3(1.0);
    transmissive_environment_light_input.layers[LAYER_BASE].NdotV = 1.0;
    transmissive_environment_light_input.P = in.world_position.xyz;
    transmissive_environment_light_input.layers[LAYER_BASE].N = -in.N;
    transmissive_environment_light_input.V = in.V;
    transmissive_environment_light_input.layers[LAYER_BASE].R = T;
    transmissive_environment_light_input.layers[LAYER_BASE].perceptual_roughness = perceptual_roughness;
    transmissive_environment_light_input.layers[LAYER_BASE].roughness = roughness;
    transmissive_environment_light_input.metallic = 0.0;
    transmissive_environment_light_input.F0_dielectric = vec3<f32>(1.0);
    transmissive_environment_light_input.F0_metallic = vec3<f32>(0.0);
    transmissive_environment_light_input.F_ab = vec2(0.1);
@if(STANDARD_MATERIAL_CLEARCOAT) {
    // No clearcoat.
    transmissive_environment_light_input.clearcoat_strength = 0.0;
    transmissive_environment_light_input.layers[LAYER_CLEARCOAT].NdotV = 0.0;
    transmissive_environment_light_input.layers[LAYER_CLEARCOAT].N = in.N;
    transmissive_environment_light_input.layers[LAYER_CLEARCOAT].R = vec3(0.0);
    transmissive_environment_light_input.layers[LAYER_CLEARCOAT].perceptual_roughness = 0.0;
    transmissive_environment_light_input.layers[LAYER_CLEARCOAT].roughness = 0.0;
}

    let transmitted_environment_light = environment_map::environment_map_light(
        &transmissive_environment_light_input,
        &clusterable_object_index_ranges,
        false,
    );

    @if(STANDARD_MATERIAL_DIFFUSE_TRANSMISSION)
    transmitted_light += transmitted_environment_light.diffuse * diffuse_transmissive_color;
    @if(STANDARD_MATERIAL_SPECULAR_TRANSMISSION)
    specular_transmitted_environment_light = transmitted_environment_light.specular * specular_transmissive_color;

}"#,
                r#"@if(STANDARD_MATERIAL_SPECULAR_TRANSMISSION) {
    let T = -normalize(
        in.V +
        refract(in.V, -in.N, 1.0 / ior) * thickness
    );

    var transmissive_environment_light_input: lighting::LightingInput;
    transmissive_environment_light_input.diffuse_color = vec3(1.0);
    transmissive_environment_light_input.layers[LAYER_BASE].NdotV = 1.0;
    transmissive_environment_light_input.P = in.world_position.xyz;
    transmissive_environment_light_input.layers[LAYER_BASE].N = -in.N;
    transmissive_environment_light_input.V = in.V;
    transmissive_environment_light_input.layers[LAYER_BASE].R = T;
    transmissive_environment_light_input.layers[LAYER_BASE].perceptual_roughness = perceptual_roughness;
    transmissive_environment_light_input.layers[LAYER_BASE].roughness = roughness;
    transmissive_environment_light_input.metallic = 0.0;
    transmissive_environment_light_input.F0_dielectric = vec3<f32>(1.0);
    transmissive_environment_light_input.F0_metallic = vec3<f32>(0.0);
    transmissive_environment_light_input.F_ab = vec2(0.1);
@if(STANDARD_MATERIAL_CLEARCOAT) {
    transmissive_environment_light_input.clearcoat_strength = 0.0;
    transmissive_environment_light_input.layers[LAYER_CLEARCOAT].NdotV = 0.0;
    transmissive_environment_light_input.layers[LAYER_CLEARCOAT].N = in.N;
    transmissive_environment_light_input.layers[LAYER_CLEARCOAT].R = vec3(0.0);
    transmissive_environment_light_input.layers[LAYER_CLEARCOAT].perceptual_roughness = 0.0;
    transmissive_environment_light_input.layers[LAYER_CLEARCOAT].roughness = 0.0;
}

    let transmitted_environment_light = environment_map::environment_map_light(
        &transmissive_environment_light_input,
        &clusterable_object_index_ranges,
        false,
    );

    @if(STANDARD_MATERIAL_DIFFUSE_TRANSMISSION)
    transmitted_light += transmitted_environment_light.diffuse * diffuse_transmissive_color;
    specular_transmitted_environment_light = transmitted_environment_light.specular * specular_transmissive_color;
}
@if(!STANDARD_MATERIAL_SPECULAR_TRANSMISSION && STANDARD_MATERIAL_DIFFUSE_TRANSMISSION) {
    if diffuse_transmission > 0.0 {
        let scale = diffuse_transmission / max((1.0 - diffuse_transmission) * (1.0 - metallic), 1e-4);
        transmitted_light += primary_env_diffuse * scale;
    }
}"#,
            ),
        ],
        true,
    );

    // 5. Shadows: full 9-tap Gaussian soft shadows on cascade 0 (0..18 m),
    //    4-tap bilinear hardware 2x2 PCF on cascade 1 (16-texel soft penumbra,
    //    18..65 m), 2-tap diagonal hardware 2x2 PCF on cascade 2 (65..200 m),
    //    and hardware 2x2 PCF on cascade 3 (200..600 m).
    patch_embedded(
        embedded,
        server,
        "bevy_pbr/render/shadows.wesl",
        &[
            (
                "        sample_shadow_map, sample_shadow_map_pcss,",
                "        sample_shadow_map, sample_shadow_map_hardware, sample_shadow_map_pcss,",
            ),
            (
                r#"    return sample_shadow_map(
        light_local.xy,
        light_local.z,
        array_index,
        frag_coord_xy,
        texel_size,
    );"#,
                r#"    @if(SHADOW_FILTER_METHOD_GAUSSIAN) {
        if (cascade_index >= 3u) {
            return sample_shadow_map_hardware(
                light_local.xy,
                light_local.z,
                array_index,
            );
        }
        if (cascade_index == 2u) {
            let inv_size = vec2<f32>(1.0) / vec2<f32>(textureDimensions(view_bindings::directional_shadow_textures));
            let o = inv_size * 0.6;
            return 0.5 * (
                sample_shadow_map_hardware(light_local.xy + vec2<f32>(-o.x, -o.y), light_local.z, array_index)
                + sample_shadow_map_hardware(light_local.xy + vec2<f32>( o.x,  o.y), light_local.z, array_index)
            );
        }
        if (cascade_index == 1u) {
            let inv_size = vec2<f32>(1.0) / vec2<f32>(textureDimensions(view_bindings::directional_shadow_textures));
            let o = inv_size * 0.75;
            return 0.25 * (
                sample_shadow_map_hardware(light_local.xy + vec2<f32>(-o.x, -o.y), light_local.z, array_index)
                + sample_shadow_map_hardware(light_local.xy + vec2<f32>( o.x, -o.y), light_local.z, array_index)
                + sample_shadow_map_hardware(light_local.xy + vec2<f32>(-o.x,  o.y), light_local.z, array_index)
                + sample_shadow_map_hardware(light_local.xy + vec2<f32>( o.x,  o.y), light_local.z, array_index)
            );
        }
    }
    return sample_shadow_map(
        light_local.xy,
        light_local.z,
        array_index,
        frag_coord_xy,
        texel_size,
    );"#,
            ),
        ],
        true,
    );
}

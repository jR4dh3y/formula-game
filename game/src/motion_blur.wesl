// Bindings match Bevy's MotionBlurPipeline. The scene colour is already resolved.
import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

@group(0) @binding(0) var scene: texture_2d<f32>;
@if(MULTISAMPLED) {
    @group(0) @binding(1) var velocity: texture_multisampled_2d<f32>;
    @group(0) @binding(2) var depth: texture_multisampled_2d<f32>;
}
@else {
    @group(0) @binding(1) var velocity: texture_2d<f32>;
    @group(0) @binding(2) var depth: texture_2d<f32>;
}

@group(0) @binding(3) var linear_sampler: sampler;

struct MotionBlur {
    shutter_angle: f32,
    samples: u32,
    @if(SIXTEEN_BYTE_ALIGNMENT)
    padding: vec2<f32>,
}
@group(0) @binding(4) var<uniform> settings: MotionBlur;

@fragment
fn fragment(
    @if(MULTISAMPLED)
    @builtin(sample_index) sample_index: u32,
    in: FullscreenVertexOutput
) -> @location(0) vec4<f32> {
    @if(MULTISAMPLED)
    let layer = i32(sample_index);
    @else
    let layer = 0;

    let size = vec2<f32>(textureDimensions(scene));
    let center = vec2<i32>(in.uv * size);
    let color = textureLoad(scene, center, 0);
    let motion = textureLoad(velocity, center, layer).xy * size;
    let travel = motion * settings.shutter_angle;
    let z = textureLoad(depth, center, layer).x;
    if z == 0.0 || dot(travel, travel) <= 1.0 {
        return color;
    }

    // Fixed symmetric taps keep the silhouette stable from frame to frame.
    // March outwards on each side so a thin occluder also blocks taps beyond it.
    let stride = travel / (2.0 * f32(settings.samples) + 1.0);
    let margin = normalize(travel) * 2.0;
    var sum = color;
    var total = 1.0;
    for (var side = -1; side <= 1; side += 2) {
        let guard = margin * f32(side);
        for (var i = 1u; i <= settings.samples; i++) {
            let p = in.uv * size + stride * f32(side) * f32(i);
            if any(p < vec2(0.0)) || any(p >= size) {
                break;
            }
            let pixel = vec2<i32>(p);
            // Relative reverse-Z separates the tyre from the road at any distance.
            let sample_z = textureLoad(depth, pixel, layer).x;
            // The resolved colour at a silhouette can already contain background.
            // Stop before those edge texels get repeated along the shutter path.
            let ahead = clamp(p + guard, vec2(0.0), size - 1.0);
            let next_z = textureLoad(depth, vec2<i32>(ahead), layer).x;
            let gap = max(abs(z - sample_z) / max(z, sample_z),
                          abs(z - next_z) / max(z, next_z));
            if gap >= 0.12 {
                break;
            }
            let weight = 1.0 - smoothstep(0.04, 0.12, gap);
            sum += textureSampleLevel(scene, linear_sampler, p / size, 0.0) * weight;
            total += weight;
        }
    }
    return sum / total;
}

// FXAA 3.11 (console variant) composited over the tonemapped LDR image.
// Runs on the final encoded image, so it softens geometry/texture edges
// without touching the lighting maths.

struct Post {
    // x = enabled (0 disables edge smoothing), yzw reserved.
    params: vec4<f32>,
};
@group(0) @binding(0) var scene_tex: texture_2d<f32>;
@group(0) @binding(1) var scene_samp: sampler;
@group(0) @binding(2) var<uniform> post: Post;
@group(0) @binding(3) var unused_tex: texture_2d<f32>;
@group(0) @binding(4) var unused_samp: sampler;

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4<f32> {
    // Oversized triangle covering the whole viewport.
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    return vec4<f32>(pos[vi], 0.0, 1.0);
}

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.299, 0.587, 0.114));
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let dims = vec2<f32>(textureDimensions(scene_tex));
    let uv = frag.xy / dims;
    let off = 1.0 / dims;

    let rgb_m = textureSample(scene_tex, scene_samp, uv).rgb;
    // params.x = 0 disables edge smoothing (plain blit).
    if (post.params.x < 0.5) {
        return vec4<f32>(rgb_m, 1.0);
    }
    let luma_m = luma(rgb_m);

    let rgb_nw = textureSample(scene_tex, scene_samp, uv + vec2<f32>(-1.0, -1.0) * off).rgb;
    let rgb_ne = textureSample(scene_tex, scene_samp, uv + vec2<f32>( 1.0, -1.0) * off).rgb;
    let rgb_sw = textureSample(scene_tex, scene_samp, uv + vec2<f32>(-1.0,  1.0) * off).rgb;
    let rgb_se = textureSample(scene_tex, scene_samp, uv + vec2<f32>( 1.0,  1.0) * off).rgb;

    let luma_nw = luma(rgb_nw);
    let luma_ne = luma(rgb_ne);
    let luma_sw = luma(rgb_sw);
    let luma_se = luma(rgb_se);

    let luma_min = min(luma_m, min(min(luma_nw, luma_ne), min(luma_sw, luma_se)));
    let luma_max = max(luma_m, max(max(luma_nw, luma_ne), max(luma_sw, luma_se)));
    let luma_range = luma_max - luma_min;
    if (luma_range < max(0.0312, luma_max * 0.125)) {
        return vec4<f32>(rgb_m, 1.0);
    }

    // Edge direction from the corner luminance gradient.
    var dir = vec2<f32>(
        -((luma_nw + luma_ne) - (luma_sw + luma_se)),
        (luma_nw + luma_sw) - (luma_ne + luma_se),
    );
    let dir_reduce = max(
        (luma_nw + luma_ne + luma_sw + luma_se) * (0.25 * 0.125),
        1.0 / 128.0,
    );
    let rcp_dir_min = 1.0 / (min(abs(dir.x), abs(dir.y)) + dir_reduce);
    dir = clamp(dir * rcp_dir_min, vec2<f32>(-8.0), vec2<f32>(8.0)) * off;

    let rgb_a = 0.5 * (
        textureSample(scene_tex, scene_samp, uv + dir * (1.0 / 3.0 - 0.5)).rgb
        + textureSample(scene_tex, scene_samp, uv + dir * (2.0 / 3.0 - 0.5)).rgb
    );
    let rgb_b = rgb_a * 0.5 + 0.25 * (
        textureSample(scene_tex, scene_samp, uv + dir * -0.5).rgb
        + textureSample(scene_tex, scene_samp, uv + dir * 0.5).rgb
    );

    let luma_b = luma(rgb_b);
    let rgb = select(rgb_b, rgb_a, luma_b < luma_min || luma_b > luma_max);
    return vec4<f32>(rgb, 1.0);
}

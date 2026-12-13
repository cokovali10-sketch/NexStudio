// Final tonemap: HDR scene + bloom -> ACES -> gamma, written to the LDR
// intermediate that the FXAA pass consumes.

struct Post {
    // x = exposure, y = bloom intensity, z = manual gamma flag,
    // w = SSAO strength.
    params: vec4<f32>,
};
@group(0) @binding(0) var scene_tex: texture_2d<f32>;
@group(0) @binding(1) var scene_samp: sampler;
@group(0) @binding(2) var<uniform> post: Post;
@group(0) @binding(3) var bloom_tex: texture_2d<f32>;
@group(0) @binding(4) var bloom_samp: sampler;
@group(0) @binding(5) var ao_tex: texture_2d<f32>;
@group(0) @binding(6) var ao_samp: sampler;

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4<f32> {
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    return vec4<f32>(pos[vi], 0.0, 1.0);
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let dims = vec2<f32>(textureDimensions(scene_tex));
    let uv = frag.xy / dims;

    var color = textureSample(scene_tex, scene_samp, uv).rgb;
    let bloom = textureSample(bloom_tex, bloom_samp, uv).rgb;
    color += bloom * max(post.params.y, 0.0);

    // Screen-space ambient occlusion, computed from the depth buffer and
    // blurred at half resolution. Strength 0 keeps the image untouched.
    let ao = textureSample(ao_tex, ao_samp, uv).r;
    let strength = clamp(post.params.w, 0.0, 1.0);
    color *= mix(1.0, ao, strength);

    color *= max(post.params.x, 0.001);

    // ACES filmic tone mapping.
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    color = clamp(
        (color * (a * color + b)) / (color * (c * color + d) + e),
        vec3<f32>(0.0),
        vec3<f32>(1.0),
    );

    // Gamma correction only for linear (non-sRGB) targets; sRGB targets are
    // encoded by the hardware.
    if (post.params.z > 0.5) {
        color = pow(color, vec3<f32>(1.0 / 2.2));
    }
    return vec4<f32>(color, 1.0);
}

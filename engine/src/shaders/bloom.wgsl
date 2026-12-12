// HDR bloom passes: bright-pass downsampling and a wide gaussian blur.
// Runs at quarter resolution so the cost stays flat regardless of viewport.

struct Post {
    params: vec4<f32>,
};
@group(0) @binding(0) var src_tex: texture_2d<f32>;
@group(0) @binding(1) var src_samp: sampler;
@group(0) @binding(2) var<uniform> post: Post;
@group(0) @binding(3) var src2_tex: texture_2d<f32>;
@group(0) @binding(4) var src2_samp: sampler;

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4<f32> {
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    return vec4<f32>(pos[vi], 0.0, 1.0);
}

// Quarter-res bright pass: 4 bilinear taps give a free 2x downsample, then a
// soft-knee threshold keeps only pixels above the bloom threshold.
@fragment
fn fs_bright(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let dims = vec2<f32>(textureDimensions(src_tex));
    // The output is 4x smaller; map its full extent across the whole source.
    let uv = frag.xy * 4.0 / dims;
    let t = 1.0 / dims;
    var c = textureSample(src_tex, src_samp, uv + vec2<f32>(-0.5, -0.5) * t).rgb;
    c += textureSample(src_tex, src_samp, uv + vec2<f32>(0.5, -0.5) * t).rgb;
    c += textureSample(src_tex, src_samp, uv + vec2<f32>(-0.5, 0.5) * t).rgb;
    c += textureSample(src_tex, src_samp, uv + vec2<f32>(0.5, 0.5) * t).rgb;
    c *= 0.25;

    let threshold = max(post.params.x, 0.0);
    let knee = max(post.params.y, 1e-4);
    let brightness = max(c.r, max(c.g, c.b));
    // Soft knee: quadratic ramp around the threshold, linear above it.
    let soft = clamp(brightness - threshold + knee, 0.0, 2.0 * knee);
    let contribution = max(soft * soft / (4.0 * knee), brightness - threshold)
        / max(brightness, 1e-4);
    return vec4<f32>(c * clamp(contribution, 0.0, 1.0), 1.0);
}

fn blur_dir(frag: vec4<f32>, dir: vec2<f32>) -> vec4<f32> {
    let dims = vec2<f32>(textureDimensions(src_tex));
    let uv = frag.xy / dims;
    let t = (1.0 / dims) * max(post.params.x, 1.0);
    let sigma = 2.0;
    let denom = 2.0 * sigma * sigma;
    var sum = vec3<f32>(0.0);
    var weight_sum = 0.0;
    for (var i = -3; i <= 3; i++) {
        let o = vec2<f32>(f32(i), f32(i)) * dir;
        let w = exp(-dot(o, o) / denom);
        sum += textureSample(src_tex, src_samp, uv + o * t).rgb * w;
        weight_sum += w;
    }
    return vec4<f32>(sum / weight_sum, 1.0);
}

// Separable gaussian: horizontal then vertical, 7 taps each (14 total
// instead of the 49 of a 2D pass).
@fragment
fn fs_blur_h(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    return blur_dir(frag, vec2<f32>(1.0, 0.0));
}

@fragment
fn fs_blur_v(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    return blur_dir(frag, vec2<f32>(0.0, 1.0));
}

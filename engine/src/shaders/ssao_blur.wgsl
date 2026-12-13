// 3x3 box blur over the half-resolution SSAO buffer. Uses the shared post
// bind-group layout: binding 0 is the AO texture, binding 1 the sampler.

struct Post {
    params: vec4<f32>,
};

@group(0) @binding(0) var ao_tex: texture_2d<f32>;
@group(0) @binding(1) var ao_samp: sampler;
@group(0) @binding(2) var<uniform> post: Post;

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
    let dims = vec2<f32>(textureDimensions(ao_tex));
    let uv = frag.xy / dims;
    let texel = 1.0 / dims;
    var sum = 0.0;
    for (var y: i32 = -1; y <= 1; y = y + 1) {
        for (var x: i32 = -1; x <= 1; x = x + 1) {
            let offset = vec2<f32>(f32(x), f32(y)) * texel;
            sum += textureSample(ao_tex, ao_samp, uv + offset).r;
        }
    }
    let ao = sum / 9.0;
    return vec4<f32>(ao, ao, ao, 1.0);
}

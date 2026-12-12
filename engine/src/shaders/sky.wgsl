struct Globals {
    view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,
    light_dir: vec4<f32>,
    light_color: vec4<f32>,
    ambient_sky: vec4<f32>,
    ambient_ground: vec4<f32>,
    point_pos: vec4<f32>,
    point_color: vec4<f32>,
    spot_dir: vec4<f32>,
    spot_color: vec4<f32>,
    fog: vec4<f32>,
    post: vec4<f32>,
};
@group(0) @binding(0) var<uniform> g: Globals;
struct VsOut { @builtin(position) clip: vec4<f32>, @location(0) uv: vec2<f32> };
@vertex fn vs_main(@builtin(vertex_index) vi: u32) -> VsOut {
    var pos = array<vec2<f32>, 3>(vec2<f32>(-1.0, -1.0), vec2<f32>(3.0, -1.0), vec2<f32>(-1.0, 3.0));
    var o: VsOut;
    o.clip = vec4<f32>(pos[vi], 0.999, 1.0);
    o.uv = pos[vi] * 0.5 + 0.5;
    return o;
}
@fragment fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let t = clamp(in.uv.y, 0.0, 1.0);
    let horizon = g.ambient_ground.rgb;
    let zenith = g.ambient_sky.rgb;
    // Sky colours are authored display-referred; pre-scale so the HDR
    // tonemap keeps the same apparent contrast as the old LDR target.
    let col = mix(horizon, zenith, pow(t, 0.7)) * 0.75;
    return vec4<f32>(col, 1.0);
}

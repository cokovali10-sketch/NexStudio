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
struct VOut { @builtin(position) clip: vec4<f32>, @location(0) color: vec4<f32> };
@vertex fn vs_main(@location(0) pos: vec3<f32>, @location(1) color: vec4<f32>) -> VOut {
    var o: VOut;
    o.clip = g.view_proj * vec4<f32>(pos, 1.0);
    o.color = color;
    return o;
}
@fragment fn fs_main(in: VOut) -> @location(0) vec4<f32> { return in.color; }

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
@group(1) @binding(0) var<uniform> bones: array<mat4x4<f32>, 64>;
struct VIn {
    @location(0) pos: vec3<f32>,
    @location(1) nrm: vec3<f32>,
    @location(2) color: vec3<f32>,
    @location(3) uv: vec2<f32>,
    @location(4) joints: vec4<u32>,
    @location(5) weights: vec4<f32>,
};
struct VOut { @builtin(position) clip: vec4<f32>, @location(0) nrm: vec3<f32>, @location(1) color: vec3<f32> };
@vertex fn vs_main(in: VIn) -> VOut {
    var skin = mat4x4<f32>(vec4<f32>(0.0), vec4<f32>(0.0), vec4<f32>(0.0), vec4<f32>(0.0));
    var pos = vec4<f32>(in.pos, 1.0);
    var nrm = vec4<f32>(in.nrm, 0.0);
    for (var i = 0u; i < 4u; i++) {
        let w = in.weights[i];
        if (w > 0.0) {
            let m = bones[in.joints[i]];
            skin = skin + m * w;
        }
    }
    var o: VOut;
    let sp = skin * pos;
    o.clip = g.view_proj * sp;
    o.nrm = normalize((skin * nrm).xyz);
    o.color = in.color;
    return o;
}
@fragment fn fs_main(in: VOut) -> @location(0) vec4<f32> {
    let n = normalize(in.nrm);
    let l = normalize(g.light_dir.xyz);
    let d = max(dot(n, l), 0.0);
    let amb = mix(g.ambient_ground.rgb, g.ambient_sky.rgb, n.y * 0.5 + 0.5);
    let lit = in.color * (amb + g.light_color.rgb * d * g.light_color.w);
    return vec4<f32>(lit * max(g.post.x, 0.001), 1.0);
}

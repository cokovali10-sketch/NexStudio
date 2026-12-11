struct Light { light_view_proj: mat4x4<f32> };
@group(0) @binding(0) var<uniform> light: Light;
struct VsIn {
    @location(0) pos: vec3<f32>,
    @location(4) i0: vec4<f32>,
    @location(5) i1: vec4<f32>,
    @location(6) i2: vec4<f32>,
    @location(7) i3: vec4<f32>,
};
@vertex fn vs_main(in: VsIn) -> @builtin(position) vec4<f32> {
    let model = mat4x4<f32>(in.i0, in.i1, in.i2, in.i3);
    let world = model * vec4<f32>(in.pos, 1.0);
    return light.light_view_proj * world;
}

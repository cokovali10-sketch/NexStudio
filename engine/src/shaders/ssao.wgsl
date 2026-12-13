// Screen-space ambient occlusion from depth only.
//
// The pass runs at half resolution: it reconstructs view-space positions from
// the depth buffer, estimates a normal from the depth derivatives, then
// samples a small deterministic hemisphere kernel per pixel. The result is a
// single-channel AO buffer that a separable box blur softens before the
// tonemap composite multiplies it into the HDR colour.

struct SsaoParams {
    inv_proj: mat4x4<f32>,
    proj: mat4x4<f32>,
    // x = full-res width, y = full-res height, z = radius (view units),
    // w = depth bias.
    params: vec4<f32>,
};

@group(0) @binding(0) var depth_tex: texture_depth_2d;
@group(0) @binding(1) var<uniform> ssao: SsaoParams;

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4<f32> {
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    return vec4<f32>(pos[vi], 0.0, 1.0);
}

// Reconstruct the view-space position for a full-resolution depth texel.
fn view_position(full_coord: vec2<i32>) -> vec3<f32> {
    let dims = ssao.params.xy;
    let uv = (vec2<f32>(full_coord) + 0.5) / dims;
    let depth = textureLoad(depth_tex, full_coord, 0);
    let ndc = vec3<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, depth);
    let view = ssao.inv_proj * vec4<f32>(ndc, 1.0);
    return view.xyz / view.w;
}

fn interleaved_gradient_noise(p: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(p, vec2<f32>(0.06711056, 0.00583715))));
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    // This pass renders at half resolution; each output pixel maps to a 2x2
    // block of full-resolution depth texels.
    let full = vec2<i32>(floor(frag.xy * 2.0));
    let dims = vec2<i32>(ssao.params.xy);
    if (full.x < 0 || full.y < 0 || full.x >= dims.x || full.y >= dims.y) {
        return vec4<f32>(1.0);
    }
    let depth = textureLoad(depth_tex, full, 0);
    // Far plane / sky: nothing to occlude.
    if (depth >= 1.0) {
        return vec4<f32>(1.0);
    }

    let pos = view_position(full);
    // Normal from the depth gradient. View space looks down -Z, so flip the
    // derived normal toward the camera.
    var normal = normalize(cross(dpdx(pos), dpdy(pos)));
    if (dot(normal, normalize(-pos)) < 0.0) {
        normal = -normal;
    }

    // Random tangent rotation (interleaved gradient noise) hides banding from
    // the fixed kernel without a noise texture.
    let rnd = interleaved_gradient_noise(frag.xy) * 6.2831853;
    let random_vec = vec3<f32>(cos(rnd), sin(rnd), 0.0);
    let tangent = normalize(random_vec - normal * dot(random_vec, normal));
    let bitangent = cross(normal, tangent);

    // Hemispherical kernel, denser near the origin and scaled up so the
    // samples cover the radius rather than a unit hemisphere.
    var kernel = array<vec3<f32>, 12>(
        vec3<f32>(0.21, 0.11, 0.64),
        vec3<f32>(-0.31, 0.42, 0.53),
        vec3<f32>(0.58, -0.27, 0.44),
        vec3<f32>(-0.62, -0.41, 0.36),
        vec3<f32>(0.12, 0.73, 0.31),
        vec3<f32>(-0.19, -0.71, 0.33),
        vec3<f32>(0.77, 0.35, 0.21),
        vec3<f32>(-0.83, 0.18, 0.19),
        vec3<f32>(0.34, -0.81, 0.24),
        vec3<f32>(0.91, -0.11, 0.12),
        vec3<f32>(-0.46, 0.87, 0.15),
        vec3<f32>(0.05, -0.95, 0.18),
    );

    let radius = ssao.params.z;
    let bias = ssao.params.w;
    var occlusion = 0.0;
    for (var i: u32 = 0u; i < 12u; i = i + 1u) {
        let dir = tangent * kernel[i].x + bitangent * kernel[i].y + normal * kernel[i].z;
        let sample_pos = pos + dir * radius;

        let clip = ssao.proj * vec4<f32>(sample_pos, 1.0);
        if (clip.w <= 0.0) {
            continue;
        }
        let ndc = clip.xyz / clip.w;
        let uv = ndc.xy * 0.5 + 0.5;
        if (uv.x < 0.0 || uv.y < 0.0 || uv.x > 1.0 || uv.y > 1.0) {
            continue;
        }

        let sample_coord = vec2<i32>(uv * vec2<f32>(dims));
        let sample_depth = textureLoad(depth_tex, sample_coord, 0);
        let sample_view = view_position(sample_coord);

        // The neighbour occludes when it sits closer to the camera than the
        // sample point (view-space Z is negative, so a larger Z is closer).
        // The range check rejects distant background silhouettes.
        if (sample_view.z >= sample_pos.z + bias && sample_view.z - pos.z < radius * 2.0) {
            occlusion += 1.0;
        }
    }

    let ao = clamp(1.0 - occlusion / 12.0, 0.0, 1.0);
    return vec4<f32>(ao, ao, ao, 1.0);
}

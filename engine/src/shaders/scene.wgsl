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
@group(0) @binding(0) var<uniform> globals: Globals;

struct Light { light_view_proj: mat4x4<f32> };
@group(1) @binding(0) var<uniform> light: Light;
@group(1) @binding(1) var shadow_map: texture_depth_2d;
@group(1) @binding(2) var shadow_sampler: sampler_comparison;
@group(2) @binding(0) var base_tex: texture_2d<f32>;
@group(2) @binding(1) var base_samp: sampler;
@group(2) @binding(2) var normal_tex: texture_2d<f32>;
@group(2) @binding(3) var normal_samp: sampler;
@group(2) @binding(4) var orm_tex: texture_2d<f32>;
@group(2) @binding(5) var orm_samp: sampler;
@group(2) @binding(6) var emissive_tex: texture_2d<f32>;
@group(2) @binding(7) var emissive_samp: sampler;

struct VsIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec3<f32>,
    @location(3) uv: vec2<f32>,
    // Per-instance attributes (locations 4..12).
    @location(4) i0: vec4<f32>,
    @location(5) i1: vec4<f32>,
    @location(6) i2: vec4<f32>,
    @location(7) i3: vec4<f32>,
    @location(8) icolor: vec4<f32>,
    @location(9) iparams: vec4<f32>,
    @location(10) iemit: vec4<f32>,
    @location(11) iuv: vec4<f32>,
};

struct VsOut {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec3<f32>,
    @location(3) uv: vec2<f32>,
    @location(4) params: vec4<f32>,
    @location(5) emission: vec4<f32>,
    @location(6) shadow_pos: vec4<f32>,
};

@vertex
fn vs_main(in: VsIn) -> VsOut {
    let model = mat4x4<f32>(in.i0, in.i1, in.i2, in.i3);
    var out: VsOut;
    let world = model * vec4<f32>(in.position, 1.0);
    out.clip_position = globals.view_proj * world;
    out.world_pos = world.xyz;
    // Non-uniform scale: use the cofactor-ish approximation via the model's upper 3x3.
    out.normal = normalize((model * vec4<f32>(in.normal, 0.0)).xyz);
    out.color = in.color * in.icolor.rgb;
    out.uv = in.uv * in.iuv.xy + in.iuv.zw;
    if (globals.spot_dir.w > 0.5) { out.uv = fract(out.uv); }
    out.params = in.iparams;
    out.emission = in.iemit;
    out.shadow_pos = light.light_view_proj * world;
    return out;
}

// GGX specular distribution.
fn distribution_ggx(n_dot_h: f32, roughness: f32) -> f32 {
    let a = roughness * roughness;
    let a2 = a * a;
    let d = n_dot_h * n_dot_h * (a2 - 1.0) + 1.0;
    return a2 / max(3.14159265 * d * d, 1e-5);
}

fn geometry_schlick(n_dot_v: f32, roughness: f32) -> f32 {
    let r = roughness + 1.0;
    let k = (r * r) / 8.0;
    return n_dot_v / max(n_dot_v * (1.0 - k) + k, 1e-5);
}

// Cotangent-frame normal mapping (no tangents needed).
// Based on Mikkelsen's screen-space derivative method; keeps the geometric
// normal as the +Z axis so a neutral map (0.5, 0.5, 1) leaves the normal intact.
fn apply_normal_map(n: vec3<f32>, uv: vec2<f32>, pos: vec3<f32>, sampled: vec3<f32>) -> vec3<f32> {
    let q0 = dpdx(pos);
    let q1 = dpdy(pos);
    let st0 = dpdx(uv);
    let st1 = dpdy(uv);

    let q1perp = cross(q1, n);
    let q0perp = cross(n, q0);
    var t = q1perp * st0.x + q0perp * st1.x;
    var b = q1perp * st0.y + q0perp * st1.y;
    let denom = max(dot(t, t), dot(b, b));
    if (!(denom > 1e-12)) {
        return n;
    }
    let invmax = inverseSqrt(denom);
    t = t * invmax;
    b = b * invmax;

    let tbn = mat3x3<f32>(t, b, n);
    var mapped = tbn * (sampled * 2.0 - vec3<f32>(1.0));
    // Never let a normal map flip the surface inside-out.
    if (dot(mapped, mapped) < 1e-12) {
        return n;
    }
    if (dot(mapped, n) < 0.0) {
        mapped = -mapped;
    }
    return normalize(mapped);
}

fn shadow_factor(sp: vec4<f32>, n_dot_l: f32) -> f32 {
    // Project to [0,1] first, then bounds-check.
    let proj = sp.xyz / sp.w;
    if proj.x <= 0.0 || proj.x >= 1.0 || proj.y <= 0.0 || proj.y >= 1.0 || proj.z >= 1.0 {
        return 1.0;
    }
    let bias = max(0.0015 * (1.0 - n_dot_l), 0.0004);
    var sum = 0.0;
    // 1 / shadow-map size (2048, see renderer.rs shadow_size).
    let texel = 1.0 / 2048.0;
    for (var x = -1; x <= 1; x++) {
        for (var y = -1; y <= 1; y++) {
            let uv = proj.xy + vec2<f32>(f32(x), f32(y)) * texel;
            sum += textureSampleCompare(shadow_map, shadow_sampler, uv, proj.z - bias);
        }
    }
    return sum / 9.0;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let n_geo = normalize(in.normal);
    let nmap = textureSample(normal_tex, normal_samp, in.uv).rgb;
    let n = apply_normal_map(n_geo, in.uv, in.world_pos, nmap);
    let l = normalize(globals.light_dir.xyz);
    let view_dir = normalize(globals.camera_pos.xyz - in.world_pos);
    let half_vec = normalize(l + view_dir);

    let n_dot_l = max(dot(n, l), 0.0);
    let n_dot_v = max(dot(n, view_dir), 1e-4);
    let n_dot_h = max(dot(n, half_vec), 0.0);
    let v_dot_h = max(dot(view_dir, half_vec), 0.0);

    let tex = textureSample(base_tex, base_samp, in.uv).rgb;
    let albedo = in.color * tex;
    let orm = textureSample(orm_tex, orm_samp, in.uv).rgb;
    let ao = clamp(in.params.w, 0.0, 1.0) * orm.r;
    let roughness = clamp(in.params.y * orm.g, 0.045, 1.0);
    let metallic = clamp(in.params.x * orm.b, 0.0, 1.0);

    let f0 = mix(vec3<f32>(0.04), albedo, metallic);
    let fresnel = f0 + (vec3<f32>(1.0) - f0) * pow(1.0 - v_dot_h, 5.0);
    let d = distribution_ggx(n_dot_h, roughness);
    let g = geometry_schlick(n_dot_v, roughness) * geometry_schlick(n_dot_l, roughness);
    let specular = (d * g * fresnel) / max(4.0 * n_dot_v * n_dot_l, 1e-4);

    let light = globals.light_color.rgb * globals.light_color.w;
    let hemi = mix(globals.ambient_ground.rgb, globals.ambient_sky.rgb, n.y * 0.5 + 0.5);

    let kd = (vec3<f32>(1.0) - fresnel) * (1.0 - metallic);
    let shadow = shadow_factor(in.shadow_pos, n_dot_l);
    let direct = (kd * albedo / 3.14159265 + specular) * light * n_dot_l * shadow;
    // Point light.
    let pv = globals.point_pos.xyz - in.world_pos;
    let pd = length(pv);
    let pl = pv / max(pd, 1e-4);
    let pn = max(dot(n, pl), 0.0);
    let patt = globals.point_color.w / (1.0 + pd * pd * 0.1);
    let pdirect = (kd * albedo / 3.14159265 + specular) * globals.point_color.rgb * pn * patt;
    // Spot light (shares point_pos as position).
    let sv = normalize(globals.spot_dir.xyz);
    let spv = globals.point_pos.xyz - in.world_pos;
    let spd = length(spv);
    let spl = spv / max(spd, 1e-4);
    let cone = max(dot(-spl, sv), 0.0);
    let spotf = smoothstep(0.85, 0.95, cone);
    let sn = max(dot(n, spl), 0.0);
    let satt = globals.spot_color.w / (1.0 + spd * spd * 0.1);
    let sdirect = (kd * albedo / 3.14159265 + specular) * globals.spot_color.rgb * sn * spotf * satt;
    let ambient = albedo * hemi * (1.0 - metallic * 0.6) * ao;
    let rim = pow(1.0 - n_dot_v, 3.0) * 0.10 * hemi;
    let emit = in.emission.rgb + textureSample(emissive_tex, emissive_samp, in.uv).rgb;
    // Cheap IBL specular: reflect view, sample sky/ground gradient.
    let refl = reflect(-view_dir, n);
    let env = mix(globals.ambient_ground.rgb, globals.ambient_sky.rgb, refl.y * 0.5 + 0.5);
    let spec_ibl = env * fresnel * (1.0 - roughness * 0.85);

    var color = direct + pdirect + sdirect + ambient + rim + emit + spec_ibl;

    // Atmospheric distance fog toward the sky colour.
    let dist = length(globals.camera_pos.xyz - in.world_pos);
    let fog_factor = 1.0 - exp(-dist * globals.fog.w);
    color = mix(color, globals.fog.rgb, clamp(fog_factor, 0.0, 0.85));

    // Exposure is a radiance multiplier applied before the tonemapper.
    color *= max(globals.post.x, 0.001);

    // ACES filmic tone mapping.
    let aces_a = 2.51; let aces_b = 0.03; let aces_c = 2.43; let aces_d = 0.59; let aces_e = 0.14;
    color = clamp((color * (aces_a * color + aces_b)) / (color * (aces_c * color + aces_d) + aces_e), vec3<f32>(0.0), vec3<f32>(1.0));

    // Gamma correction only for linear (non-sRGB) targets. When the swapchain
    // is an sRGB format the hardware already encodes, so encoding twice would
    // wash the image out.
    if (globals.camera_pos.w > 0.5) {
        color = pow(color, vec3<f32>(1.0 / 2.2));
    }

    // Debug views: 1=albedo, 2=normal, 3=roughness, 4=metallic, 5=emission.
    let dbg = globals.point_pos.w;
    if (dbg > 0.5) {
        if (dbg < 1.5) { return vec4<f32>(albedo, 1.0); }
        if (dbg < 2.5) { return vec4<f32>(n * 0.5 + 0.5, 1.0); }
        if (dbg < 3.5) { return vec4<f32>(vec3<f32>(roughness), 1.0); }
        if (dbg < 4.5) { return vec4<f32>(vec3<f32>(metallic), 1.0); }
        return vec4<f32>(emit, 1.0);
    }

    return vec4<f32>(color, 1.0);
}
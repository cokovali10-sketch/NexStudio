// Frustum culling: test AABBs against 6 half-spaces.
//
// `planes`  : 6 * 4 floats (x,y,z,d), where a point p is inside when
//              dot(plane.xyz, p) + plane.w >= 0.
// `boxes`   : n * 6 floats (min xyz, max xyz).
// `out`     : n bytes, 1 = visible, 0 = culled.
extern "C" int nex_cull_aabbs(
    const float* planes,
    int plane_count,
    const float* boxes,
    int box_count,
    unsigned char* out) {
    if (!planes || !boxes || !out || plane_count <= 0 || box_count <= 0) {
        return 0;
    }
    int visible = 0;
    for (int i = 0; i < box_count; ++i) {
        const float* b = boxes + i * 6;
        unsigned char ok = 1;
        for (int p = 0; p < plane_count; ++p) {
            const float* pl = planes + p * 4;
            // p-vertex of the box for this plane
            float px = pl[0] >= 0.0f ? b[3] : b[0];
            float py = pl[1] >= 0.0f ? b[4] : b[1];
            float pz = pl[2] >= 0.0f ? b[5] : b[2];
            float dist = pl[0] * px + pl[1] * py + pl[2] * pz + pl[3];
            if (dist < 0.0f) { ok = 0; break; }
        }
        out[i] = ok;
        if (ok) ++visible;
    }
    return visible;
}

extern "C" void nex_transform_points(
    const float* in_xyz,
    int count,
    const float* m4x4,
    float* out_xyz) {
    if (!in_xyz || !m4x4 || !out_xyz || count <= 0) return;
    for (int i = 0; i < count; ++i) {
        float x = in_xyz[i * 3 + 0];
        float y = in_xyz[i * 3 + 1];
        float z = in_xyz[i * 3 + 2];
        out_xyz[i * 3 + 0] = m4x4[0] * x + m4x4[4] * y + m4x4[8] * z + m4x4[12];
        out_xyz[i * 3 + 1] = m4x4[1] * x + m4x4[5] * y + m4x4[9] * z + m4x4[13];
        out_xyz[i * 3 + 2] = m4x4[2] * x + m4x4[6] * y + m4x4[10] * z + m4x4[14];
    }
}

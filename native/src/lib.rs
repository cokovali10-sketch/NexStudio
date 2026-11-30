//! Native C++ hot paths used by the engine. When a C++ compiler is unavailable,
//! the crate falls back to a pure-Rust implementation behind the `no_native`
//! cfg (emitted by `build.rs`), so the rest of the workspace still builds.

#[cfg(all(target_os = "windows", has_native))]
unsafe extern "C" {
    fn nex_cull_aabbs(
        planes: *const f32,
        plane_count: i32,
        boxes: *const f32,
        box_count: i32,
        out: *mut u8,
    ) -> i32;
    fn nex_transform_points(in_xyz: *const f32, count: i32, m4x4: *const f32, out_xyz: *mut f32);
}

#[cfg(not(has_native))]
unsafe extern "C" {
    // Rust fallback prototypes are provided by the cfg-gated free functions below.
}

/// A 3D axis-aligned bounding box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    pub min: [f32; 3],
    pub max: [f32; 3],
}

impl Aabb {
    pub fn new(min: [f32; 3], max: [f32; 3]) -> Self {
        Self { min, max }
    }

    /// Expand to include another box.
    pub fn merge(&mut self, other: &Self) {
        for i in 0..3 {
            self.min[i] = self.min[i].min(other.min[i]);
            self.max[i] = self.max[i].max(other.max[i]);
        }
    }
}

/// Cull a batch of AABBs against 6 frustum planes. Returns the number of visible
/// boxes and fills `visible` with `true`/`false` per input.
#[cfg(has_native)]
pub fn cull_aabbs(planes: &[[f32; 4]; 6], boxes: &[Aabb], visible: &mut [bool]) -> i32 {
    if boxes.len() != visible.len() {
        return 0;
    }
    let mut flat = vec![0.0f32; boxes.len() * 6];
    for (i, b) in boxes.iter().enumerate() {
        flat[i * 6..i * 6 + 3].copy_from_slice(&b.min);
        flat[i * 6 + 3..i * 6 + 6].copy_from_slice(&b.max);
    }
    let mut out = vec![0u8; boxes.len()];
    let n = unsafe {
        nex_cull_aabbs(
            planes.as_ptr() as *const f32,
            6,
            flat.as_ptr(),
            boxes.len() as i32,
            out.as_mut_ptr(),
        )
    };
    for (v, &u) in visible.iter_mut().zip(out.iter()) {
        *v = u != 0;
    }
    n
}

/// Pure-Rust fallback used when no C++ compiler is available.
#[cfg(not(has_native))]
pub fn cull_aabbs(planes: &[[f32; 4]; 6], boxes: &[Aabb], visible: &mut [bool]) -> i32 {
    if boxes.len() != visible.len() {
        return 0;
    }
    let mut n = 0;
    for (i, b) in boxes.iter().enumerate() {
        let mut ok = true;
        for pl in planes {
            let px = if pl[0] >= 0.0 { b.max[0] } else { b.min[0] };
            let py = if pl[1] >= 0.0 { b.max[1] } else { b.min[1] };
            let pz = if pl[2] >= 0.0 { b.max[2] } else { b.min[2] };
            let dist = pl[0] * px + pl[1] * py + pl[2] * pz + pl[3];
            if dist < 0.0 {
                ok = false;
                break;
            }
        }
        visible[i] = ok;
        if ok {
            n += 1;
        }
    }
    n
}

/// Batch-transform points by a column-major 4x4 matrix (x,y,z only).
#[cfg(has_native)]
pub fn transform_points(in_xyz: &[[f32; 3]], m: &[[f32; 4]; 4], out_xyz: &mut [[f32; 3]]) {
    if in_xyz.len() != out_xyz.len() {
        return;
    }
    let mut flat_in = vec![0.0f32; in_xyz.len() * 3];
    let mut flat_out = vec![0.0f32; out_xyz.len() * 3];
    for (i, p) in in_xyz.iter().enumerate() {
        flat_in[i * 3..i * 3 + 3].copy_from_slice(p);
    }
    unsafe {
        nex_transform_points(
            flat_in.as_ptr(),
            in_xyz.len() as i32,
            m.as_ptr() as *const f32,
            flat_out.as_mut_ptr(),
        );
    }
    for (i, p) in out_xyz.iter_mut().enumerate() {
        p.copy_from_slice(&flat_out[i * 3..i * 3 + 3]);
    }
}

#[cfg(not(has_native))]
pub fn transform_points(in_xyz: &[[f32; 3]], m: &[[f32; 4]; 4], out_xyz: &mut [[f32; 3]]) {
    if in_xyz.len() != out_xyz.len() {
        return;
    }
    for (i, p) in in_xyz.iter().enumerate() {
        let x = p[0];
        let y = p[1];
        let z = p[2];
        out_xyz[i][0] = m[0][0] * x + m[1][0] * y + m[2][0] * z + m[3][0];
        out_xyz[i][1] = m[0][1] * x + m[1][1] * y + m[2][1] * z + m[3][1];
        out_xyz[i][2] = m[0][2] * x + m[1][2] * y + m[2][2] * z + m[3][2];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cull_keeps_inside_box() {
        // Identity-ish frustum: planes ±1.
        let planes: [[f32; 4]; 6] = [
            [1.0, 0.0, 0.0, 1.0],
            [-1.0, 0.0, 0.0, 1.0],
            [0.0, 1.0, 0.0, 1.0],
            [0.0, -1.0, 0.0, 1.0],
            [0.0, 0.0, 1.0, 1.0],
            [0.0, 0.0, -1.0, 1.0],
        ];
        let boxes = [
            Aabb::new([-0.5; 3], [0.5; 3]),
            Aabb::new([2.0, 0.0, 0.0], [3.0, 1.0, 1.0]),
        ];
        let mut vis = [false; 2];
        let n = cull_aabbs(&planes, &boxes, &mut vis);
        assert_eq!(n, 1);
        assert!(vis[0]);
        assert!(!vis[1]);
    }

    #[test]
    fn transform_points_matches_scalar() {
        // Column-major matrix: scale 2, translate (1,2,3).
        let m = [
            [2.0, 0.0, 0.0, 0.0],
            [0.0, 2.0, 0.0, 0.0],
            [0.0, 0.0, 2.0, 0.0],
            [1.0, 2.0, 3.0, 1.0],
        ];
        let src = [[0.0f32, 0.0, 0.0], [1.0, 1.0, 1.0]];
        let mut dst = [[0.0f32; 3]; 2];
        transform_points(&src, &m, &mut dst);
        assert_eq!(dst[0], [1.0, 2.0, 3.0]);
        assert_eq!(dst[1], [3.0, 4.0, 5.0]);
    }
}

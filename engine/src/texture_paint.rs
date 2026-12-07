//! Texture paint: per-vertex color painting stored on a `PaintableMesh`.
//!
//! The editor can paint a tint color onto the selected mesh's vertices; the
//! result is blended over the base albedo in the renderer. Vertex colors are
//! the simplest texture paint that works without UV baking, and they export
//! through glTF color attributes.

use crate::math::Vec3;
use crate::mesh::MeshData;

/// A vertex color layer: one RGBA color per base vertex.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColorLayer {
    pub colors: Vec<[f32; 4]>,
}

impl ColorLayer {
    pub fn new(vertex_count: usize) -> Self {
        Self {
            colors: vec![[1.0, 1.0, 1.0, 1.0]; vertex_count],
        }
    }
}

/// A mesh + paint layer, ready to render with vertex-colored albedo.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PaintableMesh {
    pub mesh: MeshData,
    pub paint: ColorLayer,
}

impl PaintableMesh {
    pub fn from_mesh(data: MeshData) -> Self {
        Self {
            mesh: data,
            paint: ColorLayer::new(0),
        }
    }

    /// Ensure the paint layer matches the mesh vertex count.
    pub fn sync(&mut self) {
        if self.paint.colors.len() != self.mesh.vertices.len() {
            self.paint = ColorLayer::new(self.mesh.vertices.len());
        }
    }
}

/// Brush falloff (smoothstep).
fn falloff(dist: f32, radius: f32) -> f32 {
    if radius <= 0.0 {
        return 0.0;
    }
    let t = (dist / radius).clamp(0.0, 1.0);
    1.0 - t * t * (3.0 - 2.0 * t)
}

/// Paint mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaintMode {
    /// Paint color onto vertices.
    Color,
    /// Erase paint back to white.
    Erase,
}

impl PaintMode {
    pub fn label(&self) -> &'static str {
        match self {
            PaintMode::Color => "Color",
            PaintMode::Erase => "Erase",
        }
    }
}

/// Apply a paint brush: modify colors of vertices within `radius` of `center`.
pub fn paint(
    mesh: &mut PaintableMesh,
    mode: PaintMode,
    center: Vec3,
    radius: f32,
    strength: f32,
    color: [f32; 4],
) -> usize {
    mesh.sync();
    let vertices = &mesh.mesh.vertices;
    let paint = &mut mesh.paint.colors;
    let mut affected = 0;
    for (i, v) in vertices.iter().enumerate() {
        let p = Vec3::from_array(v.position);
        let w = falloff(p.distance(center), radius);
        if w <= 0.0 {
            continue;
        }
        affected += 1;
        let t = (strength * w).clamp(0.0, 1.0);
        let mut c = paint[i];
        match mode {
            PaintMode::Color => {
                for ch in 0..3 {
                    c[ch] = c[ch] + (color[ch] - c[ch]) * t;
                }
                c[3] = c[3] + (color[3] - c[3]) * t;
            }
            PaintMode::Erase => {
                let inv = 1.0 - t;
                for ch in 0..3 {
                    c[ch] *= inv;
                    c[ch] += color[ch] * t;
                }
                c[3] *= inv;
                c[3] += color[3] * t;
            }
        }
        c[3] = c[3].clamp(0.0, 1.0);
        paint[i] = c;
    }
    affected
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh;

    #[test]
    fn paint_colors_near_center() {
        let mut m = PaintableMesh::from_mesh(mesh::plane(1.0, [1.0; 3]));
        m.sync();
        let before = m.paint.colors[0];
        let n = paint(
            &mut m,
            PaintMode::Color,
            Vec3::ZERO,
            10.0,
            1.0,
            [1.0, 0.0, 0.0, 1.0],
        );
        assert!(n > 0);
        assert_ne!(m.paint.colors[0], before);
    }

    #[test]
    fn erase_restores_white() {
        let mut m = PaintableMesh::from_mesh(mesh::plane(1.0, [1.0; 3]));
        paint(
            &mut m,
            PaintMode::Color,
            Vec3::ZERO,
            10.0,
            1.0,
            [1.0, 0.0, 0.0, 1.0],
        );
        let red = m.paint.colors[0];
        assert!(red[0] > 0.9);
        paint(
            &mut m,
            PaintMode::Erase,
            Vec3::ZERO,
            10.0,
            1.0,
            [1.0, 1.0, 1.0, 1.0],
        );
        assert!((m.paint.colors[0][0] - 1.0).abs() < 1e-4);
    }

    #[test]
    fn radius_limits_paint() {
        let mut m = PaintableMesh::from_mesh(mesh::plane(1.0, [1.0; 3]));
        m.sync();
        let before = m.paint.colors.clone();
        let n = paint(
            &mut m,
            PaintMode::Color,
            Vec3::new(100.0, 100.0, 100.0),
            1.0,
            1.0,
            [1.0, 0.0, 0.0, 1.0],
        );
        assert_eq!(n, 0);
        assert_eq!(m.paint.colors, before);
    }

    #[test]
    fn strength_blends() {
        let mut m = PaintableMesh::from_mesh(mesh::plane(1.0, [1.0; 3]));
        paint(
            &mut m,
            PaintMode::Color,
            Vec3::ZERO,
            10.0,
            0.0,
            [1.0, 0.0, 0.0, 1.0],
        );
        assert_eq!(m.paint.colors[0], [1.0, 1.0, 1.0, 1.0]);
    }
}

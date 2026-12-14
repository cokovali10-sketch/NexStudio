//! Texture paint: layered per-vertex color painting stored on a
//! `PaintableMesh`.
//!
//! The editor paints a tint color onto the selected mesh's vertices; the
//! composite of all layers is multiplied into the base albedo and rendered
//! (and exported through glTF `COLOR_0`). Vertex colors are the simplest
//! texture paint that works without UV baking.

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

/// A mesh plus a stack of paint layers, ready to render with vertex-colored
/// albedo. The bottom layer starts white; painting writes to `active`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PaintableMesh {
    pub mesh: MeshData,
    pub layers: Vec<ColorLayer>,
    pub active: usize,
}

impl PaintableMesh {
    pub fn from_mesh(data: MeshData) -> Self {
        let layers = vec![ColorLayer::new(data.vertices.len())];
        Self {
            mesh: data,
            layers,
            active: 0,
        }
    }

    /// Ensure there is at least one layer and every layer matches the mesh
    /// vertex count.
    pub fn sync(&mut self) {
        if self.layers.is_empty() {
            self.layers.push(ColorLayer::new(self.mesh.vertices.len()));
        }
        for layer in &mut self.layers {
            if layer.colors.len() != self.mesh.vertices.len() {
                *layer = ColorLayer::new(self.mesh.vertices.len());
            }
        }
        self.active = self.active.min(self.layers.len() - 1);
    }

    /// The active layer's colors (creating/syncing as needed).
    pub fn active_colors(&mut self) -> &mut Vec<[f32; 4]> {
        self.sync();
        &mut self.layers[self.active].colors
    }

    /// Add a transparent paint layer on top and make it active.
    pub fn add_layer(&mut self) -> usize {
        self.sync();
        let mut layer = ColorLayer::new(self.mesh.vertices.len());
        // A fresh layer is fully transparent so lower layers show through.
        for c in &mut layer.colors {
            c[3] = 0.0;
        }
        self.layers.push(layer);
        self.active = self.layers.len() - 1;
        self.active
    }

    /// Remove a layer (never the last one) and clamp the active index.
    pub fn remove_layer(&mut self, index: usize) -> bool {
        if self.layers.len() <= 1 || index >= self.layers.len() {
            return false;
        }
        self.layers.remove(index);
        self.active = self.active.min(self.layers.len() - 1);
        true
    }

    /// Composite the layer stack bottom-to-top with alpha-over. The result is
    /// one RGBA color per vertex (opaque for rendered geometry).
    pub fn composite(&self) -> ColorLayer {
        let count = self.mesh.vertices.len();
        let mut out = ColorLayer::new(count);
        for layer in &self.layers {
            if layer.colors.len() != count {
                continue;
            }
            for (dst, src) in out.colors.iter_mut().zip(&layer.colors) {
                let a = src[3].clamp(0.0, 1.0);
                for ch in 0..3 {
                    dst[ch] = dst[ch] * (1.0 - a) + src[ch] * a;
                }
                dst[3] = 1.0;
            }
        }
        out
    }

    /// Mesh with the composite paint multiplied into each vertex color, ready
    /// for the GPU (and glTF `COLOR_0` export).
    pub fn colored_mesh(&self) -> MeshData {
        let mut data = self.mesh.clone();
        let paint = self.composite();
        for (v, c) in data.vertices.iter_mut().zip(&paint.colors) {
            for ch in 0..3 {
                v.color[ch] = (v.color[ch] * c[ch]).clamp(0.0, 1.0);
            }
        }
        data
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

/// Apply a paint brush to the active layer: modify colors of vertices within
/// `radius` of `center`.
pub fn paint(
    mesh: &mut PaintableMesh,
    mode: PaintMode,
    center: Vec3,
    radius: f32,
    strength: f32,
    color: [f32; 4],
) -> usize {
    mesh.sync();
    let vertices = mesh.mesh.vertices.clone();
    let active = mesh.active;
    let paint = &mut mesh.layers[active].colors;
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

    fn plane() -> PaintableMesh {
        let mut m = PaintableMesh::from_mesh(mesh::plane(1.0, [1.0; 3]));
        m.sync();
        m
    }

    #[test]
    fn paint_colors_near_center() {
        let mut m = plane();
        let before = m.layers[0].colors[0];
        let n = paint(
            &mut m,
            PaintMode::Color,
            Vec3::ZERO,
            20.0,
            1.0,
            [1.0, 0.0, 0.0, 1.0],
        );
        assert!(n > 0);
        assert_ne!(m.layers[0].colors[0], before);
        assert!(m.layers[0].colors[0][0] > 0.9);
        assert!(m.layers[0].colors[0][1] < 0.1);
    }

    #[test]
    fn paint_ignores_far_vertices_and_erase_restores() {
        let mut m = plane();
        let n = paint(
            &mut m,
            PaintMode::Color,
            Vec3::new(50.0, 0.0, 0.0),
            0.5,
            1.0,
            [1.0, 0.0, 0.0, 1.0],
        );
        assert_eq!(n, 0);
        let red = [1.0, 0.0, 0.0, 1.0];
        paint(&mut m, PaintMode::Color, Vec3::ZERO, 20.0, 1.0, red);
        paint(
            &mut m,
            PaintMode::Erase,
            Vec3::ZERO,
            20.0,
            1.0,
            [1.0, 1.0, 1.0, 1.0],
        );
        for c in &m.layers[0].colors {
            assert!((c[0] - 1.0).abs() < 0.01);
            assert!((c[1] - 1.0).abs() < 0.01);
        }
    }

    #[test]
    fn strength_scales_brush_weight() {
        let mut weak = plane();
        let mut strong = plane();
        paint(
            &mut weak,
            PaintMode::Color,
            Vec3::ZERO,
            20.0,
            0.25,
            [0.0, 0.0, 0.0, 1.0],
        );
        paint(
            &mut strong,
            PaintMode::Color,
            Vec3::ZERO,
            20.0,
            1.0,
            [0.0, 0.0, 0.0, 1.0],
        );
        assert!(strong.layers[0].colors[0][0] < weak.layers[0].colors[0][0]);
    }

    #[test]
    fn layers_composite_and_remove() {
        let mut m = plane();
        let top = m.add_layer();
        assert_eq!(top, 1);
        assert_eq!(m.layers.len(), 2);
        // New layer is transparent: composite stays white.
        assert!((m.composite().colors[0][0] - 1.0).abs() < 1e-6);
        m.active = 1;
        paint(
            &mut m,
            PaintMode::Color,
            Vec3::ZERO,
            20.0,
            1.0,
            [0.0, 0.0, 1.0, 1.0],
        );
        let c = m.composite().colors[0];
        assert!(c[2] > 0.9 && c[0] < 0.1, "top layer wins: {c:?}");
        let colored = m.colored_mesh();
        assert!(colored.vertices[0].color[2] > 0.9);
        assert!(m.remove_layer(1));
        assert_eq!(m.layers.len(), 1);
        assert!(!m.remove_layer(0), "last layer cannot be removed");
        assert!(!m.remove_layer(99));
    }
}

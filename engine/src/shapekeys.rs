//! Shape keys (morph targets) over an `EditableMesh`.
//!
//! Each `ShapeKey` stores a per-vertex position delta. `ShapeKeySet::blend`
//! sums the weighted deltas onto the base mesh, so a single mesh can be morphed
//! between expressions/shapes without destructive edits.

use crate::editable::EditableMesh;
use crate::math::Vec3;

/// A named morph target: one position delta per base vertex.
#[derive(Clone, Debug, PartialEq)]
pub struct ShapeKey {
    pub name: String,
    pub deltas: Vec<Vec3>,
}

impl ShapeKey {
    pub fn zero(name: impl Into<String>, vertex_count: usize) -> Self {
        Self {
            name: name.into(),
            deltas: vec![Vec3::ZERO; vertex_count],
        }
    }
}

/// An ordered set of shape keys with live blend weights.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShapeKeySet {
    pub keys: Vec<ShapeKey>,
    pub weights: Vec<f32>,
}

impl ShapeKeySet {
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a zeroed key sized to `base`.
    pub fn add_key(&mut self, name: impl Into<String>, base: &EditableMesh) -> usize {
        let idx = self.keys.len();
        self.keys.push(ShapeKey::zero(name, base.vertices.len()));
        self.weights.push(0.0);
        idx
    }

    /// Set a single vertex delta on a key.
    pub fn set_delta(&mut self, key: usize, vertex: usize, delta: Vec3) {
        if let Some(d) = self
            .keys
            .get_mut(key)
            .and_then(|k| k.deltas.get_mut(vertex))
        {
            *d = delta;
        }
    }

    /// Set the blend weight (0..1) of a key.
    pub fn set_weight(&mut self, key: usize, w: f32) {
        if let Some(slot) = self.weights.get_mut(key) {
            *slot = w.clamp(0.0, 1.0);
        }
    }

    /// Blend all weighted deltas onto `base`, returning a new mesh.
    pub fn blend(&self, base: &EditableMesh) -> EditableMesh {
        let mut out = base.clone();
        for (k, key) in self.keys.iter().enumerate() {
            let w = self.weights.get(k).copied().unwrap_or(0.0);
            if w.abs() < 1e-6 {
                continue;
            }
            for (i, v) in out.vertices.iter_mut().enumerate() {
                if let Some(d) = key.deltas.get(i) {
                    let p = Vec3::from_array(v.position) + *d * w;
                    v.position = p.to_array();
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editable::EditableMesh;

    fn cube() -> EditableMesh {
        EditableMesh::cube()
    }

    #[test]
    fn zero_weight_is_identity() {
        let base = cube();
        let mut set = ShapeKeySet::new();
        set.add_key("smile", &base);
        set.set_delta(0, 0, Vec3::new(1.0, 0.0, 0.0));
        let out = set.blend(&base);
        assert_eq!(out, base);
    }

    #[test]
    fn full_weight_applies_delta() {
        let base = cube();
        let before = base.vertices[0].position;
        let mut set = ShapeKeySet::new();
        set.add_key("smile", &base);
        set.set_delta(0, 0, Vec3::new(1.0, 0.0, 0.0));
        set.set_weight(0, 1.0);
        let out = set.blend(&base);
        let p = Vec3::from_array(out.vertices[0].position);
        let b = Vec3::from_array(before);
        assert!((p.x - (b.x + 1.0)).abs() < 1e-5);
    }

    #[test]
    fn half_weight_blends_half() {
        let base = cube();
        let before = base.vertices[0].position;
        let mut set = ShapeKeySet::new();
        set.add_key("k", &base);
        set.set_delta(0, 0, Vec3::new(2.0, 0.0, 0.0));
        set.set_weight(0, 0.5);
        let out = set.blend(&base);
        let p = Vec3::from_array(out.vertices[0].position);
        let b = Vec3::from_array(before);
        assert!((p.x - (b.x + 1.0)).abs() < 1e-5);
    }

    #[test]
    fn multiple_keys_sum() {
        let base = cube();
        let mut set = ShapeKeySet::new();
        set.add_key("a", &base);
        set.add_key("b", &base);
        set.set_delta(0, 0, Vec3::new(1.0, 0.0, 0.0));
        set.set_delta(1, 0, Vec3::new(0.0, 1.0, 0.0));
        set.set_weight(0, 1.0);
        set.set_weight(1, 1.0);
        let out = set.blend(&base);
        let p = Vec3::from_array(out.vertices[0].position);
        let b = Vec3::from_array(base.vertices[0].position);
        assert!((p.x - (b.x + 1.0)).abs() < 1e-5);
        assert!((p.y - (b.y + 1.0)).abs() < 1e-5);
    }
}

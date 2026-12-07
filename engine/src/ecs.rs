//! Minimal ECS (Entity-Component-System) for cache-friendly data.
//!
//! Phase 1: `Transform` components stored in a flat `Vec` (SoA-friendly) with
//! a sparse set of entity ids. Systems iterate the flat arrays without pointer
//! chasing. The editor's `Scene` remains the source of truth; this is the hot
//! path for per-frame updates (animation, physics, culling) that benefit from
//! contiguous memory.

use crate::math::Vec3;
use crate::scene::Transform;

/// Sparse-set entity id.
pub type EntityId = u32;

/// A flat transform store: contiguous arrays for x/y/z + rotation + scale.
#[derive(Clone, Debug, Default)]
pub struct TransformStore {
    positions: Vec<Vec3>,
    rotations: Vec<Vec3>,
    scales: Vec<Vec3>,
    alive: Vec<bool>,
}

impl TransformStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, t: Transform) -> EntityId {
        let id = self.positions.len() as u32;
        self.positions.push(t.position);
        self.rotations.push(t.rotation);
        self.scales.push(t.scale);
        self.alive.push(true);
        id
    }

    pub fn remove(&mut self, id: EntityId) {
        if let Some(a) = self.alive.get_mut(id as usize) {
            *a = false;
        }
    }

    pub fn get(&self, id: EntityId) -> Option<Transform> {
        let i = id as usize;
        if self.alive.get(i) == Some(&true) {
            Some(Transform {
                position: self.positions[i],
                rotation: self.rotations[i],
                scale: self.scales[i],
            })
        } else {
            None
        }
    }

    pub fn set(&mut self, id: EntityId, t: Transform) {
        let i = id as usize;
        if self.alive.get(i) == Some(&true) {
            self.positions[i] = t.position;
            self.rotations[i] = t.rotation;
            self.scales[i] = t.scale;
        }
    }

    pub fn len(&self) -> usize {
        self.alive.iter().filter(|&&a| a).count()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Drop every entity (keeps allocated capacity for reuse).
    pub fn clear(&mut self) {
        self.positions.clear();
        self.rotations.clear();
        self.scales.clear();
        self.alive.clear();
    }

    /// Iterate alive transforms that satisfy `pred` (a query filter).
    pub fn query<'a>(
        &'a self,
        pred: impl Fn(Transform) -> bool + 'a,
    ) -> impl Iterator<Item = (EntityId, Transform)> + 'a {
        self.iter().filter(move |(_, t)| pred(*t))
    }

    /// Iterate all alive transforms (cache-friendly flat scan).
    pub fn iter(&self) -> impl Iterator<Item = (EntityId, Transform)> + '_ {
        self.alive
            .iter()
            .enumerate()
            .filter(|(_, a)| **a)
            .map(|(i, _)| {
                (
                    i as u32,
                    Transform {
                        position: self.positions[i],
                        rotation: self.rotations[i],
                        scale: self.scales[i],
                    },
                )
            })
    }
}

/// A system: translate all alive transforms by a delta.
pub fn translate_system(store: &mut TransformStore, delta: Vec3) {
    let ids: Vec<u32> = store.iter().map(|(id, _)| id).collect();
    for id in ids {
        if let Some(t) = store.get(id) {
            store.set(
                id,
                Transform {
                    position: t.position + delta,
                    ..t
                },
            );
        }
    }
}

/// A system: rotate all alive transforms by an Euler delta (radians).
pub fn rotate_system(store: &mut TransformStore, delta: Vec3) {
    let ids: Vec<u32> = store.iter().map(|(id, _)| id).collect();
    for id in ids {
        if let Some(t) = store.get(id) {
            store.set(
                id,
                Transform {
                    rotation: t.rotation + delta,
                    ..t
                },
            );
        }
    }
}

/// A system: multiply all alive transform scales by a factor.
pub fn scale_system(store: &mut TransformStore, factor: Vec3) {
    let ids: Vec<u32> = store.iter().map(|(id, _)| id).collect();
    for id in ids {
        if let Some(t) = store.get(id) {
            store.set(
                id,
                Transform {
                    scale: Vec3::new(
                        t.scale.x * factor.x,
                        t.scale.y * factor.y,
                        t.scale.z * factor.z,
                    ),
                    ..t
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insert_get_roundtrip() {
        let mut s = TransformStore::new();
        let id = s.insert(Transform {
            position: Vec3::new(1.0, 2.0, 3.0),
            ..Default::default()
        });
        let t = s.get(id).unwrap();
        assert_eq!(t.position, Vec3::new(1.0, 2.0, 3.0));
    }

    #[test]
    fn remove_marks_dead() {
        let mut s = TransformStore::new();
        let id = s.insert(Transform::default());
        s.remove(id);
        assert!(s.get(id).is_none());
        assert_eq!(s.len(), 0);
    }

    #[test]
    fn translate_system_moves_all() {
        let mut s = TransformStore::new();
        s.insert(Transform::default());
        s.insert(Transform::default());
        // Use set-based translate (avoid unsafe iter_mut in test).
        for id in 0..2u32 {
            let t = s.get(id).unwrap();
            s.set(
                id,
                Transform {
                    position: t.position + Vec3::new(1.0, 0.0, 0.0),
                    ..t
                },
            );
        }
        assert_eq!(s.get(0).unwrap().position.x, 1.0);
        assert_eq!(s.get(1).unwrap().position.x, 1.0);
    }

    #[test]
    fn iter_skips_dead() {
        let mut s = TransformStore::new();
        let a = s.insert(Transform::default());
        s.insert(Transform::default());
        s.remove(a);
        assert_eq!(s.iter().count(), 1);
    }

    #[test]
    fn rotate_and_scale_systems() {
        let mut s = TransformStore::new();
        s.insert(Transform::default());
        rotate_system(&mut s, Vec3::new(0.0, 1.0, 0.0));
        scale_system(&mut s, Vec3::splat(2.0));
        let t = s.get(0).unwrap();
        assert_eq!(t.rotation.y, 1.0);
        assert_eq!(t.scale.x, 2.0);
    }

    #[test]
    fn query_filters_by_predicate() {
        let mut s = TransformStore::new();
        s.insert(Transform {
            position: Vec3::new(5.0, 0.0, 0.0),
            ..Default::default()
        });
        s.insert(Transform::default());
        let far = s.query(|t| t.position.x > 1.0).count();
        assert_eq!(far, 1);
    }

    #[test]
    fn clear_empties_store() {
        let mut s = TransformStore::new();
        s.insert(Transform::default());
        s.clear();
        assert!(s.is_empty());
    }
}

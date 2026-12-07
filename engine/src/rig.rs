//! Rigging: bones, skeleton, and CPU skinning.
//!
//! A skeleton is a tree of bones, each with a local transform and an inverse
//! bind matrix. A skinned vertex stores up to 4 joint indices + weights. CPU
//! skinning computes the world-space position of each vertex from the current
//! bone transforms — the foundation for the GPU skinning path later.

use crate::math::{Mat4, Vec3, mat_mul, mat_trs};
use crate::mesh::MeshData;
use serde::{Deserialize, Serialize};

/// A bone in a skeleton hierarchy.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bone {
    pub name: String,
    /// Index of the parent bone, or `None` for a root bone.
    pub parent: Option<usize>,
    /// Local transform relative to the parent (bind pose).
    pub local: Transform,
    /// Inverse of the bone's world bind matrix (mesh -> bone space).
    pub inverse_bind: Mat4,
}

/// A transform with position/rotation/scale (mirrors scene::Transform but
/// lives here to keep rig independent of scene serialization).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Transform {
    pub position: Vec3,
    pub rotation: Vec3,
    pub scale: Vec3,
}

impl Default for Transform {
    fn default() -> Self {
        Self {
            position: Vec3::ZERO,
            rotation: Vec3::ZERO,
            scale: Vec3::splat(1.0),
        }
    }
}

impl Transform {
    pub fn matrix(&self) -> Mat4 {
        mat_trs(self.position, self.rotation, self.scale)
    }
}

/// A skeleton: an ordered list of bones (parents before children).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Skeleton {
    pub bones: Vec<Bone>,
}

impl Skeleton {
    /// Compute each bone's world matrix from its local transform.
    pub fn world_matrices(&self) -> Vec<Mat4> {
        let ident = [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ];
        let mut out = vec![ident; self.bones.len()];
        for i in 0..self.bones.len() {
            let local = self.bones[i].local.matrix();
            out[i] = match self.bones[i].parent {
                Some(p) if p < i => mat_mul(out[p], local),
                _ => local,
            };
        }
        out
    }

    /// Compute the skinning matrix for each bone: world * inverse_bind.
    pub fn skinning_matrices(&self) -> Vec<Mat4> {
        let world = self.world_matrices();
        self.bones
            .iter()
            .enumerate()
            .map(|(i, b)| mat_mul(world[i], b.inverse_bind))
            .collect()
    }
}

/// A skinned vertex: up to 4 joint influences.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SkinVertex {
    pub joints: [u16; 4],
    pub weights: [f32; 4],
}

/// A mesh + skin binding, ready for GPU skinning.
#[derive(Clone, Debug, Default)]
pub struct SkinnedMesh {
    pub mesh: crate::mesh::MeshData,
    pub skin: Vec<SkinVertex>,
}

impl SkinnedMesh {
    /// A demo skinned cube: 2-bone skeleton, vertices weighted by height.
    pub fn demo_cube() -> (Self, Skeleton) {
        let mesh = crate::mesh::cube(0.5, [1.0; 3]);
        let mut skin = Vec::with_capacity(mesh.vertices.len());
        for v in &mesh.vertices {
            // Weight lower bone (0) at bottom, upper bone (1) at top.
            let t = (v.position[1] + 0.5).clamp(0.0, 1.0);
            skin.push(SkinVertex {
                joints: [0, 1, 0, 0],
                weights: [1.0 - t, t, 0.0, 0.0],
            });
        }
        let skeleton = Skeleton {
            bones: vec![
                Bone {
                    name: "lower".into(),
                    parent: None,
                    local: Transform::default(),
                    inverse_bind: identity(),
                },
                Bone {
                    name: "upper".into(),
                    parent: Some(0),
                    local: Transform {
                        position: Vec3::new(0.0, 1.0, 0.0),
                        ..Default::default()
                    },
                    // Bind world = translate +1Y, so inverse bind = translate -1Y.
                    inverse_bind: translate_matrix(0.0, -1.0, 0.0),
                },
            ],
        };
        (Self { mesh, skin }, skeleton)
    }
}

fn identity() -> Mat4 {
    [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

fn translate_matrix(x: f32, y: f32, z: f32) -> Mat4 {
    [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [x, y, z, 1.0],
    ]
}

/// Compute per-vertex skin weights from bone proximity (auto-skinning).
///
/// Each vertex is influenced by up to 4 nearest bone heads (bind pose), weighted
/// by inverse distance and normalized. This is the rigging-workflow first pass;
/// weight painting refines it later.
pub fn auto_weights(mesh: &MeshData, skeleton: &Skeleton) -> Vec<SkinVertex> {
    let world = skeleton.world_matrices();
    let heads: Vec<Vec3> = world
        .iter()
        .map(|m| Vec3::new(m[3][0], m[3][1], m[3][2]))
        .collect();
    mesh.vertices
        .iter()
        .map(|v| {
            let p = Vec3::from_array(v.position);
            let mut ds: Vec<(usize, f32)> = heads
                .iter()
                .enumerate()
                .map(|(i, h)| (i, p.distance(*h)))
                .collect();
            ds.sort_by(|a, b| a.1.total_cmp(&b.1));
            let mut joints = [0u16; 4];
            let mut weights = [0.0f32; 4];
            let n = ds.len().min(4);
            let mut sum = 0.0;
            for k in 0..n {
                let (bi, d) = ds[k];
                let w = 1.0 / d.max(1e-4);
                joints[k] = bi as u16;
                weights[k] = w;
                sum += w;
            }
            if sum > 0.0 {
                for w in weights.iter_mut().take(n) {
                    *w /= sum;
                }
            }
            SkinVertex { joints, weights }
        })
        .collect()
}

/// CPU skinning: transform a mesh's vertices by the skeleton's skinning matrices.
pub fn skin_mesh(mesh: &MeshData, skin: &[SkinVertex], skeleton: &Skeleton) -> MeshData {
    let mats = skeleton.skinning_matrices();
    let mut out = mesh.clone();
    for (i, v) in out.vertices.iter_mut().enumerate() {
        let Some(s) = skin.get(i) else { continue };
        let mut pos = Vec3::ZERO;
        let mut total = 0.0;
        for k in 0..4 {
            let w = s.weights[k];
            if w <= 0.0 {
                continue;
            }
            let j = s.joints[k] as usize;
            if j >= mats.len() {
                continue;
            }
            let m = mats[j];
            let p = Vec3::from_array(v.position);
            let x = m[0][0] * p.x + m[1][0] * p.y + m[2][0] * p.z + m[3][0];
            let y = m[0][1] * p.x + m[1][1] * p.y + m[2][1] * p.z + m[3][1];
            let z = m[0][2] * p.x + m[1][2] * p.y + m[2][2] * p.z + m[3][2];
            pos += Vec3::new(x, y, z) * w;
            total += w;
        }
        if total > 1e-6 {
            v.position = (pos / total).to_array();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ident() -> Mat4 {
        [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ]
    }

    #[test]
    fn single_bone_world_is_local() {
        let sk = Skeleton {
            bones: vec![Bone {
                name: "root".into(),
                parent: None,
                local: Transform {
                    position: Vec3::new(1.0, 2.0, 3.0),
                    ..Default::default()
                },
                inverse_bind: ident(),
            }],
        };
        let w = sk.world_matrices();
        assert_eq!(w[0][3][0], 1.0);
        assert_eq!(w[0][3][1], 2.0);
        assert_eq!(w[0][3][2], 3.0);
    }

    #[test]
    fn child_world_combines_parent() {
        let sk = Skeleton {
            bones: vec![
                Bone {
                    name: "root".into(),
                    parent: None,
                    local: Transform {
                        position: Vec3::new(10.0, 0.0, 0.0),
                        ..Default::default()
                    },
                    inverse_bind: ident(),
                },
                Bone {
                    name: "child".into(),
                    parent: Some(0),
                    local: Transform {
                        position: Vec3::new(5.0, 0.0, 0.0),
                        ..Default::default()
                    },
                    inverse_bind: ident(),
                },
            ],
        };
        let w = sk.world_matrices();
        assert!((w[1][3][0] - 15.0).abs() < 1e-4);
    }

    #[test]
    fn skinning_matrix_is_world_times_inverse_bind() {
        let sk = Skeleton {
            bones: vec![Bone {
                name: "b".into(),
                parent: None,
                local: Transform {
                    position: Vec3::new(5.0, 0.0, 0.0),
                    ..Default::default()
                },
                inverse_bind: ident(),
            }],
        };
        let m = sk.skinning_matrices();
        assert!((m[0][3][0] - 5.0).abs() < 1e-4);
    }

    #[test]
    fn skin_mesh_applies_bone_transform() {
        // One bone translated +5 on X; a vertex at origin bound to it moves to +5.
        let sk = Skeleton {
            bones: vec![Bone {
                name: "b".into(),
                parent: None,
                local: Transform {
                    position: Vec3::new(5.0, 0.0, 0.0),
                    ..Default::default()
                },
                inverse_bind: ident(),
            }],
        };
        let mesh = MeshData {
            vertices: vec![crate::mesh::Vertex::new(
                [0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [1.0; 3],
            )],
            indices: vec![],
        };
        let skin = vec![SkinVertex {
            joints: [0, 0, 0, 0],
            weights: [1.0, 0.0, 0.0, 0.0],
        }];
        let out = skin_mesh(&mesh, &skin, &sk);
        assert!((out.vertices[0].position[0] - 5.0).abs() < 1e-4);
    }

    #[test]
    fn demo_cube_bind_pose_is_undeformed() {
        // In bind pose, skinning matrices must be identity -> no deformation.
        let (mesh, skel) = SkinnedMesh::demo_cube();
        let out = skin_mesh(&mesh.mesh, &mesh.skin, &skel);
        for (a, b) in out.vertices.iter().zip(mesh.mesh.vertices.iter()) {
            assert!(
                a.position
                    .iter()
                    .zip(b.position.iter())
                    .all(|(x, y)| (x - y).abs() < 1e-4),
                "bind pose deformed vertex"
            );
        }
    }

    #[test]
    fn skin_mesh_blends_two_joints() {
        let sk = Skeleton {
            bones: vec![
                Bone {
                    name: "a".into(),
                    parent: None,
                    local: Transform {
                        position: Vec3::new(0.0, 0.0, 0.0),
                        ..Default::default()
                    },
                    inverse_bind: ident(),
                },
                Bone {
                    name: "b".into(),
                    parent: None,
                    local: Transform {
                        position: Vec3::new(10.0, 0.0, 0.0),
                        ..Default::default()
                    },
                    inverse_bind: ident(),
                },
            ],
        };
        let mesh = MeshData {
            vertices: vec![crate::mesh::Vertex::new(
                [0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [1.0; 3],
            )],
            indices: vec![],
        };
        let skin = vec![SkinVertex {
            joints: [0, 1, 0, 0],
            weights: [0.5, 0.5, 0.0, 0.0],
        }];
        let out = skin_mesh(&mesh, &skin, &sk);
        assert!((out.vertices[0].position[0] - 5.0).abs() < 1e-4);
    }

    #[test]
    fn auto_weights_near_bone_dominates() {
        let sk = Skeleton {
            bones: vec![
                Bone {
                    name: "a".into(),
                    parent: None,
                    local: Transform::default(),
                    inverse_bind: ident(),
                },
                Bone {
                    name: "b".into(),
                    parent: None,
                    local: Transform {
                        position: Vec3::new(100.0, 0.0, 0.0),
                        ..Default::default()
                    },
                    inverse_bind: ident(),
                },
            ],
        };
        // A vertex at the origin is nearest bone a.
        let mesh = MeshData {
            vertices: vec![crate::mesh::Vertex::new(
                [0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [1.0; 3],
            )],
            indices: vec![],
        };
        let skin = auto_weights(&mesh, &sk);
        assert_eq!(skin[0].joints[0], 0);
        assert!(skin[0].weights[0] > 0.9, "nearest bone should dominate");
        let sum: f32 = skin[0].weights.iter().sum();
        assert!((sum - 1.0).abs() < 1e-4, "weights must normalize to 1");
    }
}

//! Nex Studio engine core: rendering, scene graph, math and asset pipeline.

pub mod animation;
pub mod blueprint;
pub mod camera;
pub mod ecs;
pub mod editable;
pub mod gltf_export;
pub mod gltf_import;
pub mod math;
pub mod mesh;
pub mod particles;
pub mod physics;
pub mod renderer;
pub mod rig;
pub mod scene;
pub mod statemachine;

pub use animation::{AnimationClip, AnimationState, Keyframe};
pub use blueprint::{Blueprint, BlueprintNode, NodeKind};
pub use camera::Camera;
pub use editable::EditableMesh;
pub use math::{Mat4, Vec3};
pub use particles::{Emitter, Particle, ParticleSystem};
pub use physics::{Collider, PhysicsWorld, RigidBody};
pub use renderer::{MeshKey, RenderStats, Renderer, ViewportRect};
pub use rig::{Bone, Skeleton, SkinVertex, SkinnedMesh, skin_mesh};
pub use scene::{AssetRef, Entity, MeshSource, Primitive, Scene, Transform, World};
pub use statemachine::{State, StateMachine, Transition};

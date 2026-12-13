//! Nex Studio engine core: rendering, scene graph, math and asset pipeline.

pub mod animation;
pub mod blueprint;
pub mod boolean;
pub mod camera;
pub mod cook;
pub mod ecs;
pub mod editable;
pub mod game;
pub mod gltf_export;
pub mod gltf_import;
pub mod hud;
pub mod input;
pub mod lod;
pub mod math;
pub mod mesh;
pub mod modifiers;
pub mod nla;
pub mod particles;
pub mod physics;
pub mod post;
pub mod procedural;
pub mod renderer;
pub mod retopo;
pub mod rig;
pub mod scene;
pub mod sculpt;
pub mod shapekeys;
pub mod statemachine;
pub mod texture_paint;
pub mod uv;
pub mod vehicle;

pub use animation::{AnimEvent, AnimationClip, AnimationState, Keyframe};
pub use blueprint::{Blueprint, BlueprintNode, NodeKind};
pub use boolean::{BoolOp, boolean};
pub use camera::Camera;
pub use cook::{COOKED_PROJECT_NAME, CookReport, cook_project, read_mesh, write_mesh};
pub use editable::EditableMesh;
pub use game::{
    EnemyDef, GameLevel, GamePhase, GameSession, GameUpdate, MoverDef, PlayerController,
    PlayerInput, SAVE_VERSION, SaveData, ScriptSection, TriggerVolume, neon_arena, parse_script,
    read_save, script_errors, write_save,
};
pub use hud::HudLine;
pub use input::{
    BINDING_FIELDS, Gamepad, KeyBindings, PadFrame, binding_label, keycode_from_name, pad_frame,
};
pub use math::{Mat4, Quat, Vec3};
pub use modifiers::{Axis, Modifier, apply_stack};
pub use nla::{BlendMode, NlaStack, NlaTrack};
pub use particles::{Emitter, Particle, ParticleSystem};
pub use physics::{CharacterController, Collider, PhysicsWorld, RigidBody};
pub use procedural::{ProcTextureKind, fbm_2d, generate_texture, value_noise_2d, voronoi_2d};
pub use renderer::{MeshKey, RenderStats, Renderer, ViewportRect};
pub use retopo::{Quad, Retopo, closest_point_triangle, snap_to_surface};
pub use rig::{Bone, Skeleton, SkinVertex, SkinnedMesh, auto_weights, skin_mesh};
pub use scene::{
    AssetRef, Entity, GameplayRole, MeshSource, Prefab, Primitive, Scene, Transform, TriggerAction,
    World,
};
pub use sculpt::{Brush, sculpt};
pub use shapekeys::{ShapeKey, ShapeKeySet};
pub use statemachine::{State, StateMachine, Transition};
pub use texture_paint::{PaintMode, PaintableMesh, paint};
pub use uv::smart_project;
pub use vehicle::{VehicleController, VehicleInput, VehicleParams};

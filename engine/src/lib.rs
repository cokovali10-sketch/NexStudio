//! Nex Studio engine core: rendering, scene graph, math and asset pipeline.

pub mod camera;
pub mod math;
pub mod mesh;
pub mod renderer;
pub mod scene;

pub use camera::Camera;
pub use math::{Mat4, Vec3};
pub use renderer::{RenderStats, Renderer, ViewportRect};
pub use scene::{Entity, Primitive, Scene, Transform};

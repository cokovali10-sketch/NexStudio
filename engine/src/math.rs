//! Minimal math types. Re-export euclid for now.

pub use euclid::{Point3D, Vector3D, Transform3D};
pub type Vec3 = [f32; 3];
pub type Mat4 = euclid::Transform3D<f32, euclid::UnknownUnit, euclid::UnknownUnit>;

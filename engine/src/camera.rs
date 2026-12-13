//! Orbit camera used by the editor viewport.

use crate::math::{
    Mat4, Projected, Vec3, mat_inverse, mat_look_at, mat_mul, mat_ortho, mat_perspective,
    mat_transform_point, project,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Camera {
    pub target: Vec3,
    /// Rotation around the world Y axis, in degrees.
    pub yaw: f32,
    /// Elevation above the horizon, in degrees (clamped to ±89).
    pub pitch: f32,
    pub distance: f32,
    pub fov_deg: f32,
    #[serde(default)]
    pub ortho: bool,
    pub near: f32,
    pub far: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            target: Vec3::new(0.0, 0.75, 0.0),
            yaw: 45.0,
            pitch: 28.0,
            distance: 9.0,
            fov_deg: 55.0,
            ortho: false,
            near: 0.05,
            far: 500.0,
        }
    }
}

impl Camera {
    pub fn position(&self) -> Vec3 {
        let yaw = self.yaw.to_radians();
        let pitch = self.pitch.to_radians();
        let dir = Vec3::new(
            yaw.sin() * pitch.cos(),
            pitch.sin(),
            yaw.cos() * pitch.cos(),
        );
        self.target + dir * self.distance
    }

    pub fn view(&self) -> Mat4 {
        mat_look_at(self.position(), self.target, Vec3::Y)
    }

    /// Snap the orbit camera into a first-person eye at `eye`, looking along
    /// `yaw_deg`/`pitch_deg` (the unit forward is
    /// `(-sin yaw * cos pitch, sin pitch, -cos yaw * cos pitch)`). The orbit
    /// target is placed one unit in front of the eye so `position()` returns
    /// the eye and the existing view/projection code needs no changes: the
    /// orbit camera sits opposite its target, so only the pitch flips sign.
    pub fn set_first_person(&mut self, eye: Vec3, yaw_deg: f32, pitch_deg: f32) {
        let yaw = yaw_deg.to_radians();
        let pitch = pitch_deg.to_radians();
        let forward = Vec3::new(
            -yaw.sin() * pitch.cos(),
            pitch.sin(),
            -yaw.cos() * pitch.cos(),
        );
        self.target = eye + forward;
        self.yaw = yaw_deg.rem_euclid(360.0);
        self.pitch = -pitch_deg;
        self.distance = 1.0;
        self.ortho = false;
    }

    /// Snap into a vehicle chase camera: behind the target by `distance`
    /// (opposite the heading `yaw_deg`, engine convention 0 = -Z) and
    /// `height` above it, looking at the target. Reuses the orbit
    /// representation, so no pitch sign-flips.
    pub fn set_chase(&mut self, target: Vec3, yaw_deg: f32, distance: f32, height: f32) {
        self.set_chase_smooth(target, yaw_deg, distance, height, 1.0, 0.0);
    }

    /// Like [`Self::set_chase`], but the eye eases toward the desired chase
    /// position with rate `lag` (1/s; `>= 100` or `dt <= 0` snaps). Call
    /// [`Self::set_chase`] once first so smoothing starts from the rig.
    pub fn set_chase_smooth(
        &mut self,
        target: Vec3,
        yaw_deg: f32,
        distance: f32,
        height: f32,
        lag: f32,
        dt: f32,
    ) {
        let yaw = yaw_deg.to_radians();
        let back = Vec3::new(yaw.sin(), 0.0, yaw.cos());
        let desired = target + back * distance.max(0.1) + Vec3::Y * height;
        let blend = if lag >= 100.0 || dt <= 0.0 {
            1.0
        } else {
            1.0 - (-lag * dt).exp()
        };
        let eye = if blend >= 1.0 {
            desired
        } else {
            self.position() + (desired - self.position()) * blend
        };
        let off = eye - target;
        let len = off.length().max(1e-4);
        self.yaw = off.x.atan2(off.z).to_degrees().rem_euclid(360.0);
        self.pitch = (off.y / len).asin().to_degrees();
        self.distance = len;
        self.target = target;
        self.ortho = false;
    }

    /// Camera right vector in world space.
    pub fn right(&self) -> Vec3 {
        let yaw = self.yaw.to_radians();
        Vec3::new(yaw.cos(), 0.0, -yaw.sin())
    }

    /// Camera up vector in world space.
    pub fn up(&self) -> Vec3 {
        Vec3::Y
    }

    pub fn projection(&self, aspect: f32) -> Mat4 {
        if self.ortho {
            let h = self.distance * (self.fov_deg.to_radians() * 0.5).tan();
            mat_ortho(-h * aspect, h * aspect, -h, h, self.near, self.far)
        } else {
            mat_perspective(
                self.fov_deg.to_radians(),
                aspect.max(1e-4),
                self.near,
                self.far,
            )
        }
    }

    pub fn view_projection(&self, aspect: f32) -> Mat4 {
        mat_mul(self.projection(aspect), self.view())
    }

    /// Snap the camera to a named view preset (front/back/top/side/perspective).
    pub fn set_preset(&mut self, preset: &str) {
        let (yaw, pitch) = match preset {
            "front" => (0.0, 0.0),
            "back" => (180.0, 0.0),
            "left" => (-90.0, 0.0),
            "right" => (90.0, 0.0),
            "top" => (0.0, 89.9),
            "bottom" => (0.0, -89.9),
            _ => (self.yaw, self.pitch),
        };
        self.yaw = yaw;
        self.pitch = pitch;
    }

    /// Turntable: rotate the camera around the target by `deg` degrees.
    pub fn turntable(&mut self, deg: f32) {
        self.yaw = (self.yaw + deg).rem_euclid(360.0);
    }

    /// Fly the camera in local space (WASD + QE), `dt` seconds.
    pub fn fly(&mut self, forward: f32, right: f32, up: f32, dt: f32) {
        let speed = 10.0 * dt;
        let yaw = self.yaw.to_radians();
        let pitch = self.pitch.to_radians();
        let fwd = Vec3::new(
            yaw.sin() * pitch.cos(),
            pitch.sin(),
            yaw.cos() * pitch.cos(),
        );
        let rgt = Vec3::new(yaw.cos(), 0.0, -yaw.sin());
        let delta = fwd * forward + rgt * right + Vec3::Y * up;
        self.target += delta * speed;
    }

    pub fn orbit(&mut self, delta_x: f32, delta_y: f32) {
        self.yaw = (self.yaw - delta_x * 0.35).rem_euclid(360.0);
        self.pitch = (self.pitch + delta_y * 0.35).clamp(-89.0, 89.0);
    }

    pub fn zoom(&mut self, scroll: f32) {
        let factor = (1.0 - scroll * 0.0015).clamp(0.2, 5.0);
        self.distance = (self.distance * factor).clamp(0.35, 200.0);
    }

    /// Move the orbit target in the camera's screen plane.
    pub fn pan(&mut self, delta_x: f32, delta_y: f32) {
        let view = self.view();
        let right = Vec3::new(view[0][0], view[1][0], view[2][0]);
        let up = Vec3::new(view[0][1], view[1][1], view[2][1]);
        let speed = self.distance * 0.0016;
        self.target += right * (-delta_x * speed) + up * (delta_y * speed);
    }

    pub fn focus(&mut self, point: Vec3, radius: f32) {
        self.target = point;
        self.distance = (radius.max(0.4) * 3.2).clamp(0.5, 200.0);
    }

    /// Project a world point to screen fractions and depth.
    pub fn project(&self, point: Vec3, aspect: f32) -> Option<Projected> {
        project(self.view_projection(aspect), point)
    }

    /// Convert a `0..1` screen point to a world-space ray direction.
    pub fn screen_ray(&self, ndc_x: f32, ndc_y: f32, aspect: f32) -> Vec3 {
        let inv = mat_inverse(self.view_projection(aspect));
        let near = mat_transform_point(inv, Vec3::new(ndc_x, ndc_y, 0.0));
        let far = mat_transform_point(inv, Vec3::new(ndc_x, ndc_y, 1.0));
        let a = Vec3::new(near[0], near[1], near[2]) / near[3];
        let b = Vec3::new(far[0], far[1], far[2]) / far[3];
        (b - a).normalize()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_looks_at_target() {
        let cam = Camera::default();
        let p = cam.project(cam.target, 1.5).expect("target visible");
        assert!((p.x - 0.5).abs() < 1e-3);
        assert!((p.y - 0.5).abs() < 1e-3);
    }

    #[test]
    fn first_person_places_eye_and_looks_forward() {
        let mut cam = Camera::default();
        let eye = Vec3::new(1.0, 2.0, 3.0);
        cam.set_first_person(eye, 0.0, 0.0);
        assert!(cam.position().distance(eye) < 1e-5);
        // Yaw 0 looks down -Z, so a point 5 units ahead projects to center.
        let p = cam
            .project(eye + Vec3::new(0.0, 0.0, -5.0), 1.0)
            .expect("point ahead is visible");
        assert!((p.x - 0.5).abs() < 1e-3, "x = {}", p.x);
        assert!((p.y - 0.5).abs() < 1e-3, "y = {}", p.y);
        // Looking up by 90 degrees: pitch is clamped by callers, but the
        // forward math must still put the target above the eye.
        cam.set_first_person(eye, 90.0, 90.0);
        assert!((cam.target.y - eye.y - 1.0).abs() < 1e-4);
    }

    #[test]
    fn chase_camera_sits_behind_and_smooths() {
        let mut cam = Camera::default();
        // Vehicle at origin facing -Z (yaw 0): eye behind at +Z, above.
        cam.set_chase(Vec3::ZERO, 0.0, 10.0, 3.0);
        let p = cam.position();
        assert!(
            (p.x).abs() < 1e-4 && (p.z - 10.0).abs() < 1e-3 && (p.y - 3.0).abs() < 1e-3,
            "{p:?}"
        );
        // The vehicle projects to screen centre (it is the look target).
        let proj = cam.project(Vec3::ZERO, 1.5).expect("vehicle visible");
        assert!((proj.x - 0.5).abs() < 1e-3 && (proj.y - 0.5).abs() < 1e-3);

        // Smooth chase converges monotonically onto the desired eye point
        // (target + back*10 + up*3 for yaw 90 = (30, 3, 0)).
        let target = Vec3::new(20.0, 0.0, 0.0);
        let desired = Vec3::new(30.0, 3.0, 0.0);
        let mut prev = cam.position().distance(desired);
        for _ in 0..120 {
            cam.set_chase_smooth(target, 90.0, 10.0, 3.0, 6.0, 1.0 / 60.0);
            let d = cam.position().distance(desired);
            assert!(d <= prev + 1e-4, "eye should converge, {prev} -> {d}");
            prev = d;
        }
        assert!(prev < 0.5, "settled at the desired eye, dist {prev}");
    }

    #[test]
    fn zoom_is_clamped() {
        let mut cam = Camera::default();
        for _ in 0..1000 {
            cam.zoom(500.0);
        }
        assert!(cam.distance >= 0.35);
        for _ in 0..1000 {
            cam.zoom(-500.0);
        }
        assert!(cam.distance <= 200.0);
    }

    #[test]
    fn preset_sets_orientation() {
        let mut cam = Camera::default();
        cam.set_preset("top");
        assert!((cam.pitch - 89.9).abs() < 1e-3);
        cam.set_preset("front");
        assert!(cam.yaw.abs() < 1e-3 && cam.pitch.abs() < 1e-3);
    }

    #[test]
    fn orbit_clamps_pitch() {
        let mut cam = Camera::default();
        cam.orbit(0.0, 1000.0);
        assert!(cam.pitch <= 89.0);
        cam.orbit(0.0, -5000.0);
        assert!(cam.pitch >= -89.0);
    }
}

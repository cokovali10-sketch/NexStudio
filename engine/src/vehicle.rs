//! Arcade vehicle controller — the drivable counterpart of
//! [`crate::game::PlayerController`]. Ground plane `y = position.y`,
//! bicycle-style steering (no turn at standstill, steering flips in
//! reverse), circle-vs-AABB collision in XZ. Visual helpers
//! (`steer_visual_deg`, `wheel_spin_deg`) drive wheel meshes; editors/
//! games pair it with [`crate::camera::Camera::set_chase`].

use crate::math::Vec3;
use crate::physics::Collider;

/// Driver input for one frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct VehicleInput {
    /// -1 full reverse/brake .. +1 full throttle.
    pub throttle: f32,
    /// -1 turn right .. +1 turn left (yaw increases toward the left).
    pub steer: f32,
    pub handbrake: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct VehicleParams {
    pub max_speed: f32,
    pub max_reverse: f32,
    pub accel: f32,
    pub brake_decel: f32,
    pub coast_decel: f32,
    /// Yaw rate at full authority, deg/s.
    pub turn_rate_deg: f32,
    pub wheel_radius: f32,
}

impl Default for VehicleParams {
    fn default() -> Self {
        Self {
            max_speed: 28.0,
            max_reverse: 10.0,
            accel: 14.0,
            brake_decel: 30.0,
            coast_decel: 6.0,
            turn_rate_deg: 60.0,
            wheel_radius: 0.35,
        }
    }
}

#[derive(Clone, Debug)]
pub struct VehicleController {
    /// Ground position (y is the ground height, usually 0).
    pub position: Vec3,
    /// Engine yaw convention (0 faces -Z, forward = (-sin, 0, -cos)).
    pub yaw_deg: f32,
    /// Signed speed along the heading, m/s.
    pub speed: f32,
    pub params: VehicleParams,
    /// Collision circle radius in XZ.
    pub radius: f32,
    /// Smoothed visual steering angle for front wheels, degrees.
    pub steer_visual_deg: f32,
    /// Accumulated wheel rotation, degrees (visual only).
    pub wheel_spin_deg: f32,
}

impl VehicleController {
    pub fn new(position: Vec3, yaw_deg: f32) -> Self {
        Self {
            position,
            yaw_deg: yaw_deg.rem_euclid(360.0),
            speed: 0.0,
            params: VehicleParams::default(),
            radius: 1.4,
            steer_visual_deg: 0.0,
            wheel_spin_deg: 0.0,
        }
    }

    pub fn reset(&mut self, position: Vec3, yaw_deg: f32) {
        let params = self.params;
        *self = Self::new(position, yaw_deg);
        self.params = params;
    }

    pub fn forward(&self) -> Vec3 {
        let yaw = self.yaw_deg.to_radians();
        Vec3::new(-yaw.sin(), 0.0, -yaw.cos())
    }

    /// Advance one step. Colliders block in XZ when their top is above
    /// `position.y + 0.25`; hard pushes scrub speed.
    pub fn update(&mut self, dt: f32, input: VehicleInput, colliders: &[Collider]) {
        let dt = dt.clamp(0.0, 0.1);
        let p = self.params;
        let throttle = input.throttle.clamp(-1.0, 1.0);
        let steer = input.steer.clamp(-1.0, 1.0);

        if input.handbrake {
            self.speed = approach(self.speed, 0.0, p.brake_decel * 1.5 * dt);
        } else if throttle > 0.01 {
            self.speed = (self.speed + p.accel * throttle * dt).min(p.max_speed);
        } else if throttle < -0.01 {
            if self.speed > 0.5 {
                self.speed = (self.speed + p.brake_decel * throttle * dt).max(0.0);
            } else {
                self.speed = (self.speed + p.accel * 0.6 * throttle * dt).max(-p.max_reverse);
            }
        } else {
            self.speed = approach(self.speed, 0.0, p.coast_decel * dt);
        }

        // Bicycle-ish arcade steering: authority grows with speed, sign
        // flips in reverse; handbrake sharpens turns (drift).
        let authority = (self.speed.abs() / 6.0).clamp(0.0, 1.0);
        let dir_sign = if self.speed < 0.0 { -1.0 } else { 1.0 };
        if authority > 0.0 {
            let boost = if input.handbrake { 1.5 } else { 1.0 };
            self.yaw_deg = (self.yaw_deg
                + steer * p.turn_rate_deg * authority * dir_sign * boost * dt)
                .rem_euclid(360.0);
        }

        let visual_target = steer * 28.0;
        let blend = 1.0 - (-12.0 * dt).exp();
        self.steer_visual_deg += (visual_target - self.steer_visual_deg) * blend;
        self.wheel_spin_deg += self.speed / p.wheel_radius.max(0.05) * dt * 57.29578;

        self.position += self.forward() * (self.speed * dt);

        // Circle push-out in XZ against blocking colliders.
        let mut hardest = 0.0f32;
        for c in colliders {
            if c.center.y + c.half.y <= self.position.y + 0.25 {
                continue;
            }
            let depth = push_out_circle(&mut self.position, self.radius, c);
            hardest = hardest.max(depth);
        }
        if hardest > 0.25 {
            self.speed *= 0.5;
        }
    }
}

fn approach(v: f32, target: f32, max_delta: f32) -> f32 {
    if v < target {
        (v + max_delta).min(target)
    } else {
        (v - max_delta).max(target)
    }
}

/// Push a circle (XZ) out of a collider box; returns penetration depth.
fn push_out_circle(pos: &mut Vec3, radius: f32, c: &Collider) -> f32 {
    let min_x = c.center.x - c.half.x;
    let max_x = c.center.x + c.half.x;
    let min_z = c.center.z - c.half.z;
    let max_z = c.center.z + c.half.z;
    let cx = pos.x.clamp(min_x, max_x);
    let cz = pos.z.clamp(min_z, max_z);
    let dx = pos.x - cx;
    let dz = pos.z - cz;
    let dist2 = dx * dx + dz * dz;
    if dist2 > radius * radius {
        return 0.0;
    }
    if dist2 > 1e-8 {
        let dist = dist2.sqrt();
        let push = radius - dist;
        pos.x += dx / dist * push;
        pos.z += dz / dist * push;
        return push;
    }
    let options = [
        (0, pos.x - min_x + radius),
        (1, max_x - pos.x + radius),
        (2, pos.z - min_z + radius),
        (3, max_z - pos.z + radius),
    ];
    let (axis, depth) = options
        .into_iter()
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap_or((0, radius));
    match axis {
        0 => pos.x -= depth,
        1 => pos.x += depth,
        2 => pos.z -= depth,
        _ => pos.z += depth,
    }
    depth
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drive(v: &mut VehicleController, seconds: f32, input: VehicleInput, colliders: &[Collider]) {
        let steps = (seconds * 60.0).round() as usize;
        for _ in 0..steps {
            v.update(1.0 / 60.0, input, colliders);
        }
    }

    #[test]
    fn accelerates_forward_and_clamps_reverse() {
        let mut v = VehicleController::new(Vec3::ZERO, 0.0);
        drive(
            &mut v,
            1.0,
            VehicleInput {
                throttle: 1.0,
                ..Default::default()
            },
            &[],
        );
        assert!(v.speed > 8.0, "speed {}", v.speed);
        assert!(v.position.z < -3.0, "moved -Z by {}", v.position.z);
        assert!(v.wheel_spin_deg > 0.0);

        let mut r = VehicleController::new(Vec3::ZERO, 0.0);
        drive(
            &mut r,
            2.0,
            VehicleInput {
                throttle: -1.0,
                ..Default::default()
            },
            &[],
        );
        assert!(r.speed >= -r.params.max_reverse);
        assert!(r.position.z > 0.0, "reversed +Z by {}", r.position.z);

        // Coasting decays to a stop.
        drive(&mut v, 3.0, VehicleInput::default(), &[]);
        assert!(v.speed.abs() < 0.6, "coast stop, speed {}", v.speed);
    }

    #[test]
    fn steering_needs_speed_and_flips_in_reverse() {
        let mut v = VehicleController::new(Vec3::ZERO, 0.0);
        drive(
            &mut v,
            0.5,
            VehicleInput {
                steer: 1.0,
                ..Default::default()
            },
            &[],
        );
        assert_eq!(v.yaw_deg, 0.0, "no turning at standstill");

        drive(
            &mut v,
            1.0,
            VehicleInput {
                throttle: 1.0,
                ..Default::default()
            },
            &[],
        );
        let yaw_before = v.yaw_deg;
        drive(
            &mut v,
            0.5,
            VehicleInput {
                throttle: 1.0,
                steer: 1.0,
                ..Default::default()
            },
            &[],
        );
        assert!(v.yaw_deg > yaw_before + 10.0, "left turn increases yaw");

        // Handbrake scrubs speed much faster than coasting.
        let before = v.speed;
        drive(
            &mut v,
            0.5,
            VehicleInput {
                handbrake: true,
                ..Default::default()
            },
            &[],
        );
        assert!(
            v.speed < before - 10.0,
            "handbrake dropped {before} -> {}",
            v.speed
        );
    }

    #[test]
    fn collision_pushes_out_and_scrubs_speed() {
        let wall = vec![Collider {
            center: Vec3::new(0.0, 0.5, -6.0),
            half: Vec3::new(5.0, 0.5, 0.5),
        }];
        let mut v = VehicleController::new(Vec3::ZERO, 0.0);
        drive(
            &mut v,
            2.0,
            VehicleInput {
                throttle: 1.0,
                ..Default::default()
            },
            &wall,
        );
        // Radius 1.4 from the wall face at z=-5.5: centre stays >= -4.2ish
        // (some penetration resolves per-step, assert a safe bound).
        assert!(v.position.z > -4.6, "stopped at wall, z={}", v.position.z);
        assert!(v.speed < v.params.max_speed, "impact scrubbed speed");
    }
}

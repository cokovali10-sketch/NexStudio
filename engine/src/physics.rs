//! Simple rigid-body physics: gravity + AABB ground collision.
//!
//! A pragmatic MVP physics layer: each body is an AABB with velocity. `step`
//! integrates gravity, moves the body, and resolves collisions against a ground
//! plane (y = 0) and static AABB colliders. No rotation, no friction cone — a
//! foundation for a full Jolt/rapier integration later.

use crate::math::Vec3;
use serde::{Deserialize, Serialize};

/// A dynamic rigid body approximated as an AABB.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct RigidBody {
    pub position: Vec3,
    pub velocity: Vec3,
    /// Half-extents of the AABB.
    pub half: Vec3,
    pub restitution: f32,
    pub grounded: bool,
}

impl RigidBody {
    pub fn new(position: Vec3, half: Vec3) -> Self {
        Self {
            position,
            velocity: Vec3::ZERO,
            half,
            restitution: 0.3,
            grounded: false,
        }
    }

    fn min(&self) -> Vec3 {
        self.position - self.half
    }
    fn max(&self) -> Vec3 {
        self.position + self.half
    }
}

/// Static AABB collider.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Collider {
    pub center: Vec3,
    pub half: Vec3,
}

/// The physics world.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PhysicsWorld {
    pub bodies: Vec<RigidBody>,
    pub colliders: Vec<Collider>,
    pub gravity: f32,
    /// Leftover frame time carried between `step_fixed` calls (not saved).
    #[serde(skip)]
    step_acc: f32,
}

/// Fixed simulation timestep used by [`PhysicsWorld::step_fixed`].
pub const FIXED_STEP: f32 = 1.0 / 120.0;

impl PhysicsWorld {
    pub fn new() -> Self {
        Self {
            bodies: Vec::new(),
            colliders: Vec::new(),
            gravity: -9.81,
            step_acc: 0.0,
        }
    }

    pub fn add_body(&mut self, body: RigidBody) -> usize {
        self.bodies.push(body);
        self.bodies.len() - 1
    }

    pub fn add_collider(&mut self, c: Collider) {
        self.colliders.push(c);
    }

    /// Advance the simulation by `dt` seconds.
    pub fn step(&mut self, dt: f32) {
        let dt = dt.clamp(0.0, 0.1);
        let gravity = self.gravity;
        // Clone colliders once per step, not per body.
        let colliders = self.colliders.clone();
        for i in 0..self.bodies.len() {
            step_body(&mut self.bodies[i], dt, gravity, &colliders);
        }
    }

    /// Advance the simulation with a fixed timestep accumulator, so the
    /// result depends on total elapsed time rather than frame rate. At most
    /// 16 substeps run per call; any remaining backlog is dropped to avoid
    /// the spiral of death after a long hitch.
    pub fn step_fixed(&mut self, frame_dt: f32) {
        self.step_acc += frame_dt.clamp(0.0, 0.25);
        let mut steps = 0;
        while self.step_acc >= FIXED_STEP && steps < 16 {
            self.step(FIXED_STEP);
            self.step_acc -= FIXED_STEP;
            steps += 1;
        }
        if steps == 16 {
            self.step_acc = 0.0;
        }
    }
}

/// Kinematic character controller: an AABB moved by explicit per-step
/// deltas, pulled down by gravity, grounded on the y=0 plane and on static
/// colliders, and able to step up onto low obstacles (`step_height`).
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct CharacterController {
    /// Center of the character AABB.
    pub position: Vec3,
    pub half: Vec3,
    pub velocity_y: f32,
    pub grounded: bool,
    /// Maximum ledge height (above the feet) the controller steps onto
    /// instead of being blocked.
    pub step_height: f32,
}

impl CharacterController {
    pub fn new(position: Vec3, half: Vec3) -> Self {
        Self {
            position,
            half,
            velocity_y: 0.0,
            grounded: false,
            step_height: 0.4,
        }
    }

    fn min(&self) -> Vec3 {
        self.position - self.half
    }
    fn max(&self) -> Vec3 {
        self.position + self.half
    }

    /// Advance one step: apply gravity and `move_delta` (typically the
    /// horizontal wish movement for this step; y is replaced by gravity),
    /// then resolve collisions axis-by-axis.
    pub fn update(&mut self, dt: f32, move_delta: Vec3, colliders: &[Collider], gravity: f32) {
        let dt = dt.clamp(0.0, 0.1);
        let feet_before = self.position.y - self.half.y;
        self.velocity_y += gravity * dt;
        if self.velocity_y < -50.0 {
            self.velocity_y = -50.0;
        }
        self.grounded = false;

        // Vertical move + resolve (ground plane, landing on collider tops).
        self.position.y += self.velocity_y * dt + move_delta.y;
        if self.position.y - self.half.y < 0.0 {
            self.position.y = self.half.y;
            self.velocity_y = 0.0;
            self.grounded = true;
        }
        for c in colliders {
            if !aabb_overlap(self.min(), self.max(), c.center - c.half, c.center + c.half) {
                continue;
            }
            let top = c.center.y + c.half.y;
            if self.velocity_y <= 0.0 && feet_before >= top - 1e-4 {
                self.position.y = top + self.half.y;
                self.velocity_y = 0.0;
                self.grounded = true;
            } else if self.position.y < c.center.y {
                self.position.y = c.center.y - c.half.y - self.half.y;
                self.velocity_y = self.velocity_y.min(0.0);
            }
        }

        // Horizontal move + resolve, with step-up onto low ledges.
        self.position.x += move_delta.x;
        self.position.z += move_delta.z;
        for c in colliders {
            if !aabb_overlap(self.min(), self.max(), c.center - c.half, c.center + c.half) {
                continue;
            }
            let top = c.center.y + c.half.y;
            let feet = self.position.y - self.half.y;
            if top - feet <= self.step_height && feet < top {
                self.position.y = top + self.half.y;
                self.velocity_y = 0.0;
                self.grounded = true;
                continue;
            }
            // Push out along the smaller horizontal penetration axis.
            let dx_pos = (c.center.x + c.half.x) - self.min().x;
            let dx_neg = self.max().x - (c.center.x - c.half.x);
            let dz_pos = (c.center.z + c.half.z) - self.min().z;
            let dz_neg = self.max().z - (c.center.z - c.half.z);
            let (axis, push) = [(0, dx_pos), (0, -dx_neg), (2, dz_pos), (2, -dz_neg)]
                .into_iter()
                .min_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
                .unwrap_or((0, 0.0));
            match axis {
                0 => self.position.x += push,
                _ => self.position.z += push,
            }
        }
    }
}

fn step_body(body: &mut RigidBody, dt: f32, gravity: f32, colliders: &[Collider]) {
    body.velocity.y += gravity * dt;
    body.position += body.velocity * dt;
    body.grounded = false;

    // Ground plane y=0.
    let min_y = body.position.y - body.half.y;
    if min_y < 0.0 {
        body.position.y = body.half.y;
        if body.velocity.y < 0.0 {
            body.velocity.y = -body.velocity.y * body.restitution;
        }
        body.grounded = true;
    }

    // Static AABB colliders: resolve on the axis of least penetration.
    for c in colliders {
        let bmin = body.min();
        let bmax = body.max();
        let cmin = c.center - c.half;
        let cmax = c.center + c.half;
        if aabb_overlap(bmin, bmax, cmin, cmax) {
            resolve_aabb(body, c);
        }
    }
}

/// Distance from `origin.y` down to the highest collider top below it
/// (ground-probe for vehicles/characters), considering only colliders whose
/// XZ box (expanded by `expand`) contains the probe point. Includes the
/// world ground plane `y = 0` as a floor. `None` when nothing is within
/// `max_distance`.
pub fn raycast_down(
    origin: Vec3,
    colliders: &[Collider],
    expand: f32,
    max_distance: f32,
) -> Option<f32> {
    let mut best: Option<f32> = None;
    let consider = |top: f32, best: &mut Option<f32>| {
        let dist = origin.y - top;
        if dist >= 0.0 && dist <= max_distance && best.is_none_or(|b| dist < b) {
            *best = Some(dist);
        }
    };
    consider(0.0, &mut best);
    for c in colliders {
        if (origin.x - c.center.x).abs() <= c.half.x + expand
            && (origin.z - c.center.z).abs() <= c.half.z + expand
        {
            consider(c.center.y + c.half.y, &mut best);
        }
    }
    best
}

/// True when the XZ point is inside any collider box expanded by `expand`
/// whose top is above `min_top` (ground steering ignores low props).
pub fn point_blocked_xz(pos: Vec3, colliders: &[Collider], expand: f32, min_top: f32) -> bool {
    colliders.iter().any(|c| {
        c.center.y + c.half.y > min_top
            && (pos.x - c.center.x).abs() <= c.half.x + expand
            && (pos.z - c.center.z).abs() <= c.half.z + expand
    })
}

/// Cheap obstacle avoidance for ground steering: if the probe point ahead
/// is blocked, rotate the desired direction by the smallest tested angle
/// (±45°, then ±90°) whose probe point is clear. Returns a unit XZ dir.
pub fn steer_around(pos: Vec3, dir: Vec3, colliders: &[Collider], probe: f32) -> Vec3 {
    let len = (dir.x * dir.x + dir.z * dir.z).sqrt();
    if len < 1e-6 {
        return dir;
    }
    let dir = Vec3::new(dir.x / len, 0.0, dir.z / len);
    let blocked = |d: Vec3| {
        point_blocked_xz(
            Vec3::new(pos.x + d.x * probe, pos.y, pos.z + d.z * probe),
            colliders,
            0.4,
            pos.y,
        )
    };
    if !blocked(dir) {
        return dir;
    }
    for deg in [45.0f32, -45.0, 90.0, -90.0] {
        let a = deg.to_radians();
        let (s, c) = a.sin_cos();
        // Rotate around Y (engine yaw increases toward the left/CCW from above).
        let rotated = Vec3::new(dir.x * c - dir.z * s, 0.0, dir.x * s + dir.z * c);
        if !blocked(rotated) {
            return rotated;
        }
    }
    dir
}

fn aabb_overlap(a_min: Vec3, a_max: Vec3, b_min: Vec3, b_max: Vec3) -> bool {
    a_min.x < b_max.x
        && a_max.x > b_min.x
        && a_min.y < b_max.y
        && a_max.y > b_min.y
        && a_min.z < b_max.z
        && a_max.z > b_min.z
}

fn resolve_aabb(body: &mut RigidBody, c: &Collider) {
    // Penetration along each axis.
    let dx = (body.half.x + c.half.x) - (body.position.x - c.center.x).abs();
    let dy = (body.half.y + c.half.y) - (body.position.y - c.center.y).abs();
    let dz = (body.half.z + c.half.z) - (body.position.z - c.center.z).abs();

    if dx <= dy && dx <= dz {
        let sign = if body.position.x > c.center.x {
            1.0
        } else {
            -1.0
        };
        body.position.x += sign * dx;
        body.velocity.x = -body.velocity.x * body.restitution;
    } else if dy <= dz {
        let sign = if body.position.y > c.center.y {
            1.0
        } else {
            -1.0
        };
        body.position.y += sign * dy;
        if sign > 0.0 {
            body.grounded = true;
        }
        body.velocity.y = -body.velocity.y * body.restitution;
    } else {
        let sign = if body.position.z > c.center.z {
            1.0
        } else {
            -1.0
        };
        body.position.z += sign * dz;
        body.velocity.z = -body.velocity.z * body.restitution;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn falls_under_gravity() {
        let mut w = PhysicsWorld::new();
        w.add_body(RigidBody::new(Vec3::new(0.0, 5.0, 0.0), Vec3::splat(0.5)));
        w.step(0.1);
        assert!(w.bodies[0].velocity.y < 0.0);
        assert!(w.bodies[0].position.y < 5.0);
    }

    #[test]
    fn rests_on_ground() {
        let mut w = PhysicsWorld::new();
        w.add_body(RigidBody::new(Vec3::new(0.0, 0.6, 0.0), Vec3::splat(0.5)));
        for _ in 0..50 {
            w.step(0.05);
        }
        // Should settle at y = half.y (0.5), not sink through.
        assert!(w.bodies[0].position.y >= 0.5 - 1e-3);
        assert!(w.bodies[0].position.y < 0.6);
    }

    #[test]
    fn collides_with_static_box() {
        let mut w = PhysicsWorld::new();
        w.add_collider(Collider {
            center: Vec3::new(0.0, 0.5, 0.0),
            half: Vec3::splat(0.5),
        });
        w.add_body(RigidBody::new(Vec3::new(0.0, 3.0, 0.0), Vec3::splat(0.5)));
        for _ in 0..100 {
            w.step(0.02);
        }
        // Body must not tunnel through the box (center y > 1.0).
        assert!(w.bodies[0].position.y > 1.0 - 1e-3);
    }

    #[test]
    fn raycast_down_finds_highest_top_and_floor() {
        let colliders = vec![
            Collider {
                center: Vec3::new(0.0, 0.5, 0.0),
                half: Vec3::splat(0.5),
            },
            Collider {
                center: Vec3::new(5.0, 1.0, 0.0),
                half: Vec3::splat(1.0),
            },
        ];
        // Above the small box (top y=1): distance 2 from y=3.
        assert_eq!(
            raycast_down(Vec3::new(0.0, 3.0, 0.0), &colliders, 0.0, 10.0),
            Some(2.0)
        );
        // Over the tall box (top y=2).
        assert_eq!(
            raycast_down(Vec3::new(5.0, 3.0, 0.0), &colliders, 0.0, 10.0),
            Some(1.0)
        );
        // Empty XZ: falls to the y=0 plane; too far -> None.
        assert_eq!(
            raycast_down(Vec3::new(9.0, 3.0, 0.0), &colliders, 0.0, 10.0),
            Some(3.0)
        );
        assert_eq!(
            raycast_down(Vec3::new(9.0, 30.0, 0.0), &colliders, 0.0, 10.0),
            None
        );
        // Expand pulls nearby probes onto the box.
        assert!(raycast_down(Vec3::new(0.9, 3.0, 0.0), &colliders, 0.5, 10.0).is_some());
    }

    #[test]
    fn steer_around_deflects_from_wall() {
        let wall = vec![Collider {
            center: Vec3::new(0.0, 0.5, -3.0),
            half: Vec3::new(5.0, 0.5, 0.5),
        }];
        let pos = Vec3::ZERO;
        // Clear path stays unchanged.
        let clear = steer_around(pos, Vec3::new(1.0, 0.0, 0.0), &wall, 1.0);
        assert_eq!(clear, Vec3::new(1.0, 0.0, 0.0));
        // Driving at the wall deflects sideways.
        let deflected = steer_around(pos, Vec3::new(0.0, 0.0, -1.0), &wall, 3.0);
        assert_ne!(deflected, Vec3::new(0.0, 0.0, -1.0));
        assert!(!point_blocked_xz(
            Vec3::new(pos.x + deflected.x * 3.0, 0.0, pos.z + deflected.z * 3.0),
            &wall,
            0.4,
            0.0
        ));
    }

    #[test]
    fn step_fixed_is_frame_rate_independent() {
        let make = || {
            let mut w = PhysicsWorld::new();
            w.add_body(RigidBody::new(Vec3::new(0.0, 50.0, 0.0), Vec3::splat(0.5)));
            w
        };
        // Same total time, different frame slicing: identical trajectories
        // (up to the accumulator's sub-step remainder).
        let mut coarse = make();
        for _ in 0..6 {
            coarse.step_fixed(0.1);
        }
        let mut fine = make();
        for _ in 0..60 {
            fine.step_fixed(0.01);
        }
        let (a, b) = (coarse.bodies[0], fine.bodies[0]);
        assert!(
            (a.position.y - b.position.y).abs() < 0.05,
            "{} vs {}",
            a.position.y,
            b.position.y
        );
        // Velocity may differ by up to a couple of fixed substeps of
        // remainder (g * FIXED_STEP ≈ 0.08 each) depending on frame slicing.
        assert!((a.velocity.y - b.velocity.y).abs() < 0.2);
        // Backlog drop: a huge hitch must not spiral.
        let mut hitch = make();
        hitch.step_fixed(10.0);
        assert!(hitch.step_acc < FIXED_STEP);
    }

    #[test]
    fn character_falls_lands_and_steps_up() {
        let half = Vec3::new(0.3, 0.8, 0.3);
        // Falls and lands on the ground plane.
        let mut ch = CharacterController::new(Vec3::new(0.0, 3.0, 0.0), half);
        for _ in 0..120 {
            ch.update(1.0 / 60.0, Vec3::ZERO, &[], -9.81);
        }
        assert!(ch.grounded);
        assert!((ch.position.y - 0.8).abs() < 1e-3);

        // Steps up onto a 0.3-high box (below step_height 0.4).
        let step_box = Collider {
            center: Vec3::new(1.0, 0.15, 0.0),
            half: Vec3::new(0.5, 0.15, 0.5),
        };
        let mut ch = CharacterController::new(Vec3::new(0.0, 0.8, 0.0), half);
        for _ in 0..60 {
            ch.update(
                1.0 / 60.0,
                Vec3::new(1.5 / 60.0, 0.0, 0.0),
                &[step_box],
                -9.81,
            );
        }
        assert!(
            (ch.position.y - (0.3 + 0.8)).abs() < 1e-3,
            "should stand on the step, y={}",
            ch.position.y
        );
        assert!(ch.position.x > 0.5, "should have walked onto the box");

        // A 1.2-high wall blocks instead of stepping up.
        let wall = Collider {
            center: Vec3::new(1.0, 0.6, 0.0),
            half: Vec3::new(0.5, 0.6, 0.5),
        };
        let mut ch = CharacterController::new(Vec3::new(0.0, 0.8, 0.0), half);
        for _ in 0..120 {
            ch.update(1.0 / 60.0, Vec3::new(1.5 / 60.0, 0.0, 0.0), &[wall], -9.81);
        }
        assert!(
            ch.position.x < 0.5 + 0.3,
            "wall should block, x={}",
            ch.position.x
        );
        assert!((ch.position.y - 0.8).abs() < 1e-3);
    }
}

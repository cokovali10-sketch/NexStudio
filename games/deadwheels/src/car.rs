//! Arcade car: the player *is* the vehicle.
//!
//! Nex Studio ships only a first-person `PlayerController` (feet + eye), so
//! vehicle physics lives here in the game crate for now — see `GAPS.md` in
//! the game root for the proposed engine `VehicleController`.

use nex_engine::Vec3;

/// Axis-aligned box collider in the XZ plane (Y ignored for ground vehicles).
#[derive(Clone, Copy, Debug)]
pub struct Aabb {
    pub min: Vec3,
    pub max: Vec3,
}

impl Aabb {
    pub fn new(center: Vec3, half: Vec3) -> Self {
        Self {
            min: center - half,
            max: center + half,
        }
    }

    /// Push a circle (XZ) out of this box. Returns penetration depth along
    /// the push direction, or 0 when there is no overlap.
    pub fn push_out_circle(&self, pos: &mut Vec3, radius: f32) -> f32 {
        let cx = pos.x.clamp(self.min.x, self.max.x);
        let cz = pos.z.clamp(self.min.z, self.max.z);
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
        // Centre inside the box: escape along the shallowest axis.
        let left = pos.x - self.min.x + radius;
        let right = self.max.x - pos.x + radius;
        let near = pos.z - self.min.z + radius;
        let far = self.max.z - pos.z + radius;
        let (axis, depth) = [
            (0, left),
            (1, right),
            (2, near),
            (3, far),
            (0, f32::MAX),
            (1, f32::MAX),
            (2, f32::MAX),
            (3, f32::MAX),
        ]
        .into_iter()
        .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap())
        .unwrap();
        match axis {
            0 => pos.x -= depth,
            1 => pos.x += depth,
            2 => pos.z -= depth,
            _ => pos.z += depth,
        }
        depth
    }
}

/// Derived vehicle stats from upgrade levels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CarStats {
    pub top_speed: f32, // m/s forward
    pub accel: f32,     // m/s^2 at full throttle
    pub turn_rate: f32, // deg/s at full speed factor
    pub max_hp: f32,
    pub fuel_max: f32,
    pub fuel_use_mult: f32,
    pub kill_radius: f32, // m, zombie ram detection around the car
    pub kill_speed: f32,  // m/s minimum speed for lethal ram
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CarInput {
    /// -1 full reverse/brake .. +1 full throttle.
    pub throttle: f32,
    /// -1 turn right .. +1 turn left (yaw increases toward the left).
    pub steer: f32,
    pub handbrake: bool,
    pub boost: bool,
}

#[derive(Clone, Debug)]
pub struct Car {
    pub pos: Vec3, // ground position (y = 0)
    pub yaw_deg: f32,
    /// Signed speed along the heading, m/s.
    pub speed: f32,
    /// Smoothed visual steering angle for the front wheels, degrees.
    pub steer_visual_deg: f32,
    /// Accumulated wheel rotation, degrees (visual only).
    pub wheel_spin_deg: f32,
}

pub const CAR_RADIUS: f32 = 1.7;

impl Car {
    pub fn new(pos: Vec3, yaw_deg: f32) -> Self {
        Self {
            pos,
            yaw_deg,
            speed: 0.0,
            steer_visual_deg: 0.0,
            wheel_spin_deg: 0.0,
        }
    }

    /// Engine yaw convention: 0 faces -Z, forward = (-sin yaw, 0, -cos yaw).
    pub fn forward(&self) -> Vec3 {
        let yaw = self.yaw_deg.to_radians();
        Vec3::new(-yaw.sin(), 0.0, -yaw.cos())
    }

    pub fn speed_kmh(&self) -> f32 {
        self.speed.abs() * 3.6
    }

    /// Advance one fixed step. Returns the strongest wall impact speed
    /// this step (0 = no hit), used for crash damage by the caller.
    pub fn step(
        &mut self,
        dt: f32,
        input: CarInput,
        stats: &CarStats,
        fuel_on: bool,
        colliders: &[Aabb],
    ) -> f32 {
        let throttle = if fuel_on {
            input.throttle.clamp(-1.0, 1.0)
        } else {
            0.0
        };
        let boost = input.boost && throttle > 0.0 && fuel_on;
        let mut top = stats.top_speed;
        if boost {
            top *= 1.22;
        }

        if throttle > 0.0 {
            self.speed += throttle * stats.accel * if boost { 1.5 } else { 1.0 } * dt;
            if self.speed > top {
                self.speed = top;
            }
        } else if throttle < 0.0 {
            if self.speed > 0.5 {
                self.speed -= 20.0 * dt; // brake
                if self.speed < 0.0 {
                    self.speed = 0.0;
                }
            } else {
                self.speed += throttle * stats.accel * 0.55 * dt; // reverse
                if self.speed < -8.0 {
                    self.speed = -8.0;
                }
            }
        }
        // Rolling drag + handbrake.
        self.speed -= self.speed * 0.35 * dt;
        if input.handbrake {
            let decel = 24.0 * dt;
            self.speed -= self.speed.signum() * decel.min(self.speed.abs());
        }
        if self.speed.abs() < 0.02 && throttle == 0.0 {
            self.speed = 0.0;
        }

        // Steering needs motion; reverses naturally with signed speed.
        let speed_factor = (self.speed / 8.0).clamp(-1.0, 1.0);
        let turn_mult = if input.handbrake { 1.6 } else { 1.0 };
        self.yaw_deg += input.steer * stats.turn_rate * turn_mult * speed_factor * dt;
        self.yaw_deg = self.yaw_deg.rem_euclid(360.0);

        let target_steer = -input.steer * 26.0;
        self.steer_visual_deg += (target_steer - self.steer_visual_deg) * (dt * 10.0).min(1.0);
        self.wheel_spin_deg += self.speed / 0.32 * dt * 57.2958;

        self.pos += self.forward() * self.speed * dt;
        self.pos.x = self.pos.x.clamp(-108.0, 108.0);
        self.pos.z = self.pos.z.clamp(-108.0, 108.0);
        self.pos.y = 0.0;

        let mut impact = 0.0f32;
        let fwd = self.forward();
        for c in colliders {
            let before = self.pos;
            if c.push_out_circle(&mut self.pos, CAR_RADIUS) > 0.0 {
                let pushed = self.pos - before;
                // Closing speed along the push normal = impact severity.
                let plen = (pushed.x * pushed.x + pushed.z * pushed.z).sqrt();
                let closing = if plen > 1e-6 {
                    ((fwd * self.speed).x * pushed.x + (fwd * self.speed).z * pushed.z) / plen
                } else {
                    self.speed.abs()
                };
                impact = impact.max(closing.abs());
                self.speed *= 0.35;
            }
        }
        impact
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stats() -> CarStats {
        CarStats {
            top_speed: 25.0,
            accel: 10.0,
            turn_rate: 100.0,
            max_hp: 100.0,
            fuel_max: 100.0,
            fuel_use_mult: 1.0,
            kill_radius: 2.0,
            kill_speed: 4.0,
        }
    }

    #[test]
    fn accelerates_forward_and_caps_at_top_speed() {
        let mut car = Car::new(Vec3::ZERO, 0.0);
        for _ in 0..600 {
            car.step(
                1.0 / 60.0,
                CarInput {
                    throttle: 1.0,
                    ..Default::default()
                },
                &stats(),
                true,
                &[],
            );
        }
        assert!(car.speed > 20.0 && car.speed <= 25.0, "speed {}", car.speed);
        assert!(car.pos.z < -50.0, "drove toward -Z, z={}", car.pos.z);
    }

    #[test]
    fn steering_turns_only_with_motion_and_reverses() {
        let mut car = Car::new(Vec3::ZERO, 0.0);
        // stationary: steering does nothing
        car.step(
            0.1,
            CarInput {
                steer: 1.0,
                throttle: 0.0,
                ..Default::default()
            },
            &stats(),
            true,
            &[],
        );
        assert_eq!(car.yaw_deg, 0.0);
        car.speed = 10.0;
        car.step(
            0.1,
            CarInput {
                steer: 1.0,
                ..Default::default()
            },
            &stats(),
            true,
            &[],
        );
        assert!(
            car.yaw_deg > 0.0,
            "left steer increases yaw, got {}",
            car.yaw_deg
        );
    }

    #[test]
    fn out_of_fuel_means_no_throttle() {
        let mut car = Car::new(Vec3::ZERO, 0.0);
        car.step(
            0.5,
            CarInput {
                throttle: 1.0,
                ..Default::default()
            },
            &stats(),
            false,
            &[],
        );
        assert_eq!(car.speed, 0.0);
    }

    #[test]
    fn wall_collision_pushes_out_and_reports_impact() {
        let wall = Aabb::new(Vec3::new(0.0, 0.0, -10.0), Vec3::new(5.0, 2.0, 1.0));
        let mut car = Car::new(Vec3::new(0.0, 0.0, -8.0), 0.0);
        car.speed = 12.0;
        let impact = car.step(
            0.1,
            CarInput {
                throttle: 1.0,
                ..Default::default()
            },
            &stats(),
            true,
            &[wall],
        );
        assert!(
            car.pos.z > -10.0 + 1.0 - CAR_RADIUS - 0.01,
            "pos z {}",
            car.pos.z
        );
        assert!(impact > 1.0, "impact {impact}");
        assert!(car.speed < 12.0, "speed damped to {}", car.speed);
    }
}

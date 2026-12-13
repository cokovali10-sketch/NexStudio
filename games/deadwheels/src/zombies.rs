//! Zombie pool: wander/chase AI, ram deaths, brute variants.
//! Rendering is plain entities owned by the world builder; this module owns
//! the simulation state and the per-frame transform sync.

use crate::world::Rng;
use nex_engine::{Collider, Vec3, physics::steer_around};

pub const AGGRO_RANGE: f32 = 30.0;
pub const STOP_DISTANCE: f32 = 1.6;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ZombieState {
    Asleep, // pooled, invisible, waiting for a spawn slot
    Alive,
    Dying(f32), // fall timer (seconds since fatal hit)
    Gone,       // corpse despawned, back to pool after a delay handled by caller
}

#[derive(Clone, Debug)]
pub struct Zombie {
    pub body: usize,
    pub mesh: usize,
    pub head: usize,
    pub arm_l: usize,
    pub arm_r: usize,
    pub pos: Vec3, // ground position
    pub yaw_deg: f32,
    pub hp: f32,
    pub speed: f32,
    pub state: ZombieState,
    pub brute: bool,
    pub bob_phase: f32,
    pub attack_cd: f32,
    pub stun: f32,
    wander_target: Vec3,
}

fn yaw_toward(from: Vec3, to: Vec3) -> f32 {
    let dx = to.x - from.x;
    let dz = to.z - from.z;
    (-dx).atan2(-dz).to_degrees().rem_euclid(360.0)
}

impl Zombie {
    pub fn new(body: usize, mesh: usize, head: usize, arm_l: usize, arm_r: usize) -> Self {
        Self {
            body,
            mesh,
            head,
            arm_l,
            arm_r,
            pos: Vec3::ZERO,
            yaw_deg: 0.0,
            hp: 5.0,
            speed: 3.0,
            state: ZombieState::Asleep,
            brute: false,
            bob_phase: 0.0,
            attack_cd: 0.0,
            stun: 0.0,
            wander_target: Vec3::ZERO,
        }
    }

    pub fn spawn(&mut self, pos: Vec3, speed: f32, brute: bool, rng: &mut Rng) {
        self.pos = pos;
        self.hp = if brute { 26.0 } else { 5.0 };
        self.speed = speed * if brute { 0.72 } else { 1.0 };
        self.brute = brute;
        self.state = ZombieState::Alive;
        self.stun = 0.0;
        self.attack_cd = 0.4;
        self.wander_target = pos + rng.offset(24.0);
        self.yaw_deg = rng.range(0.0, 360.0);
    }

    pub fn is_alive(&self) -> bool {
        self.state == ZombieState::Alive
    }

    /// Apply ram damage. Returns true when this hit killed the zombie.
    pub fn ram(&mut self, impact_speed: f32) -> bool {
        if !self.is_alive() {
            return false;
        }
        self.hp -= impact_speed * 1.6;
        self.stun = 0.5;
        if self.hp <= 0.0 {
            self.state = ZombieState::Dying(0.0);
            true
        } else {
            false
        }
    }

    /// One AI step. Returns true when the zombie is in attack range this
    /// frame and its cooldown allows a bite (caller applies car damage).
    pub fn step(
        &mut self,
        dt: f32,
        car_pos: Vec3,
        rng: &mut Rng,
        speed_scale: f32,
        colliders: &[Collider],
    ) -> bool {
        match self.state {
            ZombieState::Asleep | ZombieState::Gone => false,
            ZombieState::Dying(t) => {
                let t = t + dt;
                self.state = if t > 2.5 {
                    ZombieState::Gone
                } else {
                    ZombieState::Dying(t)
                };
                false
            }
            ZombieState::Alive => {
                self.attack_cd = (self.attack_cd - dt).max(0.0);
                if self.stun > 0.0 {
                    self.stun -= dt;
                    return false;
                }
                let to_car = Vec3::new(car_pos.x - self.pos.x, 0.0, car_pos.z - self.pos.z);
                let dist = to_car.length();
                let chasing = dist < AGGRO_RANGE;
                let target = if chasing { car_pos } else { self.wander_target };
                if !chasing
                    && Vec3::new(target.x - self.pos.x, 0.0, target.z - self.pos.z).length() < 2.0
                {
                    self.wander_target = self.pos + rng.offset(24.0);
                }
                let desired = Vec3::new(target.x - self.pos.x, 0.0, target.z - self.pos.z);
                let dir = steer_around(self.pos, desired, colliders, 2.4);
                self.yaw_deg = yaw_toward(self.pos, self.pos + dir);
                let speed = self.speed * speed_scale * if chasing { 1.0 } else { 0.45 };
                if !(chasing && dist < STOP_DISTANCE) {
                    self.pos += dir * speed * dt;
                    self.bob_phase += dt * speed * 2.4;
                }
                self.pos.x = self.pos.x.clamp(-108.0, 108.0);
                self.pos.z = self.pos.z.clamp(-108.0, 108.0);
                chasing && dist < STOP_DISTANCE + 0.5 && self.attack_cd <= 0.0
            }
        }
    }

    pub fn note_attack(&mut self) {
        self.attack_cd = 0.8;
        self.stun = 0.35; // bites cost the zombie its footing: car can shake free
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ram_kills_normal_at_moderate_speed_but_not_brute() {
        let mut rng = Rng::new(7);
        let mut z = Zombie::new(0, 4, 1, 2, 3);
        z.spawn(Vec3::ZERO, 3.0, false, &mut rng);
        assert!(z.ram(6.0)); // 9.6 damage > 5 hp

        let mut brute = Zombie::new(0, 4, 1, 2, 3);
        brute.spawn(Vec3::ZERO, 3.0, true, &mut rng);
        assert!(!brute.ram(6.0));
        assert!(brute.is_alive());
        assert!(brute.ram(20.0));
        assert!(!brute.is_alive());
    }

    #[test]
    fn chases_car_inside_aggro_range() {
        let mut rng = Rng::new(3);
        let mut z = Zombie::new(0, 4, 1, 2, 3);
        z.spawn(Vec3::new(0.0, 0.0, 20.0), 4.0, false, &mut rng);
        let car = Vec3::ZERO;
        for _ in 0..60 {
            z.step(1.0 / 60.0, car, &mut rng, 1.0, &[]);
        }
        assert!(z.pos.z < 19.0, "moved toward car, z={}", z.pos.z);
    }

    #[test]
    fn dying_transitions_to_gone() {
        let mut rng = Rng::new(5);
        let mut z = Zombie::new(0, 4, 1, 2, 3);
        z.spawn(Vec3::ZERO, 3.0, false, &mut rng);
        assert!(z.ram(10.0));
        for _ in 0..200 {
            z.step(1.0 / 60.0, Vec3::ZERO, &mut rng, 1.0, &[]);
        }
        assert_eq!(z.state, ZombieState::Gone);
    }
}

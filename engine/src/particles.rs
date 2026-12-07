//! Particle system: CPU-simulated particles with an emitter.
//!
//! Particles have position/velocity/lifetime/color/size. An emitter spawns them
//! at a rate from a cone or sphere. `update(dt)` integrates motion, applies
//! gravity/drag, and culls dead particles. The renderer draws them as billboards.

use crate::math::Vec3;
use serde::{Deserialize, Serialize};

/// A single particle.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Particle {
    pub position: Vec3,
    pub velocity: Vec3,
    pub color: [f32; 3],
    pub size: f32,
    /// Remaining lifetime in seconds.
    pub life: f32,
    /// Initial lifetime (for fade).
    pub max_life: f32,
}

/// Emitter configuration.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Emitter {
    pub position: Vec3,
    /// Particles per second.
    pub rate: f32,
    /// Cone half-angle in degrees (0 = straight up).
    pub spread: f32,
    pub speed: f32,
    pub gravity: f32,
    pub drag: f32,
    pub start_life: f32,
    pub size: f32,
    pub color: [f32; 3],
    /// Accumulator for fractional spawning.
    #[serde(skip)]
    accum: f32,
}

impl Default for Emitter {
    fn default() -> Self {
        Self {
            position: Vec3::new(0.0, 1.0, 0.0),
            rate: 40.0,
            spread: 25.0,
            speed: 3.0,
            gravity: -9.8,
            drag: 0.5,
            start_life: 1.5,
            size: 0.1,
            color: [1.0, 0.8, 0.3],
            accum: 0.0,
        }
    }
}

/// A particle system holding live particles and an emitter.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ParticleSystem {
    pub particles: Vec<Particle>,
    pub emitter: Emitter,
    /// Deterministic RNG seed (xorshift) so tests are reproducible.
    #[serde(default = "default_seed")]
    rng: u32,
}

fn default_seed() -> u32 {
    0x9E3779B9
}

impl ParticleSystem {
    pub fn new(emitter: Emitter) -> Self {
        Self {
            particles: Vec::new(),
            emitter,
            rng: default_seed(),
        }
    }

    fn next_rand(&mut self) -> f32 {
        // xorshift32 -> [0,1)
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        (x & 0xFFFFFF) as f32 / 0x1000000 as f32
    }

    /// Advance the simulation by `dt` seconds.
    pub fn update(&mut self, dt: f32) {
        let dt = dt.clamp(0.0, 0.1);

        // Spawn.
        self.emitter.accum += self.emitter.rate * dt;
        let mut to_spawn = self.emitter.accum as u32;
        self.emitter.accum -= to_spawn as f32;
        while to_spawn > 0 {
            to_spawn -= 1;
            let spread_rad = self.emitter.spread.to_radians();
            let yaw = self.next_rand() * std::f32::consts::TAU;
            let pitch = (self.next_rand() - 0.5) * 2.0 * spread_rad;
            let dir = Vec3::new(
                pitch.sin() * yaw.cos(),
                pitch.cos(),
                pitch.sin() * yaw.sin(),
            )
            .normalize();
            let speed = self.emitter.speed * (0.7 + 0.6 * self.next_rand());
            self.particles.push(Particle {
                position: self.emitter.position,
                velocity: dir * speed,
                color: self.emitter.color,
                size: self.emitter.size,
                life: self.emitter.start_life,
                max_life: self.emitter.start_life,
            });
        }

        // Integrate.
        let (gravity, drag) = (self.emitter.gravity, self.emitter.drag);
        let drag_factor = (1.0 - drag * dt).max(0.0);
        for p in &mut self.particles {
            p.life -= dt;
            p.velocity.y += gravity * dt;
            p.velocity = p.velocity * drag_factor;
            p.position += p.velocity * dt;
        }
        self.particles.retain(|p| p.life > 0.0);
    }

    /// Average color with alpha fade (returns rgb + alpha).
    pub fn particle_color_alpha(p: &Particle) -> [f32; 4] {
        let a = (p.life / p.max_life.max(1e-4)).clamp(0.0, 1.0);
        [p.color[0], p.color[1], p.color[2], a]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spawns_particles_over_time() {
        let mut ps = ParticleSystem::new(Emitter::default());
        ps.update(0.5);
        assert!(!ps.particles.is_empty());
    }

    #[test]
    fn particles_die_after_lifetime() {
        let e = Emitter {
            rate: 0.0,
            start_life: 0.1,
            ..Default::default()
        };
        let mut ps = ParticleSystem::new(e);
        ps.particles.push(Particle {
            position: Vec3::ZERO,
            velocity: Vec3::ZERO,
            color: [1.0; 3],
            size: 0.1,
            life: 0.05,
            max_life: 0.1,
        });
        ps.update(0.2);
        assert!(ps.particles.is_empty());
    }

    #[test]
    fn gravity_pulls_down() {
        let e = Emitter {
            rate: 0.0,
            gravity: -10.0,
            ..Default::default()
        };
        let mut ps = ParticleSystem::new(e);
        ps.particles.push(Particle {
            position: Vec3::splat(5.0),
            velocity: Vec3::ZERO,
            color: [1.0; 3],
            size: 0.1,
            life: 1.0,
            max_life: 1.0,
        });
        ps.update(0.1);
        assert!(ps.particles[0].velocity.y < 0.0);
        assert!(ps.particles[0].position.y < 5.0);
    }

    #[test]
    fn deterministic_spawn() {
        let mut a = ParticleSystem::new(Emitter::default());
        let mut b = ParticleSystem::new(Emitter::default());
        a.update(0.3);
        b.update(0.3);
        assert_eq!(a.particles.len(), b.particles.len());
        assert_eq!(
            a.particles[0].velocity.to_array(),
            b.particles[0].velocity.to_array()
        );
    }

    #[test]
    fn alpha_fades_with_life() {
        let p = Particle {
            position: Vec3::ZERO,
            velocity: Vec3::ZERO,
            color: [1.0; 3],
            size: 0.1,
            life: 0.05,
            max_life: 0.1,
        };
        let c = ParticleSystem::particle_color_alpha(&p);
        assert!((c[3] - 0.5).abs() < 1e-4);
    }
}

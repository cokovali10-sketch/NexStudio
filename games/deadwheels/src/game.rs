//! DeadWheels game orchestration: driving phase, zombie survival loop,
//! garage upgrades, pickups, save/load. Rendering stays in `main.rs`;
//! this module is pure simulation (headless-smoke friendly).

use crate::car::{Car, CarInput, CarStats};
use crate::upgrades::{Track, Upgrades};
use crate::world::{PickupKind, Rng, WorldData, build_world};
use crate::zombies::{Zombie, ZombieState};
use nex_engine::{Collider, Particle, Scene, Vec3, physics::steer_around};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Driving,
    Garage,
    Paused,
    GameOver,
}

#[derive(Clone, Debug)]
pub struct Pickup {
    pub kind: PickupKind,
    pub entity: usize,
    pub pos: Vec3,
    pub active: bool,
    pub respawn: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SaveGame {
    pub scrap: u32,
    pub upgrades: Upgrades,
    pub total_kills: u32,
}

pub struct Game {
    pub scene: Scene,
    colliders: Vec<crate::car::Aabb>,
    engine_colliders: Vec<Collider>,
    garage_signs: Vec<usize>,
    car_entities: crate::world::CarEntities,
    garage_pads: Vec<Vec3>,
    spawn: Vec3,
    pub car: Car,
    pub zombies: Vec<Zombie>,
    pub pickups: Vec<Pickup>,
    pub particles: Vec<Particle>,
    pub upgrades: Upgrades,
    pub scrap: u32,
    pub kills: u32,
    pub total_kills: u32,
    pub hp: f32,
    pub fuel: f32,
    pub elapsed: f32,
    pub phase: Phase,
    pub game_over_reason: &'static str,
    spawn_timer: f32,
    smoke_timer: f32,
    rng: Rng,
    save_path: Option<PathBuf>,
    pickup_spin: f32,
}

impl Game {
    pub fn new(seed: u64) -> Self {
        let wd: WorldData = build_world(seed);
        let WorldData {
            scene,
            colliders,
            car: car_entities,
            zombie_bodies,
            garage_signs,
            pickup_entities,
            pickup_spawns,
            garage_pads,
            spawn,
        } = wd;
        let zombies = zombie_bodies
            .iter()
            .map(|&(b, m, h, al, ar)| Zombie::new(b, m, h, al, ar))
            .collect();
        let pickups = pickup_spawns
            .iter()
            .zip(pickup_entities.iter())
            .map(|(&(kind, pos), &entity)| Pickup {
                kind,
                entity,
                pos,
                active: true,
                respawn: 0.0,
            })
            .collect();
        let upgrades = Upgrades::default();
        let stats = upgrades.stats();
        let engine_colliders: Vec<Collider> = colliders
            .iter()
            .map(|c| Collider {
                center: (c.min + c.max) * 0.5,
                half: (c.max - c.min) * 0.5,
            })
            .collect();
        let mut game = Self {
            scene,
            colliders,
            engine_colliders,
            garage_signs,
            car_entities,
            garage_pads,
            spawn,
            car: Car::new(spawn, 0.0),
            zombies,
            pickups,
            particles: Vec::new(),
            upgrades,
            scrap: 0,
            kills: 0,
            total_kills: 0,
            hp: stats.max_hp,
            fuel: stats.fuel_max,
            elapsed: 0.0,
            phase: Phase::Driving,
            game_over_reason: "",
            spawn_timer: 1.5,
            smoke_timer: 0.0,
            rng: Rng::new(seed),
            save_path: None,
            pickup_spin: 0.0,
        };
        game.sync_visuals();
        game
    }

    /// Engine obstacle-avoidance steering for a ground actor at `pos`.
    pub fn steer(&self, pos: Vec3, dir: Vec3, probe: f32) -> Vec3 {
        steer_around(pos, dir, &self.engine_colliders, probe)
    }

    fn apply_sunset(&mut self) {
        self.scene.world.sun_pitch = (20.0 - self.elapsed * 0.03).max(3.0);
        self.scene.world.sun_yaw = 35.0 + self.elapsed * 0.15;
        self.scene.world.fog_density = (0.011 + self.elapsed * 0.00002).min(0.02);
    }

    /// 9x9 ASCII minimap around the car (14 m cells, north-up):
    /// '@' car, 'B' brute, 'z' zombie, 'G' garage pad, '#' building, '.' empty.
    pub fn minimap_rows(&self) -> Vec<String> {
        const CELL: f32 = 14.0;
        let mut rows = Vec::new();
        for row in -4i32..=4 {
            let mut line = String::new();
            for col in -4i32..=4 {
                let cx = self.car.pos.x + col as f32 * CELL;
                let cz = self.car.pos.z + row as f32 * CELL;
                let ch = if col == 0 && row == 0 {
                    '@'
                } else if self.zombies.iter().any(|z| {
                    z.is_alive()
                        && (z.pos.x - cx).abs() < CELL / 2.0
                        && (z.pos.z - cz).abs() < CELL / 2.0
                }) {
                    let brute = self.zombies.iter().any(|z| {
                        z.is_alive()
                            && z.brute
                            && (z.pos.x - cx).abs() < CELL / 2.0
                            && (z.pos.z - cz).abs() < CELL / 2.0
                    });
                    if brute { 'B' } else { 'z' }
                } else if self
                    .garage_pads
                    .iter()
                    .any(|p| (p.x - cx).abs() < CELL / 2.0 && (p.z - cz).abs() < CELL / 2.0)
                {
                    'G'
                } else if self.colliders.iter().any(|c| {
                    let center = (c.min + c.max) * 0.5;
                    (center.x - cx).abs() < CELL / 2.0 && (center.z - cz).abs() < CELL / 2.0
                }) {
                    '#'
                } else {
                    '.'
                };
                line.push(ch);
            }
            rows.push(line);
        }
        rows
    }

    pub fn stats(&self) -> CarStats {
        self.upgrades.stats()
    }

    pub fn set_save_path(&mut self, path: PathBuf) {
        self.save_path = Some(path);
    }

    pub fn save(&self) -> Result<(), String> {
        let Some(path) = &self.save_path else {
            return Err("no save path".into());
        };
        let data = SaveGame {
            scrap: self.scrap,
            upgrades: self.upgrades,
            total_kills: self.total_kills,
        };
        let text = serde_json::to_string_pretty(&data).map_err(|e| e.to_string())?;
        std::fs::write(path, text).map_err(|e| e.to_string())
    }

    pub fn load_save(&mut self) -> bool {
        let Some(path) = &self.save_path else {
            return false;
        };
        let Ok(text) = std::fs::read_to_string(path) else {
            return false;
        };
        let Ok(data) = serde_json::from_str::<SaveGame>(&text) else {
            return false;
        };
        self.scrap = data.scrap;
        self.upgrades = data.upgrades;
        self.total_kills = data.total_kills;
        let stats = self.stats();
        self.hp = stats.max_hp;
        self.fuel = stats.fuel_max;
        true
    }

    pub fn buy(&mut self, track: Track) -> bool {
        if self.phase != Phase::Garage {
            return false;
        }
        let bought = self.upgrades.buy(track, &mut self.scrap);
        if bought {
            let stats = self.stats();
            self.hp = self.hp.min(stats.max_hp);
            self.fuel = self.fuel.min(stats.fuel_max);
            let _ = self.save();
        }
        bought
    }

    pub fn exit_garage(&mut self) {
        if self.phase == Phase::Garage {
            self.phase = Phase::Driving;
        }
    }

    pub fn toggle_pause(&mut self) {
        match self.phase {
            Phase::Driving => self.phase = Phase::Paused,
            Phase::Paused => self.phase = Phase::Driving,
            _ => {}
        }
    }

    /// Restart the run: car/zombies/pickups reset, upgrades and scrap bank kept.
    pub fn reset_run(&mut self) {
        self.car = Car::new(self.spawn, 0.0);
        for z in &mut self.zombies {
            z.state = ZombieState::Asleep;
        }
        for p in &mut self.pickups {
            p.active = true;
            p.respawn = 0.0;
        }
        let stats = self.stats();
        self.hp = stats.max_hp;
        self.fuel = stats.fuel_max;
        self.kills = 0;
        self.elapsed = 0.0;
        self.spawn_timer = 2.0;
        self.phase = Phase::Driving;
        self.game_over_reason = "";
        self.sync_visuals();
    }

    fn burst(&mut self, at: Vec3, color: [f32; 3], count: u32) {
        for i in 0..count {
            let angle = i as f32 * 2.39996;
            let speed = 1.2 + (i % 5) as f32 * 0.4;
            let life = 0.5 + (i % 4) as f32 * 0.12;
            self.particles.push(Particle {
                position: at,
                velocity: Vec3::new(
                    angle.cos() * speed,
                    1.6 + (i % 4) as f32 * 0.5,
                    angle.sin() * speed,
                ),
                color,
                size: 0.09 + (i % 3) as f32 * 0.035,
                life,
                max_life: life,
            });
        }
    }

    fn spawn_zombies(&mut self, dt: f32) {
        self.spawn_timer -= dt;
        if self.spawn_timer > 0.0 {
            return;
        }
        let interval = (6.0 - self.elapsed / 60.0).max(1.4);
        self.spawn_timer = interval;
        let alive = self.zombies.iter().filter(|z| z.is_alive()).count();
        let cap = (14.0 + self.elapsed / 45.0).min(40.0) as usize;
        if alive >= cap {
            return;
        }
        let Some(zombie) = self
            .zombies
            .iter_mut()
            .find(|z| z.state == ZombieState::Asleep)
        else {
            return;
        };
        let angle = self.rng.range(0.0, std::f32::consts::TAU);
        let dist = self.rng.range(38.0, 55.0);
        let pos = Vec3::new(
            (self.car.pos.x + angle.cos() * dist).clamp(-105.0, 105.0),
            0.0,
            (self.car.pos.z + angle.sin() * dist).clamp(-105.0, 105.0),
        );
        let brute = self.elapsed > 90.0 && self.rng.next_f32() < 0.12;
        let speed_scale = (1.0 + self.elapsed / 900.0).min(1.35);
        zombie.spawn(
            pos,
            self.rng.range(2.4, 4.2) * speed_scale,
            brute,
            &mut self.rng,
        );
        let (mesh_idx, head_idx) = (zombie.mesh, zombie.head);
        let (body_color, head_color, head_emission) = if brute {
            ([0.42, 0.2, 0.18], [0.5, 0.3, 0.24], [0.9, 0.1, 0.05])
        } else {
            ([0.32, 0.42, 0.26], [0.45, 0.52, 0.34], [0.0; 3])
        };
        if let Some(e) = self.scene.entities.get_mut(mesh_idx) {
            e.color = body_color;
        }
        if let Some(e) = self.scene.entities.get_mut(head_idx) {
            e.color = head_color;
            e.emission = head_emission;
            let s = if brute { 0.55 } else { 0.38 };
            e.transform.scale = Vec3::new(s, s, s);
        }
        if let Some(e) = self.scene.entities.get_mut(mesh_idx) {
            e.transform.scale = if brute {
                Vec3::new(1.05, 1.7, 0.62)
            } else {
                Vec3::new(0.72, 1.15, 0.42)
            };
        }
    }

    pub fn update(&mut self, dt: f32, input: CarInput) {
        if self.phase == Phase::Paused || self.phase == Phase::GameOver {
            return;
        }
        // Particles keep flowing in Driving and Garage alike.
        for p in &mut self.particles {
            p.velocity.y -= 4.0 * dt;
            p.position += p.velocity * dt;
            p.life -= dt;
        }
        self.particles.retain(|p| p.life > 0.0);
        self.pickup_spin += dt * 90.0;

        if self.phase == Phase::Garage {
            self.apply_sunset();
            self.car.speed *= (1.0 - 3.0 * dt).max(0.0);
            if input.throttle.abs() > 0.05 {
                self.phase = Phase::Driving;
            }
            self.sync_visuals();
            return;
        }

        self.elapsed += dt;
        self.apply_sunset();
        let stats = self.stats();
        let fuel_on = self.fuel > 0.0;
        let impact = self.car.step(dt, input, &stats, fuel_on, &self.colliders);
        if impact > 7.0 {
            self.hp -= (impact - 4.0) * 1.5;
            let at = self.car.pos + Vec3::new(0.0, 0.8, 0.0);
            self.burst(at, [1.2, 0.7, 0.2], 10);
        }
        if fuel_on {
            let mut burn = 0.15 + input.throttle.abs() * 0.85;
            if input.boost && input.throttle > 0.0 {
                burn += 1.1;
            }
            self.fuel = (self.fuel - burn * stats.fuel_use_mult * dt).max(0.0);
        }

        if self.hp < stats.max_hp * 0.35 {
            self.smoke_timer -= dt;
            if self.smoke_timer <= 0.0 {
                self.smoke_timer = 0.09;
                let front = self.car.pos + self.car.forward() * 1.9 + Vec3::new(0.0, 0.9, 0.0);
                let back = -self.car.forward() * 0.8;
                for i in 0..2 {
                    let life = 0.7;
                    self.particles.push(Particle {
                        position: front + Vec3::new(i as f32 * 0.25 - 0.12, 0.0, 0.0),
                        velocity: back + Vec3::new(0.0, 1.3, 0.0),
                        color: [0.32, 0.32, 0.34],
                        size: 0.2,
                        life,
                        max_life: life,
                    });
                }
            }
        }

        self.spawn_zombies(dt);
        let car_pos = self.car.pos;
        let car_speed = self.car.speed.abs();
        let mut pending_bursts: Vec<(Vec3, [f32; 3], u32)> = Vec::new();
        for z in &mut self.zombies {
            if !z.is_alive() {
                let _ = z.step(dt, car_pos, &mut self.rng, 1.0, &self.engine_colliders);
                continue;
            }
            let dx = z.pos.x - car_pos.x;
            let dz = z.pos.z - car_pos.z;
            let dist = (dx * dx + dz * dz).sqrt();
            let kill_r = stats.kill_radius + if z.brute { 0.9 } else { 0.0 };
            let lethal_speed = stats.kill_speed * if z.brute { 2.2 } else { 1.0 };
            if dist < kill_r && car_speed >= lethal_speed {
                if z.ram(car_speed * 1.4) {
                    self.kills += 1;
                    self.total_kills += 1;
                    self.scrap += if z.brute { 25 } else { 12 };
                    let at = z.pos + Vec3::new(0.0, 0.9, 0.0);
                    pending_bursts.push((at, [1.3, 0.25, 0.15], 18));
                } else {
                    z.stun = 0.6;
                    push_away(&mut z.pos, car_pos, kill_r + 0.4);
                }
            } else if dist < kill_r && car_speed > 2.0 {
                // Slow contact: shove the zombie aside, scrub a little speed.
                z.stun = 0.4;
                push_away(&mut z.pos, car_pos, kill_r + 0.2);
                self.car.speed *= 0.94;
            }
            if z.step(dt, car_pos, &mut self.rng, 1.0, &self.engine_colliders)
                && self.phase == Phase::Driving
            {
                self.hp -= 6.0;
                z.note_attack();
                let at = car_pos + Vec3::new(0.0, 0.8, 0.0);
                pending_bursts.push((at, [1.0, 0.35, 0.1], 6));
            }
        }
        // Separation: living zombies shove each other apart so the horde
        // reads as a crowd instead of one stacked capsule.
        for i in 0..self.zombies.len() {
            for j in (i + 1)..self.zombies.len() {
                if !self.zombies[i].is_alive() || !self.zombies[j].is_alive() {
                    continue;
                }
                let (ax, az) = (self.zombies[i].pos.x, self.zombies[i].pos.z);
                let (bx, bz) = (self.zombies[j].pos.x, self.zombies[j].pos.z);
                let dx = bx - ax;
                let dz = bz - az;
                let dist2 = dx * dx + dz * dz;
                if dist2 < 0.95 * 0.95 {
                    // Exact overlap has no direction: shove along +X.
                    let d = dist2.sqrt().max(1e-4);
                    let push = (0.95 - d) * 0.5;
                    let (ux, uz) = if dist2 <= 1e-6 {
                        (1.0, 0.0)
                    } else {
                        (dx / d, dz / d)
                    };
                    self.zombies[i].pos.x -= ux * push;
                    self.zombies[i].pos.z -= uz * push;
                    self.zombies[j].pos.x += ux * push;
                    self.zombies[j].pos.z += uz * push;
                }
            }
        }
        for (at, color, n) in pending_bursts {
            self.burst(at, color, n);
        }

        // Pickups.
        let stats = self.stats();
        let mut pickup_bursts: Vec<(Vec3, [f32; 3], u32)> = Vec::new();
        for p in &mut self.pickups {
            if !p.active {
                p.respawn -= dt;
                if p.respawn <= 0.0 {
                    p.active = true;
                }
                continue;
            }
            let dx = p.pos.x - car_pos.x;
            let dz = p.pos.z - car_pos.z;
            if dx * dx + dz * dz < 2.3 * 2.3 {
                match p.kind {
                    PickupKind::Fuel => self.fuel = (self.fuel + 45.0).min(stats.fuel_max),
                    PickupKind::Repair => self.hp = (self.hp + 35.0).min(stats.max_hp),
                    PickupKind::Scrap => self.scrap += 18,
                }
                p.active = false;
                p.respawn = 18.0;
                let at = p.pos + Vec3::new(0.0, 0.8, 0.0);
                pickup_bursts.push((at, p.kind.color(), 12));
            }
        }
        for (at, color, n) in pickup_bursts {
            self.burst(at, color, n);
        }

        // Garage zones.
        if self.phase == Phase::Driving && car_speed < 2.0 {
            for pad in &self.garage_pads {
                let dx = pad.x - car_pos.x;
                let dz = pad.z - car_pos.z;
                if dx * dx + dz * dz < 5.5 * 5.5 {
                    self.phase = Phase::Garage;
                    self.car.speed = 0.0;
                    break;
                }
            }
        }

        if self.hp <= 0.0 {
            self.hp = 0.0;
            self.phase = Phase::GameOver;
            self.game_over_reason = "Wrecked";
        } else if self.fuel <= 0.0 && self.car.speed.abs() < 0.2 {
            self.phase = Phase::GameOver;
            self.game_over_reason = "Stranded — out of fuel";
        }
        self.sync_visuals();
    }

    pub fn sync_visuals(&mut self) {
        let root = self.car_entities.root;
        if let Some(e) = self.scene.entities.get_mut(root) {
            e.transform.position = self.car.pos + Vec3::new(0.0, 0.55, 0.0);
            e.transform.rotation = Vec3::new(0.0, self.car.yaw_deg, 0.0);
        }
        for (i, &w) in self.car_entities.wheels.iter().enumerate() {
            if let Some(e) = self.scene.entities.get_mut(w) {
                let steer = if i < 2 {
                    self.car.steer_visual_deg
                } else {
                    0.0
                };
                e.transform.rotation = Vec3::new(90.0, steer, 0.0);
            }
        }
        for z in &self.zombies {
            let visible = matches!(z.state, ZombieState::Alive | ZombieState::Dying(_));
            let (fall_deg, bob) = match z.state {
                ZombieState::Dying(t) => ((t * 2.2).min(1.0) * 84.0, 0.0),
                _ => (0.0, (z.bob_phase.sin().abs()) * 0.08),
            };
            if let Some(e) = self.scene.entities.get_mut(z.body) {
                e.visible = visible;
                e.transform.position = z.pos + Vec3::new(0.0, 0.58 + bob, 0.0);
                e.transform.rotation = Vec3::new(fall_deg, z.yaw_deg, 0.0);
            }
            if let Some(e) = self.scene.entities.get_mut(z.head) {
                e.visible = visible;
            }
            if let Some(e) = self.scene.entities.get_mut(z.mesh) {
                e.visible = visible;
            }
            for (arm, phase) in [(z.arm_l, 0.0f32), (z.arm_r, std::f32::consts::PI)] {
                if let Some(e) = self.scene.entities.get_mut(arm) {
                    e.visible = visible;
                    e.transform.rotation.x = 78.0 + (z.bob_phase * 2.0 + phase).sin() * 16.0;
                }
            }
        }
        for p in &self.pickups {
            if let Some(e) = self.scene.entities.get_mut(p.entity) {
                e.visible = p.active;
                let bob = (self.pickup_spin * 0.03).sin() * 0.15;
                e.transform.position = p.pos + Vec3::new(0.0, 0.55 + bob, 0.0);
                e.transform.rotation = Vec3::new(0.0, self.pickup_spin, 0.0);
            }
        }
        for (i, &sign) in self.garage_signs.iter().enumerate() {
            if let Some(e) = self.scene.entities.get_mut(sign) {
                let bob = (self.pickup_spin * 0.045 + i as f32 * 2.1).sin() * 0.25;
                e.transform.position.y = 3.4 + bob;
                e.transform.rotation.y = self.pickup_spin * 0.4 + i as f32 * 40.0;
            }
        }
    }

    pub fn smoke_summary(&self) -> String {
        format!(
            "deadwheels smoke: {}s, kills {}, scrap {}, car pos ({:.1},{:.1}) speed {:.1} m/s, hp {:.0}, fuel {:.0}, upgrades E{} A{} S{} T{}",
            self.elapsed,
            self.kills,
            self.scrap,
            self.car.pos.x,
            self.car.pos.z,
            self.car.speed,
            self.hp,
            self.fuel,
            self.upgrades.engine,
            self.upgrades.armor,
            self.upgrades.spikes,
            self.upgrades.tank,
        )
    }
}

fn push_away(pos: &mut Vec3, from: Vec3, min_dist: f32) {
    let dx = pos.x - from.x;
    let dz = pos.z - from.z;
    let dist = (dx * dx + dz * dz).sqrt().max(0.001);
    pos.x = from.x + dx / dist * min_dist;
    pos.z = from.z + dz / dist * min_dist;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::car::CarInput;

    fn drive(game: &mut Game, seconds: f32, input: CarInput) {
        let steps = (seconds * 60.0) as usize;
        for _ in 0..steps {
            game.update(1.0 / 60.0, input);
        }
    }

    #[test]
    fn driving_collects_scrap_and_kills() {
        let mut game = Game::new(42);
        // Park a live zombie right in front of the car, then drive into it.
        let car_pos = game.car.pos;
        let fwd = game.car.forward();
        let target = car_pos + fwd * 12.0;
        game.zombies[0].spawn(target, 0.0, false, &mut game.rng);
        drive(
            &mut game,
            3.0,
            CarInput {
                throttle: 1.0,
                ..Default::default()
            },
        );
        assert!(game.kills >= 1, "ram kill expected, kills={}", game.kills);
        assert!(game.scrap >= 12, "scrap from kill, got {}", game.scrap);
    }

    #[test]
    fn fuel_empty_strands_the_car() {
        let mut game = Game::new(7);
        game.fuel = 0.5;
        drive(
            &mut game,
            10.0,
            CarInput {
                throttle: 1.0,
                ..Default::default()
            },
        );
        assert_eq!(game.phase, Phase::GameOver);
        assert!(game.game_over_reason.contains("fuel"));
    }

    #[test]
    fn garage_buy_flow() {
        let mut game = Game::new(1);
        game.scrap = 200;
        // Teleport the car onto a garage pad and stop.
        game.car.pos = game.garage_pads[0];
        game.car.speed = 0.0;
        drive(&mut game, 0.2, CarInput::default());
        assert_eq!(game.phase, Phase::Garage);
        assert!(game.buy(Track::Engine));
        assert_eq!(game.upgrades.engine, 1);
        assert_eq!(game.scrap, 200 - 35);
        game.exit_garage();
        assert_eq!(game.phase, Phase::Driving);
    }

    #[test]
    fn sunset_lowers_the_sun() {
        let mut game = Game::new(3);
        let before = game.scene.world.sun_pitch;
        drive(
            &mut game,
            5.0,
            CarInput {
                throttle: 1.0,
                ..Default::default()
            },
        );
        assert!(game.scene.world.sun_pitch < before);
        assert!(game.scene.world.sun_pitch >= 3.0);
    }

    #[test]
    fn minimap_marks_the_car() {
        let game = Game::new(3);
        let rows = game.minimap_rows();
        assert_eq!(rows.len(), 9);
        assert!(rows.iter().all(|r| r.chars().count() == 9));
        assert_eq!(rows[4].chars().nth(4), Some('@'));
    }

    #[test]
    fn overlapping_zombies_separate() {
        let mut game = Game::new(11);
        let spot = game.car.pos + Vec3::new(10.0, 0.0, 0.0);
        game.zombies[0].spawn(spot, 0.0, false, &mut game.rng);
        game.zombies[1].spawn(spot, 0.0, false, &mut game.rng);
        game.update(1.0 / 60.0, CarInput::default());
        let a = game.zombies[0].pos;
        let b = game.zombies[1].pos;
        let dist = ((a.x - b.x).powi(2) + (a.z - b.z).powi(2)).sqrt();
        assert!(dist > 0.8, "zombies separated to {dist}");
    }

    #[test]
    fn save_roundtrip() {
        let mut game = Game::new(9);
        game.scrap = 123;
        game.upgrades.engine = 2;
        let dir = std::env::temp_dir();
        let path = dir.join(format!("deadwheels-test-{}.json", std::process::id()));
        game.set_save_path(path.clone());
        game.save().unwrap();
        let mut loaded = Game::new(9);
        loaded.set_save_path(path);
        assert!(loaded.load_save());
        assert_eq!(loaded.scrap, 123);
        assert_eq!(loaded.upgrades.engine, 2);
        let _ = std::fs::remove_file(loaded.save_path.clone().unwrap());
    }
}

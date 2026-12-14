//! Reusable first-person gameplay: movement, jumping, collectible sessions
//! and a ready-made neon arena level.
//!
//! This is the fast path from an empty editor scene to a playable prototype:
//! [`neon_arena`] builds a lit, collidable level out of primitives, and
//! [`GameSession`] owns the player, timer and pickups with a fixed-step,
//! framerate-independent update.

use crate::math::Vec3;
use crate::physics::{CharacterController, Collider};
use crate::scene::{Entity, GameplayRole, Primitive, Scene, TriggerAction, World};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Player AABB half-extents (0.7 m wide, 1.8 m tall).
pub const PLAYER_HALF: Vec3 = Vec3::new(0.35, 0.9, 0.35);
/// Gravity used by the arena session: snappier than the physical default.
pub const GAME_GRAVITY: f32 = -19.0;
const WALK_SPEED: f32 = 6.2;
const SPRINT_SPEED: f32 = 10.5;
const JUMP_SPEED: f32 = 7.4;
const FIXED_STEP: f32 = 1.0 / 120.0;
const EYE_OFFSET_Y: f32 = 0.72;

/// One frame of player input, in camera-relative axes (-1..=1).
#[derive(Clone, Copy, Debug, Default)]
pub struct PlayerInput {
    /// -1 = backward, +1 = forward.
    pub move_forward: f32,
    /// -1 = left, +1 = right.
    pub move_right: f32,
    pub sprint: bool,
    /// Edge-triggered: true only on the frame the jump key goes down.
    pub jump_pressed: bool,
}

/// First-person character controller on top of the AABB
/// [`CharacterController`]: smoothed acceleration, sprint, coyote time and
/// jump buffering so platforming feels right at any frame rate.
#[derive(Clone, Debug)]
pub struct PlayerController {
    pub body: CharacterController,
    /// Editor-camera yaw convention (0 looks down -Z). Degrees.
    pub yaw_deg: f32,
    /// Positive looks up. Degrees, clamped to +/-89 by [`Self::add_look`].
    pub pitch_deg: f32,
    pub horizontal_velocity: Vec3,
    coyote_timer: f32,
    jump_buffer: f32,
    step_acc: f32,
    sprinting: bool,
}

impl PlayerController {
    /// Spawn with feet at `feet`, facing `yaw_deg` (0 = -Z).
    pub fn new(feet: Vec3, yaw_deg: f32) -> Self {
        let mut p = Self {
            body: CharacterController::new(feet + Vec3::new(0.0, PLAYER_HALF.y, 0.0), PLAYER_HALF),
            yaw_deg,
            pitch_deg: 0.0,
            horizontal_velocity: Vec3::ZERO,
            coyote_timer: 0.0,
            jump_buffer: 0.0,
            step_acc: 0.0,
            sprinting: false,
        };
        p.body.step_height = 0.45;
        p
    }

    pub fn reset(&mut self, feet: Vec3, yaw_deg: f32) {
        *self = Self::new(feet, yaw_deg);
    }

    /// Full 3D look direction (unit).
    pub fn forward(&self) -> Vec3 {
        let yaw = self.yaw_deg.to_radians();
        let pitch = self.pitch_deg.to_radians();
        Vec3::new(
            -yaw.sin() * pitch.cos(),
            pitch.sin(),
            -yaw.cos() * pitch.cos(),
        )
    }

    /// Horizontal forward (movement basis).
    pub fn forward_horizontal(&self) -> Vec3 {
        let yaw = self.yaw_deg.to_radians();
        Vec3::new(-yaw.sin(), 0.0, -yaw.cos())
    }

    pub fn right(&self) -> Vec3 {
        let yaw = self.yaw_deg.to_radians();
        Vec3::new(yaw.cos(), 0.0, -yaw.sin())
    }

    /// Mouse look in pixels. Right/down motion turns right/down.
    pub fn add_look(&mut self, delta_x_px: f32, delta_y_px: f32) {
        const SENSITIVITY: f32 = 0.18;
        self.add_look_degrees(delta_x_px * SENSITIVITY, delta_y_px * SENSITIVITY);
    }

    /// Look by rotation deltas in degrees (gamepad sticks, `PadFrame`).
    pub fn add_look_degrees(&mut self, dx_deg: f32, dy_deg: f32) {
        self.yaw_deg = (self.yaw_deg - dx_deg).rem_euclid(360.0);
        self.pitch_deg = (self.pitch_deg - dy_deg).clamp(-89.0, 89.0);
    }

    /// Optional helper for callers that lower input on keydown instead of
    /// passing `jump_pressed` through [`PlayerInput`].
    pub fn queue_jump(&mut self) {
        self.jump_buffer = 0.12;
    }

    pub fn feet_position(&self) -> Vec3 {
        self.body.position - Vec3::new(0.0, PLAYER_HALF.y, 0.0)
    }

    pub fn eye_position(&self) -> Vec3 {
        self.body.position + Vec3::new(0.0, EYE_OFFSET_Y, 0.0)
    }

    pub fn horizontal_speed(&self) -> f32 {
        Vec3::new(self.horizontal_velocity.x, 0.0, self.horizontal_velocity.z).length()
    }

    pub fn is_sprinting(&self) -> bool {
        self.sprinting
    }

    /// Advance with an internal 120 Hz accumulator; at most 8 substeps run
    /// per call and any backlog is dropped (no spiral of death).
    pub fn update(&mut self, dt: f32, input: PlayerInput, colliders: &[Collider], gravity: f32) {
        if input.jump_pressed {
            self.jump_buffer = 0.12;
        }
        self.sprinting = input.sprint;
        self.step_acc += dt.clamp(0.0, 0.1);
        let mut steps = 0;
        while self.step_acc >= FIXED_STEP && steps < 8 {
            self.step(FIXED_STEP, &input, colliders, gravity);
            self.step_acc -= FIXED_STEP;
            steps += 1;
        }
        if steps == 8 {
            self.step_acc = 0.0;
        }
    }

    fn step(&mut self, dt: f32, input: &PlayerInput, colliders: &[Collider], gravity: f32) {
        // Jump: grounded or within coyote time, consuming the buffered press.
        let can_jump = self.body.grounded || self.coyote_timer > 0.0;
        if self.jump_buffer > 0.0 && can_jump {
            self.body.velocity_y = JUMP_SPEED;
            self.body.grounded = false;
            self.coyote_timer = 0.0;
            self.jump_buffer = 0.0;
        } else {
            self.jump_buffer = (self.jump_buffer - dt).max(0.0);
        }
        if self.body.grounded {
            self.coyote_timer = 0.12;
        } else {
            self.coyote_timer = (self.coyote_timer - dt).max(0.0);
        }

        let forward_amt = input.move_forward.clamp(-1.0, 1.0);
        let right_amt = input.move_right.clamp(-1.0, 1.0);
        let wish = self.forward_horizontal() * forward_amt + self.right() * right_amt;
        let wish_len = wish.length();
        let speed = if input.sprint {
            SPRINT_SPEED
        } else {
            WALK_SPEED
        };
        let desired = if wish_len > 1e-6 {
            wish.normalize() * speed * wish_len.min(1.0)
        } else {
            Vec3::ZERO
        };
        let rate = if self.body.grounded { 14.0 } else { 3.0 };
        let blend = 1.0 - (-rate * dt).exp();
        self.horizontal_velocity += (desired - self.horizontal_velocity) * blend;

        let delta = Vec3::new(
            self.horizontal_velocity.x * dt,
            0.0,
            self.horizontal_velocity.z * dt,
        );
        self.body.update(dt, delta, colliders, gravity);
        if self.body.grounded {
            self.coyote_timer = 0.12;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GamePhase {
    Playing,
    Paused,
    Won,
}

#[derive(Clone, Debug)]
pub struct Collectible {
    pub entity: usize,
    pub base_position: Vec3,
    pub base_rotation: Vec3,
    pub collected: bool,
}

#[derive(Clone, Debug, Default)]
pub struct GameUpdate {
    /// World positions of orbs collected this frame (for VFX).
    pub collected_positions: Vec<Vec3>,
    pub just_won: bool,
    /// True when a hazard reset the player to spawn this frame.
    pub hazard_hit: bool,
    /// Trigger entity indices entered this frame (effects already applied).
    pub trigger_entered: Vec<usize>,
    /// Trigger entity indices exited this frame.
    pub trigger_exited: Vec<usize>,
    /// `print` output from gameplay scripts this frame.
    pub script_prints: Vec<String>,
    /// `(entity name, pitch)` pairs whose `sound` should play once.
    pub script_sounds: Vec<(String, f32)>,
}

/// Tight axis-aligned half-extents for a box of `scale` yawed by `yaw_deg`
/// around Y: the AABB of the rotated box (vs. the oversized axis box).
fn yaw_half(scale: Vec3, yaw_deg: f32) -> Vec3 {
    let (s, c) = yaw_deg.to_radians().sin_cos();
    let ax = scale.x.abs() * 0.5;
    let az = scale.z.abs() * 0.5;
    Vec3::new(
        ax * c.abs() + az * s.abs(),
        scale.y.abs() * 0.5,
        ax * s.abs() + az * c.abs(),
    )
}

/// A sinusoidal mover: the entity oscillates
/// `offset * sin(2π·t/period)` around its authored position; its collider
/// (if any) follows and carries a standing player.
#[derive(Clone, Copy, Debug)]
pub struct MoverDef {
    pub entity: usize,
    pub base_position: Vec3,
    pub offset: Vec3,
    pub period: f32,
}

/// An enemy: chases the player within `range`, stops at `stop_distance`,
/// kills on contact. Home transform is restored on reset.
#[derive(Clone, Copy, Debug)]
pub struct EnemyDef {
    pub entity: usize,
    pub home_position: Vec3,
    pub home_yaw: f32,
    pub speed: f32,
    pub range: f32,
    pub stop_distance: f32,
}

/// A trigger volume: entity index plus its world AABB.
#[derive(Clone, Copy, Debug)]
pub struct TriggerVolume {
    pub entity: usize,
    pub center: Vec3,
    pub half: Vec3,
}

/// Script lifecycle sections for entity gameplay scripts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScriptSection {
    OnStart,
    OnUpdate,
    OnEnter,
    OnExit,
    OnPickup,
    OnHazard,
}

impl ScriptSection {
    fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "on_start" => Self::OnStart,
            "on_update" => Self::OnUpdate,
            "on_enter" => Self::OnEnter,
            "on_exit" => Self::OnExit,
            "on_pickup" => Self::OnPickup,
            "on_hazard" => Self::OnHazard,
            _ => return None,
        })
    }

    fn idx(self) -> usize {
        self as usize
    }

    const COUNT: usize = 6;
}

/// One parsed gameplay-script command. Entity references are by name
/// (single token, first match wins).
#[derive(Clone, Debug)]
pub enum ScriptCmd {
    Show(String),
    Hide(String),
    Toggle(String),
    Teleport(String),
    Win,
    Print(String),
    Move(String, Vec3),
    MoveDt(String, Vec3),
    SetPos(String, Vec3),
    Spin(String, f32),
    Sound(String, f32),
    /// Set the simulation rate (Unity's `Time.timeScale`), clamped 0..=4.
    TimeScale(f32),
    Prefab {
        prefab: String,
        at: String,
    },
}

/// Parse a gameplay script into per-section commands plus human-readable
/// errors (bad lines are skipped, the rest still runs). Grammar:
///
/// ```text
/// on_start:
///   print "hello"
///   show Door
/// on_update:
///   spin Lamp 90
///   move_dt Platform 1 0 0
/// on_enter:
///   hide Door
///   teleport Pad
/// ```
///
/// Commands: `show|hide|toggle <name>`, `teleport <name>`, `win`,
/// `print <text>`, `move <name> dx dy dz` (per firing),
/// `move_dt <name> dx dy dz` (units/sec, on_update),
/// `set_pos <name> x y z`, `spin <name> deg_per_sec` (on_update),
/// `sound <name> [pitch]`, `time_scale <rate>`, `prefab <PrefabName> <AnchorName>`.
pub fn parse_script(text: &str) -> (Vec<Vec<ScriptCmd>>, Vec<String>) {
    let mut sections: Vec<Vec<ScriptCmd>> = vec![Vec::new(); ScriptSection::COUNT];
    let mut errors = Vec::new();
    let mut current: Option<ScriptSection> = None;
    for (lineno, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(name) = line.strip_suffix(':') {
            match ScriptSection::from_name(name.trim()) {
                Some(s) => current = Some(s),
                None => errors.push(format!("line {}: unknown section '{name}:'", lineno + 1)),
            }
            continue;
        }
        let Some(section) = current else {
            errors.push(format!(
                "line {}: command outside a section (add on_start:/on_update:/…)",
                lineno + 1
            ));
            continue;
        };
        let tokens: Vec<&str> = line.split_whitespace().collect();
        let num = |i: usize, errors: &mut Vec<String>| -> Option<f32> {
            tokens.get(i).and_then(|t| t.parse().ok()).or_else(|| {
                errors.push(format!("line {}: expected a number", lineno + 1));
                None
            })
        };
        let name_arg = |errors: &mut Vec<String>| -> Option<String> {
            tokens.get(1).map(|s| s.to_string()).or_else(|| {
                errors.push(format!("line {}: missing entity name", lineno + 1));
                None
            })
        };
        let cmd = match tokens[0] {
            "show" => name_arg(&mut errors).map(ScriptCmd::Show),
            "hide" => name_arg(&mut errors).map(ScriptCmd::Hide),
            "toggle" => name_arg(&mut errors).map(ScriptCmd::Toggle),
            "teleport" => name_arg(&mut errors).map(ScriptCmd::Teleport),
            "sound" => match name_arg(&mut errors) {
                Some(n) => match tokens.get(2) {
                    Some(_) => num(2, &mut errors).map(|rate| ScriptCmd::Sound(n, rate)),
                    None => Some(ScriptCmd::Sound(n, 1.0)),
                },
                None => None,
            },
            "win" => Some(ScriptCmd::Win),
            "time_scale" => num(1, &mut errors).map(ScriptCmd::TimeScale),
            "print" => {
                let rest = line[5..].trim().trim_matches('"');
                Some(ScriptCmd::Print(rest.to_string()))
            }
            "spin" => match (name_arg(&mut errors), num(2, &mut errors)) {
                (Some(n), Some(d)) => Some(ScriptCmd::Spin(n, d)),
                _ => None,
            },
            "move" | "move_dt" | "set_pos" => {
                let parsed = (
                    name_arg(&mut errors),
                    num(2, &mut errors),
                    num(3, &mut errors),
                    num(4, &mut errors),
                );
                match parsed {
                    (Some(n), Some(x), Some(y), Some(z)) => Some(match tokens[0] {
                        "move" => ScriptCmd::Move(n, Vec3::new(x, y, z)),
                        "move_dt" => ScriptCmd::MoveDt(n, Vec3::new(x, y, z)),
                        _ => ScriptCmd::SetPos(n, Vec3::new(x, y, z)),
                    }),
                    _ => None,
                }
            }
            "prefab" => match (tokens.get(1), tokens.get(2)) {
                (Some(p), Some(a)) => Some(ScriptCmd::Prefab {
                    prefab: p.to_string(),
                    at: a.to_string(),
                }),
                _ => {
                    errors.push(format!(
                        "line {}: prefab needs <PrefabName> <AnchorName>",
                        lineno + 1
                    ));
                    None
                }
            },
            other => {
                errors.push(format!("line {}: unknown command '{other}'", lineno + 1));
                None
            }
        };
        if let Some(cmd) = cmd {
            sections[section.idx()].push(cmd);
        }
    }
    (sections, errors)
}

/// Just the parse errors for a gameplay script (empty = valid). Used by the
/// editor Inspector to flag problems inline.
pub fn script_errors(text: &str) -> Vec<String> {
    parse_script(text).1
}

#[derive(Clone, Debug)]
struct ScriptState {
    entity: usize,
    sections: Vec<Vec<ScriptCmd>>,
}

/// A playable level: the scene to render plus its collision/pickup data.
pub struct GameLevel {
    pub scene: Scene,
    pub colliders: Vec<Collider>,
    pub collectibles: Vec<Collectible>,
    pub spawn_feet: Vec3,
    pub spawn_yaw_deg: f32,
    /// Source entity per collider (parallel to `colliders`), so trigger
    /// show/hide effects can enable/disable collision per entity.
    pub collider_entities: Vec<Option<usize>>,
    /// Trigger volumes from [`GameplayRole::Trigger`] entities.
    pub triggers: Vec<TriggerVolume>,
    /// `(entity, visible)` snapshot for trigger targets, restored on reset.
    pub trigger_initial_visibility: Vec<(usize, bool)>,
    /// Sinusoidal movers (any visible non-spawn/pickup entity with a
    /// positive `mover_period` and non-zero offset).
    pub movers: Vec<MoverDef>,
    /// Hazard entity indices; touching one resets the player to spawn.
    pub hazards: Vec<usize>,
    /// Enemies (`GameplayRole::Enemy`).
    pub enemies: Vec<EnemyDef>,
    /// First `VehicleStart` marker as (feet position, yaw), if any.
    pub vehicle_spawn: Option<(Vec3, f32)>,
}

impl GameLevel {
    /// Turn an authored scene into a playable level using its gameplay tags.
    ///
    /// * an entity tagged [`GameplayRole::PlayerStart`] defines the spawn
    ///   position (feet) and initial yaw (its Y rotation);
    /// * entities tagged [`GameplayRole::Pickup`] become collectibles;
    /// * every other visible, collidable entity becomes an AABB collider
    ///   derived from its world transform and mesh scale;
    /// * entities tagged [`GameplayRole::Trigger`] become trigger volumes
    ///   (they do not collide; their action/target/once config is read from
    ///   the entity at fire time).
    ///
    /// Without a spawn marker the player starts at a safe default in front of
    /// the origin, so pressing Play on any scene is never a hard error.
    pub fn from_scene(scene: &Scene) -> Self {
        let mut colliders = Vec::new();
        let mut collider_entities: Vec<Option<usize>> = Vec::new();
        let mut collectibles = Vec::new();
        let mut triggers: Vec<TriggerVolume> = Vec::new();
        let mut movers: Vec<MoverDef> = Vec::new();
        let mut hazards: Vec<usize> = Vec::new();
        let mut enemies: Vec<EnemyDef> = Vec::new();
        let mut trigger_initial_visibility: Vec<(usize, bool)> = Vec::new();
        let mut spawn = None;
        let mut spawn_entity = None;
        let mut vehicle_spawn: Option<(Vec3, f32)> = None;
        let mut vehicle_entity = None;

        for (i, entity) in scene.entities.iter().enumerate() {
            if !entity.visible {
                continue;
            }
            let world = scene.world_transform(i);
            if !matches!(
                entity.gameplay,
                GameplayRole::PlayerStart | GameplayRole::Pickup
            ) && entity.mover_period > 0.0
                && entity.mover_offset.length() > 1e-6
            {
                movers.push(MoverDef {
                    entity: i,
                    base_position: entity.transform.position,
                    offset: entity.mover_offset,
                    period: entity.mover_period,
                });
            }
            match entity.gameplay {
                GameplayRole::PlayerStart => {
                    if spawn.is_none() {
                        spawn = Some((world.position, world.rotation.y));
                        spawn_entity = Some(i);
                    }
                    continue;
                }
                GameplayRole::Pickup => {
                    collectibles.push(Collectible {
                        entity: i,
                        base_position: world.position,
                        base_rotation: world.rotation,
                        collected: false,
                    });
                    continue;
                }
                GameplayRole::Trigger => {
                    let mut half = yaw_half(world.scale, world.rotation.y);
                    if matches!(
                        entity.mesh,
                        crate::scene::MeshSource::Primitive(Primitive::Plane)
                    ) {
                        half.y = half.y.max(0.05);
                    }
                    triggers.push(TriggerVolume {
                        entity: i,
                        center: world.position,
                        half,
                    });
                    if let Some(target) = entity.trigger_target
                        && !trigger_initial_visibility.iter().any(|(e, _)| *e == target)
                        && let Some(t) = scene.entities.get(target)
                    {
                        trigger_initial_visibility.push((target, t.visible));
                    }
                    continue;
                }
                GameplayRole::Hazard => {
                    hazards.push(i);
                    continue;
                }
                GameplayRole::Enemy => {
                    enemies.push(EnemyDef {
                        entity: i,
                        home_position: entity.transform.position,
                        home_yaw: entity.transform.rotation.y,
                        speed: entity.enemy_speed.max(0.0),
                        range: if entity.enemy_range > 0.0 {
                            entity.enemy_range
                        } else {
                            12.0
                        },
                        stop_distance: if entity.enemy_stop > 0.0 {
                            entity.enemy_stop
                        } else {
                            1.2
                        },
                    });
                    continue;
                }
                GameplayRole::VehicleStart => {
                    if vehicle_spawn.is_none() {
                        vehicle_spawn = Some((world.position, world.rotation.y));
                        vehicle_entity = Some(i);
                    }
                    continue;
                }
                GameplayRole::None => {}
            }
            if !entity.collides {
                continue;
            }
            let mut half = yaw_half(world.scale, world.rotation.y);
            // Flat primitives still need thickness so the player can stand on
            // a ground plane instead of falling through it.
            if matches!(
                entity.mesh,
                crate::scene::MeshSource::Primitive(Primitive::Plane)
            ) {
                half.y = half.y.max(0.05);
            }
            colliders.push(Collider {
                center: world.position,
                half,
            });
            collider_entities.push(Some(i));
        }

        let (spawn_feet, spawn_yaw_deg) = spawn
            .or(vehicle_spawn)
            .unwrap_or((Vec3::new(0.0, 2.0, 6.0), 0.0));
        let mut play_scene = scene.clone();
        // Spawn markers are authoring gizmos, not level geometry.
        for marker in [spawn_entity, vehicle_entity].into_iter().flatten() {
            if let Some(entity) = play_scene.entities.get_mut(marker) {
                entity.visible = false;
            }
        }
        Self {
            scene: play_scene,
            colliders,
            collectibles,
            spawn_feet,
            spawn_yaw_deg,
            collider_entities,
            triggers,
            trigger_initial_visibility,
            movers,
            hazards,
            enemies,
            vehicle_spawn,
        }
    }
}

/// Shortest-arc angle interpolation in degrees.
fn lerp_angle(a: f32, b: f32, t: f32) -> f32 {
    let d = (b - a + 180.0).rem_euclid(360.0) - 180.0;
    a + d * t
}

/// Per-mover runtime state.
#[derive(Clone, Copy, Debug)]
struct MoverState {
    def: MoverDef,
    collider: Option<usize>,
    prev: Vec3,
}

/// Per-trigger runtime state.
#[derive(Clone, Copy, Debug)]
struct TriggerState {
    volume: TriggerVolume,
    inside: bool,
    fired: bool,
}

/// Current save-file format version.
pub const SAVE_VERSION: u32 = 1;

/// A serializable snapshot of one run: player transform, elapsed time,
/// pickup collection, trigger arming and managed-target visibility.
/// Written as JSON via [`write_save`] / read back with [`read_save`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SaveData {
    pub version: u32,
    /// Player feet position.
    pub feet_position: Vec3,
    pub yaw_deg: f32,
    pub pitch_deg: f32,
    pub elapsed: f32,
    /// Per-collectible collected flags, in session order.
    pub collected: Vec<bool>,
    /// Per-trigger fired flags, in session order.
    pub trigger_fired: Vec<bool>,
    /// Current visibility of trigger-managed target entities.
    pub managed_visibility: Vec<(usize, bool)>,
    /// Hazard deaths this run (0 in saves written before this field).
    #[serde(default)]
    pub deaths: u32,
}

pub fn write_save(path: &Path, data: &SaveData) -> Result<(), String> {
    let json = serde_json::to_string_pretty(data).map_err(|e| e.to_string())?;
    std::fs::write(path, json).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

pub fn read_save(path: &Path) -> Result<SaveData, String> {
    let json = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    serde_json::from_str(&json).map_err(|e| format!("{}: {e}", path.display()))
}

/// Owns one run of a [`GameLevel`]: player, orbs, timer and phase.
#[derive(Clone, Debug)]
pub struct GameSession {
    pub player: PlayerController,
    pub colliders: Vec<Collider>,
    pub collectibles: Vec<Collectible>,
    pub elapsed: f32,
    pub final_time: Option<f32>,
    pub phase: GamePhase,
    /// Global simulation rate (`0` freezes, `1` real time, `>1` fast forward).
    pub time_scale: f32,
    /// Hazard resets this run.
    pub deaths: u32,
    spawn_feet: Vec3,
    spawn_yaw_deg: f32,
    /// Colliders as authored, restored when a trigger shows its target.
    base_colliders: Vec<Collider>,
    collider_entities: Vec<Option<usize>>,
    triggers: Vec<TriggerState>,
    trigger_initial_visibility: Vec<(usize, bool)>,
    movers: Vec<MoverState>,
    hazards: Vec<usize>,
    enemies: Vec<EnemyDef>,
    scripts: Vec<ScriptState>,
    script_started: bool,
    pending_script_prints: Vec<String>,
}

impl GameSession {
    pub fn from_level(level: GameLevel) -> Self {
        let mut collider_entities = level.collider_entities;
        collider_entities.resize(level.colliders.len(), None);
        let movers: Vec<MoverState> = level
            .movers
            .iter()
            .map(|&def| MoverState {
                def,
                collider: collider_entities
                    .iter()
                    .position(|e| *e == Some(def.entity)),
                prev: def.base_position,
            })
            .collect();
        let mut scripts: Vec<ScriptState> = Vec::new();
        let mut pending_script_prints: Vec<String> = Vec::new();
        for (i, entity) in level.scene.entities.iter().enumerate() {
            let Some(text) = &entity.script else { continue };
            let (sections, errors) = parse_script(text);
            for err in errors {
                pending_script_prints.push(format!("script error ({}): {err}", entity.name));
            }
            scripts.push(ScriptState {
                entity: i,
                sections,
            });
        }
        Self {
            player: PlayerController::new(level.spawn_feet, level.spawn_yaw_deg),
            base_colliders: level.colliders.clone(),
            colliders: level.colliders,
            collectibles: level.collectibles,
            elapsed: 0.0,
            final_time: None,
            phase: GamePhase::Playing,
            time_scale: 1.0,
            deaths: 0,
            spawn_feet: level.spawn_feet,
            spawn_yaw_deg: level.spawn_yaw_deg,
            collider_entities,
            triggers: level
                .triggers
                .into_iter()
                .map(|volume| TriggerState {
                    volume,
                    inside: false,
                    fired: false,
                })
                .collect(),
            trigger_initial_visibility: level.trigger_initial_visibility,
            movers,
            hazards: level.hazards,
            enemies: level.enemies,
            scripts,
            script_started: false,
            pending_script_prints,
        }
    }

    /// Advance exactly one frame while paused (editor step button / F10),
    /// then return to the paused phase unless the step won the level.
    pub fn step_frame(&mut self, dt: f32, input: PlayerInput, scene: &mut Scene) -> GameUpdate {
        if self.phase != GamePhase::Paused {
            return GameUpdate::default();
        }
        self.phase = GamePhase::Playing;
        let events = self.update(dt, input, scene);
        if self.phase == GamePhase::Playing {
            self.phase = GamePhase::Paused;
        }
        events
    }

    /// Clamp and set the simulation rate (0..=4).
    pub fn set_time_scale(&mut self, scale: f32) {
        self.time_scale = scale.clamp(0.0, 4.0);
    }

    /// Enable/disable collision for every collider sourced from `entity`.
    fn set_entity_solid(&mut self, entity: usize, solid: bool) {
        for (ci, src) in self.collider_entities.iter().enumerate() {
            if *src == Some(entity) {
                self.colliders[ci] = if solid {
                    // Restore, but respect an authored-invisible target whose
                    // base collider exists only when it was visible at build.
                    self.base_colliders[ci]
                } else {
                    // Park far underground: a zero-size box at the old spot
                    // could still snag the character controller.
                    Collider {
                        center: Vec3::new(0.0, -10_000.0, 0.0),
                        half: Vec3::ZERO,
                    }
                };
            }
        }
    }

    /// Apply one trigger firing. `scene` is the played scene copy; the
    /// trigger entity carries the action/target configuration.
    fn fire_trigger(&mut self, trigger_entity: usize, scene: &mut Scene, events: &mut GameUpdate) {
        let Some(trigger) = scene.entities.get(trigger_entity).cloned() else {
            return;
        };
        match trigger.trigger_action {
            TriggerAction::None => {}
            TriggerAction::WinLevel => {
                self.phase = GamePhase::Won;
                self.final_time = Some(self.elapsed);
                events.just_won = true;
            }
            TriggerAction::TeleportToTarget => {
                let dest = trigger
                    .trigger_target
                    .and_then(|t| scene.entities.get(t))
                    .unwrap_or(&trigger);
                self.player
                    .reset(dest.transform.position, dest.transform.rotation.y);
            }
            TriggerAction::ShowTarget | TriggerAction::HideTarget | TriggerAction::ToggleTarget => {
                let Some(target) = trigger.trigger_target else {
                    return;
                };
                let Some(entity) = scene.entities.get_mut(target) else {
                    return;
                };
                entity.visible = match trigger.trigger_action {
                    TriggerAction::ShowTarget => true,
                    TriggerAction::HideTarget => false,
                    _ => !entity.visible,
                };
                let visible = entity.visible;
                self.set_entity_solid(target, visible);
            }
        }
    }

    pub fn collected_count(&self) -> usize {
        self.collectibles.iter().filter(|c| c.collected).count()
    }

    pub fn total_count(&self) -> usize {
        self.collectibles.len()
    }

    pub fn reset(&mut self, scene: &mut Scene) {
        self.player.reset(self.spawn_feet, self.spawn_yaw_deg);
        self.elapsed = 0.0;
        self.final_time = None;
        self.phase = GamePhase::Playing;
        self.deaths = 0;
        self.script_started = false;
        for def in &self.enemies {
            if let Some(e) = scene.entities.get_mut(def.entity) {
                e.transform.position = def.home_position;
                e.transform.rotation.y = def.home_yaw;
            }
        }
        for m in &mut self.movers {
            m.prev = m.def.base_position;
            if let Some(e) = scene.entities.get_mut(m.def.entity) {
                e.transform.position = m.def.base_position;
            }
            if let Some(ci) = m.collider {
                self.colliders[ci] = self.base_colliders[ci];
            }
        }
        for t in &mut self.triggers {
            t.inside = false;
            t.fired = false;
        }
        for (entity, visible) in self.trigger_initial_visibility.clone() {
            if let Some(e) = scene.entities.get_mut(entity) {
                e.visible = visible;
            }
            self.set_entity_solid(entity, visible);
        }
        for c in &mut self.collectibles {
            c.collected = false;
            if let Some(e) = scene.entities.get_mut(c.entity) {
                e.visible = true;
                e.transform.position = c.base_position;
                e.transform.rotation = c.base_rotation;
            }
        }
    }

    /// Snapshot the run into a [`SaveData`] for [`Self::restore`].
    pub fn snapshot(&self, scene: &Scene) -> SaveData {
        SaveData {
            version: SAVE_VERSION,
            feet_position: self.player.feet_position(),
            yaw_deg: self.player.yaw_deg,
            pitch_deg: self.player.pitch_deg,
            elapsed: self.elapsed,
            collected: self.collectibles.iter().map(|c| c.collected).collect(),
            trigger_fired: self.triggers.iter().map(|t| t.fired).collect(),
            managed_visibility: self
                .trigger_initial_visibility
                .iter()
                .map(|(e, _)| {
                    (
                        *e,
                        scene.entities.get(*e).map(|en| en.visible).unwrap_or(true),
                    )
                })
                .collect(),
            deaths: self.deaths,
        }
    }

    /// Restore a snapshot: player transform/timer, pickups, trigger arming
    /// and managed visibility (+ their colliders). Length mismatches against
    /// a different level are tolerated (overlapping entries win).
    pub fn restore(&mut self, data: &SaveData, scene: &mut Scene) -> Result<(), String> {
        if data.version != SAVE_VERSION {
            return Err(format!(
                "unsupported save version {} (expected {SAVE_VERSION})",
                data.version
            ));
        }
        self.player.reset(data.feet_position, data.yaw_deg);
        self.player.pitch_deg = data.pitch_deg.clamp(-89.0, 89.0);
        self.elapsed = data.elapsed.max(0.0);
        self.phase = GamePhase::Playing;
        self.final_time = None;
        self.deaths = data.deaths;
        for (i, c) in self.collectibles.iter_mut().enumerate() {
            let collected = data.collected.get(i).copied().unwrap_or(false);
            c.collected = collected;
            if let Some(e) = scene.entities.get_mut(c.entity) {
                e.visible = !collected;
                if !collected {
                    e.transform.position = c.base_position;
                    e.transform.rotation = c.base_rotation;
                }
            }
        }
        for (i, t) in self.triggers.iter_mut().enumerate() {
            t.fired = data.trigger_fired.get(i).copied().unwrap_or(false);
            t.inside = false;
        }
        for (entity, visible) in &data.managed_visibility {
            if let Some(e) = scene.entities.get_mut(*entity) {
                e.visible = *visible;
            }
            self.set_entity_solid(*entity, *visible);
        }
        Ok(())
    }

    pub fn toggle_pause(&mut self) {
        self.phase = match self.phase {
            GamePhase::Playing => GamePhase::Paused,
            GamePhase::Paused => GamePhase::Playing,
            GamePhase::Won => GamePhase::Won,
        };
    }

    fn find_by_name(scene: &Scene, name: &str) -> Option<usize> {
        scene.entities.iter().position(|e| e.name == name)
    }

    /// Run one script section for `entity` (dt-scaled commands only move in
    /// on_update, where the real frame dt is passed).
    fn run_script_section(
        &mut self,
        entity: usize,
        section: ScriptSection,
        dt: f32,
        scene: &mut Scene,
        events: &mut GameUpdate,
    ) {
        let Some(state) = self.scripts.iter().find(|s| s.entity == entity) else {
            return;
        };
        let cmds = state.sections[section.idx()].clone();
        for cmd in cmds {
            match cmd {
                ScriptCmd::Print(text) => events.script_prints.push(text),
                ScriptCmd::Win => {
                    self.phase = GamePhase::Won;
                    self.final_time = Some(self.elapsed);
                    events.just_won = true;
                    return;
                }
                ScriptCmd::Sound(name, pitch) => events.script_sounds.push((name, pitch)),
                ScriptCmd::TimeScale(rate) => self.set_time_scale(rate),
                ScriptCmd::Show(ref name)
                | ScriptCmd::Hide(ref name)
                | ScriptCmd::Toggle(ref name) => {
                    let Some(idx) = Self::find_by_name(scene, name) else {
                        continue;
                    };
                    let Some(ent) = scene.entities.get_mut(idx) else {
                        continue;
                    };
                    ent.visible = if matches!(cmd, ScriptCmd::Show(_)) {
                        true
                    } else if matches!(cmd, ScriptCmd::Hide(_)) {
                        false
                    } else {
                        !ent.visible
                    };
                    let visible = ent.visible;
                    self.set_entity_solid(idx, visible);
                }
                ScriptCmd::Teleport(name) => {
                    let Some(idx) = Self::find_by_name(scene, &name) else {
                        continue;
                    };
                    let dest = &scene.entities[idx];
                    self.player
                        .reset(dest.transform.position, dest.transform.rotation.y);
                }
                ScriptCmd::Move(name, delta) => {
                    if let Some(idx) = Self::find_by_name(scene, &name) {
                        scene.entities[idx].transform.position += delta;
                    }
                }
                ScriptCmd::MoveDt(name, delta) => {
                    if dt > 0.0
                        && let Some(idx) = Self::find_by_name(scene, &name)
                    {
                        scene.entities[idx].transform.position += delta * dt;
                    }
                }
                ScriptCmd::SetPos(name, pos) => {
                    if let Some(idx) = Self::find_by_name(scene, &name) {
                        scene.entities[idx].transform.position = pos;
                    }
                }
                ScriptCmd::Spin(name, deg_per_sec) => {
                    if dt > 0.0
                        && let Some(idx) = Self::find_by_name(scene, &name)
                    {
                        scene.entities[idx].transform.rotation.y += deg_per_sec * dt;
                    }
                }
                ScriptCmd::Prefab { prefab, at } => {
                    let (Some(pi), Some(ai)) = (
                        scene.prefabs.iter().position(|p| p.name == prefab),
                        Self::find_by_name(scene, &at),
                    ) else {
                        continue;
                    };
                    let pos = scene.entities[ai].transform.position;
                    let created = scene.instantiate_prefab(pi, pos);
                    for idx in created {
                        let e = &scene.entities[idx];
                        if e.visible && e.collides && matches!(e.gameplay, GameplayRole::None) {
                            let w = scene.world_transform(idx);
                            let mut half = yaw_half(w.scale, w.rotation.y);
                            if matches!(
                                e.mesh,
                                crate::scene::MeshSource::Primitive(Primitive::Plane)
                            ) {
                                half.y = half.y.max(0.05);
                            }
                            let collider = Collider {
                                center: w.position,
                                half,
                            };
                            self.colliders.push(collider);
                            self.base_colliders.push(collider);
                            self.collider_entities.push(Some(idx));
                        }
                    }
                }
            }
            if self.phase != GamePhase::Playing {
                return;
            }
        }
    }

    /// Fixed-step player movement, orb animation and pickup checks.
    pub fn update(&mut self, dt: f32, input: PlayerInput, scene: &mut Scene) -> GameUpdate {
        let mut events = GameUpdate::default();
        if self.phase != GamePhase::Playing {
            return events;
        }
        let dt = (dt * self.time_scale.clamp(0.0, 4.0)).clamp(0.0, 0.1);

        // Gameplay scripts: on_start fires once per run (re-armed by reset).
        if !self.script_started {
            self.script_started = true;
            events.script_prints.append(&mut self.pending_script_prints);
            let owners: Vec<usize> = self.scripts.iter().map(|s| s.entity).collect();
            for e in owners {
                self.run_script_section(e, ScriptSection::OnStart, 0.0, scene, &mut events);
                if self.phase != GamePhase::Playing {
                    return events;
                }
            }
        }

        // Movers first: oscillate positions/colliders on the run clock and
        // carry a player standing on a moving platform.
        {
            let t = self.elapsed + dt;
            let mut carry = Vec3::ZERO;
            for m in &mut self.movers {
                let phase = (std::f32::consts::TAU * t / m.def.period).sin();
                let new_pos = m.def.base_position + m.def.offset * phase;
                let delta = new_pos - m.prev;
                if delta.length() > 1e-9 {
                    if let Some(ci) = m.collider {
                        let c = self.colliders[ci];
                        let feet = self.player.body.position.y - PLAYER_HALF.y;
                        let top = c.center.y + c.half.y;
                        let p = self.player.body.position;
                        let on_top = self.player.body.grounded
                            && (feet - top).abs() <= 0.2
                            && (p.x - c.center.x).abs() <= c.half.x + PLAYER_HALF.x
                            && (p.z - c.center.z).abs() <= c.half.z + PLAYER_HALF.z;
                        if on_top {
                            carry += delta;
                        }
                        self.colliders[ci].center += delta;
                    }
                    if let Some(e) = scene.entities.get_mut(m.def.entity) {
                        e.transform.position = new_pos;
                    }
                    m.prev = new_pos;
                }
            }
            if carry.length() > 1e-9 {
                self.player.body.position += carry;
            }
        }

        self.player.update(dt, input, &self.colliders, GAME_GRAVITY);
        self.elapsed += dt;

        // Enemies steer toward the player in the XZ plane within aggro
        // range and stop at their stop distance (movers set the absolute
        // position first, so patrol + chase compose without drift).
        for ei in 0..self.enemies.len() {
            let def = self.enemies[ei];
            let p = self.player.body.position;
            let Some(e) = scene.entities.get_mut(def.entity) else {
                continue;
            };
            let dx = p.x - e.transform.position.x;
            let dz = p.z - e.transform.position.z;
            let dist = (dx * dx + dz * dz).sqrt();
            if dist > def.range || dist < 1e-4 {
                continue;
            }
            let target_yaw = (-dx).atan2(-dz).to_degrees();
            let blend = 1.0 - (-10.0 * dt).exp();
            e.transform.rotation.y = lerp_angle(e.transform.rotation.y, target_yaw, blend);
            if def.speed > 0.0 && dist > def.stop_distance {
                let step = (def.speed * dt).min(dist - def.stop_distance);
                e.transform.position.x += dx / dist * step;
                e.transform.position.z += dz / dist * step;
            }
        }

        // Bob and spin the remaining orbs.
        for (i, c) in self.collectibles.iter().enumerate() {
            if c.collected {
                continue;
            }
            if let Some(e) = scene.entities.get_mut(c.entity) {
                e.transform.position = c.base_position
                    + Vec3::new(0.0, (self.elapsed * 2.2 + i as f32 * 0.7).sin() * 0.12, 0.0);
                e.transform.rotation.y = c.base_rotation.y + self.elapsed * 120.0;
            }
        }

        let center = self.player.body.position;
        let mut picked: Vec<usize> = Vec::new();
        for c in &mut self.collectibles {
            if c.collected {
                continue;
            }
            let Some(e) = scene.entities.get_mut(c.entity) else {
                continue;
            };
            if center.distance(e.transform.position) < 1.2 {
                c.collected = true;
                e.visible = false;
                events.collected_positions.push(c.base_position);
                picked.push(c.entity);
            }
        }
        for idx in picked {
            self.run_script_section(idx, ScriptSection::OnPickup, 0.0, scene, &mut events);
        }

        // Trigger volumes: edge-detect enter/exit against the body AABB and
        // fire effects on entry (teleports apply immediately).
        for ti in 0..self.triggers.len() {
            let volume = self.triggers[ti].volume;
            let p = self.player.body.position;
            let inside = (p.x - volume.center.x).abs() <= volume.half.x + PLAYER_HALF.x
                && (p.y - volume.center.y).abs() <= volume.half.y + PLAYER_HALF.y
                && (p.z - volume.center.z).abs() <= volume.half.z + PLAYER_HALF.z;
            let (was, fired, once) = {
                let t = &self.triggers[ti];
                let once = scene
                    .entities
                    .get(volume.entity)
                    .map(|e| e.trigger_once)
                    .unwrap_or(false);
                (t.inside, t.fired, once)
            };
            if inside && !was {
                self.triggers[ti].inside = true;
                events.trigger_entered.push(volume.entity);
                if !(once && fired) {
                    self.triggers[ti].fired = true;
                    self.fire_trigger(volume.entity, scene, &mut events);
                    self.run_script_section(
                        volume.entity,
                        ScriptSection::OnEnter,
                        0.0,
                        scene,
                        &mut events,
                    );
                }
            } else if !inside && was {
                self.triggers[ti].inside = false;
                events.trigger_exited.push(volume.entity);
                self.run_script_section(
                    volume.entity,
                    ScriptSection::OnExit,
                    0.0,
                    scene,
                    &mut events,
                );
            }
            if self.phase != GamePhase::Playing {
                break;
            }
        }

        // Hazards: touch = back to spawn, one death counted.
        for &hz in &self.hazards {
            let w = scene.world_transform(hz);
            let mut half = yaw_half(w.scale, w.rotation.y);
            half.y = half.y.max(0.05);
            let p = self.player.body.position;
            if (p.x - w.position.x).abs() <= half.x + PLAYER_HALF.x
                && (p.y - w.position.y).abs() <= half.y + PLAYER_HALF.y
                && (p.z - w.position.z).abs() <= half.z + PLAYER_HALF.z
            {
                self.deaths += 1;
                events.hazard_hit = true;
                self.player.reset(self.spawn_feet, self.spawn_yaw_deg);
                self.run_script_section(hz, ScriptSection::OnHazard, 0.0, scene, &mut events);
                break;
            }
        }

        // Enemy contact kills like a hazard (checked after steering).
        if !events.hazard_hit {
            for ei in 0..self.enemies.len() {
                let def = self.enemies[ei];
                let w = scene.world_transform(def.entity);
                let mut half = yaw_half(w.scale, w.rotation.y);
                half.y = half.y.max(0.05);
                let p = self.player.body.position;
                if (p.x - w.position.x).abs() <= half.x + PLAYER_HALF.x
                    && (p.y - w.position.y).abs() <= half.y + PLAYER_HALF.y
                    && (p.z - w.position.z).abs() <= half.z + PLAYER_HALF.z
                {
                    self.deaths += 1;
                    events.hazard_hit = true;
                    self.player.reset(self.spawn_feet, self.spawn_yaw_deg);
                    self.run_script_section(
                        def.entity,
                        ScriptSection::OnHazard,
                        0.0,
                        scene,
                        &mut events,
                    );
                    break;
                }
            }
        }

        // Per-frame script logic (dt-scaled commands move here).
        let owners: Vec<usize> = self.scripts.iter().map(|s| s.entity).collect();
        for e in owners {
            self.run_script_section(e, ScriptSection::OnUpdate, dt, scene, &mut events);
            if self.phase != GamePhase::Playing {
                break;
            }
        }

        if self.collectibles.iter().all(|c| c.collected) && !self.collectibles.is_empty() {
            self.phase = GamePhase::Won;
            self.final_time = Some(self.elapsed);
            events.just_won = true;
        }
        events
    }
}

struct LevelBuilder {
    scene: Scene,
    colliders: Vec<Collider>,
    collectibles: Vec<Collectible>,
}

impl LevelBuilder {
    #[allow(clippy::too_many_arguments)]
    fn entity(
        &mut self,
        name: &str,
        primitive: Primitive,
        position: Vec3,
        scale: Vec3,
        color: [f32; 3],
        emission: [f32; 3],
        roughness: f32,
        solid: bool,
    ) -> usize {
        let mut e = Entity::new(name, primitive, position);
        e.transform.scale = scale;
        e.color = color;
        e.emission = emission;
        e.roughness = roughness;
        let idx = self.scene.add(e);
        if solid {
            self.colliders.push(Collider {
                center: position,
                half: scale * 0.5,
            });
        }
        idx
    }

    fn orb(&mut self, position: Vec3, emission: [f32; 3]) {
        let idx = self.entity(
            "Orb",
            Primitive::Sphere,
            position,
            Vec3::splat(0.55),
            emission.map(|v| (v * 0.3).min(1.0)),
            emission,
            0.25,
            false,
        );
        self.collectibles.push(Collectible {
            entity: idx,
            base_position: position,
            base_rotation: Vec3::ZERO,
            collected: false,
        });
    }
}

/// The neon arena: a walled courtyard with stairs, platforms, glowing trim
/// and 12 orbs. Built entirely from instanced primitives behind the HDR
/// bloom pipeline, so it stays at a handful of draw calls.
pub fn neon_arena() -> GameLevel {
    let mut b = LevelBuilder {
        scene: Scene {
            name: "Neon Arena".to_string(),
            entities: Vec::new(),
            assets: Vec::new(),
            world: World {
                sun_yaw: 35.0,
                sun_pitch: 38.0,
                sun_intensity: 1.15,
                sun_color: [1.0, 0.82, 0.65],
                ambient_sky: [0.16, 0.22, 0.36],
                ambient_ground: [0.05, 0.06, 0.10],
                point_enabled: true,
                point_color: [1.0, 0.8, 0.6],
                point_power: 14.0,
                fog_color: [0.35, 0.42, 0.58],
                fog_density: 0.008,
                ..World::default()
            },
            selected: None,
            edit_meshes: Default::default(),
            animations: Vec::new(),
            prefabs: Vec::new(),
        },
        colliders: Vec::new(),
        collectibles: Vec::new(),
    };

    let slate = [0.13, 0.16, 0.24];
    let dark = [0.08, 0.10, 0.15];
    let cyan = [0.0, 2.2, 2.8];
    let magenta = [2.8, 0.3, 2.2];
    let amber = [3.0, 1.6, 0.3];

    // Ground and plaza.
    b.entity(
        "Ground",
        Primitive::Plane,
        Vec3::ZERO,
        Vec3::new(19.0, 1.0, 19.0),
        dark,
        [0.0; 3],
        0.9,
        false,
    );
    b.entity(
        "Plaza",
        Primitive::Cube,
        Vec3::new(0.0, 0.1, 0.0),
        Vec3::new(9.0, 0.2, 9.0),
        [0.15, 0.18, 0.25],
        [0.0; 3],
        0.8,
        true,
    );

    // Neon floor grid: cheap speed cues that stay under the bloom threshold.
    for i in -4..=4 {
        let t = i as f32 * 4.0;
        b.entity(
            "GridX",
            Primitive::Cube,
            Vec3::new(t, 0.03, 0.0),
            Vec3::new(0.06, 0.05, 31.0),
            [0.02, 0.12, 0.16],
            [0.0, 0.22, 0.28],
            0.5,
            false,
        );
        b.entity(
            "GridZ",
            Primitive::Cube,
            Vec3::new(0.0, 0.03, t),
            Vec3::new(31.0, 0.05, 0.06),
            [0.02, 0.12, 0.16],
            [0.0, 0.22, 0.28],
            0.5,
            false,
        );
    }

    // Spawn and finish pads.
    b.entity(
        "SpawnPad",
        Primitive::Cube,
        Vec3::new(0.0, 0.06, 12.0),
        Vec3::new(3.0, 0.12, 3.0),
        [0.05, 0.3, 0.35],
        [0.0, 0.7, 0.9],
        0.6,
        true,
    );
    b.entity(
        "FinishPad",
        Primitive::Cube,
        Vec3::new(0.0, 0.06, -13.0),
        Vec3::new(5.0, 0.12, 3.0),
        [0.35, 0.05, 0.30],
        [0.9, 0.0, 0.7],
        0.6,
        true,
    );

    // Perimeter walls with emissive top trim and corner towers.
    for (pos, scale) in [
        (Vec3::new(0.0, 1.2, -16.0), Vec3::new(33.0, 2.4, 1.0)),
        (Vec3::new(0.0, 1.2, 16.0), Vec3::new(33.0, 2.4, 1.0)),
        (Vec3::new(-16.0, 1.2, 0.0), Vec3::new(1.0, 2.4, 33.0)),
        (Vec3::new(16.0, 1.2, 0.0), Vec3::new(1.0, 2.4, 33.0)),
    ] {
        b.entity(
            "Wall",
            Primitive::Cube,
            pos,
            scale,
            slate,
            [0.0; 3],
            0.85,
            true,
        );
    }
    for (pos, scale, glow) in [
        (
            Vec3::new(0.0, 2.5, -16.0),
            Vec3::new(33.0, 0.18, 0.3),
            magenta,
        ),
        (Vec3::new(0.0, 2.5, 16.0), Vec3::new(33.0, 0.18, 0.3), cyan),
        (Vec3::new(-16.0, 2.5, 0.0), Vec3::new(0.3, 0.18, 33.0), cyan),
        (
            Vec3::new(16.0, 2.5, 0.0),
            Vec3::new(0.3, 0.18, 33.0),
            magenta,
        ),
    ] {
        b.entity(
            "WallTrim",
            Primitive::Cube,
            pos,
            scale,
            glow.map(|v| v * 0.3),
            glow,
            0.4,
            false,
        );
    }
    for sx in [-15.0, 15.0] {
        for sz in [-15.0, 15.0] {
            b.entity(
                "Tower",
                Primitive::Cube,
                Vec3::new(sx, 2.0, sz),
                Vec3::new(2.0, 4.0, 2.0),
                slate,
                [0.0; 3],
                0.85,
                true,
            );
            b.entity(
                "TowerLight",
                Primitive::Sphere,
                Vec3::new(sx, 4.3, sz),
                Vec3::splat(0.7),
                [0.3, 0.3, 0.4],
                amber,
                0.3,
                false,
            );
        }
    }

    // West staircase up to a viewpoint platform.
    b.entity(
        "Steps1",
        Primitive::Cube,
        Vec3::new(-11.0, 0.25, -1.0),
        Vec3::new(4.0, 0.5, 2.5),
        slate,
        [0.0; 3],
        0.8,
        true,
    );
    b.entity(
        "Steps2",
        Primitive::Cube,
        Vec3::new(-11.0, 0.5, -3.5),
        Vec3::new(4.0, 1.0, 2.5),
        slate,
        [0.0; 3],
        0.8,
        true,
    );
    b.entity(
        "Steps3",
        Primitive::Cube,
        Vec3::new(-11.0, 0.75, -6.0),
        Vec3::new(4.0, 1.5, 2.5),
        slate,
        [0.0; 3],
        0.8,
        true,
    );
    b.entity(
        "ViewPlatform",
        Primitive::Cube,
        Vec3::new(-11.0, 0.75, -9.5),
        Vec3::new(5.0, 1.5, 4.0),
        [0.20, 0.24, 0.34],
        [0.0; 3],
        0.8,
        true,
    );

    // East floating platforms linked by a mid step.
    b.entity(
        "EastPlatform1",
        Primitive::Cube,
        Vec3::new(10.0, 0.6, -2.0),
        Vec3::new(4.0, 1.2, 3.0),
        slate,
        [0.0; 3],
        0.8,
        true,
    );
    b.entity(
        "EastStep",
        Primitive::Cube,
        Vec3::new(10.0, 0.8, -4.8),
        Vec3::new(3.0, 1.6, 2.2),
        slate,
        [0.0; 3],
        0.8,
        true,
    );
    b.entity(
        "EastPlatform2",
        Primitive::Cube,
        Vec3::new(10.0, 1.0, -7.5),
        Vec3::new(3.5, 2.0, 3.0),
        slate,
        [0.0; 3],
        0.8,
        true,
    );

    // Central pillars (obstacles with glowing tips) and the finish ring.
    for (x, z) in [(-3.0, -3.0), (3.0, -3.0), (-3.0, 3.0), (3.0, 3.0)] {
        b.entity(
            "Pillar",
            Primitive::Cone,
            Vec3::new(x, 1.5, z),
            Vec3::new(1.4, 3.0, 1.4),
            [0.22, 0.26, 0.36],
            [0.0; 3],
            0.7,
            true,
        );
        b.entity(
            "PillarTip",
            Primitive::Sphere,
            Vec3::new(x, 3.2, z),
            Vec3::splat(0.45),
            [0.3, 0.9, 1.0],
            cyan,
            0.3,
            false,
        );
    }
    let ring = b.entity(
        "FinishRing",
        Primitive::Torus,
        Vec3::new(0.0, 2.4, -13.5),
        Vec3::splat(2.4),
        magenta.map(|v| v * 0.3),
        magenta,
        0.35,
        false,
    );
    // Torus primitives lie in the XZ plane; stand the finish ring up to face spawn.
    b.scene.entities[ring].transform.rotation.x = 90.0;
    b.entity(
        "FinishPillarL",
        Primitive::Cube,
        Vec3::new(-2.6, 1.4, -13.5),
        Vec3::new(0.8, 2.8, 0.8),
        slate,
        [0.0; 3],
        0.8,
        true,
    );
    b.entity(
        "FinishPillarR",
        Primitive::Cube,
        Vec3::new(2.6, 1.4, -13.5),
        Vec3::new(0.8, 2.8, 0.8),
        slate,
        [0.0; 3],
        0.8,
        true,
    );

    // Twelve orbs: a route from spawn, up both staircases, to the finish.
    for (pos, glow) in [
        (Vec3::new(0.0, 1.4, 9.0), cyan),
        (Vec3::new(-5.0, 1.3, 5.0), cyan),
        (Vec3::new(5.0, 1.3, 5.0), cyan),
        (Vec3::new(-11.0, 1.1, -1.0), amber),
        (Vec3::new(-11.0, 1.6, -3.5), amber),
        (Vec3::new(-11.0, 2.1, -6.0), amber),
        (Vec3::new(-11.0, 2.1, -9.5), amber),
        (Vec3::new(10.0, 1.8, -2.0), magenta),
        (Vec3::new(10.0, 2.2, -4.8), magenta),
        (Vec3::new(10.0, 2.6, -7.5), magenta),
        (Vec3::new(0.0, 1.4, -6.0), cyan),
        (Vec3::new(0.0, 2.0, -13.0), magenta),
    ] {
        b.orb(pos, glow);
    }

    let collider_count = b.colliders.len();
    GameLevel {
        scene: b.scene,
        colliders: b.colliders,
        collectibles: b.collectibles,
        spawn_feet: Vec3::new(0.0, 0.12, 12.0),
        spawn_yaw_deg: 0.0,
        collider_entities: vec![None; collider_count],
        triggers: Vec::new(),
        trigger_initial_visibility: Vec::new(),
        movers: Vec::new(),
        hazards: Vec::new(),
        enemies: Vec::new(),
        vehicle_spawn: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_player(player: &mut PlayerController, input: PlayerInput, seconds: f32) {
        let dt = 1.0 / 60.0;
        let steps = (seconds / dt) as usize;
        for _ in 0..steps {
            player.update(dt, input, &[], GAME_GRAVITY);
        }
    }

    #[test]
    fn sprint_is_faster_than_walk_and_yaw_turns_right() {
        let mut walk = PlayerController::new(Vec3::ZERO, 0.0);
        run_player(
            &mut walk,
            PlayerInput {
                move_forward: 1.0,
                ..Default::default()
            },
            1.0,
        );
        let mut sprint = PlayerController::new(Vec3::ZERO, 0.0);
        run_player(
            &mut sprint,
            PlayerInput {
                move_forward: 1.0,
                sprint: true,
                ..Default::default()
            },
            1.0,
        );
        assert!(sprint.feet_position().z < walk.feet_position().z - 2.0);
        assert!(sprint.horizontal_speed() > walk.horizontal_speed() + 2.0);

        // Mouse right (positive dx) turns the -Z heading toward +X (right).
        let mut p = PlayerController::new(Vec3::ZERO, 0.0);
        p.add_look(500.0, 0.0);
        assert!(
            p.forward_horizontal().x > 0.9,
            "forward = {:?}",
            p.forward_horizontal()
        );
        p.add_look(0.0, -1000.0);
        assert!(p.pitch_deg > 80.0);
    }

    #[test]
    fn jump_leaves_ground_and_lands() {
        let mut p = PlayerController::new(Vec3::ZERO, 0.0);
        // Settle first so grounded/coyote are primed.
        run_player(&mut p, PlayerInput::default(), 0.1);
        assert!(p.body.grounded);
        p.update(
            1.0 / 60.0,
            PlayerInput {
                jump_pressed: true,
                ..Default::default()
            },
            &[],
            GAME_GRAVITY,
        );
        run_player(&mut p, PlayerInput::default(), 0.25);
        assert!(
            p.feet_position().y > 0.5,
            "feet y = {}",
            p.feet_position().y
        );
        run_player(&mut p, PlayerInput::default(), 1.5);
        assert!(p.body.grounded);
        assert!(p.feet_position().y.abs() < 0.05);
    }

    #[test]
    fn wall_blocks_forward_movement() {
        let mut p = PlayerController::new(Vec3::new(0.0, 0.0, 0.0), 0.0);
        let wall = Collider {
            center: Vec3::new(0.0, 1.0, -3.0),
            half: Vec3::new(2.0, 2.0, 0.5),
        };
        let dt = 1.0 / 60.0;
        for _ in 0..120 {
            p.update(
                dt,
                PlayerInput {
                    move_forward: 1.0,
                    ..Default::default()
                },
                &[wall],
                GAME_GRAVITY,
            );
        }
        let feet = p.feet_position();
        assert!(
            feet.z > -2.6,
            "player tunneled into the wall: z = {}",
            feet.z
        );
        assert!(
            feet.z < -1.0,
            "player never approached the wall: z = {}",
            feet.z
        );
    }

    #[test]
    fn scene_gameplay_tags_build_a_level() {
        let mut scene = Scene::demo();
        let spawn = Entity {
            gameplay: GameplayRole::PlayerStart,
            ..Entity::new("Spawn", Primitive::Cube, Vec3::new(1.0, 0.0, 4.0))
        };
        let spawn = Entity {
            transform: crate::scene::Transform {
                rotation: Vec3::new(0.0, 90.0, 0.0),
                ..spawn.transform
            },
            ..spawn
        };
        scene.add(spawn);
        let pickup = Entity {
            gameplay: GameplayRole::Pickup,
            ..Entity::new("Coin", Primitive::Sphere, Vec3::new(2.0, 1.0, 0.0))
        };
        scene.add(pickup);
        let ghost = Entity {
            collides: false,
            ..Entity::new("Ghost", Primitive::Cube, Vec3::new(0.0, 0.0, 0.0))
        };
        scene.add(ghost);

        let level = GameLevel::from_scene(&scene);
        assert_eq!(level.spawn_feet, Vec3::new(1.0, 0.0, 4.0));
        assert_eq!(level.spawn_yaw_deg, 90.0);
        assert_eq!(level.collectibles.len(), 1);
        assert_eq!(level.collectibles[0].entity, 4);
        // Ground + Cube + Sphere collide; the spawn, pickup and ghost do not.
        assert_eq!(level.colliders.len(), 3);
        assert_eq!(level.scene.entities.len(), scene.entities.len());

        // A scene without a spawn marker still yields a playable level.
        let plain = Scene::demo();
        let level = GameLevel::from_scene(&plain);
        assert_eq!(level.spawn_feet, Vec3::new(0.0, 2.0, 6.0));
        assert_eq!(level.collectibles.len(), 0);
    }

    #[test]
    fn triggers_become_volumes_not_colliders() {
        let mut scene = Scene::demo();
        scene.entities[1].transform.position = Vec3::new(5.0, 0.5, 0.0);
        let trigger = Entity {
            gameplay: GameplayRole::Trigger,
            trigger_action: TriggerAction::ToggleTarget,
            trigger_target: Some(1),
            trigger_once: true,
            ..Entity::new("DoorTrigger", Primitive::Cube, Vec3::new(0.0, 1.0, 0.0))
        };
        let mut trigger = trigger;
        trigger.transform.scale = Vec3::splat(2.0);
        scene.add(trigger);

        let level = GameLevel::from_scene(&scene);
        assert_eq!(level.triggers.len(), 1);
        assert_eq!(level.triggers[0].entity, 3);
        assert_eq!(level.triggers[0].center, Vec3::new(0.0, 1.0, 0.0));
        assert_eq!(level.triggers[0].half, Vec3::splat(1.0));
        // Ground + Cube + Sphere collide; the trigger does not.
        assert_eq!(level.colliders.len(), 3);
        assert!(level.collider_entities.contains(&Some(1)));
        assert_eq!(level.trigger_initial_visibility, vec![(1, true)]);
    }

    #[test]
    fn trigger_toggles_target_once_and_reset_restores() {
        let mut scene = Scene::demo();
        scene.entities[1].transform.position = Vec3::new(5.0, 0.5, 0.0);
        scene.add(Entity {
            gameplay: GameplayRole::PlayerStart,
            ..Entity::new("Spawn", Primitive::Cube, Vec3::new(0.0, 0.6, 0.0))
        });
        let mut trigger = Entity {
            gameplay: GameplayRole::Trigger,
            trigger_action: TriggerAction::ToggleTarget,
            trigger_target: Some(1),
            trigger_once: true,
            ..Entity::new("DoorTrigger", Primitive::Cube, Vec3::new(0.0, 1.0, 0.0))
        };
        trigger.transform.scale = Vec3::splat(3.0);
        scene.add(trigger);

        let level = GameLevel::from_scene(&scene);
        let mut play = level.scene.clone();
        let mut session = GameSession::from_level(level);
        let cube_collider = session
            .collider_entities
            .iter()
            .position(|e| *e == Some(1))
            .unwrap();

        // Spawn sits inside the trigger: first frame enters and toggles.
        let ev = session.update(1.0 / 60.0, PlayerInput::default(), &mut play);
        assert_eq!(ev.trigger_entered, vec![4]);
        assert!(!play.entities[1].visible);
        assert_eq!(session.colliders[cube_collider].center.y, -10_000.0);

        // Leaving reports exit; re-entering does not refire (once=true).
        session.player.body.position += Vec3::new(50.0, 0.0, 0.0);
        let ev = session.update(1.0 / 60.0, PlayerInput::default(), &mut play);
        assert_eq!(ev.trigger_exited, vec![4]);
        session.player.body.position = Vec3::new(0.0, 0.6 + PLAYER_HALF.y, 0.0);
        let ev = session.update(1.0 / 60.0, PlayerInput::default(), &mut play);
        assert_eq!(ev.trigger_entered, vec![4]);
        assert!(!play.entities[1].visible, "once-trigger must not refire");

        // Reset restores visibility + collider and re-arms the trigger.
        session.reset(&mut play);
        assert!(play.entities[1].visible);
        assert_eq!(
            session.colliders[cube_collider].center,
            Vec3::new(5.0, 0.5, 0.0)
        );
        let ev = session.update(1.0 / 60.0, PlayerInput::default(), &mut play);
        assert_eq!(ev.trigger_entered, vec![4]);
        assert!(!play.entities[1].visible);
    }

    #[test]
    fn trigger_teleports_and_wins() {
        // Teleport: spawn inside the trigger, destination elsewhere.
        let mut scene = Scene::demo();
        scene.add(Entity {
            gameplay: GameplayRole::PlayerStart,
            ..Entity::new("Spawn", Primitive::Cube, Vec3::new(0.0, 0.6, 0.0))
        });
        let mut dest = Entity::new("Pad", Primitive::Cube, Vec3::new(5.0, 0.0, 5.0));
        dest.transform.rotation.y = 90.0;
        scene.add(dest);
        let mut trigger = Entity {
            gameplay: GameplayRole::Trigger,
            trigger_action: TriggerAction::TeleportToTarget,
            trigger_target: Some(4),
            ..Entity::new("Teleporter", Primitive::Cube, Vec3::new(0.0, 1.0, 0.0))
        };
        trigger.transform.scale = Vec3::splat(3.0);
        scene.add(trigger);

        let level = GameLevel::from_scene(&scene);
        let mut play = level.scene.clone();
        let mut session = GameSession::from_level(level);
        let ev = session.update(1.0 / 60.0, PlayerInput::default(), &mut play);
        assert_eq!(ev.trigger_entered, vec![5]);
        assert_eq!(session.player.feet_position(), Vec3::new(5.0, 0.0, 5.0));
        assert_eq!(session.player.yaw_deg, 90.0);

        // Win: entering a WinLevel trigger finishes the run.
        let mut scene = Scene::demo();
        scene.add(Entity {
            gameplay: GameplayRole::PlayerStart,
            ..Entity::new("Spawn", Primitive::Cube, Vec3::new(0.0, 0.6, 0.0))
        });
        let mut goal = Entity {
            gameplay: GameplayRole::Trigger,
            trigger_action: TriggerAction::WinLevel,
            ..Entity::new("Goal", Primitive::Cube, Vec3::new(0.0, 1.0, 0.0))
        };
        goal.transform.scale = Vec3::splat(3.0);
        scene.add(goal);

        let level = GameLevel::from_scene(&scene);
        let mut play = level.scene.clone();
        let mut session = GameSession::from_level(level);
        let ev = session.update(1.0 / 60.0, PlayerInput::default(), &mut play);
        assert!(ev.just_won);
        assert_eq!(session.phase, GamePhase::Won);
        assert!(session.final_time.is_some());
    }

    #[test]
    fn save_snapshot_restores_run_and_file_roundtrip() {
        let level = neon_arena();
        let mut scene = level.scene.clone();
        let mut session = GameSession::from_level(level);
        session.player.reset(Vec3::new(1.0, 0.5, 2.0), 45.0);
        session.player.pitch_deg = 10.0;
        session.elapsed = 12.5;
        session.collectibles[0].collected = true;
        session.deaths = 3;
        let orb = session.collectibles[0].entity;
        scene.entities[orb].visible = false;
        let data = session.snapshot(&scene);
        assert_eq!(data.version, SAVE_VERSION);
        assert_eq!(data.collected.iter().filter(|c| **c).count(), 1);

        let level2 = neon_arena();
        let mut scene2 = level2.scene.clone();
        let mut session2 = GameSession::from_level(level2);
        session2.restore(&data, &mut scene2).unwrap();
        assert_eq!(session2.collected_count(), 1);
        assert!(!scene2.entities[orb].visible);
        assert_eq!(session2.player.feet_position(), Vec3::new(1.0, 0.5, 2.0));
        assert_eq!(session2.player.yaw_deg, 45.0);
        assert_eq!(session2.player.pitch_deg, 10.0);
        assert_eq!(session2.elapsed, 12.5);
        assert_eq!(session2.phase, GamePhase::Playing);
        assert_eq!(session2.deaths, 3);

        // File roundtrip + version guard.
        let path = std::env::temp_dir().join(format!("nex-save-test-{}.json", std::process::id()));
        crate::game::write_save(&path, &data).unwrap();
        let loaded = crate::game::read_save(&path).unwrap();
        assert_eq!(loaded, data);
        let _ = std::fs::remove_file(&path);
        let mut future = data.clone();
        future.version = 99;
        assert!(session2.restore(&future, &mut scene2).is_err());
    }

    #[test]
    fn mover_oscillates_and_carries_player() {
        let mut scene = Scene::demo();
        scene.entities[0].transform.position.y = -2.0; // safety floor far below
        scene.entities[1].transform.position = Vec3::new(5.0, 0.5, 0.0);
        scene.entities[2].transform.position = Vec3::new(6.0, 0.75, -0.5);
        let mut platform = Entity::new("Platform", Primitive::Cube, Vec3::new(0.0, 0.5, 0.0));
        platform.transform.scale = Vec3::new(3.0, 0.5, 3.0);
        platform.mover_offset = Vec3::new(2.0, 0.0, 0.0);
        platform.mover_period = 2.0;
        scene.add(platform);
        scene.add(Entity {
            gameplay: GameplayRole::PlayerStart,
            ..Entity::new("Spawn", Primitive::Cube, Vec3::new(0.0, 0.75, 0.0))
        });

        let level = GameLevel::from_scene(&scene);
        assert_eq!(level.movers.len(), 1);
        assert_eq!(level.movers[0].entity, 3);
        let mut play = level.scene.clone();
        let mut session = GameSession::from_level(level);

        // Half a period: sin(pi/2) = 1, platform and rider both at x=+2.
        for _ in 0..30 {
            session.update(1.0 / 60.0, PlayerInput::default(), &mut play);
        }
        assert!(
            (play.entities[3].transform.position.x - 2.0).abs() < 0.05,
            "platform x = {}",
            play.entities[3].transform.position.x
        );
        let feet = session.player.feet_position();
        assert!(feet.x > 1.7, "carried player feet x = {}", feet.x);
        assert!(session.player.body.grounded);
    }

    #[test]
    fn hazard_resets_to_spawn_and_counts_death() {
        let mut scene = Scene::demo();
        scene.entities[0].transform.position.y = -2.0;
        scene.add(Entity {
            gameplay: GameplayRole::PlayerStart,
            ..Entity::new("Spawn", Primitive::Cube, Vec3::new(0.0, 0.6, 0.0))
        });
        let mut hazard = Entity {
            gameplay: GameplayRole::Hazard,
            ..Entity::new("Spikes", Primitive::Cube, Vec3::new(0.0, 1.2, 0.0))
        };
        hazard.transform.scale = Vec3::splat(2.0);
        scene.add(hazard);

        let level = GameLevel::from_scene(&scene);
        assert_eq!(level.hazards, vec![4]);
        // Hazard never becomes a collider.
        assert!(!level.collider_entities.contains(&Some(4)));
        let mut play = level.scene.clone();
        let mut session = GameSession::from_level(level);
        let ev = session.update(1.0 / 60.0, PlayerInput::default(), &mut play);
        assert!(ev.hazard_hit);
        assert_eq!(session.deaths, 1);
        assert_eq!(session.player.feet_position(), Vec3::new(0.0, 0.6, 0.0));
    }

    #[test]
    fn script_on_start_hides_and_on_update_spins() {
        let mut scene = Scene::demo();
        scene.entities[0].transform.position.y = -2.0;
        let mut spawn = Entity {
            gameplay: GameplayRole::PlayerStart,
            script: Some("on_start:\n  hide Cube\non_update:\n  spin Sphere 90".to_string()),
            ..Entity::new("Spawn", Primitive::Cube, Vec3::new(0.0, 0.6, 0.0))
        };
        spawn.collides = false;
        scene.add(spawn);

        let level = GameLevel::from_scene(&scene);
        let mut play = level.scene.clone();
        let mut session = GameSession::from_level(level);
        for _ in 0..30 {
            session.update(1.0 / 60.0, PlayerInput::default(), &mut play);
        }
        assert!(!play.entities[1].visible, "on_start hid the Cube");
        let cube_collider = session
            .collider_entities
            .iter()
            .position(|e| *e == Some(1))
            .unwrap();
        assert_eq!(session.colliders[cube_collider].center.y, -10_000.0);
        let rot = play.entities[2].transform.rotation.y;
        assert!(
            (rot - 45.0).abs() < 1.0,
            "Sphere spun ~45° in 0.5s, got {rot}"
        );
    }

    #[test]
    fn script_time_scale_sets_the_run_clock_rate() {
        let (sections, errors) = parse_script("on_start:\n  time_scale 0.5");
        assert!(errors.is_empty(), "{errors:?}");
        assert!(matches!(
            sections[ScriptSection::OnStart.idx()].as_slice(),
            [ScriptCmd::TimeScale(r)] if (*r - 0.5).abs() < 1e-6
        ));

        let mut scene = Scene::demo();
        scene.entities[0].transform.position.y = -2.0;
        let mut spawn = Entity {
            gameplay: GameplayRole::PlayerStart,
            script: Some("on_start:\n  time_scale 2".to_string()),
            ..Entity::new("Spawn", Primitive::Cube, Vec3::new(0.0, 0.6, 0.0))
        };
        spawn.collides = false;
        scene.add(spawn);

        let level = GameLevel::from_scene(&scene);
        let mut play = level.scene.clone();
        let mut session = GameSession::from_level(level);
        session.update(0.05, PlayerInput::default(), &mut play);
        assert!((session.time_scale - 2.0).abs() < 1e-6);
        // The rate takes effect from the next frame (dt was scaled before
        // on_start ran), so one 2x frame advances 0.1 s on top of the 0.05.
        assert!((session.elapsed - 0.05).abs() < 1e-5, "{}", session.elapsed);
        session.update(0.05, PlayerInput::default(), &mut play);
        assert!((session.elapsed - 0.15).abs() < 1e-5, "{}", session.elapsed);
    }

    #[test]
    fn script_on_enter_and_pickup_fire() {
        let mut scene = Scene::demo();
        scene.entities[0].transform.position.y = -2.0;
        scene.add(Entity {
            gameplay: GameplayRole::PlayerStart,
            ..Entity::new("Spawn", Primitive::Cube, Vec3::new(0.0, 0.6, 0.0))
        });
        let mut trigger = Entity {
            gameplay: GameplayRole::Trigger,
            script: Some("on_enter:\n  print \"entered\"\n  hide Sphere".to_string()),
            ..Entity::new("Zone", Primitive::Cube, Vec3::new(0.0, 1.0, 0.0))
        };
        trigger.transform.scale = Vec3::splat(3.0);
        scene.add(trigger);
        let mut pickup = Entity {
            gameplay: GameplayRole::Pickup,
            script: Some("on_pickup:\n  print \"got it\"".to_string()),
            ..Entity::new("Coin", Primitive::Sphere, Vec3::new(0.0, 1.4, 0.0))
        };
        pickup.collides = false;
        scene.add(pickup);

        let level = GameLevel::from_scene(&scene);
        let mut play = level.scene.clone();
        let mut session = GameSession::from_level(level);
        let ev = session.update(1.0 / 60.0, PlayerInput::default(), &mut play);
        assert_eq!(ev.trigger_entered, vec![4]);
        assert!(!play.entities[2].visible, "on_enter hid the Sphere");
        assert!(ev.script_prints.iter().any(|p| p.contains("entered")));
        assert!(ev.script_prints.iter().any(|p| p.contains("got it")));
    }

    #[test]
    fn script_prefab_spawns_with_collider_and_errors_surface() {
        let mut scene = Scene::demo();
        scene.entities[0].transform.position.y = -2.0;
        let cube_idx = scene.entities.len();
        scene.add(Entity::new(
            "Block",
            Primitive::Cube,
            Vec3::new(0.0, 0.5, 0.0),
        ));
        let prefab = scene.create_prefab_from_subtree(cube_idx).unwrap();
        scene.prefabs[prefab].name = "BlockPrefab".to_string();
        let mut spawn = Entity {
            gameplay: GameplayRole::PlayerStart,
            script: Some("on_start:\n  prefab BlockPrefab Spawn\n  bogus_command X".to_string()),
            ..Entity::new("Spawn", Primitive::Cube, Vec3::new(0.0, 0.6, 0.0))
        };
        spawn.collides = false;
        scene.add(spawn);

        let colliders_before = GameLevel::from_scene(&scene).colliders.len();
        let level = GameLevel::from_scene(&scene);
        let mut play = level.scene.clone();
        let mut session = GameSession::from_level(level);
        let before = play.entities.len();
        let ev = session.update(1.0 / 60.0, PlayerInput::default(), &mut play);
        assert_eq!(play.entities.len(), before + 1, "prefab stamped one entity");
        let stamped = &play.entities[before];
        assert_eq!(stamped.name, "Block");
        assert_eq!(stamped.transform.position, Vec3::new(0.0, 0.6, 0.0));
        assert_eq!(
            session.colliders.len(),
            colliders_before + 1,
            "stamped prefab gained a collider"
        );
        assert!(
            ev.script_prints
                .iter()
                .any(|p| p.contains("script error") && p.contains("bogus_command")),
            "parse errors surface as prints: {:?}",
            ev.script_prints
        );
        assert!(crate::script_errors("on_start:\n  spin Lamp 90").is_empty());
    }

    #[test]
    fn enemy_chases_then_stops_at_stop_distance() {
        let mut scene = Scene::demo();
        scene.entities[0].transform.position.y = -2.0;
        scene.entities[1].transform.position = Vec3::new(8.0, 0.5, 0.0);
        scene.add(Entity {
            gameplay: GameplayRole::PlayerStart,
            ..Entity::new("Spawn", Primitive::Cube, Vec3::new(0.0, 0.6, 0.0))
        });
        let mut enemy = Entity {
            gameplay: GameplayRole::Enemy,
            enemy_speed: 2.0,
            enemy_range: 10.0,
            enemy_stop: 1.2,
            ..Entity::new("Chaser", Primitive::Cone, Vec3::new(5.0, 1.0, 0.0))
        };
        enemy.collides = false;
        scene.add(enemy);

        let level = GameLevel::from_scene(&scene);
        assert_eq!(level.enemies.len(), 1);
        assert!(!level.collider_entities.contains(&Some(4)));
        let mut play = level.scene.clone();
        let mut session = GameSession::from_level(level);
        for _ in 0..180 {
            session.update(1.0 / 60.0, PlayerInput::default(), &mut play);
        }
        let ep = play.entities[4].transform.position;
        let dist = (ep.x * ep.x + ep.z * ep.z).sqrt();
        assert!(
            (dist - 1.2).abs() < 0.2,
            "enemy stopped near stop distance, dist={dist}"
        );
        assert_eq!(session.deaths, 0);
        // Reset sends it home.
        session.reset(&mut play);
        assert_eq!(
            play.entities[4].transform.position,
            Vec3::new(5.0, 1.0, 0.0)
        );
    }

    #[test]
    fn enemy_kills_on_contact_and_idles_out_of_range() {
        let mut scene = Scene::demo();
        scene.entities[0].transform.position.y = -2.0;
        scene.add(Entity {
            gameplay: GameplayRole::PlayerStart,
            ..Entity::new("Spawn", Primitive::Cube, Vec3::new(0.0, 0.6, 0.0))
        });
        let mut killer = Entity {
            gameplay: GameplayRole::Enemy,
            enemy_speed: 5.0,
            enemy_range: 10.0,
            enemy_stop: 0.4,
            ..Entity::new("Killer", Primitive::Cone, Vec3::new(2.0, 1.0, 0.0))
        };
        killer.collides = false;
        scene.add(killer);
        let mut far = Entity {
            gameplay: GameplayRole::Enemy,
            enemy_speed: 3.0,
            enemy_range: 4.0,
            enemy_stop: 1.0,
            ..Entity::new("Far", Primitive::Cone, Vec3::new(20.0, 1.0, 0.0))
        };
        far.collides = false;
        scene.add(far);

        let level = GameLevel::from_scene(&scene);
        let mut play = level.scene.clone();
        let mut session = GameSession::from_level(level);
        let mut hit = false;
        for _ in 0..120 {
            let ev = session.update(1.0 / 60.0, PlayerInput::default(), &mut play);
            hit |= ev.hazard_hit;
            if hit {
                break;
            }
        }
        assert!(hit, "fast enemy should reach and kill the idle player");
        assert_eq!(session.deaths, 1);
        assert_eq!(session.player.feet_position(), Vec3::new(0.0, 0.6, 0.0));
        assert_eq!(
            play.entities[5].transform.position,
            Vec3::new(20.0, 1.0, 0.0),
            "out-of-range enemy never moved"
        );
    }

    #[test]
    fn vehicle_start_is_recorded_and_fallback_spawn() {
        let mut scene = Scene::demo();
        let mut marker = Entity {
            gameplay: GameplayRole::VehicleStart,
            ..Entity::new(
                "VehicleStart",
                Primitive::Cylinder,
                Vec3::new(3.0, 0.0, 4.0),
            )
        };
        marker.transform.rotation.y = 30.0;
        marker.transform.scale = Vec3::new(2.0, 0.3, 2.0);
        scene.add(marker);

        let level = GameLevel::from_scene(&scene);
        assert_eq!(level.vehicle_spawn, Some((Vec3::new(3.0, 0.0, 4.0), 30.0)));
        assert_eq!(level.spawn_feet, Vec3::new(3.0, 0.0, 4.0));
        assert_eq!(level.spawn_yaw_deg, 30.0);
        // Marker hidden in the played copy, and not a collider.
        assert!(!level.scene.entities[3].visible);
        assert!(!level.collider_entities.contains(&Some(3)));
    }

    #[test]
    fn yawed_colliders_use_tight_rotated_aabb() {
        let mut scene = Scene::demo();
        let mut barrier = Entity::new("Barrier", Primitive::Cube, Vec3::new(0.0, 0.5, 0.0));
        barrier.transform.scale = Vec3::new(4.0, 1.0, 1.0);
        barrier.transform.rotation.y = 90.0; // long axis now along Z
        let barrier_idx = scene.add(barrier);
        let mut crate45 = Entity::new("Crate45", Primitive::Cube, Vec3::new(5.0, 0.5, 0.0));
        crate45.transform.scale = Vec3::new(2.0, 1.0, 1.0);
        crate45.transform.rotation.y = 45.0;
        let crate_idx = scene.add(crate45);

        let level = GameLevel::from_scene(&scene);
        let half_of = |entity: usize| {
            let ci = level
                .collider_entities
                .iter()
                .position(|e| *e == Some(entity))
                .unwrap();
            level.colliders[ci].half
        };
        let hb = half_of(barrier_idx);
        assert!(
            (hb.x - 0.5).abs() < 1e-4 && (hb.z - 2.0).abs() < 1e-4,
            "barrier half {hb:?}"
        );
        let hc = half_of(crate_idx);
        let expect = 1.5 * std::f32::consts::FRAC_1_SQRT_2;
        assert!(
            (hc.x - expect).abs() < 1e-3 && (hc.z - expect).abs() < 1e-3,
            "crate half {hc:?}"
        );
    }

    #[test]
    fn arena_session_collects_wins_and_resets() {
        let level = neon_arena();
        let mut scene = level.scene.clone();
        let mut session = GameSession::from_level(level);
        assert_eq!(session.total_count(), 12);
        assert!(!session.colliders.is_empty());
        assert!(scene.entities.len() > 40);

        // Teleport onto each orb: the session should collect and win.
        let targets: Vec<Vec3> = session
            .collectibles
            .iter()
            .map(|c| c.base_position)
            .collect();
        for target in targets {
            session.player.body.position = target;
            session.player.body.velocity_y = 0.0;
            session.update(1.0 / 120.0, PlayerInput::default(), &mut scene);
        }
        assert_eq!(session.collected_count(), 12);
        assert_eq!(session.phase, GamePhase::Won);
        assert!(session.final_time.is_some());
        for c in &session.collectibles {
            assert!(!scene.entities[c.entity].visible);
        }

        session.reset(&mut scene);
        assert_eq!(session.collected_count(), 0);
        assert_eq!(session.phase, GamePhase::Playing);
        assert_eq!(session.elapsed, 0.0);
        for c in &session.collectibles {
            let e = &scene.entities[c.entity];
            assert!(e.visible);
            assert_eq!(e.transform.position, c.base_position);
        }
    }

    #[test]
    fn time_scale_accelerates_and_freezes_the_run_clock() {
        let level = GameLevel::from_scene(&Scene::demo());
        let mut scene = level.scene.clone();
        let mut session = GameSession::from_level(level);
        assert_eq!(session.time_scale, 1.0);

        session.set_time_scale(2.0);
        session.update(0.05, PlayerInput::default(), &mut scene);
        assert!((session.elapsed - 0.1).abs() < 1e-5, "2x clock");

        // Zero freezes gameplay but the session stays playable.
        session.set_time_scale(0.0);
        let before = session.elapsed;
        session.update(0.05, PlayerInput::default(), &mut scene);
        assert_eq!(session.elapsed, before);
        assert_eq!(session.phase, GamePhase::Playing);

        // Out-of-range requests clamp.
        session.set_time_scale(99.0);
        assert_eq!(session.time_scale, 4.0);
        session.set_time_scale(-3.0);
        assert_eq!(session.time_scale, 0.0);
    }

    #[test]
    fn paused_step_advances_exactly_one_frame() {
        let level = GameLevel::from_scene(&Scene::demo());
        let mut scene = level.scene.clone();
        let mut session = GameSession::from_level(level);
        session.toggle_pause();
        assert_eq!(session.phase, GamePhase::Paused);

        // Normal updates are inert while paused.
        session.update(0.05, PlayerInput::default(), &mut scene);
        assert_eq!(session.elapsed, 0.0);

        let dt = 1.0 / 30.0;
        session.step_frame(dt, PlayerInput::default(), &mut scene);
        assert!((session.elapsed - dt).abs() < 1e-5);
        assert_eq!(session.phase, GamePhase::Paused, "step re-pauses");

        // A step call while playing is a no-op (the button is pause-only).
        session.toggle_pause();
        assert_eq!(session.phase, GamePhase::Playing);
        let events = session.step_frame(dt, PlayerInput::default(), &mut scene);
        assert!(events.collected_positions.is_empty());
        assert!((session.elapsed - dt).abs() < 1e-5);
    }
}

//! Scene graph: entities, transforms, mesh sources, assets and project files.

use crate::editable::EditableMesh;
use crate::math::{Mat4, Vec3, mat_mul, mat_trs};
use crate::rig::Skeleton;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Which analytic primitive an entity renders.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Primitive {
    Cube,
    Sphere,
    Plane,
    Cone,
    Torus,
    Terrain,
    Cylinder,
    Capsule,
}

impl Primitive {
    pub const ALL: [Primitive; 8] = [
        Primitive::Cube,
        Primitive::Sphere,
        Primitive::Plane,
        Primitive::Cone,
        Primitive::Torus,
        Primitive::Terrain,
        Primitive::Cylinder,
        Primitive::Capsule,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Primitive::Cube => "Cube",
            Primitive::Sphere => "Sphere",
            Primitive::Plane => "Plane",
            Primitive::Cone => "Cone",
            Primitive::Torus => "Torus",
            Primitive::Terrain => "Terrain",
            Primitive::Cylinder => "Cylinder",
            Primitive::Capsule => "Capsule",
        }
    }

    pub fn cycle(self) -> Self {
        match self {
            Primitive::Cube => Primitive::Sphere,
            Primitive::Sphere => Primitive::Plane,
            Primitive::Plane => Primitive::Cone,
            Primitive::Cone => Primitive::Torus,
            Primitive::Torus => Primitive::Terrain,
            Primitive::Terrain => Primitive::Cylinder,
            Primitive::Cylinder => Primitive::Capsule,
            Primitive::Capsule => Primitive::Cube,
        }
    }
}

/// Where an entity's geometry comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MeshSource {
    Primitive(Primitive),
    /// Index into [`Scene::assets`].
    Asset(u32),
}

impl Default for MeshSource {
    fn default() -> Self {
        MeshSource::Primitive(Primitive::Cube)
    }
}

/// A mesh file referenced by the scene (path kept relative to the project).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AssetRef {
    pub name: String,
    pub path: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Transform {
    pub position: Vec3,
    pub rotation: Vec3,
    pub scale: Vec3,
}

impl Default for Transform {
    fn default() -> Self {
        Self {
            position: Vec3::ZERO,
            rotation: Vec3::ZERO,
            scale: Vec3::ONE,
        }
    }
}

impl Transform {
    pub fn matrix(&self) -> Mat4 {
        mat_trs(self.position, self.rotation, self.scale)
    }
}

/// Lighting environment for the scene (sun + hemispheric ambient).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct World {
    /// Sun azimuth in degrees.
    pub sun_yaw: f32,
    /// Sun elevation in degrees.
    pub sun_pitch: f32,
    pub sun_intensity: f32,
    pub sun_color: [f32; 3],
    pub ambient_sky: [f32; 3],
    pub ambient_ground: [f32; 3],
    #[serde(default)]
    pub point_enabled: bool,
    #[serde(default)]
    pub point_color: [f32; 3],
    #[serde(default = "default_point_power")]
    pub point_power: f32,
    #[serde(default)]
    pub spot_enabled: bool,
    #[serde(default)]
    pub spot_color: [f32; 3],
    #[serde(default = "default_point_power")]
    pub spot_power: f32,
    #[serde(default)]
    pub spot_yaw: f32,
    #[serde(default = "default_spot_pitch")]
    pub spot_pitch: f32,
    #[serde(default)]
    pub fog_color: [f32; 3],
    #[serde(default = "default_fog_density")]
    pub fog_density: f32,
    /// Master audio volume (0..1), applied to the runtime mixer.
    #[serde(default = "default_audio_volume")]
    pub audio_volume: f32,
    #[serde(default)]
    pub audio_muted: bool,
    /// Rebindable gameplay keys (defaults for older projects).
    #[serde(default)]
    pub key_bindings: crate::input::KeyBindings,
}

impl Default for World {
    fn default() -> Self {
        Self {
            sun_yaw: 35.0,
            sun_pitch: 55.0,
            sun_intensity: 1.0,
            sun_color: [1.0, 0.96, 0.90],
            ambient_sky: [0.24, 0.28, 0.38],
            ambient_ground: [0.10, 0.11, 0.14],
            point_enabled: false,
            point_color: [1.0, 0.9, 0.7],
            point_power: 0.0,
            spot_enabled: false,
            spot_color: [1.0, 1.0, 1.0],
            spot_power: 0.0,
            spot_yaw: 0.0,
            spot_pitch: -90.0,
            fog_color: [0.55, 0.62, 0.75],
            fog_density: 0.015,
            audio_volume: 0.8,
            audio_muted: false,
            key_bindings: crate::input::KeyBindings::default(),
        }
    }
}

fn default_point_power() -> f32 {
    0.0
}

fn default_spot_pitch() -> f32 {
    -90.0
}

fn default_fog_density() -> f32 {
    0.015
}

fn default_audio_volume() -> f32 {
    0.8
}

impl World {
    /// Unit vector pointing *towards* the sun.
    pub fn sun_dir(&self) -> Vec3 {
        let yaw = self.sun_yaw.to_radians();
        let pitch = self.sun_pitch.to_radians();
        Vec3::new(
            yaw.sin() * pitch.cos(),
            pitch.sin(),
            yaw.cos() * pitch.cos(),
        )
    }
}

fn default_roughness() -> f32 {
    0.55
}

/// Compose parent then child transform (parent * child).
fn compose_transform(parent: Transform, child: Transform) -> Transform {
    let pm = parent.matrix();
    let cm = child.matrix();
    let m = mat_mul(pm, cm);
    // Decompose: position = m * origin; scale = column lengths; rotation kept from child (approx).
    let pos = Vec3::new(m[3][0], m[3][1], m[3][2]);
    let sx = Vec3::new(m[0][0], m[0][1], m[0][2]).length();
    let sy = Vec3::new(m[1][0], m[1][1], m[1][2]).length();
    let sz = Vec3::new(m[2][0], m[2][1], m[2][2]).length();
    Transform {
        position: pos,
        rotation: child.rotation,
        scale: Vec3::new(sx, sy, sz),
    }
}

fn default_normal_scale() -> f32 {
    1.0
}

fn default_ao() -> f32 {
    1.0
}

fn default_uv_scale() -> [f32; 2] {
    [1.0, 1.0]
}

fn default_true() -> bool {
    true
}

/// What an entity does when the scene runs in play mode. This is the first
/// gameplay component: authored levels use it to mark the spawn point, pickups
/// and (implicitly, everything else) solid level geometry.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GameplayRole {
    /// Pure scenery / level geometry that also blocks the player by default.
    #[default]
    None,
    /// Where the player spawns. Uses the entity's world position as the feet
    /// position and its Y rotation as the initial yaw.
    PlayerStart,
    /// A collectible; collecting every pickup ends a run.
    Pickup,
    /// A trigger volume: fires its [`TriggerAction`] when the player enters.
    Trigger,
    /// Deadly volume: touching it resets the player to spawn (deaths++).
    /// Never collides, whatever `collides` says.
    Hazard,
    /// A chaser: steers toward the player within aggro range and kills on
    /// contact (like a hazard). Never collides.
    Enemy,
    /// Vehicle spawn marker (feet position + yaw for driving games).
    /// Also used as the session spawn when no Player Start exists.
    VehicleStart,
}

impl GameplayRole {
    pub const ALL: [GameplayRole; 7] = [
        GameplayRole::None,
        GameplayRole::PlayerStart,
        GameplayRole::Pickup,
        GameplayRole::Trigger,
        GameplayRole::Hazard,
        GameplayRole::Enemy,
        GameplayRole::VehicleStart,
    ];

    pub fn label(self) -> &'static str {
        match self {
            GameplayRole::None => "None",
            GameplayRole::PlayerStart => "Player Start",
            GameplayRole::Pickup => "Pickup",
            GameplayRole::Trigger => "Trigger",
            GameplayRole::Hazard => "Hazard",
            GameplayRole::Enemy => "Enemy",
            GameplayRole::VehicleStart => "Vehicle Start",
        }
    }
}

/// What a [`GameplayRole::Trigger`] entity does when the player enters it.
/// Effects (visibility, colliders, teleport, finishing) are applied by the
/// game session itself, so editor play and the standalone player behave
/// identically; enter/exit events are also reported for VFX/audio.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TriggerAction {
    #[default]
    None,
    ShowTarget,
    HideTarget,
    ToggleTarget,
    /// Move the player to the target entity (feet + yaw); to this entity
    /// itself when no target is set.
    TeleportToTarget,
    /// Finish the run (like collecting the last pickup).
    WinLevel,
}

impl TriggerAction {
    pub const ALL: [TriggerAction; 6] = [
        TriggerAction::None,
        TriggerAction::ShowTarget,
        TriggerAction::HideTarget,
        TriggerAction::ToggleTarget,
        TriggerAction::TeleportToTarget,
        TriggerAction::WinLevel,
    ];

    pub fn label(self) -> &'static str {
        match self {
            TriggerAction::None => "None",
            TriggerAction::ShowTarget => "Show Target",
            TriggerAction::HideTarget => "Hide Target",
            TriggerAction::ToggleTarget => "Toggle Target",
            TriggerAction::TeleportToTarget => "Teleport To Target",
            TriggerAction::WinLevel => "Win Level",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entity {
    pub name: String,
    pub transform: Transform,
    #[serde(default)]
    pub mesh: MeshSource,
    pub color: [f32; 3],
    #[serde(default)]
    pub metallic: f32,
    #[serde(default = "default_roughness")]
    pub roughness: f32,
    #[serde(default)]
    pub emission: [f32; 3],
    #[serde(default = "default_normal_scale")]
    pub normal_scale: f32,
    #[serde(default = "default_ao")]
    pub ao: f32,
    #[serde(default = "default_uv_scale")]
    pub uv_scale: [f32; 2],
    #[serde(default)]
    pub uv_offset: [f32; 2],
    pub visible: bool,
    /// Optional parent entity index (scene hierarchy).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<usize>,
    /// Optional skeleton for skinned rendering (not yet wired to GPU).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skeleton: Option<Skeleton>,
    /// Authoring role used by the play mode (spawn, pickup, plain geometry).
    #[serde(default)]
    pub gameplay: GameplayRole,
    /// Whether the entity contributes a collision box during play. Pickups and
    /// the spawn marker are excluded automatically regardless of this flag.
    #[serde(default = "default_true")]
    pub collides: bool,
    /// Optional looping sound (WAV path, relative to the project file)
    /// played as a spatial source at this entity during play.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sound: Option<String>,
    /// Action fired when a [`GameplayRole::Trigger`] entity is entered.
    #[serde(default)]
    pub trigger_action: TriggerAction,
    /// Entity the trigger action applies to (visibility / teleport target).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger_target: Option<usize>,
    /// Fire only once per run (re-armed by reset).
    #[serde(default)]
    pub trigger_once: bool,
    /// Sinusoidal mover: oscillation offset from the authored position.
    /// Zero offset or `mover_period == 0` means static.
    #[serde(default)]
    pub mover_offset: Vec3,
    /// Full oscillation cycle in seconds.
    #[serde(default)]
    pub mover_period: f32,
    /// Optional gameplay script (text DSL, see `game::parse_script`) run by
    /// the game session on lifecycle/play events for this entity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script: Option<String>,
    /// Enemy chase speed (m/s); `<= 0` means a static enemy.
    #[serde(default)]
    pub enemy_speed: f32,
    /// Enemy aggro radius in metres; `<= 0` falls back to 12.
    #[serde(default)]
    pub enemy_range: f32,
    /// Enemy stop distance from the player centre; `<= 0` falls back to 1.2.
    #[serde(default)]
    pub enemy_stop: f32,
}

impl Entity {
    pub fn new(name: impl Into<String>, primitive: Primitive, position: Vec3) -> Self {
        Self {
            name: name.into(),
            transform: Transform {
                position,
                ..Default::default()
            },
            mesh: MeshSource::Primitive(primitive),
            color: [0.62, 0.66, 0.74],
            metallic: 0.0,
            roughness: 0.55,
            emission: [0.0, 0.0, 0.0],
            normal_scale: 1.0,
            ao: 1.0,
            uv_scale: [1.0, 1.0],
            uv_offset: [0.0, 0.0],
            visible: true,
            parent: None,
            skeleton: None,
            gameplay: GameplayRole::None,
            collides: true,
            sound: None,
            trigger_action: TriggerAction::None,
            trigger_target: None,
            trigger_once: false,
            mover_offset: Vec3::ZERO,
            mover_period: 0.0,
            script: None,
            enemy_speed: 0.0,
            enemy_range: 0.0,
            enemy_stop: 0.0,
        }
    }

    pub fn from_asset(name: impl Into<String>, asset: u32, position: Vec3) -> Self {
        Self {
            name: name.into(),
            transform: Transform {
                position,
                ..Default::default()
            },
            mesh: MeshSource::Asset(asset),
            color: [1.0, 1.0, 1.0],
            metallic: 0.0,
            roughness: 0.55,
            emission: [0.0, 0.0, 0.0],
            normal_scale: 1.0,
            ao: 1.0,
            uv_scale: [1.0, 1.0],
            uv_offset: [0.0, 0.0],
            visible: true,
            parent: None,
            skeleton: None,
            gameplay: GameplayRole::None,
            collides: true,
            sound: None,
            trigger_action: TriggerAction::None,
            trigger_target: None,
            trigger_once: false,
            mover_offset: Vec3::ZERO,
            mover_period: 0.0,
            script: None,
            enemy_speed: 0.0,
            enemy_range: 0.0,
            enemy_stop: 0.0,
        }
    }

    pub fn primitive(&self) -> Option<Primitive> {
        match self.mesh {
            MeshSource::Primitive(p) => Some(p),
            MeshSource::Asset(_) => None,
        }
    }
}

/// Versioned on-disk project file (`*.nexproj`).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProjectFile {
    pub format: u32,
    pub name: String,
    pub entities: Vec<Entity>,
    #[serde(default)]
    pub assets: Vec<AssetRef>,
    #[serde(default)]
    pub world: World,
    #[serde(default)]
    pub animations: Vec<crate::animation::AnimationClip>,
    #[serde(default)]
    pub prefabs: Vec<Prefab>,
}

pub const PROJECT_FORMAT: u32 = 3;

/// A reusable entity template stored in the project. `entities[0]` is the
/// root; `parent` indices are **local** to `entities` (not scene indices).
/// Asset references keep their project asset indices, so prefabs are
/// per-project templates for now.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Prefab {
    pub name: String,
    #[serde(default)]
    pub entities: Vec<Entity>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Scene {
    pub name: String,
    pub entities: Vec<Entity>,
    #[serde(default)]
    pub assets: Vec<AssetRef>,
    #[serde(default)]
    pub world: World,
    #[serde(skip)]
    pub selected: Option<usize>,
    /// Per-entity editable mesh overrides (entity index -> mesh).
    /// Not serialized; rebuilt from primitives on load.
    #[serde(skip)]
    pub edit_meshes: HashMap<usize, EditableMesh>,
    /// Animation clips saved with the project.
    #[serde(default)]
    pub animations: Vec<crate::animation::AnimationClip>,
    /// Reusable entity templates (see [`Prefab`]).
    #[serde(default)]
    pub prefabs: Vec<Prefab>,
}

impl Scene {
    pub fn demo() -> Self {
        let mut scene = Self {
            name: "Untitled".to_string(),
            entities: Vec::new(),
            assets: Vec::new(),
            world: World::default(),
            selected: Some(0),
            edit_meshes: HashMap::new(),
            animations: Vec::new(),
            prefabs: Vec::new(),
        };
        scene
            .entities
            .push(Entity::new("Ground", Primitive::Plane, Vec3::ZERO));
        scene.entities[0].transform.scale = Vec3::new(4.0, 1.0, 4.0);
        scene.entities[0].color = [0.30, 0.32, 0.36];

        let mut cube = Entity::new("Cube", Primitive::Cube, Vec3::new(0.0, 0.5, 0.0));
        cube.color = [0.85, 0.55, 0.25];
        scene.entities.push(cube);

        let mut sphere = Entity::new("Sphere", Primitive::Sphere, Vec3::new(2.0, 0.75, -0.5));
        sphere.color = [0.35, 0.65, 0.85];
        scene.entities.push(sphere);

        scene
    }

    /// Compare only persisted content, ignoring transient selection state.
    pub fn content_eq(&self, other: &Self) -> bool {
        self.name == other.name
            && self.entities == other.entities
            && self.assets == other.assets
            && self.world == other.world
            && self.edit_meshes == other.edit_meshes
            && self.animations == other.animations
            && self.prefabs == other.prefabs
    }

    pub fn selected_entity(&self) -> Option<&Entity> {
        self.selected.and_then(|i| self.entities.get(i))
    }

    pub fn selected_entity_mut(&mut self) -> Option<&mut Entity> {
        self.selected.and_then(|i| self.entities.get_mut(i))
    }

    /// True when `idx` is `root` or one of its descendants (cycle-safe).
    fn is_in_subtree(&self, idx: usize, root: usize) -> bool {
        let mut cur = Some(idx);
        let mut steps = 0;
        while let Some(i) = cur {
            if i == root {
                return true;
            }
            steps += 1;
            if steps > self.entities.len() {
                return false;
            }
            cur = self.entities.get(i).and_then(|e| e.parent);
        }
        false
    }

    /// Capture the subtree rooted at `root` (root first, then descendants in
    /// scene order) as a new prefab. Local transforms are preserved as-is,
    /// so children keep their offsets relative to their parents; the root's
    /// own parent is dropped. Returns the new prefab index.
    pub fn create_prefab_from_subtree(&mut self, root: usize) -> Option<usize> {
        self.entities.get(root)?;
        let mut members: Vec<usize> = (0..self.entities.len())
            .filter(|&i| self.is_in_subtree(i, root))
            .collect();
        if let Some(pos) = members.iter().position(|&i| i == root) {
            let r = members.remove(pos);
            members.insert(0, r);
        }
        let local_of: HashMap<usize, usize> = members
            .iter()
            .enumerate()
            .map(|(local, &global)| (global, local))
            .collect();
        let entities: Vec<Entity> = members
            .iter()
            .map(|&g| {
                let mut e = self.entities[g].clone();
                e.parent = e.parent.and_then(|p| local_of.get(&p).copied());
                e
            })
            .collect();
        let base_name = self.entities[root].name.clone();
        let mut name = base_name.clone();
        let mut n = 2;
        while self.prefabs.iter().any(|p| p.name == name) {
            name = format!("{base_name} {n}");
            n += 1;
        }
        self.prefabs.push(Prefab { name, entities });
        Some(self.prefabs.len() - 1)
    }

    /// Instantiate a prefab with its root at `at` (world position; children
    /// keep their local offsets). Returns the new entity indices, root first.
    pub fn instantiate_prefab(&mut self, prefab: usize, at: Vec3) -> Vec<usize> {
        let Some(template) = self.prefabs.get(prefab).cloned() else {
            return Vec::new();
        };
        let base = self.entities.len();
        let mut created = Vec::with_capacity(template.entities.len());
        for (local, mut entity) in template.entities.into_iter().enumerate() {
            entity.parent = entity.parent.map(|lp| base + lp);
            if local == 0 {
                entity.transform.position = at;
            }
            created.push(self.entities.len());
            self.entities.push(entity);
        }
        created
    }

    pub fn delete_prefab(&mut self, prefab: usize) -> bool {
        if prefab < self.prefabs.len() {
            self.prefabs.remove(prefab);
            true
        } else {
            false
        }
    }

    /// Resolve an entity's world transform by walking the parent chain.
    pub fn world_transform(&self, index: usize) -> Transform {
        let Some(entity) = self.entities.get(index) else {
            return Transform::default();
        };
        // Fast path: the overwhelmingly common case (no parent) needs no
        // allocation or matrix composition at all.
        if entity.parent.is_none() {
            return entity.transform;
        }
        let mut chain = Vec::new();
        let mut cur = index;
        let mut guard = 0;
        while let Some(e) = self.entities.get(cur) {
            chain.push(e.transform);
            match e.parent {
                Some(p) if p < self.entities.len() && guard < 64 => {
                    cur = p;
                    guard += 1;
                }
                _ => break,
            }
        }
        let mut result = Transform::default();
        for t in chain.iter().rev() {
            result = compose_transform(result, *t);
        }
        result
    }

    pub fn add(&mut self, entity: Entity) -> usize {
        self.entities.push(entity);
        self.entities.len() - 1
    }

    /// Register a mesh asset and return its index (deduplicating by path).
    pub fn add_asset(&mut self, name: impl Into<String>, path: impl Into<String>) -> u32 {
        let path = path.into();
        if let Some(i) = self.assets.iter().position(|a| a.path == path) {
            return i as u32;
        }
        self.assets.push(AssetRef {
            name: name.into(),
            path,
        });
        (self.assets.len() - 1) as u32
    }

    pub fn duplicate_selected(&mut self) -> Option<usize> {
        let idx = self.selected?;
        let mut copy = self.entities.get(idx)?.clone();
        copy.name = format!("{} Copy", copy.name);
        copy.transform.position.x += 1.0;
        let new_idx = self.add(copy);
        // Carry over the edited mesh, if any, to the duplicate.
        if let Some(mesh) = self.edit_meshes.get(&idx).cloned() {
            self.edit_meshes.insert(new_idx, mesh);
        }
        Some(new_idx)
    }

    pub fn remove_selected(&mut self) -> Option<Entity> {
        let idx = self.selected?;
        if idx >= self.entities.len() {
            return None;
        }
        let removed = self.entities.remove(idx);
        // Re-index edit_meshes so keys keep pointing at the same entities.
        if !self.edit_meshes.is_empty() {
            let old = std::mem::take(&mut self.edit_meshes);
            for (key, mesh) in old {
                if key < idx {
                    self.edit_meshes.insert(key, mesh);
                } else if key > idx {
                    self.edit_meshes.insert(key - 1, mesh);
                }
                // key == idx: the edited entity was removed, drop its mesh.
            }
        }
        self.selected = if self.entities.is_empty() {
            None
        } else {
            Some(idx.min(self.entities.len() - 1))
        };
        Some(removed)
    }

    pub fn to_project(&self) -> ProjectFile {
        ProjectFile {
            format: PROJECT_FORMAT,
            name: self.name.clone(),
            entities: self.entities.clone(),
            assets: self.assets.clone(),
            world: self.world.clone(),
            animations: self.animations.clone(),
            prefabs: self.prefabs.clone(),
        }
    }

    pub fn from_project(project: ProjectFile) -> Self {
        Self {
            name: project.name,
            selected: if project.entities.is_empty() {
                None
            } else {
                Some(0)
            },
            entities: project.entities,
            assets: project.assets,
            world: project.world,
            edit_meshes: HashMap::new(),
            animations: project.animations,
            prefabs: project.prefabs,
        }
    }

    pub fn save_json(&self) -> String {
        serde_json::to_string_pretty(&self.to_project()).unwrap_or_else(|_| "{}".to_string())
    }

    pub fn load_json(json: &str) -> Result<Self, String> {
        let project: ProjectFile = serde_json::from_str(json).map_err(|e| e.to_string())?;
        if project.format > PROJECT_FORMAT {
            return Err(format!(
                "unsupported project format {} (this build supports up to {})",
                project.format, PROJECT_FORMAT
            ));
        }
        Ok(Self::from_project(project))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_project_json() {
        let mut scene = Scene::demo();
        let idx = scene.add_asset("crate", "assets/crate.glb");
        scene
            .entities
            .push(Entity::from_asset("Crate", idx, Vec3::ZERO));
        let json = scene.save_json();
        let loaded = Scene::load_json(&json).unwrap();
        assert_eq!(loaded.entities.len(), scene.entities.len());
        assert_eq!(loaded.entities[1].name, "Cube");
        assert_eq!(loaded.assets.len(), 1);
        assert_eq!(loaded.entities[3].mesh, MeshSource::Asset(0));
        assert_eq!(loaded.selected, Some(0));
        assert_eq!(loaded.world, scene.world);
    }

    #[test]
    fn gameplay_tags_survive_project_roundtrip() {
        let mut scene = Scene::demo();
        scene.entities[0].gameplay = GameplayRole::PlayerStart;
        scene.entities[1].gameplay = GameplayRole::Pickup;
        scene.entities[2].collides = false;
        let loaded = Scene::load_json(&scene.save_json()).unwrap();
        assert_eq!(loaded.entities[0].gameplay, GameplayRole::PlayerStart);
        assert_eq!(loaded.entities[1].gameplay, GameplayRole::Pickup);
        assert!(!loaded.entities[2].collides);
        // Older files without the fields keep the safe defaults.
        let no_fields = format!(
            "{{\"format\":{PROJECT_FORMAT},\"name\":\"Old\",\"entities\":[{{\
             \"name\":\"Cube\",\"transform\":{{\"position\":{{\"x\":0.0,\"y\":0.0,\"z\":0.0}},\
             \"rotation\":{{\"x\":0.0,\"y\":0.0,\"z\":0.0}},\"scale\":{{\"x\":1.0,\"y\":1.0,\"z\":1.0}}}},\
             \"color\":[0.5,0.5,0.5],\"visible\":true}}],\"assets\":[]}}"
        );
        let loaded = Scene::load_json(&no_fields).unwrap();
        assert_eq!(loaded.entities[0].gameplay, GameplayRole::None);
        assert!(loaded.entities[0].collides);
    }

    #[test]
    fn audio_settings_and_entity_sound_roundtrip() {
        let mut scene = Scene::demo();
        scene.world.audio_volume = 0.35;
        scene.world.audio_muted = true;
        scene.entities[1].sound = Some("sounds/coin.wav".to_string());
        let loaded = Scene::load_json(&scene.save_json()).unwrap();
        assert_eq!(loaded.world.audio_volume, 0.35);
        assert!(loaded.world.audio_muted);
        assert_eq!(loaded.entities[1].sound.as_deref(), Some("sounds/coin.wav"));
        assert_eq!(loaded.entities[0].sound, None);
        // Older files without the fields keep safe defaults: strip them out.
        fn strip_field(json: &str, key: &str) -> String {
            let pat = format!("\"{key}\":");
            let Some(i) = json.find(&pat) else {
                return json.to_string();
            };
            // Backtrack over whitespace to the preceding comma (pretty JSON
            // puts the comma at the end of the previous line).
            let bytes = json.as_bytes();
            let mut start = i;
            while start > 0 {
                start -= 1;
                if bytes[start] == b',' {
                    break;
                }
                if !matches!(bytes[start], b' ' | b'\n' | b'\r' | b'\t') {
                    start = i;
                    break;
                }
            }
            let rest = &json[i + pat.len()..];
            let end = rest
                .find([',', '}'])
                .map(|e| i + pat.len() + e)
                .unwrap_or(json.len());
            format!("{}{}", &json[..start], &json[end..])
        }
        let old = strip_field(
            &strip_field(&scene.save_json(), "audio_volume"),
            "audio_muted",
        );
        let loaded = Scene::load_json(&old).unwrap();
        assert_eq!(loaded.world.audio_volume, 0.8);
        assert!(!loaded.world.audio_muted);
        assert_eq!(World::default().audio_volume, 0.8);
        assert_eq!(loaded.world.key_bindings.forward, "KeyW");
    }

    #[test]
    fn trigger_fields_survive_roundtrip() {
        let mut scene = Scene::demo();
        scene.entities[0].gameplay = GameplayRole::Trigger;
        scene.entities[0].trigger_action = TriggerAction::TeleportToTarget;
        scene.entities[0].trigger_target = Some(2);
        scene.entities[0].trigger_once = true;
        let loaded = Scene::load_json(&scene.save_json()).unwrap();
        assert_eq!(loaded.entities[0].gameplay, GameplayRole::Trigger);
        assert_eq!(
            loaded.entities[0].trigger_action,
            TriggerAction::TeleportToTarget
        );
        assert_eq!(loaded.entities[0].trigger_target, Some(2));
        assert!(loaded.entities[0].trigger_once);
        assert_eq!(loaded.entities[1].trigger_action, TriggerAction::None);
        assert_eq!(loaded.entities[1].trigger_target, None);
    }

    #[test]
    fn prefab_subtree_create_instantiate_and_roundtrip() {
        let mut scene = Scene::demo();
        // Parent (idx 3) with a child (idx 4) hanging off it.
        scene.add(Entity::new(
            "Rig",
            Primitive::Cube,
            Vec3::new(1.0, 0.0, 0.0),
        ));
        let child = scene.add(Entity::new(
            "Lamp",
            Primitive::Sphere,
            Vec3::new(0.0, 2.0, 0.0),
        ));
        scene.entities[child].parent = Some(3);

        let prefab = scene.create_prefab_from_subtree(3).unwrap();
        assert_eq!(scene.prefabs[prefab].entities.len(), 2);
        assert_eq!(scene.prefabs[prefab].name, "Rig");
        assert_eq!(scene.prefabs[prefab].entities[0].parent, None);
        assert_eq!(scene.prefabs[prefab].entities[1].parent, Some(0));

        let created = scene.instantiate_prefab(prefab, Vec3::new(10.0, 0.0, 0.0));
        assert_eq!(created.len(), 2);
        assert_eq!(
            scene.entities[created[0]].transform.position,
            Vec3::new(10.0, 0.0, 0.0)
        );
        assert_eq!(scene.entities[created[0]].name, "Rig");
        assert_eq!(scene.entities[created[1]].parent, Some(created[0]));
        // Child keeps its local offset relative to the new root.
        assert_eq!(
            scene.entities[created[1]].transform.position,
            Vec3::new(0.0, 2.0, 0.0)
        );

        // Leaf-only prefab, duplicate naming, bad inputs, persistence.
        let leaf = scene.create_prefab_from_subtree(2).unwrap();
        assert_eq!(scene.prefabs[leaf].entities.len(), 1);
        let again = scene.create_prefab_from_subtree(3).unwrap();
        assert_eq!(scene.prefabs[again].name, "Rig 2");
        assert!(scene.instantiate_prefab(999, Vec3::ZERO).is_empty());
        assert!(scene.delete_prefab(again));
        assert!(!scene.delete_prefab(999));

        let loaded = Scene::load_json(&scene.save_json()).unwrap();
        assert_eq!(loaded.prefabs.len(), 2);
        assert_eq!(loaded.prefabs[prefab].entities[1].parent, Some(0));
        assert!(loaded.content_eq(&scene));
    }

    #[test]
    fn mover_fields_and_hazard_survive_roundtrip() {
        let mut scene = Scene::demo();
        scene.entities[0].gameplay = GameplayRole::Hazard;
        scene.entities[1].mover_offset = Vec3::new(1.0, 2.0, 3.0);
        scene.entities[1].mover_period = 2.5;
        let loaded = Scene::load_json(&scene.save_json()).unwrap();
        assert_eq!(loaded.entities[0].gameplay, GameplayRole::Hazard);
        assert_eq!(loaded.entities[1].mover_offset, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(loaded.entities[1].mover_period, 2.5);
        assert_eq!(loaded.entities[2].mover_period, 0.0);
        scene.entities[1].script = Some("on_start:\n  print \"hi\"".to_string());
        let loaded = Scene::load_json(&scene.save_json()).unwrap();
        assert_eq!(
            loaded.entities[1].script.as_deref(),
            Some("on_start:\n  print \"hi\"")
        );
        assert_eq!(loaded.entities[0].script, None);
        scene.entities[2].gameplay = GameplayRole::Enemy;
        scene.entities[2].enemy_speed = 3.5;
        scene.entities[2].enemy_range = 9.0;
        scene.entities[2].enemy_stop = 1.5;
        let loaded = Scene::load_json(&scene.save_json()).unwrap();
        assert_eq!(loaded.entities[2].gameplay, GameplayRole::Enemy);
        assert_eq!(loaded.entities[2].enemy_speed, 3.5);
        assert_eq!(loaded.entities[2].enemy_range, 9.0);
        assert_eq!(loaded.entities[2].enemy_stop, 1.5);
    }

    #[test]
    fn asset_registration_dedupes() {
        let mut scene = Scene::default();
        let a = scene.add_asset("a", "assets/a.glb");
        let b = scene.add_asset("a again", "assets/a.glb");
        assert_eq!(a, b);
        assert_eq!(scene.assets.len(), 1);
    }

    #[test]
    fn duplicate_and_remove_keep_selection_valid() {
        let mut scene = Scene::demo();
        scene.selected = Some(1);
        let dup = scene.duplicate_selected().unwrap();
        assert_eq!(scene.entities[dup].name, "Cube Copy");
        scene.selected = Some(dup);
        scene.remove_selected().unwrap();
        assert!(scene.selected.unwrap() < scene.entities.len());
    }

    #[test]
    fn world_transform_root_is_exact_passthrough() {
        let mut scene = Scene::default();
        let mut e = Entity::new("Root", Primitive::Cube, Vec3::new(1.0, 2.0, 3.0));
        e.transform.rotation = Vec3::new(0.3, 0.4, 0.5);
        e.transform.scale = Vec3::new(2.0, 3.0, 4.0);
        let i = scene.add(e);
        let wt = scene.world_transform(i);
        assert_eq!(wt.position, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(wt.rotation, Vec3::new(0.3, 0.4, 0.5));
        assert_eq!(wt.scale, Vec3::new(2.0, 3.0, 4.0));
    }

    #[test]
    fn world_transform_composes_parent() {
        let mut scene = Scene::default();
        let parent = scene.add(Entity::new(
            "Parent",
            Primitive::Cube,
            Vec3::new(10.0, 0.0, 0.0),
        ));
        let child = scene.add(Entity::new(
            "Child",
            Primitive::Cube,
            Vec3::new(5.0, 0.0, 0.0),
        ));
        scene.entities[child].parent = Some(parent);
        let wt = scene.world_transform(child);
        assert!((wt.position.x - 15.0).abs() < 1e-4);
    }

    #[test]
    fn duplicate_carries_edit_mesh() {
        let mut scene = Scene::demo();
        scene.selected = Some(0);
        scene
            .edit_meshes
            .insert(0, crate::editable::EditableMesh::cube());
        let dup = scene.duplicate_selected().unwrap();
        assert!(scene.edit_meshes.contains_key(&dup));
    }

    #[test]
    fn remove_reindexes_edit_meshes() {
        let mut scene = Scene::demo();
        scene
            .edit_meshes
            .insert(1, crate::editable::EditableMesh::cube());
        scene
            .edit_meshes
            .insert(2, crate::editable::EditableMesh::cube());
        scene.selected = Some(0);
        scene.remove_selected().unwrap();
        // Keys shift down by one; the edited mesh at old index 1 -> 0, 2 -> 1.
        assert!(scene.edit_meshes.contains_key(&0));
        assert!(scene.edit_meshes.contains_key(&1));
    }

    #[test]
    fn selection_does_not_change_content() {
        let scene = Scene::demo();
        let mut other = scene.clone();
        other.selected = Some(2);
        assert!(scene.content_eq(&other));
    }

    #[test]
    fn load_rejects_future_format() {
        let json = r#"{"format":999,"name":"x","entities":[],"assets":[],"world":{}}"#;
        assert!(Scene::load_json(json).is_err());
    }

    #[test]
    fn load_accepts_current_format() {
        let scene = Scene::demo();
        let json = scene.save_json();
        assert!(Scene::load_json(&json).is_ok());
    }

    #[test]
    fn animations_roundtrip_through_project() {
        let mut scene = Scene::demo();
        let mut clip = crate::animation::AnimationClip::new("walk");
        clip.add_keyframe(0.0, Transform::default());
        clip.add_keyframe(
            1.0,
            Transform {
                position: Vec3::new(1.0, 0.0, 0.0),
                ..Default::default()
            },
        );
        scene.animations.push(clip);
        let json = scene.save_json();
        let loaded = Scene::load_json(&json).unwrap();
        assert_eq!(loaded.animations.len(), 1);
        assert_eq!(loaded.animations[0].name, "walk");
    }
}

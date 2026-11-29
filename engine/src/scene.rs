//! Scene graph: entities, transforms, primitives and project persistence.

use crate::math::{mat_trs, Mat4, Vec3};
use serde::{Deserialize, Serialize};

/// Which analytic primitive an entity renders.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Primitive {
    Cube,
    Sphere,
    Plane,
}

impl Primitive {
    pub const ALL: [Primitive; 3] = [Primitive::Cube, Primitive::Sphere, Primitive::Plane];

    pub fn label(self) -> &'static str {
        match self {
            Primitive::Cube => "Cube",
            Primitive::Sphere => "Sphere",
            Primitive::Plane => "Plane",
        }
    }

    pub fn cycle(self) -> Self {
        match self {
            Primitive::Cube => Primitive::Sphere,
            Primitive::Sphere => Primitive::Plane,
            Primitive::Plane => Primitive::Cube,
        }
    }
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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entity {
    pub name: String,
    pub transform: Transform,
    pub primitive: Primitive,
    pub color: [f32; 3],
    pub visible: bool,
}

impl Entity {
    pub fn new(name: impl Into<String>, primitive: Primitive, position: Vec3) -> Self {
        Self {
            name: name.into(),
            transform: Transform {
                position,
                ..Default::default()
            },
            primitive,
            color: [0.62, 0.66, 0.74],
            visible: true,
        }
    }
}

/// Versioned on-disk project file (`*.nexproj`).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProjectFile {
    pub format: u32,
    pub name: String,
    pub entities: Vec<Entity>,
}

pub const PROJECT_FORMAT: u32 = 1;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Scene {
    pub name: String,
    pub entities: Vec<Entity>,
    #[serde(skip)]
    pub selected: Option<usize>,
}

impl Scene {
    pub fn demo() -> Self {
        let mut scene = Self {
            name: "Untitled".to_string(),
            entities: Vec::new(),
            selected: Some(0),
        };
        scene.entities.push(Entity::new("Ground", Primitive::Plane, Vec3::ZERO));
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
        self.name == other.name && self.entities == other.entities
    }

    pub fn selected_entity(&self) -> Option<&Entity> {
        self.selected.and_then(|i| self.entities.get(i))
    }

    pub fn selected_entity_mut(&mut self) -> Option<&mut Entity> {
        self.selected.and_then(|i| self.entities.get_mut(i))
    }

    pub fn add(&mut self, entity: Entity) -> usize {
        self.entities.push(entity);
        self.entities.len() - 1
    }

    pub fn duplicate_selected(&mut self) -> Option<usize> {
        let idx = self.selected?;
        let mut copy = self.entities.get(idx)?.clone();
        copy.name = format!("{} Copy", copy.name);
        copy.transform.position.x += 1.0;
        Some(self.add(copy))
    }

    pub fn remove_selected(&mut self) -> Option<Entity> {
        let idx = self.selected?;
        if idx >= self.entities.len() {
            return None;
        }
        let removed = self.entities.remove(idx);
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
        }
    }

    pub fn from_project(project: ProjectFile) -> Self {
        Self {
            name: project.name,
            selected: if project.entities.is_empty() { None } else { Some(0) },
            entities: project.entities,
        }
    }

    pub fn save_json(&self) -> String {
        serde_json::to_string_pretty(&self.to_project()).unwrap_or_else(|_| "{}".to_string())
    }

    pub fn load_json(json: &str) -> Result<Self, String> {
        let project: ProjectFile = serde_json::from_str(json).map_err(|e| e.to_string())?;
        Ok(Self::from_project(project))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_project_json() {
        let scene = Scene::demo();
        let json = scene.save_json();
        let loaded = Scene::load_json(&json).unwrap();
        assert_eq!(loaded.entities.len(), scene.entities.len());
        assert_eq!(loaded.entities[1].name, "Cube");
        assert_eq!(loaded.selected, Some(0));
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
}

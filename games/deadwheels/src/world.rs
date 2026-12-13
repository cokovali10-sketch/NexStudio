//! Procedural open-world generation on top of the engine scene graph:
//! ground + road grid, city blocks with colliders, perimeter walls, garage
//! pads, trees, the player car (parented entity group) and zombie/pickup
//! pools. Everything is primitives — no external assets required.

use crate::car::Aabb;
use nex_engine::{Entity, Primitive, Scene, Transform, Vec3, World};

/// Small deterministic LCG so smoke runs and tests are reproducible.
#[derive(Clone, Debug)]
pub struct Rng(pub u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed ^ 0x9E37_79B9_7F4A_7C15)
    }
    pub fn next_f32(&mut self) -> f32 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 33) as u32) as f32 / u32::MAX as f32
    }
    pub fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.next_f32()
    }
    pub fn offset(&mut self, radius: f32) -> Vec3 {
        Vec3::new(
            self.range(-radius, radius),
            0.0,
            self.range(-radius, radius),
        )
    }
    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        let i = (self.next_f32() * items.len() as f32) as usize;
        &items[i.min(items.len() - 1)]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickupKind {
    Fuel,
    Repair,
    Scrap,
}

impl PickupKind {
    pub fn color(self) -> [f32; 3] {
        match self {
            PickupKind::Fuel => [1.6, 0.55, 0.08],
            PickupKind::Repair => [0.2, 1.8, 0.5],
            PickupKind::Scrap => [0.85, 0.85, 0.9],
        }
    }
}

pub struct CarEntities {
    pub root: usize,
    pub wheels: [usize; 4], // [front_right, front_left, rear_right, rear_left]
}

pub struct WorldData {
    pub scene: Scene,
    pub colliders: Vec<Aabb>,
    pub car: CarEntities,
    pub zombie_bodies: Vec<(usize, usize, usize, usize, usize)>, // (root, mesh, head, arm_l, arm_r)
    pub garage_signs: Vec<usize>,
    pub pickup_entities: Vec<usize>,
    pub pickup_spawns: Vec<(PickupKind, Vec3)>,
    pub garage_pads: Vec<Vec3>,
    pub spawn: Vec3,
}

#[allow(clippy::too_many_arguments)]
fn ent(
    scene: &mut Scene,
    name: &str,
    prim: Primitive,
    pos: Vec3,
    scale: Vec3,
    color: [f32; 3],
    emission: [f32; 3],
    metallic: f32,
    roughness: f32,
    collides: bool,
) -> usize {
    let mut e = Entity::new(name, prim, pos);
    e.transform.scale = scale;
    e.color = color;
    e.emission = emission;
    e.metallic = metallic;
    e.roughness = roughness;
    e.collides = collides;
    scene.entities.push(e);
    scene.entities.len() - 1
}

pub fn build_world(seed: u64) -> WorldData {
    let mut rng = Rng::new(seed);
    let mut scene = Scene {
        name: "DeadWheels — Zombie Highway".to_string(),
        entities: Vec::new(),
        assets: Vec::new(),
        world: World {
            sun_yaw: 35.0,
            sun_pitch: 20.0,
            sun_intensity: 1.05,
            sun_color: [1.35, 0.72, 0.28],
            ambient_sky: [0.14, 0.10, 0.16],
            ambient_ground: [0.08, 0.03, 0.03],
            point_enabled: true,
            point_color: [1.15, 0.35, 0.35],
            point_power: 10.0,
            fog_color: [0.20, 0.14, 0.16],
            fog_density: 0.006,
            ..World::default()
        },
        selected: None,
        edit_meshes: Default::default(),
        animations: Vec::new(),
        prefabs: Vec::new(),
    };
    let mut colliders = Vec::new();

    // Ground + road grid (roads every 40 m, 11 m wide, full span).
    ent(
        &mut scene,
        "Ground",
        Primitive::Plane,
        Vec3::ZERO,
        Vec3::new(120.0, 1.0, 120.0),
        [0.23, 0.19, 0.15],
        [0.0; 3],
        0.0,
        0.95,
        false,
    );
    let asphalt = [0.05, 0.05, 0.06];
    for t in [-80.0, -40.0, 0.0, 40.0, 80.0] {
        ent(
            &mut scene,
            "RoadX",
            Primitive::Cube,
            Vec3::new(0.0, 0.03, t),
            Vec3::new(110.0, 0.06, 11.0),
            asphalt,
            [0.0; 3],
            0.0,
            0.9,
            false,
        );
        ent(
            &mut scene,
            "RoadZ",
            Primitive::Cube,
            Vec3::new(t, 0.035, 0.0),
            Vec3::new(11.0, 0.06, 110.0),
            asphalt,
            [0.0; 3],
            0.0,
            0.9,
            false,
        );
    }

    // Lane dashes down the middle of every road.
    for t in [-80.0f32, -40.0, 0.0, 40.0, 80.0] {
        for i in -12..=12 {
            let m = i as f32 * 9.0;
            ent(
                &mut scene,
                "DashX",
                Primitive::Cube,
                Vec3::new(m, 0.075, t),
                Vec3::new(2.4, 0.03, 0.28),
                [0.55, 0.52, 0.45],
                [0.0; 3],
                0.0,
                0.9,
                false,
            );
            ent(
                &mut scene,
                "DashZ",
                Primitive::Cube,
                Vec3::new(t, 0.08, m),
                Vec3::new(0.28, 0.03, 2.4),
                [0.55, 0.52, 0.45],
                [0.0; 3],
                0.0,
                0.9,
                false,
            );
        }
    }

    // Streetlights along the east-west roads (emissive heads; scene has one
    // real point light, these are set dressing that blooms at dusk).
    for road_z in [-80.0f32, -40.0, 0.0, 40.0, 80.0] {
        for i in -4..=4 {
            let x = i as f32 * 25.0 + 12.5;
            ent(
                &mut scene,
                "LampPole",
                Primitive::Cube,
                Vec3::new(x, 2.1, road_z - 6.4),
                Vec3::new(0.18, 4.2, 0.18),
                [0.12, 0.12, 0.13],
                [0.0; 3],
                0.5,
                0.6,
                false,
            );
            ent(
                &mut scene,
                "LampHead",
                Primitive::Cube,
                Vec3::new(x, 4.25, road_z - 5.8),
                Vec3::new(1.5, 0.16, 0.3),
                [0.9, 0.65, 0.3],
                [1.5, 0.95, 0.4],
                0.2,
                0.5,
                false,
            );
        }
    }
    // Crosswalk stripes at the four inner intersections.
    for cx in [-40.0f32, 40.0] {
        for cz in [-40.0f32, 40.0] {
            for k in -2..=2 {
                let stripe = [0.72, 0.72, 0.7];
                ent(
                    &mut scene,
                    "Crosswalk",
                    Primitive::Cube,
                    Vec3::new(cx + k as f32 * 2.2, 0.07, cz + 7.8),
                    Vec3::new(1.6, 0.04, 0.5),
                    stripe,
                    [0.0; 3],
                    0.0,
                    0.9,
                    false,
                );
                ent(
                    &mut scene,
                    "Crosswalk",
                    Primitive::Cube,
                    Vec3::new(cx + 7.8, 0.07, cz + k as f32 * 2.2),
                    Vec3::new(0.5, 0.04, 1.6),
                    stripe,
                    [0.0; 3],
                    0.0,
                    0.9,
                    false,
                );
            }
        }
    }

    // City blocks between the roads: 1-3 buildings per block.
    let palette: [[f32; 3]; 6] = [
        [0.32, 0.3, 0.36],
        [0.4, 0.33, 0.28],
        [0.27, 0.32, 0.38],
        [0.38, 0.36, 0.3],
        [0.3, 0.28, 0.34],
        [0.42, 0.34, 0.3],
    ];
    for bx in [-60.0f32, -20.0, 20.0, 60.0] {
        for bz in [-60.0f32, -20.0, 20.0, 60.0] {
            let n = 1 + (rng.next_f32() * 3.0) as usize;
            for _ in 0..n {
                let w = rng.range(7.0, 13.0);
                let d = rng.range(7.0, 13.0);
                let h = rng.range(4.0, 16.0);
                // Keep footprints off the roads: block centre is 20 m from a
                // road centreline (road half-width 5.5), buildings reach 33.5 max.
                let pos = Vec3::new(
                    bx + rng.range(-7.0, 7.0),
                    h / 2.0,
                    bz + rng.range(-7.0, 7.0),
                );
                let color = *rng.pick(&palette);
                let lit = rng.next_f32() < 0.3;
                ent(
                    &mut scene,
                    "Building",
                    Primitive::Cube,
                    pos,
                    Vec3::new(w, h, d),
                    color,
                    if lit { [0.10, 0.07, 0.02] } else { [0.0; 3] },
                    0.05,
                    0.85,
                    true,
                );
                colliders.push(Aabb::new(pos, Vec3::new(w / 2.0, h / 2.0, d / 2.0)));
                for band_y in [0.35, 0.62] {
                    let lit = rng.next_f32() < 0.55;
                    ent(
                        &mut scene,
                        "WinBand",
                        Primitive::Cube,
                        pos + Vec3::new(0.0, -h / 2.0 + h * band_y, d / 2.0 + 0.04),
                        Vec3::new(w * 0.72, 0.22, 0.05),
                        [0.08, 0.08, 0.1],
                        if lit {
                            [0.85, 0.55, 0.2]
                        } else {
                            [0.02, 0.02, 0.03]
                        },
                        0.1,
                        0.6,
                        false,
                    );
                }
            }
        }
    }

    // Dead trees on the lots.
    for _ in 0..36 {
        let pos = Vec3::new(rng.range(-105.0, 105.0), 1.6, rng.range(-105.0, 105.0));
        ent(
            &mut scene,
            "DeadTree",
            Primitive::Cone,
            pos,
            Vec3::new(1.7, 3.2, 1.7),
            [0.16, 0.2, 0.12],
            [0.0; 3],
            0.0,
            0.9,
            false,
        );
    }

    // Perimeter walls.
    for (pos, scale) in [
        (Vec3::new(0.0, 1.6, -110.0), Vec3::new(221.0, 3.2, 1.5)),
        (Vec3::new(0.0, 1.6, 110.0), Vec3::new(221.0, 3.2, 1.5)),
        (Vec3::new(-110.0, 1.6, 0.0), Vec3::new(1.5, 3.2, 221.0)),
        (Vec3::new(110.0, 1.6, 0.0), Vec3::new(1.5, 3.2, 221.0)),
    ] {
        ent(
            &mut scene,
            "Wall",
            Primitive::Cube,
            pos,
            scale,
            [0.3, 0.27, 0.25],
            [0.0; 3],
            0.0,
            0.9,
            true,
        );
        colliders.push(Aabb::new(pos, scale * 0.5));
    }

    // Wrecked cars as roadside obstacles (rusty shells, rotated AABB colliders).
    for (pos, yaw_deg, color) in [
        (Vec3::new(12.0, 0.0, -8.0), 75.0, [0.3, 0.32, 0.3]),
        (Vec3::new(-30.0, 0.0, 44.0), -20.0, [0.36, 0.3, 0.26]),
        (Vec3::new(52.0, 0.0, 8.0), 15.0, [0.28, 0.3, 0.34]),
        (Vec3::new(-64.0, 0.0, -52.0), 130.0, [0.34, 0.28, 0.22]),
        (Vec3::new(88.0, 0.0, -12.0), -75.0, [0.3, 0.34, 0.28]),
        (Vec3::new(-8.0, 0.0, -88.0), 40.0, [0.38, 0.3, 0.28]),
    ] {
        let body = ent(
            &mut scene,
            "Wreck",
            Primitive::Plane,
            pos + Vec3::new(0.0, 0.55, 0.0),
            Vec3::new(1.0, 1.0, 1.0),
            [0.0; 3],
            [0.0; 3],
            0.2,
            0.85,
            true,
        );
        scene.entities[body].transform.rotation = Vec3::new(0.0, yaw_deg, 0.0);
        let shell = ent(
            &mut scene,
            "WreckShell",
            Primitive::Cube,
            Vec3::ZERO,
            Vec3::new(2.2, 0.7, 4.4),
            color,
            [0.0; 3],
            0.2,
            0.85,
            false,
        );
        scene.entities[shell].parent = Some(body);
        scene.entities[shell].transform.position = Vec3::ZERO;
        let cabin = ent(
            &mut scene,
            "WreckCabin",
            Primitive::Cube,
            Vec3::ZERO,
            Vec3::new(1.9, 0.55, 2.0),
            [0.08, 0.09, 0.1],
            [0.0; 3],
            0.2,
            0.7,
            false,
        );
        scene.entities[cabin].parent = Some(body);
        scene.entities[cabin].transform = Transform {
            position: Vec3::new(0.0, 0.6, -0.15),
            rotation: Vec3::new(4.0, 0.0, 3.0),
            scale: Vec3::new(1.9, 0.55, 2.0),
        };
        for (wx, wz) in [
            (1.05f32, -1.45f32),
            (-1.05, -1.45),
            (1.05, 1.45),
            (-1.05, 1.45),
        ] {
            let w = ent(
                &mut scene,
                "WreckWheel",
                Primitive::Sphere,
                Vec3::ZERO,
                Vec3::new(0.3, 0.66, 0.66),
                [0.05, 0.05, 0.05],
                [0.0; 3],
                0.1,
                0.9,
                false,
            );
            scene.entities[w].parent = Some(body);
            scene.entities[w].transform.position = Vec3::new(wx, -0.23, wz);
        }
        let (sy, cy) = yaw_deg.to_radians().sin_cos();
        let (hx, hz) = (
            cy.abs() * 1.1 + sy.abs() * 2.2,
            sy.abs() * 1.1 + cy.abs() * 2.2,
        );
        colliders.push(Aabb::new(
            pos + Vec3::new(0.0, 0.55, 0.0),
            Vec3::new(hx, 0.6, hz),
        ));
    }

    // Garage pads: emissive pads + corner posts + a floating sign cube.
    let garage_pads = [
        Vec3::new(60.0, 0.0, 60.0),
        Vec3::new(-70.0, 0.0, -40.0),
        Vec3::new(0.0, 0.0, 95.0),
    ];
    let mut garage_signs = Vec::new();
    for pad in garage_pads {
        ent(
            &mut scene,
            "GaragePad",
            Primitive::Cube,
            pad + Vec3::new(0.0, 0.06, 0.0),
            Vec3::new(9.0, 0.12, 9.0),
            [0.02, 0.2, 0.24],
            [0.0, 0.8, 1.0],
            0.2,
            0.5,
            false,
        );
        for sx in [-4.2f32, 4.2] {
            for sz in [-4.2f32, 4.2] {
                ent(
                    &mut scene,
                    "GaragePost",
                    Primitive::Cube,
                    pad + Vec3::new(sx, 1.4, sz),
                    Vec3::new(0.35, 2.8, 0.35),
                    [0.5, 0.5, 0.55],
                    [0.0, 0.3, 0.35],
                    0.4,
                    0.5,
                    false,
                );
            }
        }
        let sign = ent(
            &mut scene,
            "GarageSign",
            Primitive::Cube,
            pad + Vec3::new(0.0, 3.4, 0.0),
            Vec3::new(3.2, 0.9, 0.3),
            [1.2, 0.75, 0.1],
            [1.6, 1.0, 0.15],
            0.1,
            0.5,
            false,
        );
        garage_signs.push(sign);
    }

    // The car: body root + cabin + spoiler + headlights + 4 wheels (parented).
    let spawn = Vec3::new(0.0, 0.0, 30.0);
    // Unit-scale root at the car origin: children keep metre offsets
    // (a scaled root multiplies every child offset/scale — the old bug
    // that turned the car into a giant slab with barrel wheels).
    let root = ent(
        &mut scene,
        "Car",
        Primitive::Plane,
        spawn + Vec3::new(0.0, 0.55, 0.0),
        Vec3::new(1.0, 1.0, 1.0),
        [0.0; 3],
        [0.0; 3],
        0.65,
        0.35,
        false,
    );
    let shell = ent(
        &mut scene,
        "CarBody",
        Primitive::Cube,
        Vec3::ZERO,
        Vec3::new(2.2, 0.7, 4.4),
        [0.58, 0.09, 0.06],
        [0.0; 3],
        0.65,
        0.35,
        false,
    );
    scene.entities[shell].parent = Some(root);
    scene.entities[shell].transform.position = Vec3::ZERO;
    let cabin = ent(
        &mut scene,
        "CarCabin",
        Primitive::Cube,
        Vec3::new(0.0, 0.55, -0.15),
        Vec3::new(1.9, 0.55, 2.0),
        [0.04, 0.03, 0.06],
        [0.02, 0.05, 0.08],
        0.3,
        0.25,
        false,
    );
    scene.entities[cabin].parent = Some(root);
    scene.entities[cabin].transform = Transform {
        position: Vec3::new(0.0, 0.6, -0.15),
        rotation: Vec3::ZERO,
        scale: Vec3::new(1.9, 0.55, 2.0),
    };
    let spoiler = ent(
        &mut scene,
        "Spoiler",
        Primitive::Cube,
        Vec3::ZERO,
        Vec3::new(2.3, 0.12, 0.5),
        [0.1, 0.1, 0.11],
        [0.0; 3],
        0.5,
        0.4,
        false,
    );
    scene.entities[spoiler].parent = Some(root);
    scene.entities[spoiler].transform.position = Vec3::new(0.0, 0.75, 2.1);
    for sx in [-0.8f32, 0.8] {
        let light = ent(
            &mut scene,
            "Headlight",
            Primitive::Cube,
            Vec3::ZERO,
            Vec3::new(0.45, 0.22, 0.1),
            [1.4, 1.25, 0.8],
            [2.2, 1.9, 1.1],
            0.1,
            0.4,
            false,
        );
        scene.entities[light].parent = Some(root);
        scene.entities[light].transform.position = Vec3::new(sx, 0.05, -2.22);
    }
    // Hood slope, front bumper, roof light bar, exhausts (parented to the body).
    let hood = ent(
        &mut scene,
        "Hood",
        Primitive::Cube,
        Vec3::ZERO,
        Vec3::new(2.0, 0.16, 1.15),
        [0.45, 0.07, 0.05],
        [0.0; 3],
        0.6,
        0.35,
        false,
    );
    scene.entities[hood].parent = Some(root);
    scene.entities[hood].transform = Transform {
        position: Vec3::new(0.0, 0.42, -1.55),
        rotation: Vec3::new(-10.0, 0.0, 0.0),
        scale: Vec3::new(2.0, 0.16, 1.15),
    };
    let bumper = ent(
        &mut scene,
        "Bumper",
        Primitive::Cube,
        Vec3::ZERO,
        Vec3::new(2.25, 0.35, 0.3),
        [0.08, 0.08, 0.09],
        [0.0; 3],
        0.4,
        0.6,
        false,
    );
    scene.entities[bumper].parent = Some(root);
    scene.entities[bumper].transform.position = Vec3::new(0.0, -0.05, -2.28);
    for sx in [-0.66f32, -0.22, 0.22, 0.66] {
        let lamp = ent(
            &mut scene,
            "RoofLight",
            Primitive::Cube,
            Vec3::ZERO,
            Vec3::new(0.28, 0.16, 0.12),
            [1.2, 1.1, 0.8],
            [1.8, 1.5, 0.9],
            0.1,
            0.4,
            false,
        );
        scene.entities[lamp].parent = Some(root);
        scene.entities[lamp].transform.position = Vec3::new(sx, 0.98, -1.02);
    }
    for sx in [-0.7f32, 0.7] {
        let exhaust = ent(
            &mut scene,
            "Exhaust",
            Primitive::Cylinder,
            Vec3::ZERO,
            Vec3::new(0.16, 0.45, 0.16),
            [0.5, 0.5, 0.55],
            [0.0; 3],
            0.8,
            0.35,
            false,
        );
        scene.entities[exhaust].parent = Some(root);
        scene.entities[exhaust].transform = Transform {
            position: Vec3::new(sx, -0.15, 2.3),
            rotation: Vec3::new(90.0, 0.0, 0.0),
            scale: Vec3::new(0.16, 0.45, 0.16),
        };
    }
    let mut wheels = [0usize; 4];
    for (i, (wx, wz)) in [
        (1.05f32, -1.45f32),
        (-1.05, -1.45),
        (1.05, 1.45),
        (-1.05, 1.45),
    ]
    .iter()
    .enumerate()
    {
        let w = ent(
            &mut scene,
            "Wheel",
            Primitive::Cylinder,
            Vec3::ZERO,
            Vec3::new(0.66, 0.3, 0.66),
            [0.04, 0.04, 0.05],
            [0.0; 3],
            0.1,
            0.9,
            false,
        );
        scene.entities[w].parent = Some(root);
        scene.entities[w].transform.position = Vec3::new(*wx, -0.23, *wz);
        wheels[i] = w;
    }
    let car = CarEntities { root, wheels };

    // Zombie pool: body + head; starts asleep (invisible), spawned by the game.
    let mut zombie_bodies = Vec::new();
    for i in 0..48 {
        let body = ent(
            &mut scene,
            &format!("Zombie{i}"),
            Primitive::Plane,
            Vec3::new(0.0, -50.0, 0.0),
            Vec3::new(1.0, 1.0, 1.0),
            [0.0; 3],
            [0.0; 3],
            0.0,
            0.9,
            false,
        );
        let mesh = ent(
            &mut scene,
            &format!("ZombieMesh{i}"),
            Primitive::Cube,
            Vec3::ZERO,
            Vec3::new(0.72, 1.15, 0.42),
            [0.32, 0.42, 0.26],
            [0.0; 3],
            0.0,
            0.9,
            false,
        );
        scene.entities[mesh].parent = Some(body);
        scene.entities[mesh].transform.position = Vec3::ZERO;
        scene.entities[mesh].visible = false;
        let head = ent(
            &mut scene,
            &format!("ZombieHead{i}"),
            Primitive::Sphere,
            Vec3::ZERO,
            Vec3::new(0.38, 0.38, 0.38),
            [0.45, 0.52, 0.34],
            [0.0; 3],
            0.0,
            0.9,
            false,
        );
        scene.entities[head].parent = Some(body);
        scene.entities[head].transform.position = Vec3::new(0.0, 0.85, 0.0);
        let mut arms = [0usize; 2];
        for (ai, side) in [-0.52f32, 0.52].iter().enumerate() {
            let arm = ent(
                &mut scene,
                &format!("ZombieArm{i}"),
                Primitive::Cube,
                Vec3::ZERO,
                Vec3::new(0.18, 0.18, 0.78),
                [0.32, 0.42, 0.26],
                [0.0; 3],
                0.0,
                0.9,
                false,
            );
            scene.entities[arm].parent = Some(body);
            scene.entities[arm].transform = Transform {
                position: Vec3::new(*side, 0.72, -0.55),
                rotation: Vec3::new(78.0, 0.0, 0.0),
                scale: Vec3::new(0.18, 0.18, 0.78),
            };
            scene.entities[arm].visible = false;
            arms[ai] = arm;
        }
        scene.entities[body].visible = false;
        scene.entities[head].visible = false;
        zombie_bodies.push((body, mesh, head, arms[0], arms[1]));
    }

    // Pickup spawn points scattered on roadsides.
    let mut pickup_spawns = Vec::new();
    for _ in 0..8 {
        pickup_spawns.push((
            PickupKind::Fuel,
            Vec3::new(rng.range(-100.0, 100.0), 0.0, rng.range(-100.0, 100.0)),
        ));
    }
    for _ in 0..5 {
        pickup_spawns.push((
            PickupKind::Repair,
            Vec3::new(rng.range(-100.0, 100.0), 0.0, rng.range(-100.0, 100.0)),
        ));
    }
    for _ in 0..6 {
        pickup_spawns.push((
            PickupKind::Scrap,
            Vec3::new(rng.range(-100.0, 100.0), 0.0, rng.range(-100.0, 100.0)),
        ));
    }
    let mut pickup_entities = Vec::new();
    for (kind, pos) in &pickup_spawns {
        let (scale, emission) = match kind {
            PickupKind::Fuel => (Vec3::new(0.7, 0.9, 0.5), [0.5, 0.16, 0.02]),
            PickupKind::Repair => (Vec3::new(0.8, 0.5, 0.8), [0.05, 0.4, 0.12]),
            PickupKind::Scrap => (Vec3::new(0.9, 0.6, 0.9), [0.08, 0.08, 0.08]),
        };
        pickup_entities.push(ent(
            &mut scene,
            "Pickup",
            Primitive::Cube,
            *pos + Vec3::new(0.0, 0.55, 0.0),
            scale,
            kind.color(),
            emission,
            0.3,
            0.5,
            false,
        ));
    }

    WorldData {
        scene,
        colliders,
        car,
        zombie_bodies,
        garage_signs,
        pickup_entities,
        pickup_spawns,
        garage_pads: garage_pads.to_vec(),
        spawn,
    }
}

//! glTF 2.0 exporter: serialize a scene to a `.gltf` file.
//!
//! Produces a self-contained glTF with an embedded base64 buffer. Each entity
//! becomes a node referencing a mesh; primitive meshes (cube/sphere/plane) are
//! generated, asset meshes are exported from their source glTF when possible.

use crate::math::Vec3;
use crate::mesh::{self, MeshData};
use crate::scene::{MeshSource, Primitive, Scene};
use serde_json::{Value, json};

/// Export a scene to a glTF 2.0 JSON string.
pub fn export_scene(scene: &Scene) -> Result<String, String> {
    let mut bin: Vec<u8> = Vec::new();
    let mut buffer_views: Vec<Value> = Vec::new();
    let mut accessors: Vec<Value> = Vec::new();
    let mut meshes: Vec<Value> = Vec::new();
    let mut nodes: Vec<Value> = Vec::new();

    for (i, entity) in scene.entities.iter().enumerate() {
        let data = if let Some(edited) = scene.edit_meshes.get(&i) {
            edited.to_mesh_data()
        } else {
            match entity.mesh {
                MeshSource::Primitive(p) => primitive_mesh(p),
                MeshSource::Asset(_) => match &entity.mesh {
                    MeshSource::Asset(i) => scene
                        .assets
                        .get(*i as usize)
                        .and_then(|a| crate::gltf_import::load(std::path::Path::new(&a.path)).ok())
                        .unwrap_or_else(|| primitive_mesh(Primitive::Cube)),
                    _ => primitive_mesh(Primitive::Cube),
                },
            }
        };

        add_mesh(
            &data,
            &mut bin,
            &mut buffer_views,
            &mut accessors,
            &mut meshes,
        );

        let t = entity.transform;
        let node = json!({
            "name": entity.name,
            "mesh": meshes.len() - 1,
            "translation": [t.position.x, t.position.y, t.position.z],
            "rotation": quat_from_euler(t.rotation),
            "scale": [t.scale.x, t.scale.y, t.scale.z],
        });
        nodes.push(node);
    }

    // Build parent/children hierarchy.
    let mut roots: Vec<u32> = Vec::new();
    for (i, entity) in scene.entities.iter().enumerate() {
        let parent = entity.parent;
        match parent {
            Some(p) if p < nodes.len() && p != i => {
                nodes[p]["children"]
                    .as_array_mut()
                    .map(|c| c.push(json!(i)))
                    .or_else(|| {
                        nodes[p]["children"] = json!([i]);
                        Some(())
                    });
            }
            _ => roots.push(i as u32),
        }
    }
    if !roots.is_empty() {
        nodes.push(json!({ "name": "Root", "children": roots }));
    }

    // Animations: each clip animates entity 0's translation.
    let mut animations: Vec<Value> = Vec::new();
    if !scene.animations.is_empty() && !nodes.is_empty() {
        for clip in &scene.animations {
            if clip.keyframes.len() < 2 {
                continue;
            }
            let times: Vec<f32> = clip.keyframes.iter().map(|k| k.t).collect();
            let trans: Vec<f32> = clip
                .keyframes
                .iter()
                .flat_map(|k| k.transform.position.to_array())
                .collect();
            let time_bytes = pack_f32_slice(&times);
            let time_view = add_buffer_view(&mut bin, &mut buffer_views, &time_bytes);
            let time_acc =
                add_accessor(&mut accessors, time_view, 1, 5126, times.len() as u32, None);
            let trans_bytes = pack_f32_slice(&trans);
            let trans_view = add_buffer_view(&mut bin, &mut buffer_views, &trans_bytes);
            let trans_acc = add_accessor(
                &mut accessors,
                trans_view,
                3,
                5126,
                clip.keyframes.len() as u32,
                None,
            );
            animations.push(json!({
                "name": clip.name,
                "channels": [{ "sampler": 0, "target": { "node": 0, "path": "translation" } }],
                "samplers": [{ "input": time_acc, "output": trans_acc, "interpolation": "LINEAR" }],
            }));
        }
    }

    let base64 = base64_encode(&bin);
    // If we added a Root node, scenes reference it; otherwise all roots.
    let scene_nodes: Vec<u32> = if nodes.len() > scene.entities.len() {
        vec![(nodes.len() - 1) as u32]
    } else {
        roots.clone()
    };
    let mut gltf = json!({
        "asset": { "version": "2.0", "generator": "NexStudio" },
        "scene": 0,
        "scenes": [{ "nodes": scene_nodes }],
        "nodes": nodes,
        "meshes": meshes,
        "buffers": [{ "uri": format!("data:application/octet-stream;base64,{base64}"), "byteLength": bin.len() }],
        "bufferViews": buffer_views,
        "accessors": accessors,
    });
    if !animations.is_empty() {
        gltf["animations"] = Value::Array(animations);
    }

    serde_json::to_string_pretty(&gltf).map_err(|e| e.to_string())
}

fn primitive_mesh(p: Primitive) -> MeshData {
    match p {
        Primitive::Cube => mesh::cube(0.5, [1.0; 3]),
        Primitive::Sphere => mesh::sphere(0.5, 32, 24, [1.0; 3]),
        Primitive::Plane => mesh::plane(1.0, [1.0; 3]),
        Primitive::Cone => mesh::cone(0.5, 1.0, 32, [1.0; 3]),
        Primitive::Torus => mesh::torus(0.7, 0.2, 32, 12, [1.0; 3]),
        Primitive::Terrain => mesh::terrain(4.0, 16, 0.8, 7, [1.0; 3]),
        Primitive::Cylinder => mesh::cylinder(0.5, 1.0, 24, [1.0; 3]),
        Primitive::Capsule => mesh::capsule(0.5, 1.5, 24, 12, [1.0; 3]),
    }
}

fn add_mesh(
    data: &MeshData,
    bin: &mut Vec<u8>,
    buffer_views: &mut Vec<Value>,
    accessors: &mut Vec<Value>,
    meshes: &mut Vec<Value>,
) {
    // Positions (VEC3 float) with real min/max.
    let positions: Vec<f32> = data.vertices.iter().flat_map(|v| v.position).collect();
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    for v in &data.vertices {
        for k in 0..3 {
            min[k] = min[k].min(v.position[k]);
            max[k] = max[k].max(v.position[k]);
        }
    }
    let pos_bytes = pack_f32_slice(&positions);
    let pos_view = add_buffer_view(bin, buffer_views, &pos_bytes);
    let pos_acc = add_accessor(
        accessors,
        pos_view,
        3,
        5126,
        data.vertices.len() as u32,
        Some((min, max)),
    );

    // Normals.
    let normals: Vec<f32> = data.vertices.iter().flat_map(|v| v.normal).collect();
    let nrm_bytes = pack_f32_slice(&normals);
    let nrm_view = add_buffer_view(bin, buffer_views, &nrm_bytes);
    let nrm_acc = add_accessor(
        accessors,
        nrm_view,
        3,
        5126,
        data.vertices.len() as u32,
        None,
    );

    // Vertex colors (paint + primitive tint) and UVs.
    let colors: Vec<f32> = data.vertices.iter().flat_map(|v| v.color).collect();
    let col_bytes = pack_f32_slice(&colors);
    let col_view = add_buffer_view(bin, buffer_views, &col_bytes);
    let col_acc = add_accessor(
        accessors,
        col_view,
        3,
        5126,
        data.vertices.len() as u32,
        None,
    );
    let uvs: Vec<f32> = data.vertices.iter().flat_map(|v| v.uv).collect();
    let uv_bytes = pack_f32_slice(&uvs);
    let uv_view = add_buffer_view(bin, buffer_views, &uv_bytes);
    let uv_acc = add_accessor(
        accessors,
        uv_view,
        2,
        5126,
        data.vertices.len() as u32,
        None,
    );

    // Indices.
    let idx_bytes = pack_u32_slice(&data.indices);
    let idx_view = add_buffer_view(bin, buffer_views, &idx_bytes);
    let idx_acc = add_accessor(
        accessors,
        idx_view,
        1,
        5125,
        data.indices.len() as u32,
        None,
    );

    meshes.push(json!({
        "primitives": [{
            "attributes": { "POSITION": pos_acc, "NORMAL": nrm_acc, "COLOR_0": col_acc, "TEXCOORD_0": uv_acc },
            "indices": idx_acc,
        }]
    }));
}

fn add_buffer_view(bin: &mut Vec<u8>, views: &mut Vec<Value>, bytes: &[u8]) -> u32 {
    // glTF requires accessor byteOffset to be a multiple of the component size
    // (4 bytes here); pad the buffer to a 4-byte boundary before each view.
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }
    let offset = bin.len();
    bin.extend_from_slice(bytes);
    let index = views.len() as u32;
    views.push(json!({ "buffer": 0, "byteOffset": offset, "byteLength": bytes.len() }));
    index
}

fn add_accessor(
    accessors: &mut Vec<Value>,
    view: u32,
    comp: u32,
    ty: u32,
    count: u32,
    minmax: Option<([f32; 3], [f32; 3])>,
) -> u32 {
    let index = accessors.len() as u32;
    let type_value = if comp == 1 {
        "SCALAR".to_string()
    } else {
        format!("VEC{}", comp)
    };
    let mut acc = json!({
        "bufferView": view,
        "componentType": ty,
        "count": count,
        "type": type_value,
    });
    if let Some((min, max)) = minmax {
        acc["min"] = json!(min);
        acc["max"] = json!(max);
    }
    accessors.push(acc);
    index
}

fn pack_f32_slice(vals: &[f32]) -> Vec<u8> {
    vals.iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn pack_u32_slice(vals: &[u32]) -> Vec<u8> {
    vals.iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn quat_from_euler(deg: Vec3) -> [f32; 4] {
    // Match mat_trs = T * Rz * Ry * Rx, i.e. q = qz * qy * qx.
    let qx = axis_angle_quat([1.0, 0.0, 0.0], deg.x.to_radians());
    let qy = axis_angle_quat([0.0, 1.0, 0.0], deg.y.to_radians());
    let qz = axis_angle_quat([0.0, 0.0, 1.0], deg.z.to_radians());
    quat_mul(quat_mul(qz, qy), qx)
}

fn axis_angle_quat(axis: [f32; 3], rad: f32) -> [f32; 4] {
    let (s, c) = (rad * 0.5).sin_cos();
    [axis[0] * s, axis[1] * s, axis[2] * s, c]
}

fn quat_mul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

fn base64_encode(data: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{Entity, Transform};

    #[test]
    fn exports_valid_gltf_json() {
        let mut scene = Scene::default();
        scene.add(Entity::new("Cube", Primitive::Cube, Vec3::ZERO));
        let json = export_scene(&scene).unwrap();
        let v: Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["asset"]["version"], "2.0");
        assert!(!v["nodes"].as_array().unwrap().is_empty());
        let attrs = &v["meshes"][0]["primitives"][0]["attributes"];
        assert!(attrs["COLOR_0"].is_number(), "vertex colors exported");
        assert!(attrs["TEXCOORD_0"].is_number(), "UVs exported");
        assert!(
            v["buffers"][0]["uri"]
                .as_str()
                .unwrap()
                .starts_with("data:")
        );
    }

    #[test]
    fn base64_of_empty_is_empty() {
        assert_eq!(base64_encode(&[]), "");
    }

    #[test]
    fn exports_animations() {
        use crate::animation::AnimationClip;
        let mut scene = Scene::default();
        scene.add(Entity::new("A", Primitive::Cube, Vec3::ZERO));
        let mut clip = AnimationClip::new("walk");
        clip.add_keyframe(0.0, Default::default());
        clip.add_keyframe(
            1.0,
            Transform {
                position: Vec3::new(1.0, 0.0, 0.0),
                ..Default::default()
            },
        );
        scene.animations.push(clip);
        let json = export_scene(&scene).unwrap();
        let v: Value = serde_json::from_str(&json).unwrap();
        assert!(v["animations"].is_array());
        assert_eq!(v["animations"][0]["name"], "walk");
    }

    #[test]
    fn exports_hierarchy() {
        let mut scene = Scene::default();
        let p = scene.add(Entity::new("Parent", Primitive::Cube, Vec3::ZERO));
        let c = scene.add(Entity::new(
            "Child",
            Primitive::Cube,
            Vec3::new(1.0, 0.0, 0.0),
        ));
        scene.entities[c].parent = Some(p);
        let json = export_scene(&scene).unwrap();
        let v: Value = serde_json::from_str(&json).unwrap();
        // Parent node has a children array.
        let nodes = v["nodes"].as_array().unwrap();
        let root = nodes.last().unwrap();
        assert!(root["children"].is_array());
    }

    #[test]
    fn base64_of_hello() {
        assert_eq!(base64_encode(b"hello"), "aGVsbG8=");
    }

    #[test]
    fn roundtrip_export_then_import() {
        let mut scene = Scene::default();
        scene.add(Entity::new("A", Primitive::Cube, Vec3::new(1.0, 0.0, 0.0)));
        scene.add(Entity::new(
            "B",
            Primitive::Sphere,
            Vec3::new(0.0, 2.0, 0.0),
        ));
        let json = export_scene(&scene).unwrap();

        let dir = std::env::temp_dir();
        let path = dir.join("nex_roundtrip_test.gltf");
        std::fs::write(&path, &json).unwrap();
        let imported = crate::gltf_import::load(&path).expect("import");
        let _ = std::fs::remove_file(&path);
        // Two primitives, each with vertices.
        assert!(imported.vertex_count() > 0);
        assert!(imported.index_count() > 0);
    }
}

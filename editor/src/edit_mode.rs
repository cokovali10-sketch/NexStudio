//! Edit-mode mesh selection: picking, topology deletion and viewport overlay.
//!
//! `mesh_selection` holds indices whose meaning depends on `SelectMode`:
//! vertex indices, unique-edge indices, or triangle-face indices.

use super::*;
use crate::gizmo;
use egui::{Color32, Painter, Pos2, Rect, Stroke};
use nex_engine::ViewportRect;
use nex_engine::math::{Mat4, Vec3, mat_inverse, mat_transform_point};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MeshOp {
    Extrude,
    Inset,
    Bevel,
}

/// In-progress gizmo drag on Edit Mode elements. All positions are captured at
/// drag start so every frame applies the total delta instead of accumulating.
#[derive(Clone, Debug)]
pub(crate) struct MeshDrag {
    pub(crate) drag: gizmo::DragState,
    /// World-space median of the selected vertices at drag start.
    pivot_world: Vec3,
    /// Selected vertices with their local positions at drag start.
    start: Vec<(u32, Vec3)>,
}

impl App {
    /// Make sure the selected entity has an editable mesh and is the current
    /// edit target. Changing target clears the element selection.
    pub(crate) fn ensure_edit_mesh(&mut self) -> Option<usize> {
        let index = self.scene.selected?;
        if self.edit_target != Some(index) {
            self.edit_target = Some(index);
            self.mesh_selection.clear();
        }
        if !self.scene.edit_meshes.contains_key(&index) {
            let base = self.entity_base_mesh(index)?;
            self.scene
                .edit_meshes
                .insert(index, nex_engine::EditableMesh::from_mesh_data(&base));
        }
        Some(index)
    }

    /// Unique undirected edges of a mesh, sorted for stable indices.
    pub(crate) fn edit_edges(em: &nex_engine::EditableMesh) -> Vec<(u32, u32)> {
        let mut set = BTreeSet::new();
        for face in &em.faces {
            for (a, b) in [
                (face.v[0], face.v[1]),
                (face.v[1], face.v[2]),
                (face.v[2], face.v[0]),
            ] {
                set.insert(if a < b { (a, b) } else { (b, a) });
            }
        }
        set.into_iter().collect()
    }

    /// Unique vertex indices touched by the current element selection.
    pub(crate) fn selected_vertices(&self, em: &nex_engine::EditableMesh) -> BTreeSet<u32> {
        let mut set = BTreeSet::new();
        match self.select_mode {
            SelectMode::Vertex => set.extend(self.mesh_selection.iter().map(|i| *i as u32)),
            SelectMode::Edge => {
                let edges = Self::edit_edges(em);
                for ei in &self.mesh_selection {
                    if let Some(&(a, b)) = edges.get(*ei) {
                        set.insert(a);
                        set.insert(b);
                    }
                }
            }
            SelectMode::Face => {
                for fi in &self.mesh_selection {
                    if let Some(face) = em.faces.get(*fi) {
                        set.extend(face.v);
                    }
                }
            }
        }
        set
    }

    /// Local-space median of the selected elements, if any.
    pub(crate) fn mesh_selection_pivot_local(&self) -> Option<Vec3> {
        let index = self.scene.selected?;
        let em = self.scene.edit_meshes.get(&index)?;
        let verts = self.selected_vertices(em);
        if verts.is_empty() {
            return None;
        }
        let mut sum = Vec3::ZERO;
        let mut count = 0.0;
        for vi in verts {
            if let Some(v) = em.vertices.get(vi as usize) {
                sum += Vec3::from_array(v.position);
                count += 1.0;
            }
        }
        Some(sum / count)
    }

    /// World-space position of the selection median (gizmo origin).
    pub(crate) fn mesh_selection_pivot_world(&self) -> Option<Vec3> {
        let index = self.scene.selected?;
        let local = self.mesh_selection_pivot_local()?;
        let world = self.scene.world_transform(index).matrix();
        let w = mat_transform_point(world, local);
        Some(Vec3::new(w[0], w[1], w[2]))
    }

    /// Start dragging the element selection with the gizmo.
    pub(crate) fn begin_mesh_drag(
        &self,
        axis: usize,
        pointer: Pos2,
        viewport: ViewportRect,
        screen: Rect,
    ) -> Option<MeshDrag> {
        let index = self.scene.selected?;
        let em = self.scene.edit_meshes.get(&index)?;
        let pivot_world = self.mesh_selection_pivot_world()?;
        let drag = gizmo::begin_drag(
            self.gizmo_mode,
            axis,
            pointer,
            &self.camera,
            viewport,
            screen,
            pivot_world,
            nex_engine::Transform::default(),
        )?;
        let start = self
            .selected_vertices(em)
            .into_iter()
            .filter_map(|vi| {
                em.vertices
                    .get(vi as usize)
                    .map(|v| (vi, Vec3::from_array(v.position)))
            })
            .collect();
        Some(MeshDrag {
            drag,
            pivot_world,
            start,
        })
    }

    /// Apply a drag to the selected vertices, reading back from the captured
    /// start positions so the result is exact rather than incremental.
    pub(crate) fn apply_mesh_drag(&mut self, md: &MeshDrag, pointer: Pos2, snap: Option<f32>) {
        let Some(index) = self.scene.selected else {
            return;
        };
        let world = self.scene.world_transform(index).matrix();
        let inv = mat_inverse(world);
        let delta = md.drag.world_delta(pointer);
        let Some(em) = self.scene.edit_meshes.get_mut(&index) else {
            return;
        };
        for &(vi, p0) in &md.start {
            let p1 = transform_vertex(
                md.drag.mode,
                md.drag.axis,
                delta,
                snap,
                md.pivot_world,
                world,
                inv,
                p0,
            );
            if let Some(v) = em.vertices.get_mut(vi as usize) {
                v.position = p1.to_array();
            }
        }
        em.recompute_normals();
        self.invalidate_edit_mesh(index);
    }

    fn project_local(
        camera: &nex_engine::Camera,
        world: nex_engine::Mat4,
        local: Vec3,
        aspect: f32,
        screen: Rect,
    ) -> Option<(Pos2, f32)> {
        let w = mat_transform_point(world, local);
        let p = camera.project(Vec3::new(w[0], w[1], w[2]), aspect)?;
        let pos = Pos2::new(
            screen.min.x + p.x * screen.width(),
            screen.min.y + p.y * screen.height(),
        );
        Some((pos, p.depth))
    }

    /// Pick a vertex/edge/face under the pointer. `additive` toggles membership.
    pub(crate) fn pick_mesh_element(
        &mut self,
        viewport: ViewportRect,
        screen: Rect,
        pointer: Pos2,
        additive: bool,
    ) {
        let Some(index) = self.ensure_edit_mesh() else {
            return;
        };
        let aspect = viewport.aspect();
        let world = self.scene.world_transform(index).matrix();
        let Some(em) = self.scene.edit_meshes.get(&index) else {
            return;
        };

        let mut best: Option<(usize, f32, f32)> = None; // (index, screen dist, depth)
        let mut consider = |idx: usize, local: Vec3, radius: f32| {
            if let Some((pos, depth)) =
                Self::project_local(&self.camera, world, local, aspect, screen)
            {
                let d = (pos - pointer).length();
                if d <= radius {
                    let better = best
                        .map(|(_, bd, bz)| d < bd || (d == bd && depth < bz))
                        .unwrap_or(true);
                    if better {
                        best = Some((idx, d, depth));
                    }
                }
            }
        };

        match self.select_mode {
            SelectMode::Vertex => {
                for (i, v) in em.vertices.iter().enumerate() {
                    consider(i, Vec3::from_array(v.position), 11.0);
                }
            }
            SelectMode::Edge => {
                let edges = Self::edit_edges(em);
                for (i, (a, b)) in edges.iter().enumerate() {
                    let pa = Vec3::from_array(em.vertices[*a as usize].position);
                    let pb = Vec3::from_array(em.vertices[*b as usize].position);
                    consider(i, (pa + pb) * 0.5, 10.0);
                }
            }
            SelectMode::Face => {
                for (i, face) in em.faces.iter().enumerate() {
                    consider(i, em.face_center(face), 22.0);
                }
            }
        }

        match best {
            Some((idx, _, _)) => {
                if additive {
                    if !self.mesh_selection.insert(idx) {
                        self.mesh_selection.remove(&idx);
                    }
                } else {
                    self.mesh_selection.clear();
                    self.mesh_selection.insert(idx);
                }
            }
            None if !additive => self.mesh_selection.clear(),
            None => {}
        }
    }

    /// Delete the current element selection. Returns `true` if anything changed.
    pub(crate) fn delete_mesh_selection(&mut self) -> bool {
        let Some(index) = self.scene.selected else {
            return false;
        };
        if self.mesh_selection.is_empty() {
            return false;
        }
        let mode = self.select_mode;
        let selection = std::mem::take(&mut self.mesh_selection);
        let Some(em) = self.scene.edit_meshes.get_mut(&index) else {
            return false;
        };
        match mode {
            SelectMode::Vertex => {
                let verts: BTreeSet<u32> = selection.into_iter().map(|i| i as u32).collect();
                em.delete_vertices(&verts);
            }
            SelectMode::Face => em.delete_faces(&selection),
            SelectMode::Edge => {
                let edges = Self::edit_edges(em);
                let mut faces = BTreeSet::new();
                for ei in &selection {
                    if let Some(&(a, b)) = edges.get(*ei) {
                        for (fi, face) in em.faces.iter().enumerate() {
                            if face.v.contains(&a) && face.v.contains(&b) {
                                faces.insert(fi);
                            }
                        }
                    }
                }
                em.delete_faces(&faces);
            }
        }
        self.invalidate_edit_mesh(index);
        true
    }

    /// Apply a modeling op to every selected face.
    pub(crate) fn apply_mesh_op(&mut self, op: MeshOp) {
        let Some(index) = self.scene.selected else {
            return;
        };
        let mut faces: Vec<usize> = self.mesh_selection.iter().copied().collect();
        faces.sort_unstable();
        if faces.is_empty() {
            self.log(
                Level::Warn,
                "Select one or more faces first (press 3 for Face mode)",
            );
            return;
        }
        let Some(em) = self.scene.edit_meshes.get_mut(&index) else {
            return;
        };
        // Work from the highest index down: extrude/inset/bevel replace the
        // face in place and append new geometry, so lower indices stay valid.
        for &fi in faces.iter().rev() {
            match op {
                MeshOp::Extrude => em.extrude_face(fi, 0.25),
                MeshOp::Inset => em.inset_face(fi, 0.25),
                MeshOp::Bevel => em.bevel_face(fi, 0.04),
            }
        }
        self.invalidate_edit_mesh(index);
        self.log(Level::Info, format!("{:?}: {} face(s)", op, faces.len()));
    }

    pub(crate) fn invalidate_edit_mesh(&mut self, index: usize) {
        if let Some(renderer) = self.renderer.as_mut() {
            renderer.invalidate_asset(u32::MAX - index as u32);
        }
    }

    /// Draw the edit-mode wireframe, vertices and selection highlight.
    pub(crate) fn draw_edit_overlay(
        &self,
        painter: &Painter,
        viewport: ViewportRect,
        screen: Rect,
    ) {
        if !self.edit_mode {
            return;
        }
        let Some(index) = self.scene.selected else {
            return;
        };
        let Some(em) = self.scene.edit_meshes.get(&index) else {
            return;
        };
        let aspect = viewport.aspect();
        let world = self.scene.world_transform(index).matrix();
        let project = |local: Vec3| -> Option<Pos2> {
            let w = mat_transform_point(world, local);
            self.camera
                .project(Vec3::new(w[0], w[1], w[2]), aspect)
                .map(|p| {
                    Pos2::new(
                        screen.min.x + p.x * screen.width(),
                        screen.min.y + p.y * screen.height(),
                    )
                })
        };

        let edges = Self::edit_edges(em);
        for (a, b) in &edges {
            let pa = Vec3::from_array(em.vertices[*a as usize].position);
            let pb = Vec3::from_array(em.vertices[*b as usize].position);
            if let (Some(pa), Some(pb)) = (project(pa), project(pb)) {
                painter.line_segment(
                    [pa, pb],
                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(130, 180, 255, 70)),
                );
            }
        }

        match self.select_mode {
            SelectMode::Vertex => {
                for (i, v) in em.vertices.iter().enumerate() {
                    if let Some(p) = project(Vec3::from_array(v.position)) {
                        let selected = self.mesh_selection.contains(&i);
                        painter.circle_filled(
                            p,
                            if selected { 5.0 } else { 2.5 },
                            if selected {
                                style::ACCENT
                            } else {
                                Color32::from_rgba_unmultiplied(200, 220, 255, 160)
                            },
                        );
                    }
                }
            }
            SelectMode::Edge => {
                for (i, (a, b)) in edges.iter().enumerate() {
                    if !self.mesh_selection.contains(&i) {
                        continue;
                    }
                    let pa = Vec3::from_array(em.vertices[*a as usize].position);
                    let pb = Vec3::from_array(em.vertices[*b as usize].position);
                    if let (Some(pa), Some(pb)) = (project(pa), project(pb)) {
                        painter.line_segment([pa, pb], Stroke::new(3.0_f32, style::ACCENT));
                    }
                }
            }
            SelectMode::Face => {
                for &fi in &self.mesh_selection {
                    let Some(face) = em.faces.get(fi) else {
                        continue;
                    };
                    let pts: Vec<Pos2> = face
                        .v
                        .iter()
                        .filter_map(|vi| {
                            em.vertices
                                .get(*vi as usize)
                                .and_then(|v| project(Vec3::from_array(v.position)))
                        })
                        .collect();
                    if pts.len() == 3 {
                        painter.add(egui::Shape::convex_polygon(
                            pts,
                            Color32::from_rgba_unmultiplied(90, 150, 255, 90),
                            Stroke::new(1.5_f32, style::ACCENT),
                        ));
                    }
                }
            }
        }
    }
}

/// Transform one vertex from its drag-start local position.
///
/// The operation runs in world space (where the gizmo axes live) and is mapped
/// back through the entity's inverse matrix, so object parenting, rotation and
/// scale are respected.
#[allow(clippy::too_many_arguments)]
pub(crate) fn transform_vertex(
    mode: gizmo::GizmoMode,
    axis: usize,
    delta: f32,
    snap: Option<f32>,
    pivot_world: Vec3,
    world: Mat4,
    inv: Mat4,
    p0: Vec3,
) -> Vec3 {
    let axis = axis.min(2);
    let step = snap.unwrap_or(0.0);
    let w = mat_transform_point(world, p0);
    let p0w = Vec3::new(w[0], w[1], w[2]);
    let p1w = match mode {
        gizmo::GizmoMode::Translate => p0w + gizmo::AXES[axis] * gizmo::snap_value(delta, step),
        gizmo::GizmoMode::Rotate => {
            let mut degrees = delta * 45.0;
            if snap.is_some() {
                degrees = (degrees / 15.0).round() * 15.0;
            }
            gizmo::rotate_around_axis(p0w, pivot_world, axis, degrees.to_radians())
        }
        gizmo::GizmoMode::Scale => {
            let mut factor = (1.0 + delta * 0.5).clamp(0.02, 100.0);
            if snap.is_some() {
                factor = (factor * 10.0).round() / 10.0;
            }
            let mut d = p0w - pivot_world;
            match axis {
                0 => d.x *= factor,
                1 => d.y *= factor,
                _ => d.z *= factor,
            }
            pivot_world + d
        }
    };
    let l = mat_transform_point(inv, p1w);
    Vec3::new(l[0], l[1], l[2])
}

#[cfg(test)]
mod tests {
    use super::*;
    use nex_engine::math::mat_trs;

    fn identity() -> Mat4 {
        mat_trs(Vec3::ZERO, Vec3::ZERO, Vec3::ONE)
    }

    fn world_inv() -> (Mat4, Mat4) {
        let world = mat_trs(
            Vec3::new(2.0, -1.0, 0.5),
            Vec3::new(10.0, 20.0, 30.0),
            Vec3::new(2.0, 2.0, 2.0),
        );
        (world, mat_inverse(world))
    }

    fn to_vec3(a: [f32; 4]) -> Vec3 {
        Vec3::new(a[0], a[1], a[2])
    }

    #[test]
    fn translate_moves_along_world_axis() {
        let (world, inv) = world_inv();
        let p0 = Vec3::new(0.3, -0.2, 0.1);
        let p1 = transform_vertex(
            gizmo::GizmoMode::Translate,
            0,
            1.0,
            None,
            Vec3::ZERO,
            world,
            inv,
            p0,
        );
        let w0 = to_vec3(mat_transform_point(world, p0));
        let w1 = to_vec3(mat_transform_point(world, p1));
        assert!((w1.x - (w0.x + 1.0)).abs() < 1e-3);
        assert!((w1.y - w0.y).abs() < 1e-3);
        assert!((w1.z - w0.z).abs() < 1e-3);
    }

    #[test]
    fn translate_snaps_to_grid() {
        let id = identity();
        let p1 = transform_vertex(
            gizmo::GizmoMode::Translate,
            1,
            0.62,
            Some(0.25),
            Vec3::ZERO,
            id,
            id,
            Vec3::ZERO,
        );
        assert!((p1.y - 0.5).abs() < 1e-5);
    }

    #[test]
    fn rotate_quarter_turn_maps_x_to_y() {
        let id = identity();
        // 45° per world unit → delta 2.0 is a 90° turn.
        let p1 = transform_vertex(
            gizmo::GizmoMode::Rotate,
            2,
            2.0,
            None,
            Vec3::ZERO,
            id,
            id,
            Vec3::X,
        );
        assert!((p1 - Vec3::Y).length() < 1e-5, "got {p1:?}");
    }

    #[test]
    fn rotate_preserves_distance_to_pivot_under_object_transform() {
        let (world, inv) = world_inv();
        // The app passes a world-space pivot; derive it the same way.
        let pivot = to_vec3(mat_transform_point(world, Vec3::new(0.5, 0.5, 0.0)));
        let p0 = Vec3::new(1.5, 0.5, 0.0);
        let p1 = transform_vertex(
            gizmo::GizmoMode::Rotate,
            2,
            2.0,
            None,
            pivot,
            world,
            inv,
            p0,
        );
        let wp0 = to_vec3(mat_transform_point(world, p0));
        let wp1 = to_vec3(mat_transform_point(world, p1));
        let before = (wp0 - pivot).length();
        let after = (wp1 - pivot).length();
        assert!(
            (before - after).abs() < 1e-3,
            "before {before} after {after}"
        );
    }

    #[test]
    fn scale_doubles_distance_from_pivot() {
        let id = identity();
        let pivot = Vec3::ZERO;
        let p1 = transform_vertex(
            gizmo::GizmoMode::Scale,
            0,
            2.0,
            None,
            pivot,
            id,
            id,
            Vec3::new(2.0, 1.0, 0.0),
        );
        assert!((p1.x - 4.0).abs() < 1e-5);
        assert!((p1.y - 1.0).abs() < 1e-5);
    }
}

//! Edit-mode mesh selection: picking, topology deletion and viewport overlay.
//!
//! `mesh_selection` holds indices whose meaning depends on `SelectMode`:
//! vertex indices, unique-edge indices, or triangle-face indices.

use super::*;
use crate::gizmo;
use egui::{Color32, Painter, Pos2, Rect, Stroke};
use nex_engine::ViewportRect;
use nex_engine::math::{Mat4, Vec3, mat_inverse, mat_transform_dir, mat_transform_point};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MeshOp {
    Extrude,
    Inset,
    Bevel,
    Merge,
    Subdivide,
    SubdivideSurface,
    Knife,
    Bridge,
    Fill,
    Dissolve,
    LoopCut,
    Symmetrize,
    Spin,
}

/// Unique vertex indices touched by a selection in `mode`.
pub(crate) fn selection_vertices(
    em: &nex_engine::EditableMesh,
    mode: SelectMode,
    selection: &BTreeSet<usize>,
) -> BTreeSet<u32> {
    let mut set = BTreeSet::new();
    match mode {
        SelectMode::Vertex => set.extend(selection.iter().map(|i| *i as u32)),
        SelectMode::Edge => {
            let edges = App::edit_edges(em);
            for ei in selection {
                if let Some(&(a, b)) = edges.get(*ei) {
                    set.insert(a);
                    set.insert(b);
                }
            }
        }
        SelectMode::Face => {
            for fi in selection {
                if let Some(face) = em.faces.get(*fi) {
                    set.extend(face.v);
                }
            }
        }
    }
    set
}

/// Faces touched by a selection in `mode`. Face mode uses the indices
/// directly; vertex/edge modes resolve to every face containing the selected
/// element.
pub(crate) fn selection_faces(
    em: &nex_engine::EditableMesh,
    mode: SelectMode,
    selection: &BTreeSet<usize>,
) -> BTreeSet<usize> {
    match mode {
        SelectMode::Face => selection
            .iter()
            .copied()
            .filter(|fi| *fi < em.faces.len())
            .collect(),
        SelectMode::Vertex => {
            let verts: BTreeSet<u32> = selection.iter().map(|i| *i as u32).collect();
            em.faces
                .iter()
                .enumerate()
                .filter(|(_, f)| f.v.iter().any(|v| verts.contains(v)))
                .map(|(i, _)| i)
                .collect()
        }
        SelectMode::Edge => {
            let edges = App::edit_edges(em);
            let mut out = BTreeSet::new();
            for ei in selection {
                if let Some(&(a, b)) = edges.get(*ei) {
                    for (fi, face) in em.faces.iter().enumerate() {
                        if face.v.contains(&a) && face.v.contains(&b) {
                            out.insert(fi);
                        }
                    }
                }
            }
            out
        }
    }
}

/// Number of selectable elements in `mode`.
pub(crate) fn element_count(em: &nex_engine::EditableMesh, mode: SelectMode) -> usize {
    match mode {
        SelectMode::Vertex => em.vertices.len(),
        SelectMode::Edge => App::edit_edges(em).len(),
        SelectMode::Face => em.faces.len(),
    }
}

/// Grow an edge selection along the straightest continuation through each
/// adjacent face. On quad strips this traces an edge loop/ring; on triangle
/// meshes it follows the least-bent edge so the walk stays on one band.
pub(crate) fn edge_loop(em: &nex_engine::EditableMesh, seed: &BTreeSet<usize>) -> BTreeSet<usize> {
    let edges = App::edit_edges(em);
    if edges.is_empty() {
        return BTreeSet::new();
    }
    let pos = |vi: u32| Vec3::from_array(em.vertices[vi as usize].position);
    let mut edge_index: BTreeMap<(u32, u32), usize> = BTreeMap::new();
    for (i, (a, b)) in edges.iter().enumerate() {
        edge_index.insert((*a, *b), i);
    }
    let face_edges: Vec<[usize; 3]> = em
        .faces
        .iter()
        .map(|face| {
            let mut arr = [usize::MAX; 3];
            for i in 0..3 {
                let a = face.v[i];
                let b = face.v[(i + 1) % 3];
                let key = if a < b { (a, b) } else { (b, a) };
                if let Some(&ei) = edge_index.get(&key) {
                    arr[i] = ei;
                }
            }
            arr
        })
        .collect();
    let mut adjacent: Vec<Vec<usize>> = vec![Vec::new(); edges.len()];
    for (fi, arr) in face_edges.iter().enumerate() {
        for &ei in arr {
            if ei != usize::MAX {
                adjacent[ei].push(fi);
            }
        }
    }
    let dir = |ei: usize| {
        let (a, b) = edges[ei];
        (pos(b) - pos(a)).normalize()
    };

    let mut selected: BTreeSet<usize> = seed.iter().copied().filter(|e| *e < edges.len()).collect();
    let mut stack: Vec<usize> = selected.iter().copied().collect();
    while let Some(e) = stack.pop() {
        let d = dir(e);
        for &fi in &adjacent[e] {
            let best = face_edges[fi]
                .iter()
                .copied()
                .filter(|c| *c != e && *c != usize::MAX)
                .max_by(|x, y| {
                    dir(*x)
                        .dot(d)
                        .abs()
                        .partial_cmp(&dir(*y).dot(d).abs())
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
            if let Some(best) = best
                && selected.insert(best)
            {
                stack.push(best);
            }
        }
    }
    selected
}

/// In-progress gizmo drag on Edit Mode elements. All positions are captured at
/// drag start so every frame applies the total delta instead of accumulating.
#[derive(Clone, Debug)]
pub(crate) struct MeshDrag {
    pub(crate) drag: gizmo::DragState,
    /// Selected vertices with their local start position and world pivot.
    start: Vec<(u32, Vec3, Vec3)>,
}

fn to_vec3(v: [f32; 4]) -> Vec3 {
    Vec3::new(v[0], v[1], v[2])
}

/// True when a world-space face normal points away from the eye.
pub(crate) fn face_faces_away(normal_world: Vec3, center_world: Vec3, eye: Vec3) -> bool {
    normal_world.dot(eye - center_world) <= 0.0
}

/// Vertices belonging only to triangles that face away from the eye.
///
/// Used for solid (non-X-ray) selection and overlay: back-facing geometry is
/// treated as occluded, so it cannot be picked and is not drawn.
pub(crate) fn hidden_vertices(
    em: &nex_engine::EditableMesh,
    world: Mat4,
    eye: Vec3,
) -> BTreeSet<u32> {
    let mut front = BTreeSet::new();
    for face in &em.faces {
        let n = mat_transform_dir(world, em.face_normal(face)).normalize();
        let center = to_vec3(mat_transform_point(world, em.face_center(face)));
        if !face_faces_away(n, center, eye) {
            front.extend(face.v);
        }
    }
    let mut hidden = BTreeSet::new();
    for face in &em.faces {
        for v in face.v {
            if !front.contains(&v) {
                hidden.insert(v);
            }
        }
    }
    hidden
}

/// Flood-fill the connected vertex component containing `seed`.
pub(crate) fn linked_vertices(
    em: &nex_engine::EditableMesh,
    seed: &BTreeSet<u32>,
) -> BTreeSet<u32> {
    let mut adj: BTreeMap<u32, BTreeSet<u32>> = BTreeMap::new();
    for face in &em.faces {
        for i in 0..3 {
            let a = face.v[i];
            let b = face.v[(i + 1) % 3];
            adj.entry(a).or_default().insert(b);
            adj.entry(b).or_default().insert(a);
        }
    }
    let mut out = BTreeSet::new();
    let mut stack: Vec<u32> = seed.iter().copied().collect();
    while let Some(v) = stack.pop() {
        if out.insert(v)
            && let Some(neighbours) = adj.get(&v)
        {
            stack.extend(neighbours.iter().copied());
        }
    }
    out
}

/// Flood-fill the connected face component containing `seed` (connected by
/// shared vertices).
pub(crate) fn linked_faces(
    em: &nex_engine::EditableMesh,
    seed: &BTreeSet<usize>,
) -> BTreeSet<usize> {
    let mut by_vertex: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    for (fi, face) in em.faces.iter().enumerate() {
        for v in face.v {
            by_vertex.entry(v).or_default().push(fi);
        }
    }
    let mut out = BTreeSet::new();
    let mut stack: Vec<usize> = seed.iter().copied().collect();
    while let Some(fi) = stack.pop() {
        if out.insert(fi)
            && let Some(face) = em.faces.get(fi)
        {
            for v in face.v {
                if let Some(list) = by_vertex.get(&v) {
                    stack.extend(list.iter().copied());
                }
            }
        }
    }
    out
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
        selection_vertices(em, self.select_mode, &self.mesh_selection)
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

    /// World-space position of the selection pivot (gizmo origin).
    pub(crate) fn mesh_selection_pivot_world(&self) -> Option<Vec3> {
        if self.pivot_mode == PivotMode::Cursor {
            return Some(self.pivot_cursor);
        }
        let index = self.scene.selected?;
        let local = self.mesh_selection_pivot_local()?;
        let world = self.scene.world_transform(index).matrix();
        let w = mat_transform_point(world, local);
        Some(Vec3::new(w[0], w[1], w[2]))
    }

    /// World-space pivot for every selected vertex, honoring `PivotMode`.
    ///
    /// Median and cursor use one shared pivot; individual pivots around each
    /// element's own center (vertex position, edge midpoint or face centroid).
    fn vertex_pivots_world(&self, index: usize, em: &nex_engine::EditableMesh) -> Vec<(u32, Vec3)> {
        let world = self.scene.world_transform(index).matrix();
        let to_world = |local: Vec3| to_vec3(mat_transform_point(world, local));
        let selected = self.selected_vertices(em);
        match self.pivot_mode {
            PivotMode::Cursor => selected
                .into_iter()
                .map(|v| (v, self.pivot_cursor))
                .collect(),
            PivotMode::Median => {
                let Some(local) = self.mesh_selection_pivot_local() else {
                    return Vec::new();
                };
                let pivot = to_world(local);
                selected.into_iter().map(|v| (v, pivot)).collect()
            }
            PivotMode::Individual => {
                let mut pivots: BTreeMap<u32, Vec3> = BTreeMap::new();
                match self.select_mode {
                    SelectMode::Vertex => {
                        for v in selected {
                            if let Some(vert) = em.vertices.get(v as usize) {
                                pivots.insert(v, to_world(Vec3::from_array(vert.position)));
                            }
                        }
                    }
                    SelectMode::Edge => {
                        let edges = Self::edit_edges(em);
                        for ei in &self.mesh_selection {
                            if let Some(&(a, b)) = edges.get(*ei)
                                && let (Some(va), Some(vb)) =
                                    (em.vertices.get(a as usize), em.vertices.get(b as usize))
                            {
                                let pa = Vec3::from_array(va.position);
                                let pb = Vec3::from_array(vb.position);
                                let p = to_world((pa + pb) * 0.5);
                                pivots.entry(a).or_insert(p);
                                pivots.entry(b).or_insert(p);
                            }
                        }
                    }
                    SelectMode::Face => {
                        for fi in &self.mesh_selection {
                            if let Some(face) = em.faces.get(*fi) {
                                let p = to_world(em.face_center(face));
                                for v in face.v {
                                    pivots.entry(v).or_insert(p);
                                }
                            }
                        }
                    }
                }
                pivots.into_iter().collect()
            }
        }
    }

    /// Select the whole connected component(s) touching the current selection.
    pub(crate) fn select_linked(&mut self) {
        let Some(index) = self.ensure_edit_mesh() else {
            return;
        };
        if self.mesh_selection.is_empty() {
            self.log(
                Level::Warn,
                "Select something first, then link the selection",
            );
            return;
        }
        let Some(em) = self.scene.edit_meshes.get(&index).cloned() else {
            return;
        };
        let seed = self.mesh_selection.clone();
        let linked: BTreeSet<usize> = match self.select_mode {
            SelectMode::Vertex => {
                let verts: BTreeSet<u32> = seed.iter().map(|i| *i as u32).collect();
                linked_vertices(&em, &verts)
                    .into_iter()
                    .map(|v| v as usize)
                    .collect()
            }
            SelectMode::Face => linked_faces(&em, &seed),
            SelectMode::Edge => {
                let edges = Self::edit_edges(&em);
                let mut seed_v = BTreeSet::new();
                for ei in &seed {
                    if let Some(&(a, b)) = edges.get(*ei) {
                        seed_v.insert(a);
                        seed_v.insert(b);
                    }
                }
                let verts = linked_vertices(&em, &seed_v);
                edges
                    .iter()
                    .enumerate()
                    .filter(|(_, (a, b))| verts.contains(a) && verts.contains(b))
                    .map(|(i, _)| i)
                    .collect()
            }
        };
        let count = linked.len();
        self.mesh_selection = linked;
        self.log(Level::Info, format!("Linked select: {count} element(s)"));
    }

    /// Expand the edge selection along the straightest edge band.
    pub(crate) fn select_edge_loop(&mut self) {
        if self.select_mode != SelectMode::Edge {
            self.log(Level::Warn, "Edge loop select works in Edge mode (press 2)");
            return;
        }
        let Some(index) = self.ensure_edit_mesh() else {
            return;
        };
        if self.mesh_selection.is_empty() {
            self.log(Level::Warn, "Select an edge first, then grow its loop");
            return;
        }
        let Some(em) = self.scene.edit_meshes.get(&index).cloned() else {
            return;
        };
        let grown = edge_loop(&em, &self.mesh_selection);
        let count = grown.len();
        self.mesh_selection = grown;
        self.log(Level::Info, format!("Edge loop: {count} edge(s)"));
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
        let pivots = self.vertex_pivots_world(index, em);
        let mut start = Vec::with_capacity(pivots.len());
        for (vi, pivot) in pivots {
            if let Some(v) = em.vertices.get(vi as usize) {
                start.push((vi, Vec3::from_array(v.position), pivot));
            }
        }
        Some(MeshDrag { drag, start })
    }

    /// Apply a drag to the selected vertices, reading back from the captured
    /// start positions so the result is exact rather than incremental.
    pub(crate) fn apply_mesh_drag(&mut self, md: &MeshDrag, pointer: Pos2, snap: Option<f32>) {
        let Some(index) = self.scene.selected else {
            return;
        };
        let world = self.scene.world_transform(index).matrix();
        let inv = mat_inverse(world);
        let mut delta = md.drag.world_delta(pointer);
        let mut grid = snap;
        // Vertex snapping only makes sense for translation; nudge the delta so
        // the anchor vertex lands exactly on a nearby vertex.
        if self.snap_vertex && md.drag.mode == gizmo::GizmoMode::Translate {
            let anchor = md.start.first().map(|s| s.2).unwrap_or_default();
            let exclude: BTreeSet<u32> = md.start.iter().map(|s| s.0).collect();
            if let Some(em) = self.scene.edit_meshes.get(&index)
                && let Some(d) =
                    snap_translate_delta(em, world, md.drag.axis, anchor, delta, &exclude)
            {
                delta = d;
                grid = None;
            }
        }
        let Some(em) = self.scene.edit_meshes.get_mut(&index) else {
            return;
        };
        for &(vi, p0, pivot) in &md.start {
            let p1 = transform_vertex(
                md.drag.mode,
                md.drag.axis,
                delta,
                grid,
                pivot,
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
        let hidden = if self.xray {
            BTreeSet::new()
        } else {
            hidden_vertices(em, world, self.camera.position())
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
                    if !self.xray && hidden.contains(&(i as u32)) {
                        continue;
                    }
                    consider(i, Vec3::from_array(v.position), 11.0);
                }
            }
            SelectMode::Edge => {
                let edges = Self::edit_edges(em);
                for (i, (a, b)) in edges.iter().enumerate() {
                    if !self.xray && hidden.contains(a) && hidden.contains(b) {
                        continue;
                    }
                    let pa = Vec3::from_array(em.vertices[*a as usize].position);
                    let pb = Vec3::from_array(em.vertices[*b as usize].position);
                    consider(i, (pa + pb) * 0.5, 10.0);
                }
            }
            SelectMode::Face => {
                for (i, face) in em.faces.iter().enumerate() {
                    if !self.xray {
                        let n = mat_transform_dir(world, em.face_normal(face)).normalize();
                        let center = to_vec3(mat_transform_point(world, em.face_center(face)));
                        if face_faces_away(n, center, self.camera.position()) {
                            continue;
                        }
                    }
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

    /// Select every element whose projected center falls inside `area`
    /// (screen-space box select). `additive` (Shift) unions with the current
    /// selection instead of replacing it. Respects X-ray/back-face rules
    /// like click picking.
    pub(crate) fn select_in_screen_rect(
        &mut self,
        viewport: ViewportRect,
        screen: Rect,
        area: Rect,
        additive: bool,
    ) {
        let Some(index) = self.scene.selected else {
            return;
        };
        let aspect = viewport.aspect();
        let world = self.scene.world_transform(index).matrix();
        let Some(em) = self.scene.edit_meshes.get(&index).cloned() else {
            return;
        };
        let hidden = if self.xray {
            BTreeSet::new()
        } else {
            hidden_vertices(&em, world, self.camera.position())
        };
        let inside = |local: Vec3| -> bool {
            Self::project_local(&self.camera, world, local, aspect, screen)
                .map(|(pos, _)| area.contains(pos))
                .unwrap_or(false)
        };
        let mut picked: BTreeSet<usize> = BTreeSet::new();
        match self.select_mode {
            SelectMode::Vertex => {
                for (i, v) in em.vertices.iter().enumerate() {
                    if !self.xray && hidden.contains(&(i as u32)) {
                        continue;
                    }
                    if inside(Vec3::from_array(v.position)) {
                        picked.insert(i);
                    }
                }
            }
            SelectMode::Edge => {
                for (i, (a, b)) in Self::edit_edges(&em).iter().enumerate() {
                    if !self.xray && hidden.contains(a) && hidden.contains(b) {
                        continue;
                    }
                    let pa = Vec3::from_array(em.vertices[*a as usize].position);
                    let pb = Vec3::from_array(em.vertices[*b as usize].position);
                    if inside((pa + pb) * 0.5) {
                        picked.insert(i);
                    }
                }
            }
            SelectMode::Face => {
                for (i, face) in em.faces.iter().enumerate() {
                    if !self.xray {
                        let n = mat_transform_dir(world, em.face_normal(face)).normalize();
                        let center = to_vec3(mat_transform_point(world, em.face_center(face)));
                        if face_faces_away(n, center, self.camera.position()) {
                            continue;
                        }
                    }
                    if inside(em.face_center(face)) {
                        picked.insert(i);
                    }
                }
            }
        }
        if additive {
            self.mesh_selection.extend(picked);
        } else {
            self.mesh_selection = picked;
        }
        let count = self.mesh_selection.len();
        self.log(Level::Info, format!("Box select: {count} element(s)"));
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
        let mode = self.select_mode;
        let selection = self.mesh_selection.clone();
        let knife_axis = self.knife_axis.min(2);
        let spin_angle_deg = self.spin_angle_deg;
        let spin_angle = spin_angle_deg.to_radians();
        let spin_steps = self.spin_steps.max(1);
        let cursor_world = self
            .mesh_selection_pivot_world()
            .unwrap_or(self.pivot_cursor);
        let world = self.scene.world_transform(index).matrix();
        let inv = mat_inverse(world);

        // Resolve the selection with an immutable borrow first so validation
        // can log freely before taking the mutable edit borrow.
        let (faces, edge_pairs) = {
            let Some(em) = self.scene.edit_meshes.get(&index) else {
                return;
            };
            let faces = selection_faces(em, mode, &selection);
            let edge_pairs = if op == MeshOp::Dissolve {
                let all = Self::edit_edges(em);
                selection
                    .iter()
                    .filter_map(|ei| all.get(*ei).copied())
                    .collect::<BTreeSet<(u32, u32)>>()
            } else {
                BTreeSet::new()
            };
            (faces, edge_pairs)
        };

        if faces.is_empty()
            && !matches!(
                op,
                MeshOp::SubdivideSurface | MeshOp::Fill | MeshOp::Symmetrize
            )
        {
            self.log(
                Level::Warn,
                "Select mesh elements first (1/2/3 switch vertex/edge/face)",
            );
            return;
        }
        if op == MeshOp::Bridge && faces.len() != 2 {
            self.log(Level::Warn, "Bridge needs exactly two selected faces");
            return;
        }
        if op == MeshOp::Dissolve {
            if mode != SelectMode::Edge {
                self.log(Level::Warn, "Dissolve works on selected edges (press 2)");
                return;
            }
            if edge_pairs.is_empty() {
                self.log(Level::Warn, "Select one or more edges to dissolve");
                return;
            }
        }

        let Some(em) = self.scene.edit_meshes.get_mut(&index) else {
            return;
        };
        let before = (em.vertices.len(), em.faces.len());
        let mut clear_selection = false;
        let message = match op {
            MeshOp::Extrude | MeshOp::Inset | MeshOp::Bevel => {
                // Work from the highest index down: each op replaces the face
                // in place and appends new geometry, so lower indices stay valid.
                for &fi in faces.iter().rev() {
                    match op {
                        MeshOp::Extrude => em.extrude_face(fi, 0.25),
                        MeshOp::Inset => em.inset_face(fi, 0.25),
                        _ => em.bevel_face(fi, 0.04),
                    }
                }
                format!("{op:?}: {} face(s)", faces.len())
            }
            MeshOp::Merge => {
                let verts = selection_vertices(em, mode, &selection);
                let removed = em.merge_vertices(&verts);
                format!("Merge: welded {removed} vertex(es)")
            }
            MeshOp::Subdivide => {
                let added = em.subdivide_faces(&faces);
                format!("Subdivide: +{added} face(s)")
            }
            MeshOp::SubdivideSurface => {
                em.catmull_clark(1);
                "Subdivision surface: 1 Catmull–Clark level".to_string()
            }
            MeshOp::Knife => {
                // Convert the world-space cursor and axis into object space.
                let origin = to_vec3(mat_transform_point(inv, cursor_world));
                let normal = mat_transform_dir(inv, gizmo::AXES[knife_axis]).normalize();
                let created = em.cut_plane(origin, normal);
                format!("Knife: plane cut, +{created} vertex(es)")
            }
            MeshOp::Bridge => {
                let mut it = faces.iter();
                let a = *it.next().expect("checked two faces");
                let b = *it.next().expect("checked two faces");
                if em.bridge_faces(a, b) {
                    clear_selection = true;
                    "Bridge: two faces stitched".to_string()
                } else {
                    "Bridge failed (faces share vertices?)".to_string()
                }
            }
            MeshOp::Fill => {
                let filled = em.fill_holes();
                clear_selection = true;
                format!("Fill holes: {filled} loop(s)")
            }
            MeshOp::Dissolve => {
                let dissolved = em.dissolve_edges(&edge_pairs);
                clear_selection = true;
                format!("Dissolve: {dissolved} edge(s)")
            }
            MeshOp::LoopCut => {
                let origin = to_vec3(mat_transform_point(inv, cursor_world));
                let normal = mat_transform_dir(inv, gizmo::AXES[knife_axis]).normalize();
                let created = em.cut_plane_filtered(origin, normal, Some(&faces));
                clear_selection = true;
                format!(
                    "Loop cut: {} selected face(s), +{created} vertex(es)",
                    faces.len()
                )
            }
            MeshOp::Symmetrize => {
                let added = em.symmetrize(knife_axis);
                clear_selection = true;
                format!("Symmetrize: mirrored {added} vertex(es)")
            }
            MeshOp::Spin => {
                let pivot = to_vec3(mat_transform_point(inv, cursor_world));
                let added = em.spin(&faces, knife_axis, pivot, spin_angle, spin_steps);
                clear_selection = true;
                format!(
                    "Spin: {added} face(s) around {} over {:.0}°",
                    ["X", "Y", "Z"][knife_axis],
                    spin_angle_deg
                )
            }
        };
        em.recompute_normals();
        let after = (em.vertices.len(), em.faces.len());
        if clear_selection {
            self.mesh_selection.clear();
        }
        self.invalidate_edit_mesh(index);
        self.log(
            Level::Info,
            format!(
                "{message} · verts {}→{} · faces {}→{}",
                before.0, after.0, before.1, after.1
            ),
        );
    }

    /// Deselect every mesh element.
    pub(crate) fn mesh_select_none(&mut self) {
        self.mesh_selection.clear();
        self.edit_all = false;
        self.log(Level::Info, "Select none");
    }

    /// Select every mesh element in the current mode.
    pub(crate) fn mesh_select_all(&mut self) {
        let Some(index) = self.ensure_edit_mesh() else {
            return;
        };
        let mode = self.select_mode;
        let Some(em) = self.scene.edit_meshes.get(&index) else {
            return;
        };
        let count = element_count(em, mode);
        self.mesh_selection = (0..count).collect();
        self.edit_all = true;
        self.log(Level::Info, format!("Select all: {count} element(s)"));
    }

    /// Invert the current mesh element selection.
    pub(crate) fn mesh_select_invert(&mut self) {
        let Some(index) = self.ensure_edit_mesh() else {
            return;
        };
        let mode = self.select_mode;
        let Some(em) = self.scene.edit_meshes.get(&index) else {
            return;
        };
        let count = element_count(em, mode);
        let previous = std::mem::take(&mut self.mesh_selection);
        self.mesh_selection = (0..count).filter(|i| !previous.contains(i)).collect();
        let selected = self.mesh_selection.len();
        self.log(
            Level::Info,
            format!("Invert selection: {selected} of {count} selected"),
        );
    }

    pub(crate) fn invalidate_edit_mesh(&mut self, index: usize) {
        self.edit_revision = self.edit_revision.wrapping_add(1);
        if let Some(renderer) = self.renderer.as_mut() {
            renderer.invalidate_asset(u32::MAX - index as u32);
        }
    }

    /// Draw the edit-mode wireframe, vertices and selection highlight.
    pub(crate) fn draw_edit_overlay(
        &mut self,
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
        let eye = self.camera.position();
        let project_world = |w: Vec3| -> Option<Pos2> {
            self.camera.project(w, aspect).map(|p| {
                Pos2::new(
                    screen.min.x + p.x * screen.width(),
                    screen.min.y + p.y * screen.height(),
                )
            })
        };
        let project = |local: Vec3| -> Option<Pos2> {
            project_world(to_vec3(mat_transform_point(world, local)))
        };
        let hidden = if self.xray {
            BTreeSet::new()
        } else {
            hidden_vertices(em, world, eye)
        };

        let edges = Self::edit_edges(em);
        let edge_alpha = if self.xray { 110 } else { 70 };
        for (a, b) in &edges {
            if !self.xray && hidden.contains(a) && hidden.contains(b) {
                continue;
            }
            let pa = Vec3::from_array(em.vertices[*a as usize].position);
            let pb = Vec3::from_array(em.vertices[*b as usize].position);
            if let (Some(pa), Some(pb)) = (project(pa), project(pb)) {
                painter.line_segment(
                    [pa, pb],
                    Stroke::new(
                        1.0_f32,
                        Color32::from_rgba_unmultiplied(130, 180, 255, edge_alpha),
                    ),
                );
            }
        }

        match self.select_mode {
            SelectMode::Vertex => {
                for (i, v) in em.vertices.iter().enumerate() {
                    let selected = self.mesh_selection.contains(&i);
                    if !self.xray && !selected && hidden.contains(&(i as u32)) {
                        continue;
                    }
                    if let Some(p) = project(Vec3::from_array(v.position)) {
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

        // Measurement overlay: show the distance for a clear two-element pick.
        let measure: Option<(Vec3, Vec3)> = (|| -> Option<(Vec3, Vec3)> {
            match self.select_mode {
                SelectMode::Vertex if self.mesh_selection.len() == 2 => {
                    let mut it = self.mesh_selection.iter();
                    let a = *it.next()?;
                    let b = *it.next()?;
                    match (em.vertices.get(a), em.vertices.get(b)) {
                        (Some(a), Some(b)) => {
                            Some((Vec3::from_array(a.position), Vec3::from_array(b.position)))
                        }
                        _ => None,
                    }
                }
                SelectMode::Edge if self.mesh_selection.len() == 1 => {
                    let ei = *self.mesh_selection.iter().next()?;
                    let (a, b) = *edges.get(ei)?;
                    Some((
                        Vec3::from_array(em.vertices[a as usize].position),
                        Vec3::from_array(em.vertices[b as usize].position),
                    ))
                }
                SelectMode::Face if self.mesh_selection.len() == 2 => {
                    let mut it = self.mesh_selection.iter();
                    let a = em.faces.get(*it.next()?)?;
                    let b = em.faces.get(*it.next()?)?;
                    Some((em.face_center(a), em.face_center(b)))
                }
                _ => None,
            }
        })();
        if let Some((a, b)) = measure {
            let wa = to_vec3(mat_transform_point(world, a));
            let wb = to_vec3(mat_transform_point(world, b));
            let distance = (wa - wb).length();
            if let (Some(pa), Some(pb)) = (project_world(wa), project_world(wb)) {
                painter.line_segment(
                    [pa, pb],
                    Stroke::new(1.5_f32, Color32::from_rgb(255, 210, 90)),
                );
                let mid = Pos2::new((pa.x + pb.x) * 0.5, (pa.y + pb.y) * 0.5);
                painter.text(
                    mid,
                    egui::Align2::CENTER_BOTTOM,
                    format!("{distance:.3} m"),
                    egui::FontId::monospace(12.0),
                    Color32::from_rgb(255, 225, 120),
                );
            }
        }

        // 3D cursor marker when it drives the pivot.
        if self.pivot_mode == PivotMode::Cursor
            && let Some(p) = project_world(self.pivot_cursor)
        {
            let stroke = Stroke::new(1.5_f32, Color32::from_rgb(255, 140, 70));
            painter.line_segment(
                [Pos2::new(p.x - 9.0, p.y), Pos2::new(p.x + 9.0, p.y)],
                stroke,
            );
            painter.line_segment(
                [Pos2::new(p.x, p.y - 9.0), Pos2::new(p.x, p.y + 9.0)],
                stroke,
            );
            painter.circle_stroke(p, 4.0, stroke);
        }

        // Symmetrize preview: ghost wireframe of the mirrored result.
        // Cached per (entity, edit revision, axis) — symmetrizing clones the
        // mesh, so doing it every frame would hitch on dense meshes.
        if self.symmetrize_preview {
            let axis = self.knife_axis;
            let revision = self.edit_revision;
            let hit = matches!(
                &self.sym_ghost,
                Some((i, r, a, _)) if *i == index && *r == revision && *a == axis
            );
            if !hit {
                let mut ghost = em.clone();
                ghost.symmetrize(axis);
                self.sym_ghost = Some((index, revision, axis, ghost));
            }
            let stroke = Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 170, 60, 140));
            if let Some((_, _, _, ghost)) = &self.sym_ghost {
                for (a, b) in Self::edit_edges(ghost) {
                    let pa = Vec3::from_array(ghost.vertices[a as usize].position);
                    let pb = Vec3::from_array(ghost.vertices[b as usize].position);
                    if let (Some(pa), Some(pb)) = (project(pa), project(pb)) {
                        painter.line_segment([pa, pb], stroke);
                    }
                }
            }
        }
    }
}

/// World-space position of a local point through `world`.
fn world_position(world: Mat4, local: Vec3) -> Vec3 {
    let w = mat_transform_point(world, local);
    Vec3::new(w[0], w[1], w[2])
}

/// If translating `anchor` by `delta` along `axis` lands near another vertex,
/// edge or face, return the delta that lands exactly on the closest such
/// element (snap-to-vertex/edge/face).
///
/// The proximity threshold scales with the mesh's world bounding diagonal so
/// the feel is consistent on both tiny and huge meshes. Vertices in `exclude`
/// (the ones already being moved) are ignored; edges/faces touching only
/// excluded vertices are skipped too.
pub(crate) fn snap_translate_delta(
    em: &nex_engine::EditableMesh,
    world: Mat4,
    axis: usize,
    anchor: Vec3,
    delta: f32,
    exclude: &BTreeSet<u32>,
) -> Option<f32> {
    if em.vertices.is_empty() {
        return None;
    }
    let dir = gizmo::AXES[axis.min(2)];
    let desired = anchor + dir * delta;
    let world_verts: Vec<Vec3> = em
        .vertices
        .iter()
        .map(|v| world_position(world, Vec3::from_array(v.position)))
        .collect();
    let mut min = Vec3::new(f32::INFINITY, f32::INFINITY, f32::INFINITY);
    let mut max = Vec3::new(f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
    for w in &world_verts {
        min = Vec3::new(min.x.min(w.x), min.y.min(w.y), min.z.min(w.z));
        max = Vec3::new(max.x.max(w.x), max.y.max(w.y), max.z.max(w.z));
    }
    let threshold = (max - min).length().max(1e-4) * 0.05;
    let mut best: Option<(f32, f32)> = None;
    let consider = |point: Vec3, best: &mut Option<(f32, f32)>| {
        let dist = (point - desired).length();
        if dist <= threshold && best.is_none_or(|(bd, _)| dist < bd) {
            *best = Some((dist, (point - anchor).dot(dir)));
        }
    };

    // Vertices.
    for (i, w) in world_verts.iter().enumerate() {
        if !exclude.contains(&(i as u32)) {
            consider(*w, &mut best);
        }
    }
    // Edges: closest point on each segment not fully excluded.
    for (a, b) in App::edit_edges(em) {
        if exclude.contains(&a) && exclude.contains(&b) {
            continue;
        }
        let (pa, pb) = (world_verts[a as usize], world_verts[b as usize]);
        let ab = pb - pa;
        let len2 = ab.dot(ab);
        let t = if len2 > 1e-12 {
            ((desired - pa).dot(ab) / len2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        consider(pa + ab * t, &mut best);
    }
    // Faces: closest point on each triangle not fully excluded.
    for face in &em.faces {
        if face.v.iter().all(|vi| exclude.contains(vi)) {
            continue;
        }
        let (cp, _) = nex_engine::closest_point_triangle(
            desired,
            world_verts[face.v[0] as usize],
            world_verts[face.v[1] as usize],
            world_verts[face.v[2] as usize],
        );
        consider(cp, &mut best);
    }
    best.map(|(_, d)| d)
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

    fn quad_patch() -> nex_engine::EditableMesh {
        let v = |p: [f32; 3]| nex_engine::mesh::Vertex::new(p, [0.0, 1.0, 0.0], [1.0; 3]);
        nex_engine::EditableMesh {
            vertices: vec![
                v([0.0, 0.0, 0.0]),
                v([1.0, 0.0, 0.0]),
                v([1.0, 1.0, 0.0]),
                v([0.0, 1.0, 0.0]),
            ],
            faces: vec![
                nex_engine::editable::Face { v: [0, 1, 2] },
                nex_engine::editable::Face { v: [0, 2, 3] },
            ],
        }
    }

    #[test]
    fn face_faces_away_depends_on_eye_side() {
        let normal = Vec3::Z;
        let center = Vec3::ZERO;
        assert!(!face_faces_away(normal, center, Vec3::new(0.0, 0.0, 5.0)));
        assert!(face_faces_away(normal, center, Vec3::new(0.0, 0.0, -5.0)));
    }

    #[test]
    fn hidden_vertices_culls_back_faces() {
        let em = nex_engine::EditableMesh::cube();
        let world = identity();
        let eye = Vec3::new(3.0, 0.0, 0.0);
        let hidden = hidden_vertices(&em, world, eye);
        let front: BTreeSet<u32> = em
            .faces
            .iter()
            .filter(|f| em.face_normal(f).x > 0.9)
            .flat_map(|f| f.v)
            .collect();
        assert!(!front.is_empty(), "cube must have a +X facing side");
        assert_eq!(hidden.len(), em.vertices.len() - front.len());
        for v in front {
            assert!(!hidden.contains(&v), "front vertex {v} must stay visible");
        }
    }

    #[test]
    fn linked_vertices_follows_shared_edges() {
        let em = quad_patch();
        let linked = linked_vertices(&em, &BTreeSet::from([0u32]));
        assert_eq!(linked, BTreeSet::from([0, 1, 2, 3]));
    }

    #[test]
    fn linked_faces_follows_shared_vertices() {
        let em = quad_patch();
        let linked = linked_faces(&em, &BTreeSet::from([0usize]));
        assert_eq!(linked, BTreeSet::from([0, 1]));
    }

    fn two_quad_strip() -> nex_engine::EditableMesh {
        let v = |p: [f32; 3]| nex_engine::mesh::Vertex::new(p, [0.0, 0.0, 1.0], [1.0; 3]);
        nex_engine::EditableMesh {
            vertices: vec![
                v([0.0, 0.0, 0.0]),
                v([1.0, 0.0, 0.0]),
                v([2.0, 0.0, 0.0]),
                v([0.0, 1.0, 0.0]),
                v([1.0, 1.0, 0.0]),
                v([2.0, 1.0, 0.0]),
            ],
            faces: vec![
                nex_engine::editable::Face { v: [0, 1, 4] },
                nex_engine::editable::Face { v: [0, 4, 3] },
                nex_engine::editable::Face { v: [1, 2, 5] },
                nex_engine::editable::Face { v: [1, 5, 4] },
            ],
        }
    }

    #[test]
    fn edge_loop_grows_and_stays_in_bounds() {
        let em = two_quad_strip();
        let edges = App::edit_edges(&em);
        let seed = edges
            .iter()
            .position(|&(a, b)| a == 0 && b == 1)
            .expect("bottom edge exists");
        let grown = edge_loop(&em, &BTreeSet::from([seed]));
        assert!(grown.contains(&seed));
        assert!(grown.len() >= 2, "loop should include neighbours");
        assert!(grown.iter().all(|e| *e < edges.len()));
    }

    #[test]
    fn snap_translate_lands_on_nearest_vertex_only_when_close() {
        let v = |p: [f32; 3]| nex_engine::mesh::Vertex::new(p, [0.0, 1.0, 0.0], [1.0; 3]);
        let em = nex_engine::EditableMesh {
            vertices: vec![v([0.0, 0.0, 0.0]), v([1.0, 0.0, 0.0])],
            faces: vec![],
        };
        let id = identity();
        let exclude = BTreeSet::from([0u32]);
        let snapped =
            snap_translate_delta(&em, id, 0, Vec3::ZERO, 0.97, &exclude).expect("near vertex");
        assert!((snapped - 1.0).abs() < 1e-4, "delta should land on x=1");
        assert!(
            snap_translate_delta(&em, id, 0, Vec3::ZERO, 0.5, &exclude).is_none(),
            "far drag must not snap"
        );
    }

    #[test]
    fn snap_translate_lands_on_edge_and_face() {
        let em = quad_patch();
        let id = identity();
        let exclude = BTreeSet::from([0u32]);
        // Desired point sits on the bottom edge (0,0)-(1,0) but far from any
        // vertex: vertex-only snapping would miss, edge snapping must hit.
        let snapped =
            snap_translate_delta(&em, id, 0, Vec3::ZERO, 0.45, &exclude).expect("edge snap");
        assert!(
            (snapped - 0.45).abs() < 1e-4,
            "delta should stay 0.45, got {snapped}"
        );
        // Desired point hovers just above the quad interior: face snap.
        let anchor = Vec3::new(0.0, 0.45, 0.03);
        let snapped = snap_translate_delta(&em, id, 0, anchor, 0.45, &exclude).expect("face snap");
        assert!(
            (snapped - 0.45).abs() < 1e-4,
            "delta should stay 0.45, got {snapped}"
        );
        // Far above the quad: no snap.
        let high = Vec3::new(0.0, 0.45, 2.0);
        assert!(
            snap_translate_delta(&em, id, 0, high, 0.45, &exclude).is_none(),
            "far drag must not snap"
        );
    }
}

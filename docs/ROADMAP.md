# Nex Studio — Product & Engineering Roadmap

> Goal: grow the current Rust prototype into a focused, fast 3D studio for
> **modeling, animation and game building** — not a clone of every DCC feature,
> but a coherent tool where a small team can model a character, rig and animate
> it, build a level and ship a real game.

This document is the long-range plan. Short-term work lives in issues/commits;
this file states the destination and the order we get there.

> **v1.0 shipped (2026-12-14).** The stable release covers the studio scope
> described here: modeling, UV/sculpt/rig, layered paint, materials, animation,
> gameplay runtime, scripts, audio, cooking and the standalone player. Items
> still listed as future work are deliberately out of the 1.0 scope.

---

## 1. Vision and pillars

**One pipeline, one file format, one runtime.** Everything authored in the
editor must run in the game runtime without an export roulette.

Pillars, in priority order:

1. **Modeling that feels direct.** Selection, transform, extrude/bevel/loop cut,
   modifiers, UVs — all with predictable undo and snapping.
2. **Animation that is usable.** Timeline, graph editor, NLA, constraints,
   skinning, state machines, root motion, events.
3. **A real renderer.** Correct PBR, shadows, image-based lighting, post FX,
   instancing, LOD, and a headless mode for CI and thumbnails.
4. **A real game runtime.** Scene streaming, physics, gameplay scripting (NEX),
   audio, input, save/load, packaging for Windows/Linux.
5. **Fast and stable.** Deterministic builds, golden-image tests, crash-safe
   saves, profiling budgets, no silent feature stubs.

Non-goals for the near term: sculpting at ZBrush density, VFX compositing,
video editing, full CAD accuracy.

---

## 2. Baseline (what exists today)

- Rust workspace: `engine`, `editor`, `nex-scripting`, `native` (C++ culling).
- wgpu renderer: PBR, sun/point/spot, shadows, IBL approximation, fog, particles,
  GPU skinning, frustum culling, LOD, wireframe, debug views.
- Editor: hierarchy, inspector, world panel, gizmo, undo/redo, project files,
  glTF import/export, UV editor, texture paint, command palette, profiler.
- Modeling: editable triangles, extrude/inset/bevel, modifier stack,
  sculpt brushes, shape keys, auto-weight rigging.
- Animation: clips, timeline, Hermite interpolation, state machine, NLA stack.
- NEX integration: lint/run, scene import, optional FFI.
- Quality: ~260 unit tests, headless smoke + screenshot, CI.

**Honest gaps:** triangle-only mesh editing, normal-map/tangent robustness,
shadows are a single 2048 map with 3×3 PCF (no cascades), post FX stop at
bloom + ACES + FXAA + depth SSAO (no TAA/DOF/motion blur yet), basic audio
(mixer + spatial sources, no music streaming),
several features are demo-driven rather than general.

---

## 3. Target architecture

```
crates/
  nex-math        — vectors, matrices, quaternions, rays, AABB, noise
  nex-core        — ECS, scene graph, assets, serialization, events
  nex-mesh        — half-edge mesh, attributes, triangulation, UV, normals
  nex-render      — wgpu device/queue, passes, pipelines, materials, post FX
  nex-anim        — clips, curves, blend trees, NLA, constraints, skinning
  nex-physics     — rigid bodies, colliders, queries, character controller
  nex-audio       — mixer, spatial sources, streaming
  nex-runtime     — game loop, scene streaming, input, save/load, packaging
  nex-script      — NEX bridge, hot reload, FFI, sandbox
  nex-editor      — UI, tools, viewport, undo, asset browser, panels
  nex-cli         — build/export/package/CI commands
```

Key decisions:

- **Half-edge mesh** replaces `EditableMesh` triangles for authoring; triangles
  remain the render/export form. All tools operate on half-edge topology.
- **Quaternions** for rotation everywhere; Euler only in UI.
- **Stable IDs** for entities, meshes, materials, bones and animation targets.
- **Undo as commands** (not full-scene snapshots) once scenes grow.
- **Asset database** with content hashes, import settings, dependency graph.
- **Deterministic runtime**: fixed timestep, seeded RNG, replayable input.
- **Golden-image + unit + integration tests** gate every milestone.

---

## 4. Milestones

Each milestone has a demo that must work end-to-end before moving on.

### M0 — Stabilize the foundation ✅ (done)
- Green `fmt` / `clippy -D warnings` / tests / smoke.
- Correct normal mapping, gamma, shadow direction, screenshots.
- Remove machine-specific paths; CI runs on a clean checkout.

### M1 — Mesh editing core (done)
Demo: open a cube, enter Edit Mode, switch Vertex/Edge/Face, box-select with
Shift, delete, extrude/inset/bevel the selection, undo everything.

- Selection model (vertex/edge/face), screen-space picking, Shift add/remove.
- ✅ Box select: LMB drag rectangle in Edit Mode (Shift unions), respecting
  X-ray/back-face rules (`--boxselect` smoke flag).
- Viewport overlay: wireframe, vertex dots, selected faces, hover highlight.
- ✅ X-ray toggle (`Alt+Z`) with back-face culling in solid mode, and linked
  select (`Ctrl+L`). Remaining: select none/invert.
- Delete vertices/edges/faces with topology cleanup.
- Move/rotate/scale mesh selection with the gizmo (not just the object).
- ✅ Pivot options (median, individual, cursor) and `Ctrl` snapping.
- Undo/redo for every mesh op.

### M2 — Modeling suite (in progress)
Demo: box-model a chair from a cube, add a mirror + bevel modifier, unwrap it.

- ✅ Merge (weld selected vertices to their centroid) and weld-by-position.
- ✅ Face subdivide (1→4 with shared edge midpoints).
- ✅ Subdivision surface (Catmull–Clark, weld + smooth, tri output).
- ✅ Knife plane cut at the 3D cursor along X/Y/Z (bisect, both halves).
- ✅ Localized loop cut (slice only selected faces) and edge-loop select.
- ✅ Symmetrize across X/Y/Z with a watertight mirror seam.
- ✅ Spin (revolve selected profile faces around X/Y/Z with configurable
  angle and ring count; full turns share the seam).
- ✅ Bridge two selected faces, fill boundary holes, dissolve interior edges.
- ✅ Select none/invert, persistent grid and snap-to-vertex translation.
- ✅ Modifier stack with reorder, live per-modifier parameters and apply-to-mesh.
- ✅ Boolean CSG (union/subtract/intersect) via a BSP-tree backend between two
  entities, with operand space conversion.
- ✅ Mesh symmetrize preview (orange ghost wireframe, not applied).
- ✅ Bevel modifier (width + segments) and weighted normals: vertex normals
  are now area-weighted in `recompute_normals`, with an explicit
  WeightedNormals stack entry.
- ✅ Snap-to-vertex/edge/face translation.
- ✅ Decimate modifier (vertex-cluster collapse, game LOD/export).
- ✅ Unit grid emphasis lines in the viewport grid (every 10th line).
- ✅ Capsule primitive (cylinder wall + hemisphere caps) in the renderer,
  glTF export, editor base meshes and UV editor.
- ✅ Distance measurement overlay for a two-element pick.

### M3 — Materials, textures and asset pipeline
Demo: build a PBR material in the node graph, paint it, save and reuse it.

- ✅ Real node values → material fields live (graph sync/apply), including
  Texture-node average-colour tinting of the base colour. Remaining: true
  per-entity GPU texture bindings.
- ✅ Texture import (PNG/JPEG/BMP) with sRGB base-colour decode and a
  generated mip chain. Remaining: KTX2/compression.
- ✅ Layered vertex-colour texture painting with undo: paint layers with
  alpha-over compositing, baked into the entity's editable mesh (rendered
  with vertex colours, undo/redo snapshots restore them) and exported via
  glTF `COLOR_0`/`TEXCOORD_0`.
- 🟡 Asset browser: search filter + missing-file indicators + image
  thumbnails done; folders and drag-and-drop remain.
- Content-addressed asset cache and missing-asset recovery (indicators done).
- HDRI environment import and skybox.

### M4 — Animation suite
Demo: rig a character, skin it, animate a walk cycle, blend idle/walk/run.

- ✅ Quaternion animation + proper shortest-path interpolation (clip
  sampling, state-machine crossfades and NLA all slerp).
- Graph editor with tangents, easing, copy/paste, curve modifiers.
- Dope sheet, markers, loop regions, onion skin.
- ✅ NLA with additive/replace layers and quaternion blending (per-track
  blend-mode toggle in the NLA panel).
- Constraints: IK, look-at, copy transform, limit.
- Blend tree / state machine with parameters and transitions.
- 🟡 Root motion remains; animation events done (named clip markers fired
  into the editor log during playback, loop-aware). Retargeting between
  skeletons remains.

### M5 — Rendering and look development
Demo: a lit interior scene at 60 fps with soft shadows, AO and bloom.

- 🟡 Soft shadows: single 2048² shadow map with 3×3 PCF (raised from 1024²).
  Cascaded shadow maps, PCF/PCSS tuning and contact shadows remain.
- Image-based lighting from HDRI, specular prefiltering.
- Post FX: bloom, tonemap choices, color grading, FXAA/TAA, SSAO.
- Material variants, decals, terrain splatting.
- GPU-driven culling and indirect draws; render graph with explicit barriers.
- Frame budget profiler and GPU timings.

### M6 — Game runtime and packaging
Demo: build and run a small playable level with physics, AI and audio.

- 🟡 Fixed-step game loop: physics now integrates with a fixed-step
  accumulator (`step_fixed`, 120 Hz, anti-spiral cap); the editor frame
  loop itself is still variable-rate. Entity prefabs shipped (subtree
  templates, instantiate at cursor); scene streaming by region remains.
- 🟡 Rigid-body physics + kinematic character controller done (gravity,
  ground/collider landing, step-up ledges, wall blocking; engine-tested).
  Character-controller editor integration done (below); triggers shipped.
- ✅ Authored-scene play mode done: gameplay tags on entities (`Player Start`,
  `Pickup`, `Collides`) are compiled by `GameLevel::from_scene` into spawn,
  collectibles and AABB colliders; `File > Play Scene` / `F5` / `--play` run
  the current scene first-person, and the Game menu drops markers at the 3D
  cursor.
- ✅ Trigger volumes shipped: `GameplayRole::Trigger` with actions
  (show/hide/toggle target + its collision, teleport to a pad, win level),
  once-per-run option, enter/exit events, reset re-arming — in editor play
  and `nex-player` alike.
- ✅ Audio mixer + spatial sources done (`nex-audio`: WAV clips, looping
  voices, distance attenuation/panning, master volume/mute, cpal output with
  silent fallback; entity `sound` fields loop in play mode and `nex-player`).
  Music streaming and ducking remain.
- ✅ Input mapping done: rebindable keyboard bindings persisted per project
  (World → Keys, conflict warnings) and gilrs gamepad merged into play input
  in editor and `nex-player`.
- 🟡 Game save/load done (versioned `SaveData`, F6/F8 in editor play and
  `nex-player`, auto-load at player startup). Settings screens and
  localization hooks remain.
- 🟡 Gameplay scripting v1 shipped: in-process per-entity script DSL
  (lifecycle sections + show/hide/move/spin/teleport/prefab/win/print/sound)
  in editor play and `nex-player`. The external `.nex` FFI runtime,
  timers/coroutines and entity queries remain.
- 🟡 Standalone packaging done: `nex-player` runs a `.nexproj` (or `--arena`)
  without the editor, `File > Build Standalone Player...` writes
  `dist/<scene>/`, and `nex-build` CLI + editor Build Cooked Game bake glTF
  assets to `.nexmesh` LOD binaries with a rewritten project and BUILD.txt
  report. Compression of cooked assets remains.

### M7 — Studio scale
- 🟡 Autosave + crash recovery done (120 s sidecar autosave of dirty
  projects, `File > Recover Autosave`, cleared on save; startup detection
  warns about leftovers). Snapshot history UI remains. Project format is
  versioned (`PROJECT_FORMAT`, currently 3, newer files rejected cleanly).
- Multi-scene/prefab workflow and asset references.
- Plugin/extension API for tools and importers.
- AI assistant grounded in scene + diagnostics (optional, local-first).
- Telemetry-free performance dashboards and reproducible benchmarks.

---

## 5. First sprint (M1+M2, complete)

1. ✅ Selection state + `SelectMode` wired into the editor.
2. ✅ Engine topology ops: `delete_vertices`, `delete_faces`, vertex compaction.
3. ✅ Viewport picking for vertices/edges/faces with Shift add/remove.
4. ✅ Edit-mode overlay: wireframe, dots, highlighted selection.
5. ✅ Selection-based Extrude / Inset / Bevel and Delete.
6. ✅ Tests for topology ops; `--edit` smoke screenshot of Edit Mode.
7. ✅ Move/rotate/scale the mesh selection with the gizmo (median pivot,
   world-space axes mapped through the object matrix, `Ctrl` snapping).
8. ✅ X-ray toggle (with back-face culling), linked select, explicit pivot
   options (median / individual / cursor).
9. ✅ Select none/invert and persistent snapping.
10. ✅ M2 core ops: merge, face subdivide, Catmull–Clark, knife plane cut,
   localized loop cut, symmetrize, spin, bridge, fill holes, dissolve, edge
   loops, plus a reorderable modifier stack with live parameters, boolean
   CSG, bevel modifier, snap-to-edge/face and the symmetrize preview.
   M1/M2 are complete; current work is the M3–M7 slices marked 🟡 above and
   the audit fixes (see CHANGELOG [Unreleased]).

Acceptance: the demo above works on cube/sphere/plane, undo restores topology,
`cargo test` and `clippy -D warnings` stay green.

---

## 6. Quality gates (every PR)

- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test --workspace`
- `cargo run -p nex-editor -- --smoke 5 --screenshot <tmp>.png`
- No machine-specific paths, no `unwrap()` on user input, no silent stubs.

---

## 7. Principles

- **Ship vertical slices.** A small feature that works end-to-end beats five
  half-wired panels.
- **Delete stubs or label them.** If a button does nothing, it must say so.
- **Measure before optimizing.** Keep a benchmark scene and frame budget.
- **Data > demo.** Features must work on imported and authored content, not only
  on `Scene::demo()`.
- **Undo is sacred.** Every mutating action is reversible from day one.

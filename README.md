# Nex Studio

[![CI](https://github.com/cokovali10-sketch/NexStudio/actions/workflows/ci.yml/badge.svg)](https://github.com/cokovali10-sketch/NexStudio/actions)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/rust-2024-orange.svg)](Cargo.toml)
[![Tests](https://img.shields.io/badge/tests-160-brightgreen.svg)](#what-works-today)

A game development studio written in Rust, with **NEX** as the scripting
language, C++ for performance-critical paths, and a modern UI. It ships a real
3D viewport, scene graph, transform gizmo, project files, a full mesh-modeling
Edit Mode (including BSP boolean CSG), and NEX-powered diagnostics.

![Nex Studio editor — Edit Mode on the default scene](docs/images/editor.png)

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for the crate layout and data
flow, [docs/ROADMAP.md](docs/ROADMAP.md) for the milestone plan,
[CHANGELOG.md](CHANGELOG.md) for release notes, and
[CONTRIBUTING.md](CONTRIBUTING.md) for the development workflow.

## Vision

- **Engine core in Rust** — memory safety, ECS, asset pipeline, serialization.
- **Scripting in NEX** — game logic, editor scripts, AI tools (hot-reload).
- **Performance-critical paths in C++** — SIMD, physics, audio (via FFI).
- **UI** — dockable panels, node graphs, timeline, AI assistant panel.
- **3D modeling** built in: primitives, mesh editing, UV, rigging, animation.
- **AI as a first-class citizen** — MCP-style tools, auto-error detection, suggestions.
- **Target:** indie-to-AAA realism, strong optimization (LOD, culling, profiling).

## Build

```powershell
cargo build
cargo run -p nex-editor
cargo test --workspace
```

Requires Rust 1.88+ (stable; see `rust-toolchain.toml`) and a GPU with
Vulkan/Metal/DX12 support. On Linux CI installs clang plus the winit/Wayland
libraries (`libxkbcommon-dev libwayland-dev libx11-dev libgl1-mesa-dev`).

Quality gates (mirrored in CI on Windows + Ubuntu):

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --no-fail-fast
cargo run -p nex-editor -- --smoke 3   # headless render check, prints stats
```

## What works today

- **Studio UX** — custom dark theme, top toolbar (New/Open/Save/Play/Wireframe/
  Add/Export), bottom status bar (live fps/draws/tris/particles/bodies + dirty
  indicator), toast notifications, command palette (`Ctrl+K`, 30 commands with
  fuzzy search + keyboard navigation).
- **3D viewport** — GGX specular + hemispheric ambient PBR shading with
  emission and AO, primitives (cube, sphere, plane), imported glTF meshes, ground
  grid, depth buffer, per-object uniforms, HUD with FPS/draw calls/triangles/
  culling stats.
- **Frustum culling** — C++ hot path (`native/`) with pure-Rust fallback; culled
  entities are excluded from draw calls (visible/culled counts in the HUD).
- **Camera** — orbit (RMB), pan (MMB), zoom (wheel), focus (`F`).
- **Scene graph** — hierarchy panel with filter, add/duplicate/delete, visibility.
- **Inspector** — name, primitive/asset, colour, metallic/roughness, normal scale,
  AO, emission, position/rotation/scale drag fields, reset, focus.
- **World panel** — sun yaw/pitch/power/colour, sky and ground ambient, reset.
- **Transform gizmo** — move/rotate/scale (`W`/`E`/`R`), axis picking and
  screen-space dragging, selection outline box.
- **Undo/redo** — frame-accurate scene diffing (`Ctrl+Z` / `Ctrl+Y`).
- **Projects** — `project.nexproj` JSON save/load (`Ctrl+S`), dirty indicator.
- **glTF import** — `.gltf`/`.glb` files flatten into engine meshes with baked
  node transforms and material colours; assets are cached per file and reusable.
- **glTF export** — `File > Export glTF` writes the scene to a self-contained
  `.gltf` (embedded base64 buffer); round-trip export→import is unit-tested.
- **NEX diagnostics** — `nex lint` on `scripts/main.nex` with hot-reload polling,
  console output, AI context panel (copy diagnostics for the AI layer).
- **Play mode** — `Ctrl+P` runs the NEX project (`nex run`), streams output.
- **NEX FFI** — `nex build --emit sharedlib` produces a `.dll`/`.so`/`.dylib`
  exporting `nex_main`; `nex_scripting::NexLibrary` loads it in-process and
  resolves the entry point (opt-in test via `NEX_TEST_LIB`).
- **Import NEX scene** — `File > Import NEX scene` runs the script, parses
  `NEXSCENE <name> <kind> <x> <y> <z>` lines and adds them as entities. The
  bundled `scripts/src/main.nex` generates Hero/Ball/Ground.
- **Wireframe overlay** — `Z` toggles a depth-tested edge overlay (unique edge
  list generated from triangle indices).
- **Mesh editing** — `EditableMesh` with extrude/inset/bevel, merge (weld to
  centroid), face subdivide (1→4), Catmull–Clark subdivision surface, knife
  plane cut, localized loop cut, symmetrize, spin (revolve), bridging two faces,
  filling holes, dissolving edges and BSP boolean CSG (union/subtract/intersect
  against another entity); inspector buttons edit the selected mesh live.
- **Edit Mode** — `Tab` toggles vertex/edge/face editing (`1`/`2`/`3`) with
  viewport picking, Shift multi-select, `A`/`Alt+A`/`Ctrl+I` select
  all/none/invert, `Ctrl+L` linked select, `Alt+L` edge loop grow, selected-face
  extrude/inset/bevel and topology-aware delete, plus a live wireframe overlay.
  Non-X-ray mode
  culls back-facing geometry; `Alt+Z` enables X-ray selection. The transform
  gizmo targets the selected vertices with median / individual / cursor pivots
  for move/rotate/scale (with optional persistent grid or vertex snapping), and
  normals are recomputed after each edit. Picking exactly two vertices (or one
  edge / two faces) draws a live distance measurement line and HUD label.
- **Material node graph** — `View > Material graph` opens a draggable node
  canvas with 7 PBR nodes (base colour, metallic, roughness, emission, AO,
  normal scale, texture). Click a node to edit its value inline; edits apply
  live to the selected entity (values sync from the entity on selection
  change). Texture node loads PNG/JPEG with thumbnail preview.
- **UV editor** — `View > UV editor` draws the selected entity's UV layout on a
  checker grid with triangle overlay and vertex dots (primitives, glTF, edited).
- **Console** — level filter (All/Info/Warn/Error), auto-scroll, clear.
- **Hierarchy** — filter, add/duplicate/delete, visibility, reparent (right-click).
- **Status bar** — fps, draws, tris, verts, particles, bodies, anims, dirty.
- **Lighting** — directional sun + point light + spot light (cone), IBL specular,
  ambient sky/ground, all controllable in the World panel.
- **Profiler** — `View > Profiler` shows an FPS line graph plus draw/triangle/
  culled history over the last 120 frames, and CPU frame time min/avg/max (ms).
- **Particles** — `View > Particles`: a CPU emitter (rate/speed/spread/gravity/
  life/size/color) rendered as unlit camera-facing billboards.
- **Physics** — `View > Physics`: rigid bodies with gravity, ground, static
  AABB collision, restitution; add falling bodies and ground boxes live.
- **Blueprint** — `View > Blueprint`: visual node graph (Event/Print/Move/Spawn/Branch)
  that generates runnable NEX code (Unreal-like visual scripting).
- **State Machine** — `View > State Machine`: named animation states with
  crossfade transitions (walk/run), live pose blending.
- **Screenshot** — `nex-editor --smoke N --screenshot out.png` renders N frames
  and writes a PNG (readback), CI-friendly.
- **Camera** — orbit (RMB), pan (MMB), zoom (wheel), fly (WASD/QE/Shift),
  turntable (T), view presets (F1–F6), frame all (Home).
- **Smoke mode** — `nex-editor --smoke 60 --asset assets/test_cube.gltf` renders
  a fixed number of frames, prints render stats and exits (CI-friendly).
  `--edit` boots into face Edit Mode; `--subsurf` applies a Catmull–Clark level,
  `--symmetrize` mirrors the half-mesh, `--spin` revolves the ground plane,
  `--boolean` unions the cube with the sphere, `--measure` shows the distance
  overlay and `--materials` opens the material graph, so every modeling
  pipeline can be captured headlessly.
- **Tests** — 160 unit tests over math, meshes (incl. cone/torus/terrain),
  editable mesh ops, BSP boolean CSG, glTF import/export round-trip (incl.
  animations + hierarchy), scene serialization, PBR world state, gizmo picking,
  frustum planes, native culling/transform, animation, state machine,
  rigging/skinning, particles, physics, ECS (translate/rotate/scale systems +
  query filter), UV smart-project unwrap + island packing, non-destructive
  modifier stack (subdivide/mirror/array/solidify) with reorder, live parameter
  editing and apply-to-mesh, sculpt brushes (draw/crease/grab/smooth), shape
  keys (morph blend), auto-weight rigging (bone proximity), NEX scene
  parsing/FFI, and crash-safe atomic project writes.

## Controls

| Input | Action |
| --- | --- |
| RMB drag | Orbit camera |
| MMB drag | Pan camera |
| Wheel | Zoom |
| LMB click | Select object |
| LMB drag on gizmo | Move/rotate/scale along axis |
| `W` / `E` / `R` | Move / rotate / scale gizmo |
| `F` | Focus selection |
| `Del` | Delete selection |
| `Ctrl+S` / `Ctrl+Z` / `Ctrl+Y` | Save / undo / redo |
| `Ctrl+P` | Play / stop NEX script |
| `Ctrl+K` | Command palette |
| `Ctrl+D` | Duplicate selected |
| `G` | Toggle ground grid |
| `T` | Turntable camera +15° |
| `Z` | Toggle wireframe overlay |
| `Tab` | Toggle Edit Mode |
| `1` / `2` / `3` | Edit Mode: vertex / edge / face select |
| `A` | Edit Mode: select all |
| `Alt+A` / `Ctrl+I` | Edit Mode: select none / invert |
| `Alt+Z` | Edit Mode: toggle X-ray |
| `Ctrl+L` | Edit Mode: select linked |
| `Alt+L` | Edit Mode: grow edge loop |
| `Home` | Frame all (camera frames whole scene) |
| `Ctrl` (drag) | Snap gizmo drag to 0.25 grid |

## Layout

```
NexStudio/
  engine/        Core engine (renderer, camera, math, meshes, glTF, scene graph)
  editor/        Editor binary (winit + egui + viewport + gizmo)
  nex-scripting/ NEX toolchain bridge (lint, check, run, hot-reload watcher)
  native/        C++ hot paths (frustum culling, point transform) with Rust fallback
```

## Roadmap

Milestones live in [docs/ROADMAP.md](docs/ROADMAP.md); the short version:

- **M0 Foundation / M1 Editor shell** — done: wgpu PBR viewport, scene graph,
  gizmo, projects, glTF, NEX lint bridge, CI.
- **M2 Modeling suite** — done: Edit Mode selection + ops, knife/loop cut,
  symmetrize, spin, boolean CSG, modifier stack, snap-to-vertex, measurement
  overlay.
- **M3 Materials, textures and asset pipeline** — PBR node graph polish,
  texture painting, asset pipeline.
- **M4 Animation suite / M5 Rendering and look development** — NLA, retopo,
  weighted normals, bevel modifier, GI/audio groundwork.
- **M6 Game runtime and packaging / M7 Studio scale** — play-mode runtime,
  packaging, AI integration (MCP tools, auto-error detection).

Release binaries for Windows/Linux are built by
`.github/workflows/release.yml` on every `v*.*.*` tag; see
[CHANGELOG.md](CHANGELOG.md).

## License

MIT

# Nex Studio

[![CI](https://github.com/cokovali10-sketch/NexStudio/actions/workflows/ci.yml/badge.svg)](https://github.com/cokovali10-sketch/NexStudio/actions)
[![Latest release](https://img.shields.io/github/v/release/cokovali10-sketch/NexStudio)](https://github.com/cokovali10-sketch/NexStudio/releases/latest)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/rust-2024-orange.svg)](Cargo.toml)
[![Tests](https://img.shields.io/badge/tests-260-brightgreen.svg)](#features)
[![Status](https://img.shields.io/badge/status-v1.0%20stable-2ea44f.svg)](CHANGELOG.md)

**Status: v1.0 — stable, feature-complete for the documented scope.** The
editor, engine and standalone player build from source and ship prebuilt
binaries; the full workspace test suite, `clippy -D warnings` and `cargo fmt`
gate every push in CI. See the [changelog](CHANGELOG.md) for the 1.0 notes.

A game development studio in Rust: a `wgpu` PBR engine, **NEX** scripting with
hot reload, C++ hot paths with a pure-Rust fallback — and a built-in modeling
workspace with a full Edit Mode (extrude/inset/bevel, knife and loop cuts,
symmetrize, spin, BSP boolean CSG), UV editing, sculpting and rigging),
all driven by one dark, dockable editor UI.

![Nex Studio editor in Edit Mode on the default scene](docs/images/editor.png)

## Download

Grab a prebuilt editor from the
[latest GitHub Release](https://github.com/cokovali10-sketch/NexStudio/releases/latest):

| Platform | Package |
| --- | --- |
| Windows x64 | `nex-studio-<version>-windows-x64.zip` |
| Linux x64 | `nex-studio-<version>-linux-x64.zip` |

Unzip and run `nex-editor` — no installation needed. A GPU with
Vulkan/Metal/DX12 support is required. Prefer building from source? See
[Build](#build).

## Highlights

- **Modeling that feels like a real tool** — vertex/edge/face Edit Mode with
  X-ray picking, linked select, edge loops, transform gizmo with
  median/individual/cursor pivots, grid + vertex snapping, and a live
  distance measurement overlay.
- **Non-destructive stack** — reorderable
  Subdivide/Mirror/Array/Solidify/Bevel/Weighted-Normals
  modifiers with live parameters and apply-to-mesh, plus BSP boolean CSG
  (union/subtract/intersect) between entities.
- **Animation end-to-end** — timeline, state-machine crossfades, NLA blending
  in quaternion space, sculpt brushes, shape keys, auto-weight rigging.
- **Scriptable** — NEX lint/check/run with hot-reload diagnostics, Blueprint
  node graphs that generate NEX code, in-process DLL FFI, and an AI context
  panel that collects grounded diagnostics.
- **CI-grade quality** — 257 unit tests, `clippy -D warnings` and `fmt` clean,
  headless smoke pipelines for every modeling feature, green on Windows and
  Ubuntu for every commit.

## Build

```powershell
cargo build
cargo run -p nex-editor
cargo test --workspace
```

For interactive use prefer a release build: unoptimized dependencies make
debug runs of the editor noticeably laggy (`cargo run -p nex-editor --release`).

Prerequisites:

- **Rust 1.88+** stable (`rust-toolchain.toml` pins stable + rustfmt/clippy).
- A GPU with Vulkan/Metal/DX12 support.
- A C++ toolchain for the `native` crate — Windows: clang (set
  `NEX_NATIVE_CXX`), Linux: `clang`. Without one, the crate falls back to a
  pure-Rust implementation automatically.
- Linux also needs: `libxkbcommon-dev libwayland-dev libx11-dev libgl1-mesa-dev`.
- The external [NEX](https://github.com/cokovali10-sketch/NEX) toolchain is
  optional; the editor degrades gracefully without it.

Quality gates (mirrored in CI on Windows + Ubuntu):

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --no-fail-fast
cargo run -p nex-editor -- --smoke 3   # headless render check, prints stats
```

## Features

### Engine & rendering

- `wgpu` renderer: GGX specular + hemispheric ambient PBR with emission and
  material AO; directional sun, point light and spot light controllable in
  the World panel.
- Depth-based screen-space ambient occlusion (SSAO): half-resolution AO is
  reconstructed from the depth buffer, blurred and composited into the HDR
  image; strength is exposed as `--ssao X` (`--nossao` disables it).
- Frustum culling on a C++ hot path (`native/`) with pure-Rust fallback;
  culled entities are excluded from draw calls (HUD shows visible/culled).
- Distance LOD: primitives ship hand-tuned LOD chains and imported glTF
  meshes get automatically decimated levels (vertex clustering) on import;
  levels are chosen by on-screen size (distance relative to bounding
  radius), so far-away high-poly assets render cheap.
- Scene graph with parenting, visibility and per-entity transforms; glTF
  import (`.gltf`/`.glb`, baked node transforms/materials, cached assets) runs
  on background workers with progress/cancellation in the Asset Browser (or
  drag-and-drop a model onto the window); self-contained glTF export with a
  unit-tested round-trip.
- Primitives: cube, sphere, plane, cone, torus, terrain — plus imported
  meshes. Depth-tested wireframe overlay (`Z`).

### Editor

- Dark studio theme, top toolbar, bottom status bar (fps, draws, tris, verts,
  particles, bodies, anims, dirty indicator), toast notifications, and a
  command palette (`Ctrl+K`, fuzzy search + keyboard navigation).
- Hierarchy with filter/add/duplicate/delete/visibility/reparent; inspector
  for name, mesh, colours, PBR scalars, UV transform and TRS drag fields.
- Transform gizmo (move/rotate/scale, `W`/`E`/`R`) with axis picking and
  screen-space dragging; camera orbit/pan/zoom, fly mode, turntable, view
  presets (F1–F6) and frame-all (`Home`).
- Frame-accurate undo/redo (`Ctrl+Z`/`Ctrl+Y`); crash-safe `project.nexproj`
  JSON saves with atomic write + backup, periodic autosave of dirty projects
  and `File > Recover Autosave` after a crash.
- Rendering: linear HDR scene target, quarter-res soft-knee bloom, exposure +
  ACES tonemapping and FXAA 3.11 composite (`View > FXAA` or `--nofxaa`);
  Exposure/Bloom sliders live in the World panel.
- Profiler window: FPS graph plus p50/p99 frame times, 60 Hz budget-miss
  ratio, per-frame CPU encode time, asynchronous GPU pass timestamps
  (shadow/scene/bloom/tonemap/FXAA) and draw/triangle/culled history; the
  viewport HUD turns amber/red when p99 blows the frame budget. `View > VSync`
  (or `--novsync`) toggles vertical sync for uncapped benchmarks.
- **Play the scene you are editing** (`File > Play Scene`, `F5`, the Game
  menu or `--play`): entities are turned into a playable level from their
  gameplay tags — a `Player Start` marker sets spawn position and yaw,
  `Pickup` entities become collectibles, and every other visible entity with
  `Collides` on becomes an AABB collider. Spawn/pickups are dropped from the
  Game menu (or command palette) at the 3D cursor, and the Inspector exposes
  the role/collision toggles, so any level is playable without hand-editing
  JSON. The authoring scene is stashed and restored on exit.
- Playable Neon Arena demo (`File > Play Neon Arena`, command palette, or
  `--game`): the same first-person sprint/jump controller (coyote time, jump
  buffering) on a generated neon level with 12 glowing pickups, pause/restart
  and an FPS/score HUD. It is now just one authored level on top of the
  scene-play pipeline.
- **Standalone player** (`nex-player`, no editor UI): `cargo build -p
  nex-player --release`, then `nex-player game.nexproj` (or `--arena` for the
  demo). Same controller/session/HDR renderer, pickup bursts, pause/restart,
  and the `--smoke/--screenshot/--ssao/--bloom/...` flags. Editor
  `File > Build Standalone Player...` saves the project and packages
  `dist/<scene-name>/` with the player binary, `game.nexproj`, every
  referenced asset at its relative path, and a README — a folder you can zip
  and hand to a player.
- **Cook step + `nex-build` CLI**: `nex-build game.nexproj [--out DIR]
  [--player PATH] [--no-player]` bakes every glTF asset into a compact
  `.nexmesh` binary with its LOD chain, rewrites the project to reference
  the cooked files (`game.nexproj`), copies `nex-player` alongside and
  writes a `BUILD.txt` report (missing assets/warnings included, never
  fatal). `nex-player` reads `.nexmesh` directly. The editor's
  `File > Build Cooked Game...` does the same without leaving the GUI.
- **Audio** (`nex-audio`): WAV clips (PCM8/16, float32), a stereo mixer with
  per-voice volume, looping, spatial attenuation + equal-power panning
  against the player listener, master volume/mute with soft clipping, and
  cpal output that degrades to silence when no device exists (headless CI
  safe). Any entity's Inspector **Sound** field (WAV path relative to the
  project) loops as a spatial source in play mode and in `nex-player`;
  World settings persist `audio_volume`/`audio_muted`; pickup/win synth SFX
  play in both. Player flags: `--volume X`, `--mute`.
- **Trigger volumes** (`GameplayRole::Trigger`, Game menu > Add Trigger):
  entering the volume fires an action configured in the Inspector — Show /
  Hide / Toggle a target entity (with its collision), Teleport the player to
  a target pad, or Win Level — optionally once per run. `GameSession`
  edge-detects enter/exit, applies effects (including dynamic colliders) and
  reports events for VFX/audio; reset restores authored visibility and
  re-arms triggers. Works identically in editor play and `nex-player`.
- **Prefabs**: Inspector → **Prefab from subtree** (or the command palette)
  saves the selected entity and its children as a reusable template in the
  project; the Asset Browser's Prefabs row instantiates any of them at the
  3D cursor (parenting and local offsets preserved) or deletes them. Built
  levels from stamped-out prefab copies — players/platforms/props groups
  included.
- **Game saves**: `GameSession::snapshot`/`restore` (`SaveData`, versioned
  JSON via `write_save`/`read_save`) captures player transform, elapsed
  time, collected pickups, trigger arming and managed visibility+colliders.
  **F6** save / **F8** load in editor play and `nex-player`; the player
  auto-loads `<project>.save.json` at startup (`--save-file PATH`,
  `--ignore-save`).
- **Moving platforms & hazards**: any entity with a Motion offset + Period
  (Inspector, or Game → Add Moving Platform) oscillates sinusoidally; its
  collider follows and carries a standing player. `GameplayRole::Hazard`
  volumes (Game → Add Hazard) reset the player to spawn and count deaths
  (shown in the HUD/title, persisted in saves) — hazards can move too.
- **Gameplay scripts** (Inspector → Add gameplay script): a small in-process
  DSL stored per entity — `on_start` / `on_update` / `on_enter` / `on_exit` /
  `on_pickup` / `on_hazard` sections with commands like `show Door`,
  `spin Lamp 90`, `move_dt Platform 1 0 0`, `teleport Pad`,
  `prefab BlockPrefab Spawn`, `sound Coin`, `time_scale 0.5`, `win`,
  `print "…"`. The session
  parses once (errors surface in the Inspector and as `[script]` prints),
  executes in editor play and `nex-player` identically.
- **Play-mode transport**: pause/resume, single-frame step (F10) and a
  0–2× time-scale slider (`[` / `]`, also settable from scripts with
  `time_scale`) with a green/amber state frame around the viewport.
- **Gamepad + rebindable keys**: gilrs gamepads work in editor play and
  `nex-player` (left stick move, right stick look, South jump, East/triggers
  sprint, Start pause; merges with keyboard). All ten actions are rebindable
  in World → Keys (click, press a key; conflicts flagged) and persist in the
  project `World.key_bindings` (defaults for older projects); arrow keys
  always supplement movement.
- **Enemies** (`GameplayRole::Enemy`, Game → Add Enemy): chasers with speed,
  aggro range and stop distance (Inspector sliders) that steer toward the
  player in editor play and `nex-player`, face them, and kill on contact
  through the hazard path (death counter, `on_hazard` scripts). Moving
  enemies patrol via Motion and switch to chase inside aggro range; reset
  sends them home.
- **Engine HUD text** (`Renderer::draw_hud` + `HudLine`): a procedural 5×7
  bitmap font rendered into the swapchain after the scene composite — games
  and `nex-player` get titles, counters, hints and centered PAUSED/WON
  banners without dragging egui into the runtime.
- **Vehicles & driving helpers** (from DeadWheels' GAPS list): engine
  `VehicleController` (arcade bicycle steering, reverse, handbrake,
  circle-collision, wheel/steer visuals), `VehicleStart` role, chase camera
  (`Camera::set_chase`/`set_chase_smooth`), `Cylinder` primitive (wheels!),
  ground probe (`physics::raycast_down`), XZ block query and
  `physics::steer_around` avoidance, plus editor Vehicle/Garage Pad prefabs
  (Game menu) to block out driving games without code.

### Mesh modeling (Edit Mode)

Press `Tab`, then `1`/`2`/`3` for vertex/edge/face selection:

- **Selection** — viewport picking with Shift multi-select, select
  all/none/invert (`A`, `Alt+A`, `Ctrl+I`), linked select (`Ctrl+L`), edge
  loop growth (`Alt+L`), X-ray (`Alt+Z`); back faces are occluded otherwise.
- **Topology ops** — extrude, inset, bevel, merge/weld, face subdivide
  (1→4), Catmull–Clark subdivision surface, knife plane cut, localized loop
  cut, symmetrize, spin/revolve, bridge two faces, fill holes, dissolve
  edges, topology-aware delete.
- **Boolean CSG** — union/subtract/intersect the selected mesh against any
  other entity (BSP tree backend, operand transformed into local space).
- **Transforms** — gizmo targets the selection with median/individual/cursor
  pivots, persistent grid snap and snap-to-vertex/edge/face (`Ctrl` snaps
  per-drag); normals recompute after every edit. A **Preview** checkbox next
  to Symmetrize shows the mirrored result as an orange ghost first.
- **Measurement** — pick exactly two vertices (one edge, or two faces) to see
  a live distance line and HUD label.

### Materials, UV & textures

- Material node graph (`View > Material graph`): seven draggable PBR nodes
  (base colour, metallic, roughness, emission, AO, normal scale, texture).
  Click a node to edit its value inline — changes apply live to the selected
  entity; the texture node loads PNG/JPEG with thumbnail preview.
- Material presets (Gold/Plastic/Rubber/Neon) in the inspector.
- UV editor with checker grid, triangle overlay and vertex dots; Smart UV
  Project (unwrap + island packing) for primitives, glTF and edited meshes.

### Animation & rigging

- Keyframe clips with quaternion-slerp rotation interpolation, timeline
  editing, state machine with crossfade transitions, and an NLA stack that
  blends tracks in quaternion space.
- Sculpt brushes (draw/crease/grab/smooth), shape keys with morph blending,
  texture paint (vertex colours), retopo with surface snapping and smooth
  quad normals.
- Skeleton authoring with bone-proximity auto-weights and a 2-bone skinned
  preview.

### Simulation

- CPU particles (rate/speed/spread/gravity/life/size/colour) rendered as
  unlit camera-facing billboards.
- Rigid-body physics: gravity, ground plane, static AABB collision and
  restitution — add falling bodies and ground boxes live.
- A tiny ECS (translate/rotate/scale systems + query filters) underneath.

### Scripting (NEX)

- Diagnostics: `nex lint`/`nex check` on hot reload, streamed console output,
  and an AI context panel that collects diagnostics for the AI layer.
- Play mode (`Ctrl+P`) runs the NEX project; `File > Import NEX scene` runs a
  script and builds entities from its `NEXSCENE` output.
- Blueprint visual scripting: Event/Print/Move/Spawn/Branch graphs that
  generate runnable NEX code.
- FFI: `nex build --emit sharedlib` produces a library exporting `nex_main`,
  loaded in-process by `nex_scripting::NexLibrary`.

### Headless smoke pipelines

`nex-editor --smoke N` renders N frames, prints render stats plus p50/p99
frame times (after a 10-frame warmup) and exits — CI-friendly. Flags compose
with it:

| Flag | Effect |
| --- | --- |
| `--screenshot <path>` | Write a PNG readback of the first frame |
| `--edit` | Boot into face Edit Mode |
| `--subsurf` | Apply one Catmull–Clark level to the cube |
| `--symmetrize` | Mirror the half-mesh across an axis |
| `--spin` | Revolve the ground plane into a curved sheet |
| `--boolean` | Union the cube with the sphere |
| `--measure` | Show the two-vertex distance overlay |
| `--materials` | Open the material graph window |
| `--bevel` | Apply a bevel modifier stack to the cube |
| `--sympreview` | Show the symmetrize ghost preview |
| `--boxselect` | Box-select all visible elements |
| `--autosave` | Write + recover an autosave (round-trip) |
| `--instances N` | Spawn N cubes (draw-call/frame-time benchmark) |
| `--play` | Play the current scene from its gameplay tags (first-person) |
| `--game` | Boot into the playable Neon Arena demo (first-person collectathon) |
| `--novsync` | Disable VSync at startup (uncapped frame rate) |
| `--nofxaa` | Skip the FXAA composite (plain blit) |
| `--ssao X` | Depth-based SSAO strength, 0..1 (default 0.6) |
| `--nossao` | Disable the screen-space AO pass (equivalent to `--ssao 0`) |
| `--exposure X` | Override camera exposure (default 1.0) |
| `--bloom X` | Override bloom intensity (default 0.35) |
| `--emissive` | Make the demo cube/sphere emissive (bloom test) |

Benchmark a scene: `cargo run -p nex-editor -- --smoke 120 --instances 5000`
prints the p50/p99 frame times and draw calls for that load.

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
| LMB drag (empty area) | Edit Mode: box select (`Shift` adds) |
| `Home` | Frame all (camera frames whole scene) |
| `Ctrl` (drag) | Snap gizmo drag to grid |

## Project layout

```
NexStudio/
  engine/         Core engine: wgpu PBR renderer, scene graph, math, meshes,
                  glTF, editable meshes, boolean CSG, modifiers, animation,
                  rigging, particles, physics, ECS
  editor/         Editor binary (winit + egui): viewport, panels, gizmo,
                  Edit Mode, material graph, UV editor, timeline
  nex-scripting/  Bridge to the external NEX toolchain (lint, check, run,
                  hot-reload watcher, shared-library FFI)
  native/         C++ hot paths (frustum culling, point transform)
                  with a pure-Rust fallback
  scripts/        Bundled NEX project (scene generator demo)
  docs/           Architecture, roadmap, screenshots
```

## Roadmap

Milestones live in [docs/ROADMAP.md](docs/ROADMAP.md); the short version:

- **M0 Foundation / M1 Editor shell** — done: wgpu PBR viewport, scene graph,
  gizmo, projects, glTF, NEX lint bridge, CI.
- **M2 Modeling suite** — done: Edit Mode selection + ops, knife/loop cut,
  symmetrize, spin, boolean CSG, modifier stack, snap-to-vertex,
  measurement overlay.
- **M3 Materials, textures and asset pipeline** — PBR node graph polish,
  texture painting, asset pipeline.
- **M4 Animation suite / M5 Rendering and look development** — NLA, retopo,
  weighted normals, bevel modifier, GI/audio groundwork.
- **M6 Game runtime and packaging / M7 Studio scale** — play-mode runtime,
  packaging, AI integration (MCP tools, auto-error detection).

Release binaries are built by `.github/workflows/release.yml` on every
`v*.*.*` tag; see [CHANGELOG.md](CHANGELOG.md) for version notes.

## Documentation

- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) — crate layout and data flow
- [docs/ROADMAP.md](docs/ROADMAP.md) — milestone plan (M0–M7) and quality gates
- [docs/GAME_TRACK.md](docs/GAME_TRACK.md) — engine work needed for a high-FPS game
- [CHANGELOG.md](CHANGELOG.md) — release notes
- [CONTRIBUTING.md](CONTRIBUTING.md) — dev workflow and the CI gate
- [SECURITY.md](SECURITY.md) — how to report vulnerabilities privately

## Contributing

Issues and PRs are welcome — start with the
[issue templates](https://github.com/cokovali10-sketch/NexStudio/issues/new/choose)
and [CONTRIBUTING.md](CONTRIBUTING.md). By contributing you agree your work is
licensed under the MIT License below.

## License

MIT — see [LICENSE](LICENSE).

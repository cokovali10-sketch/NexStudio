# Nex Studio — Changelog

All notable changes to Nex Studio are documented here.
Format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
versioning follows [SemVer](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

_Nothing yet._

## [1.0.0] - 2026-12-14

First stable release: the studio is feature-complete for its documented
scope — modeling (extrude/bevel/subdivide/Catmull-Clark/booleans/UV),
layered vertex paint, materials and node graph, animation + rigging,
gameplay tags with a first-person runtime, NEX scripts, audio with pitch,
cooking/standalone player, and a CI-gated test suite.

### Added

- Play-mode transport (Unity-like): pause/resume, single-frame step (`F10`
  or the Step button), 0–2× time-scale slider/`[` `]` keys and a
  green/amber/mint viewport state frame. `GameSession` gains a clamped
  `time_scale` (`set_time_scale`) plus `step_frame`, and scripts can set it
  with `time_scale <rate>`.
- Asset browser image thumbnails: PNG/JPEG/BMP assets load a 40px preview
  (cached per path) beside their place button.
- Material/export polish: layered vertex-colour texture paint (add/remove/
  reorder layers, alpha-over composite) now bakes into the editable mesh so
  it renders and undoes with the scene, and glTF export writes `COLOR_0`
  vertex colours plus `TEXCOORD_0` UVs and prefers edited meshes. New
  Decimate modifier (vertex-cluster collapse) in the modifier stack for
  game LOD/export.
- Modeling polish: `Capsule` primitive (cylinder wall + hemisphere caps,
  smooth normals, wrapped UVs) across renderer, glTF export and editor
  base/UV meshes, plus emphasized major grid lines every 10 units.
- Audio pitch/playback-rate: `PlayOptions::pitch` (0.25–4.0) and
  `Mixer::set_voice_pitch`/`voice_pitch` resample voices in real time;
  `synth_engine_loop` bakes a click-free additive engine hum and
  `engine_pitch(normalized_speed)` maps 0→0.6× idle to 1→2.3× redline.
  Scripts accept `sound <name> [pitch]`, and both editor play-mode and
  `nex-player` pass the pitch into the mixer.
- Tight rotated colliders: `GameLevel` computes the AABB of yawed boxes
  (triggers, solids, hazards, pushers) instead of the oversized axis box,
  so 45°/90° props collide where they look.
- Vehicle/driving support (from DeadWheels' `games/deadwheels/GAPS.md`):
  engine `VehicleController` (throttle/steer/handbrake, bicycle-style yaw
  authority, reverse clamp, XZ circle collision with impact speed scrub,
  wheel-spin/steer visuals), `Camera::set_chase`/`set_chase_smooth`,
  `Cylinder` primitive everywhere primitives are matched (renderer, glTF
  export, editor base meshes), `physics::raycast_down` ground probe,
  `point_blocked_xz` and `steer_around` avoidance helpers, and a
  `VehicleStart` gameplay role recorded by `GameLevel` (also the FPS spawn
  fallback). Editor: Game → Add Vehicle Start, Add Vehicle (prefab: body,
  cabin, cylinder wheels, lights) and Add Garage Pad (prefab: pad + trigger
  with an `on_enter` print script).
- Engine HUD text: procedural 5×7 bitmap font atlas (`hud` module) with
  `HudLine` layout and an instanced screen-space pipeline in
  `Renderer::draw_hud` (swapchain-alpha pass after the post composite).
  `nex-player` now draws its title/progress/hints and centered
  PAUSED/LEVEL COMPLETE banners with it instead of only the window title —
  the same widget game code on the engine can reuse without egui.
- Asset cook step + `nex-build` CLI (new `build` crate): engine
  `cook::cook_project` bakes referenced glTF assets into `.nexmesh`
  binaries (magic header + LOD levels, bytemuck vertices/indices), rewrites
  asset paths in a cooked `game.nexproj` and returns a `CookReport`
  (missing assets and gameplay warnings are reported, not fatal).
  `nex-build <project> [--out DIR] [--player PATH] [--no-player]` prints
  the report, copies `nex-player` next to the cooked game and writes
  `BUILD.txt`. `nex-player` loads `.nexmesh` with its LOD chain. Editor:
  File → Build Cooked Game… runs the same cook into `dist-cooked/<scene>/`.
  Release archives ship `nex-build` too.
- Enemies: `GameplayRole::Enemy` entities with `enemy_speed`/`enemy_range`/
  `enemy_stop` (fallbacks 0 / 12m / 1.2m). `GameLevel` compiles them to
  `EnemyDef`s (never colliders); `GameSession` steers them toward the player
  in XZ within aggro range (smooth shortest-arc facing, clamped step to the
  stop distance) after movers run, so patrol-by-motion plus chase compose.
  Contact kills through the hazard path (deaths++, spawn reset, `on_hazard`
  script section); reset restores home position/yaw. Editor: Game → Add
  Enemy with chase presets and Inspector sliders.
- Gamepad support and rebindable keyboard input: engine `input` module with
  `KeyBindings` (10 actions stored by key name in `World`, defaults merge
  into older projects, duplicate detection), a pure `pad_frame` mapping
  (deadzone, jump/pause edges) and gilrs polling behind the `gamepad`
  feature (state refresh via event draining; first pad wins; no pad =
  keyboard only). Editor play and `nex-player` merge pad axes/buttons with
  bound keys (arrows always supplement movement); World → Keys captures the
  next key press per binding with conflict warnings; HUD/control hints are
  generated from the active bindings. CI/release Linux installs
  `libudev-dev` for gilrs.
- Gameplay scripts: per-entity `script` text executed in-process by
  `GameSession` in editor play and `nex-player`. Sections
  `on_start`/`on_update`/`on_enter`/`on_exit`/`on_pickup`/`on_hazard`;
  commands `show|hide|toggle`, `teleport`, `win`, `print`, `move`,
  `move_dt`, `set_pos`, `spin`, `sound`, `prefab` (by entity/prefab name).
  `parse_script`/`script_errors` in the engine; the Inspector edits the
  script inline with live parse errors, prints go to the editor console /
  player stdout, `sound` plays the named entity's sound. Prefabs stamped
  from scripts gain colliders immediately. (External `.nex` toolchain
  scripts remain editor lint/run only — in-process FFI is roadmap work.)
- Moving platforms and hazards: entities gain `mover_offset`/`mover_period`
  (Inspector Motion row; Game → Add Moving Platform presets a platform).
  `GameSession` oscillates them on the run clock, moves their colliders and
  carries a grounded rider; reset restores authored positions/colliders.
  `GameplayRole::Hazard` volumes never collide — touching one returns the
  player to spawn, increments `GameSession.deaths` (HUD/title display,
  persisted in `SaveData.deaths` with a serde default for older saves) and
  reports `hazard_hit`. Movers compose with hazards/triggers.
- Game saves: versioned `SaveData` snapshots of a run (player transform,
  elapsed time, collected pickups, trigger fired flags, managed-target
  visibility) with `GameSession::snapshot`/`restore` and JSON
  `write_save`/`read_save` helpers. F6 saves and F8 loads in editor play
  mode (file next to the project) and in `nex-player`, which also
  auto-loads its save slot at startup (`--save-file`, `--ignore-save`).
- Prefabs: per-project entity templates (`Scene.prefabs`, persisted through
  `ProjectFile` with defaults for older projects). `create_prefab_from_subtree`
  captures a root entity plus descendants (root first, parent indices
  remapped to prefab-local, local transforms preserved);
  `instantiate_prefab` stamps a copy at a world position with parents
  remapped to the new indices. Editor: Inspector "Prefab from subtree"
  button and command-palette command to create, Asset Browser Prefabs row
  to instantiate at the 3D cursor or delete.
- Trigger volumes: `GameplayRole::Trigger` entities with a `TriggerAction`
  (Show/Hide/Toggle Target, Teleport To Target, Win Level), optional target
  entity and once-per-run flag, all persisted with safe defaults. The engine
  `GameLevel` compiles them into AABB volumes (not colliders);
  `GameSession` edge-detects enter/exit, fires effects (visibility plus
  per-entity collider enable/disable, teleport to the target's feet/yaw,
  finishing the run), reports `trigger_entered`/`trigger_exited` events and
  restores authored visibility/colliders on reset. Editor: Game > Add
  Trigger plus Inspector action/target/once controls and a synth trigger
  tone; `nex-player` consumes the same events (burst + tone).
- Audio runtime (`nex-audio` crate): WAV decoding (PCM8/16 and float32,
  mono/stereo), synth tone/melody generators, and a stereo `Mixer` with
  registered clips, per-voice volume, looping, spatial attenuation and
  equal-power panning toward the listener, master volume/mute and soft-clip
  limiting. cpal output (`open_output`) is best-effort — no device means a
  silent, fully working run. Entities gain an optional `sound` WAV path that
  loops as a spatial source in editor play mode and in `nex-player`
  (Inspector field; missing files warn, never block); `World` persists
  `audio_volume`/`audio_muted` (World panel sliders, defaults for older
  projects) with pickup/win synth SFX in both runtimes and `--volume/--mute`
  player flags. Linux CI installs `libasound2-dev` for cpal.
- Standalone player (`nex-player` crate/binary) and one-click game packaging:
  `nex-player <project.nexproj>` (or `--arena`) runs a saved project with the
  same first-person controller, `GameSession`, pickup bursts and HDR renderer
  as editor play mode, but without any editor UI. Referenced glTF assets are
  re-imported at startup (paths resolve relative to the project file), the
  window title shows pickups/time/score, and `--smoke/--screenshot/--novsync/
  --nofxaa/--ssao/--exposure/--bloom` mirror the editor. `File > Build
  Standalone Player...` (and the command palette) saves the project and
  writes `dist/<scene-name>/` containing the player binary, `game.nexproj`,
  copied assets at their relative paths and a README. CI runs a headless
  player smoke on Windows/Linux; release archives ship both binaries.
- Play the scene you are editing: entities now carry gameplay tags
  (`GameplayRole::PlayerStart` / `Pickup`, plus a `Collides` flag) that
  `GameLevel::from_scene` turns into a level — spawn marker sets position and
  yaw, pickups become collectibles, every other visible collidable entity
  becomes an AABB collider. `File > Play Scene`, `F5`, the Game menu and
  `--play` enter first-person play on the current scene (the authoring scene
  is restored on exit); the same Game menu adds Player Start / Pickup markers
  at the 3D cursor, and the Inspector edits role and collision. Neon Arena
  now runs on this same pipeline as a bundled demo level. Tags persist in
  project files with safe defaults for older projects.
- Screen-space ambient occlusion (SSAO): a half-resolution depth-based pass
  reconstructs view-space positions and normals, samples a 12-tap hemisphere
  kernel, blurs the result and composites it into the HDR chain before
  tonemapping. Strength is `--ssao X` (default 0.6, 0..1); `--nossao`
  disables the pass. Per-entity material AO still comes from the ORM map.
  The AO and blur passes have their own GPU timestamp pair.
- Screen-size LOD selection: each uploaded mesh reports its bounding
  radius, and the LOD thresholds scale with radius × world scale using the
  world-space distance to the camera. Huge imported models keep full detail
  until they are genuinely small on screen, and parented entities no longer
  use their local position for LOD.
- Automatic LOD chains for imported meshes: a new engine `lod` module
  decimates meshes by vertex clustering (averaged vertices, collapsed and
  duplicate triangles dropped, deterministic output) and the renderer
  uploads `[full, medium, low]` levels per asset, selected by the existing
  distance LOD. The import log reports the level count. Small props keep a
  single level, and levels that do not reduce the mesh are skipped.
- Background asset importing: glTF/GLB imports now run on worker threads
  with per-primitive progress, cancellation and elapsed timing in the Asset
  Browser; dropping a model file onto the editor window queues the same
  pipeline. LOD decimation also runs on the worker, so results are applied
  on the main thread as just asset registration, GPU upload and camera
  focus; the UI does not stall on large models. The deterministic `--asset`
  smoke path stays synchronous.
- GPU pass timings in the studio profiler: when the adapter supports
  timestamp queries, shadow/scene/bloom/tonemap/FXAA durations are resolved
  asynchronously (ring of staging buffers, no frame stall) into
  `RenderStats::gpu_*_ms` and shown in the HUD, profiler and `--smoke`
  output. The renderer's culling/grouping scratch buffers are also reused
  across frames instead of allocating new vectors/maps every draw.
- Playable Neon Arena game mode (`File > Play Neon Arena`, command palette,
  `--game`): first-person controller with sprint FOV kick, jumping with
  coyote time and input buffering, AABB collision against a generated neon
  level (stairs, platforms, walls, glowing orbs), 12-orb collectathon with
  timer/score, pickup particle bursts, pause/restart and a preserved editor
  scene on exit. Engine-side `game` module (`PlayerController`,
  `GameSession`, `neon_arena`) is reusable from code and unit-tested.
- HDR post-processing chain: scene passes render to `Rgba16Float`, a
  soft-knee bright pass + separable gaussian bloom (quarter res) feeds an
  exposure/ACES tonemap, and an FXAA 3.11 pass composites the LDR result into
  the swapchain. Editor sliders for Exposure and Bloom, `View > FXAA`,
  command-palette toggles and `--exposure/--bloom/--nofxaa` smoke flags; a
  `--emissive` demo makes the cube/sphere glow for verification.
- Frame-budget profiling: profiler window reports p50/p99 frame times and the
  share of frames missing the 60 Hz budget, the viewport HUD turns amber/red
  when p99 exceeds it, and `--smoke` prints p50/p99 after a warmup (plus
  `--instances N` for quick draw-call/frame-time benchmarks).
- Box select in Edit Mode: drag a rectangle on empty viewport area to select
  every vertex/edge/face inside it (Shift unions), respecting X-ray rules.
- Audit fixes: no more per-frame scene clone for undo snapshots (only
  frames that can mutate the scene snapshot now), cached symmetrize ghost,
  autosave serialization on a worker thread, cached asset missing-flags,
  boolean worker spawn failure falls back inline instead of panicking,
  material-graph sync keyed by (entity index, name).

### Fixed

- Background glTF imports now mark the project dirty and capture an undo
  snapshot when they land, so a finished import is undoable and prompts on
  close/autosave like any other scene change.
- Large scenes: the per-instance vertex buffer grows on demand instead of
  silently dropping entities past 1024, so `--instances 5000` really renders
  all spawned cubes instead of a truncated subset.
- A continuous gizmo/slider drag now produces one undo entry: a new snapshot
  is only taken when an interaction starts, not once per frame.
- Import progress counts only primitives reachable from the selected scene,
  so the Asset Browser bar reaches 100% even with unreferenced meshes.
- Frustum culling uses each mesh's real bounding radius (and uploads imported
  assets before culling), so large imported models are no longer culled as if
  they were unit cubes.
- UV sphere was wound inward and emitted degenerate triangles at both
  poles: it is now outward-wound with no zero-area faces (fixes backface
  culling and boolean CSG leaks on spheres/imported meshes).
- Boolean output drops sliver faces by cross-product magnitude after
  welding, not just repeated indices.
- `serde_json` vulnerabilities (RUSTSEC-2026-0649/0650/0659) and yanked
  `serde` 1.0.229: locked versions bumped (serde_json 1.0.157, serde
  1.0.230); `cargo audit` now reports 0 vulnerabilities and runs in CI
  (remaining warnings are informational: unmaintained transitives plus
  yanked `owned_ttf_parser` 0.25.1, pinned because 0.25.3 breaks `ab_glyph`).

### Changed

- Undo snapshots cost one scene clone per continuous edit instead of one per
  interactive frame: plain pointer movement no longer triggers a clone, and
  the pending snapshot is kept across frames until the scene actually
  changes (a slider drag or gizmo move is a single undo step). Project
  load/new, autosave recovery, undo/redo and game-mode transitions drop the
  pending snapshot. A debug-build warning at startup points to
  cargo run -p nex-editor --release, since unoptimized dependencies make
  debug runs much slower.
- Large-scene CPU cost: instance uniforms are uploaded with one
  `write_buffer` per frame instead of one per entity, the hierarchy list is
  virtualized (`show_rows`), and the renderer resolves each world transform
  once per frame (root entities take an allocation-free fast path). The
  1000-entity `--instances` benchmark now encodes the scene in ~1.6 ms CPU
  (was ~8.4 ms) and runs at ~97 fps p50 with VSync off.
- Inline WGSL sources for the particle/skin/shadow/sky passes moved out of
  `renderer.rs` into `engine/src/shaders/*.wgsl` (`include_str!`).
- Runtime VSync toggle (`View > VSync`, command palette, `--novsync`) instead
  of always-on FIFO; `RenderStats::cpu_ms` reports the per-frame CPU encode
  cost and `--smoke`/HUD print it.

## [0.2.0] — 2026-12-12

### Added

- Animation events: named markers on clips (`add_event`), fired into the
  editor log when playback crosses them, including across loop wraps.
- `CharacterController` in the physics engine: kinematic AABB character
  with gravity, ground/collider landing, step-up onto low ledges and wall
  blocking (unit-tested).
- Shadow map resolution doubled to 2048² (PCF texel size kept in sync in
  the shader), for visibly softer/cleaner shadow edges.
- Autosave & crash recovery: dirty projects autosave every 120 s to a
  `.autosave` sidecar (cleared on explicit save), startup warns about
  leftovers, and `File > Recover Autosave` restores them. `--autosave`
  smoke flag round-trips the path headlessly.
- NLA blend modes: tracks can be Replace (weighted-averaged base pose) or
  Additive (rest-relative offset layered on top, quaternion delta for
  rotation), selectable per track in the NLA panel.
- Fixed-step physics: `PhysicsWorld::step_fixed` accumulates frame time
  and integrates at a fixed 120 Hz (max 16 substeps, backlog dropped), so
  trajectories no longer depend on frame rate. The editor uses it.
- Texture node evaluation in the material graph: the loaded image's average
  colour tints the base colour (idempotent across applies).
- Asset browser search filter (name/path) and ⚠ missing-file indicators.
- Base-colour textures now decode as sRGB (GPU converts to linear) with the
  existing generated mip chain.
- Snap-to-edge and snap-to-face for Edit Mode translation (in addition to
  snap-to-vertex): the dragged anchor lands on the closest vertex, edge
  point or face point within the mesh-scaled threshold.
- Symmetrize preview: an orange ghost wireframe of the mirrored result,
  toggled next to the Symmetrize button (`--sympreview` smoke flag).
- Bevel modifier (width + strip segments) for the modifier stack: faces
  shrink toward their centroids, edge strips connect them and corner fans
  cap the original vertices — watertight on closed meshes (unit-tested).
  New `--bevel` smoke flag. Weighted-normals groundwork: vertex normals are
  now area-weighted, with an explicit WeightedNormals stack entry.
- README rewritten: download section for the prebuilt Windows/Linux release
  zips, grouped feature tour (engine/editor/modeling/materials/animation/
  simulation/scripting), smoke-flag table, and a documentation index.
- Material graph values are now real: each node carries an editable
  scalar/RGB value that applies live to the selected entity, and nodes are
  laid out relative to the canvas (they were previously drawn at absolute
  screen coordinates and clipped away). New `--materials` smoke flag.
- `Quat` type in `engine::math` (Euler-degrees `Rz·Ry·Rx` convention matching
  `mat_trs`, matrix conversion, shortest-path slerp), exported from the crate.

### Fixed

- Rotation blending everywhere now goes through quaternions: clip sampling,
  state-machine crossfades and the NLA stack previously lerped Euler angles,
  spinning the long way around (350° → 10° swept −340°). NLA tracks are
  blended as a sign-aligned weighted quaternion sum.
- Retopo `to_mesh_data` now computes smooth area-weighted vertex normals
  from the quads instead of hard-coding `[0, 1, 0]` for every vertex
  (isolated vertices still fall back to +Y).
- Linux CI build: the C++ extern block in `nex-native` was gated to Windows
  only, so `has_native` builds on Linux failed with unresolved symbols.
  CI now runs `fmt`, `build --all-targets`, `test --no-fail-fast` and
  `clippy --all-targets -D warnings` on Windows and Ubuntu.

## [0.1.0]

First public milestone: a working Rust game-development studio with a 3D
modeling toolset, built on the M0–M2 roadmap in [docs/ROADMAP.md](docs/ROADMAP.md).

### Added

- **Engine** — wgpu PBR renderer (GGX + hemispheric ambient, emission, AO),
  frustum culling through a C++ hot path with a pure-Rust fallback, scene
  graph with parenting, glTF import/export round-trip, keyframe animation,
  CPU skinning with auto-weights, particles and rigid-body physics.
- **Editor** — dark egui studio: hierarchy, inspector, world panel, command
  palette, bottom status bar, profiler, toasts, crash-safe project saves
  (`.nexproj`) and frame-accurate undo/redo.
- **Mesh modeling (Edit Mode)** — vertex/edge/face selection with X-ray,
  linked select and edge loops; extrude/inset/bevel, merge, subdivide,
  Catmull–Clark subdivision surface, knife and loop cuts, symmetrize,
  spin/revolve, bridge, fill holes, dissolve; transform gizmo with
  median/individual/cursor pivots, grid snap and snap-to-vertex; live
  distance measurement overlay.
- **Modifiers & CSG** — non-destructive, reorderable modifier stack
  (Subdivide, Mirror, Array, Solidify) with live parameters, plus BSP-tree
  boolean CSG (union/subtract/intersect) between entities.
- **Authoring tools** — Smart UV Project + UV editor, material node graph
  with texture node, sculpt brushes, shape keys, texture paint, blueprint
  node graph generating NEX code, animation state machine and NLA stack.
- **Scripting** — NEX toolchain bridge (lint/check/run with hot reload),
  in-process DLL FFI, `NEXSCENE` scene import, AI diagnostics panel.
- **Headless smoke pipelines** — `nex-editor --smoke N` with flags
  `--edit`, `--subsurf`, `--symmetrize`, `--spin`, `--boolean` and
  `--measure` for CI-friendly screenshots and render-stat checks.

### Quality

- 158 unit tests (engine, editor, scripting) — all green.
- `cargo clippy --workspace --all-targets -- -D warnings` and `cargo fmt`
  clean.

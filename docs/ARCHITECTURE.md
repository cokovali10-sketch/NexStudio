# Nex Studio — Architecture

Nex Studio is a Rust workspace implementing a game engine and editor. The NEX
scripting language lives in a separate repository and is integrated as an
external toolchain (lint, run, and — via `--emit sharedlib` — in-process FFI).

## Workspace layout

```
NexStudio/
  engine/        Core engine (no windowing deps beyond wgpu/winit)
    math.rs        Mat4/Vec3, projections, frustum planes
    mesh.rs        Vertex, MeshData, primitive generators, edge lists
    editable.rs    EditableMesh: extrude/inset/bevel, merge, subdivide,
                   Catmull-Clark, knife/loop cuts, symmetrize, spin, bridge,
                   fill, dissolve
    boolean.rs     BSP-tree CSG (union/difference/intersection)
    modifiers.rs   Non-destructive stack: Subdivide/Mirror/Array/Solidify
    gltf_import.rs glTF 2.0 loader (flatten to meshes)
    gltf_export.rs glTF 2.0 writer (embedded base64 buffer)
    scene.rs       Scene graph, entities, world, serialization
    animation.rs   Keyframes, clips, player (linear / smoothstep)
    rig.rs         Skeleton, skinning (CPU + SkinnedMesh)
    sculpt.rs      Draw/Crease/Grab/Smooth brushes
    shapekeys.rs   Morph targets (authoring + blend)
    texture_paint.rs Vertex-color paint modes
    retopo.rs      Quad retopo + surface snap
    uv.rs          Smart UV Project (unwrap + island packing)
    ecs.rs         Tiny ECS (transform systems + query filter)
    procedural.rs  Noise/voronoi texture generation
    blueprint.rs   Visual-script graphs -> NEX code
    statemachine.rs Animation states + transitions
    nla.rs         Non-linear animation stack
    particles.rs   CPU particle emitter
    physics.rs     Rigid bodies, gravity, AABB collision
    renderer.rs    wgpu renderer: PBR, culling, wireframe, particles, skinning
    post.rs        HDR post chain: bloom -> tonemap -> FXAA
    camera.rs      Orbit camera

  editor/        egui + winit editor binary
    main.rs        App state, construction, logging, winit ApplicationHandler
    commands.rs    Project lifecycle, file I/O, import/export, command dispatch
    panels.rs      Every egui panel and window (menu, hierarchy, inspector, …)
    input.rs       Keyboard shortcuts + viewport entity picking
    render.rs      Per-frame update + GPU frame rendering (scene/egui/smoke)
    crashsafe.rs   Atomic, backup-preserving file writes (.tmp/.bak)
    edit_mode.rs   Edit-mode selection, picking, ops, overlay, mesh gizmo
    gizmo.rs       Translate/rotate/scale gizmo + snap
    material_graph.rs  Node graph (PBR + texture), live values
    material_presets.rs Material preset definitions (Gold/Plastic/…)
    blueprint_panel.rs Blueprint visual-scripting window
    uv_editor.rs   UV layout viewer
    timeline.rs    Animation timeline
    profiler.rs    FPS / draw-call graph
    rig_panel.rs   Bone hierarchy
    world_panels.rs    Particles + physics controls
    palette.rs     Command palette (Ctrl+K)
    style.rs       Dark studio theme
    toasts.rs      Toast notifications

  engine/ (renderer shaders)
    src/shaders/scene.wgsl   PBR scene shader (include_str!)
    src/shaders/line.wgsl    Wireframe/line shader (include_str!)
    src/shaders/skin.wgsl    GPU skinning (max 64 bones)
    src/shaders/shadow.wgsl  Depth-only shadow pass
    src/shaders/sky.wgsl     Sky/atmosphere pass
    src/shaders/particle.wgsl Unlit particle quads
    src/shaders/bloom.wgsl   HDR bright pass + separable gaussian blur
    src/shaders/tonemap.wgsl Exposure + ACES into the LDR intermediate
    src/shaders/fxaa.wgsl    FXAA 3.11 composite to the swapchain

  nex-scripting/ NEX toolchain bridge (lint, run, scene parse, FFI loader)
  native/        C++ hot paths (frustum culling, point transform)
  scripts/       NEX project (game logic, scene generator)
```

## Data flow (frame)

1. `editor` polls input, updates camera, particles, physics, animation.
2. `renderer.draw_scene` builds globals + per-object uniforms, frustum-culls,
   renders linear HDR, then `post.rs` runs bloom, tonemap and FXAA into the
   draws opaque meshes, wireframe overlay, particles, and (optionally) skinned
   meshes.
3. egui tessellates panels and overlays the viewport.
4. `editor` presents the swapchain.

## Rendering features

- Cook-Torrance PBR (GGX) + hemispheric ambient, emission, AO.
- Frustum culling via C++ hot path (`native`) with Rust fallback.
- Wireframe overlay (unique edge list, depth-tested).
- Particle billboards (unlit, alpha-blended).
- GPU skinning (4-joint, bone uniform buffer).

## Scripting (NEX)

- `nex lint` / `nex check` diagnostics with hot-reload polling.
- `nex run` play mode (child process).
- `nex build --emit sharedlib` → `nex_main` FFI entry point, loaded in-process
  via `nex_scripting::NexLibrary`.

## Testing

- 180 unit tests across engine, editor, scripting and native crates.
- Crash-safe project writes (`.tmp` + `.bak`) guard against corruption on save.
- Headless smoke mode: `nex-editor --smoke N [--asset file.gltf]` renders N
  frames and prints stats (CI-friendly, no window).
- CI gate (`.github/workflows/ci.yml`, Windows + Ubuntu):
  `cargo fmt --check`, `cargo build --all-targets`,
  `cargo test --no-fail-fast`, and `cargo clippy --all-targets -- -D warnings`
  block the merge. Tagged `v*.*.*` pushes build release binaries via
  `.github/workflows/release.yml`.
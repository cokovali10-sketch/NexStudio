# Nex Studio

A game development studio written in Rust, with **NEX** as the scripting language,
C++ for performance-critical paths, and a modern UI. Phase 0 is in progress:
a wgpu-based renderer showing a colored triangle.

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
```

Requires Rust 1.85+ and a GPU with Vulkan/Metal/DX12 support.

## Layout

```
NexStudio/
  engine/        Core engine (rendering, ECS, assets)
  editor/        Editor binary (winit window + renderer)
  nex-scripting/ NEX scripting bridge
```

## Roadmap

- Phase 0: Foundation (rendering, ECS, asset pipeline) — in progress
- Phase 1: Editor v0.1 (viewport, panels, glTF import)
- Phase 2: Modeling tools (mesh editing, UV, rigging, animation)
- Phase 3: AI integration (MCP tools, auto-error detection)
- Phase 4: AAA realism (PBR, GI, physics, audio, optimization)
- Phase 5: Polish and release

## License

MIT

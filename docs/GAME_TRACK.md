# Game-production track (after 0.2.0)

Goal: ship a high-FPS game on Rust built with Nex Studio, with top-tier
graphics and predictable frame times. This document lists what the engine
still needs to get there; it is deliberately separate from the editor
roadmap (M0–M7) so the two can progress independently.

## What already exists

- `wgpu` PBR forward renderer: GGX, IBL sky, directional/point/spot lights,
  2048² shadow map, particle + sky passes, GPU skinning (64 bones).
- Scene graph, ECS-lite transforms, fixed-step physics, CharacterController,
  animation clips/state machine/NLA, NEX scripting with hot reload.
- Content path: primitives + glTF import, material graph, UV editor, sculpt,
  rigging, edit-mode modeling with undo.

## Gaps for a 60/144 Hz game

1. **Frame-time tooling** — per-pass GPU/CPU timings, frame budget HUD,
   benchmark scene with a checked-in target (p50/p99 ms).
2. **Draw-call reduction** — instance/batch primitives and static meshes;
   frustum culling already exists, add occlusion and LOD selection driven by
   distance/screen size.
3. **Culling + LOD** — real LOD chains for imported assets (renderer already
   builds one for primitives), shadow-caster culling, terrain chunking.
4. **Materials** — bindless-ish texture arrays or material batching, plus
   alpha-blend/alpha-test pipeline variants and decals.
5. **Lighting** — clustered forward+ (hundreds of lights), cascaded shadows
   for large worlds, SSAO/SSR as optional passes.
6. **Post-processing** — tonemap (ACES) with exposure, bloom, FXAA/TAA,
   optional SSAO/DOF; currently only debug views.
7. **Streaming** — async asset loading with a budget per frame; the editor
   currently loads glTF synchronously while building meshes.
8. **Audio** — mixer, spatial sources, streaming music (no audio layer yet).
9. **Networking** (if multiplayer) — transport + snapshot/interpolation;
   keep determinism in fixed-step physics.
10. **Platform/packaging** — asset cook step, compression, Windows/Linux
    release hardening, crash reports from shipped builds.

## Order of attack

Phase A (engine): frame-time HUD + benchmark scene → instancing → LOD +
occlusion → clustered lights + cascades → post stack.
Phase B (content): async loading + cook step → audio → gameplay systems.
Phase C (game): vertical slice on the benchmark scene, then content
production with the editor; keep the gates below.

## Gates for game work

- p99 frame time inside budget on the target GPU, measured in CI-nightly
  benchmark runs (not only unit tests).
- No per-frame heap churn on the hot path; scene snapshots only on edits.
- Every shipped frame path has a CPU+GPU timestamp; regressions block merges.

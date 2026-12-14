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
- Frame tooling: p50/p99 frame times, 60 Hz budget-miss ratio, per-frame CPU
  encode cost (`RenderStats::cpu_ms`), runtime VSync toggle, and an
  `--instances N` benchmark scene (`--smoke 120 --instances 1000 --novsync`).
- Instanced draws (one draw call per mesh/LOD bucket) and distance LOD for
  primitives; frustum culling of entities.
- Playable game loop: first-person controller (sprint/jump/coyote/buffer),
  scene AABB collision, collectible session with timer/score, pause/restart,
  and the Neon Arena vertical slice (`--game`, `File > Play Neon Arena`).
- Play any authored scene: entities carry gameplay tags (`Player Start`,
  `Pickup`, `Collides`) and `GameLevel::from_scene` builds spawn, collectibles
  and AABB colliders from them (`File > Play Scene`, `F5`, Game menu, `--play`).
  Markers can be placed from the Game menu at the 3D cursor; Neon Arena is a
  bundled level on the same pipeline rather than a special-cased mode.
- Trigger volumes (`GameplayRole::Trigger`): enter/exit edge detection with
  actions (show/hide/toggle target + collision, teleport pad, win level),
  optional once-per-run, reset re-arming — engine-applied, so editor play
  and `nex-player` match.
- Prefabs: subtree templates saved in the project and stamped back into the
  scene at the 3D cursor (Inspector create, Asset Browser instantiate).
- Game saves: versioned `SaveData` snapshots (player, timer, pickups,
  triggers) with F6/F8 in editor play and `nex-player` auto-load.
- Movers & hazards: sinusoidal moving platforms (collider follows, rider
  carried) and hazard volumes with death counter — both in editor play and
  `nex-player`.
- Gameplay scripts: in-process per-entity DSL (`on_start`…`on_hazard`;
  show/hide/move/spin/teleport/prefab/win/print/sound) executed by the
  session in both runtimes, with parse errors surfaced in the Inspector.
- Input: rebindable keyboard bindings (per-project, World → Keys) and gilrs
  gamepad merged into play input in both runtimes.
- Enemies: chasers with aggro range/stop distance (patrol via movers plus
  chase), contact death through the hazard path, home reset — in both
  runtimes.
- Engine HUD text: procedural bitmap-font `draw_hud` for games/player
  (titles, counters, hints, banners) without egui in the runtime.
- Vehicles: `VehicleController`, chase camera, cylinder primitive,
  `VehicleStart`, ground-probe/steer-around physics helpers, Vehicle and
  Garage Pad prefabs (from DeadWheels' GAPS list).
- Audio: mixer playback-rate/pitch per voice, click-free engine-loop synth
  and `engine_pitch(speed)` mapping (script `sound <name> [pitch]`).
- Collision: yaw-aware tight AABBs for rotated solids/triggers/hazards.
- Paint/export: layered vertex-colour paint baked into editable meshes
  (rendered + undoable), glTF `COLOR_0`/`TEXCOORD_0` export, Decimate
  modifier for game LODs.
- Play-mode transport: pause/step (`F10`), 0–2× time scale (slider, `[` `]`,
  script `time_scale <rate>`) and a state-coloured viewport frame.

## Gaps for a 60/144 Hz game

1. ~~**Frame-time tooling**~~ — shipped CPU p50/p99 + budget HUD and
   asynchronous per-pass *GPU* timestamps (shadow/scene/bloom/tonemap/FXAA).
2. **Draw-call reduction** — instancing for primitives is done; still need
   static-mesh merging and material batching so imported scenes don't explode
   draw calls, plus occlusion culling.
3. **Culling + LOD** — LOD chains for imported assets are generated on import
   (vertex-cluster decimation, tested); still missing shadow-caster culling,
   terrain chunking and occlusion culling.
4. **Materials** — bindless-ish texture arrays or material batching, plus
   alpha-blend/alpha-test pipeline variants and decals.
5. **Lighting** — clustered forward+ (hundreds of lights), cascaded shadows
   for large worlds, SSAO/SSR as optional passes.
6. **Post-processing** — HDR bloom, exposure + ACES, FXAA and depth SSAO are
   shipped; still missing TAA, DOF, motion blur and lens effects.
7. **Streaming** — background glTF import with progress/cancellation is
   shipped; still missing texture streaming, per-frame load budgets and a
   cooked asset format.
8. **Audio** — `nex-audio` mixer + spatial sources shipped (WAV clips,
   looping entity sounds, master volume/mute, cpal output with no-device
   fallback, synth SFX); streaming music and ducking remain.
9. **Networking** (if multiplayer) — transport + snapshot/interpolation;
   keep determinism in fixed-step physics.
10. **Platform/packaging** — standalone `nex-player`, editor packaging and
    the `nex-build` cook step shipped (glTF → `.nexmesh` LOD binaries +
    rewritten project + player copy + BUILD.txt); still missing compression
    of cooked assets, Windows/Linux release hardening, crash reports from
    shipped builds.

## Order of attack

Phase A (engine): frame-time HUD + benchmark scene → instancing → LOD +
occlusion → clustered lights + cascades → post stack.
Phase B (content): async loading + cook step → audio → gameplay systems.
Phase C (game): the Neon Arena vertical slice ships — extend it with more
levels, enemies, audio and a cooked standalone build; keep the gates below.

## Gates for game work

- p99 frame time inside budget on the target GPU, measured in CI-nightly
  benchmark runs (not only unit tests).
- No per-frame heap churn on the hot path; scene snapshots only on edits.
- Every shipped frame path has a CPU+GPU timestamp; regressions block merges.

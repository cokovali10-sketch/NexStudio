# Nex Studio engine gaps found while building DeadWheels

Written from the game side (2026-12-13): everything below was worked around
inside the game crate. Ordered by how much it hurt.

**Update (same day):** the engine side landed most of this list —
`VehicleController` + `Camera::set_chase[_smooth]` + `Cylinder` primitive +
`physics::raycast_down`/`steer_around` (commit `3858ef5`) and bitmap-font HUD
text rendering (commit `0e4fb2b`). Deadwheel's car now delegates to the
engine controller, wheels are cylinders, the camera is the engine chase rig
and the HUD is drawn with `Renderer::draw_hud`. Items 6–10 remain open.

1. **No vehicle controller.** `PlayerController` is feet/eye FPS with jump,
   coyote time and step height; `GameSession` spawns at *feet* and the
   player camera is the eye. A driving game needs a `VehicleController`
   (pos/yaw/speed/steer, wheelbase turn model) and something like a
   `VehicleStart` gameplay role. DeadWheels ships its own arcade car in
   `src/car.rs` as the prototype API shape.
2. **`GameSession` is FPS-coupled.** Pickups/hazards/enemies resolve against
   the FPS player position. `GameLevel::from_scene` (colliders, triggers,
   movers, hazards, enemy defs) is reusable, but `session.update` is not
   drivable by a vehicle — the game bypasses the session entirely and drives
   entities itself. A role-agnostic "world simulation" entry would help.
3. **No chase-camera helper.** We abuse `Camera::set_first_person` with a
   manually lerped position behind the car and a negative pitch. A
   `set_chase(target, yaw, distance, height, lag)` would save every vehicle
   game the same hack (and the pitch sign-flip is a footgun).
4. **No in-game HUD text API in the player path.** Status rides in the
   window title. (Noted during development: `Renderer` gained `hud_*`
   fields and the player started using them — once that API is stable,
   games should draw HP/fuel/scrap on screen instead of in the title bar.)
5. **No cylinder primitive.** Wheels are flattened spheres; a `Cylinder`
   primitive (or at least wheel-shaped defaults) would make vehicles look
   right out of the box. Wheel spin is also invisible on smooth primitives.
6. **Rotated-entity colliders are AABB approximations.** `from_scene`
   derives boxes from world transform + scale; yawed props get oversized
   boxes. Fine for our axis-aligned city, wrong for angled barriers.
7. **No ground-probe/raycast game API.** Vehicle grounding and zombie
   separation are hand-rolled against the flat `y=0` assumption. A
   `raycast_down` / AABB query helper would generalize terrain play.
8. **No navigation/avoidance helper.** Enemy chasers (and our smoke driver)
   steer straight at the target and grind on walls. Even a cheap
   "steer-around-AABB" helper in the engine would improve every genre.
9. **Audio hooks stop at scene sounds.** No looping engine hum whose pitch
   follows speed, no skid/impact-by-speed one-shots from the game side
   without reaching into `nex-audio` mixer internals ourselves.
10. **No car prefab/template ships with the studio.** Prefabs exist, but a
    ready "Vehicle" prefab (body/cabin/wheels/headlights) and a "Garage pad"
    trigger template would let designers block out driving games in the
    editor instead of in code like we did.

Positives worth keeping: `GameLevel::from_scene` colliders/triggers,
parented entities with composed world transforms, `Particle` bursts,
rebindable input types, and the player loop pattern all reused cleanly.

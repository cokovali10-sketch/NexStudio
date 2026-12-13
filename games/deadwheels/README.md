# DeadWheels — zombie car survival

**You are the car.** Ram zombies for scrap, grab fuel and repairs, stop at
garage pads to upgrade, and don't run dry in a dead open-world city.

Built on Nex Studio (`nex-engine`): procedural city generated in code
(road grid, buildings with AABB colliders, perimeter walls, garage pads),
parented-entity car with spinning/steering wheels, chase camera, zombie
pool with wander/chase AI, brute variants, pickups, garage upgrades and
JSON savekeeping. No external assets required.

## Run

```powershell
cargo run -p deadwheels                 # windowed game
cargo run -p deadwheels -- --smoke 3600 # headless simulation, prints summary
cargo test -p deadwheels                # unit tests (car physics, zombies, garage, save)
```

Options: `--seed N` (world seed), `--save PATH`, `--screenshot PATH`,
`--novsync`, `--nofxaa`.

## Controls

| Input | Action |
|---|---|
| `W` / `↑` | throttle |
| `S` / `↓` | brake / reverse |
| `A` / `D` | steer |
| `Shift` | boost (extra thrust, extra fuel burn) |
| `Space` | handbrake |
| stop on a cyan pad | enter the garage |
| `1`–`4` in garage | buy Engine / Armor / Spikes / Tank |
| `W` or `Esc` in garage | leave |
| `P` | pause · `R` restart run (keeps upgrades + scrap) |
| `F6` / `F8` | save / load (scrap + upgrades) |

## Upgrades (5 levels each, bought with scrap)

| Track | Effect |
|---|---|
| Engine | top speed, acceleration, turn rate |
| Armor | max HP (200→350 at max) |
| Spikes | ram kill radius up, lethal speed down (2.0→0.5 m) |
| Fuel tank | bigger tank, lower consumption |

## Loop

Zombies spawn in a ring around the car and hunt it down. Running them over
at speed kills them for scrap; slow contact just shoves them aside. They
bite when they reach the car — being stopped near a horde is how you die.
Fuel drains with throttle/boost; empty tank + stopped = stranded (game over).
Garage pads (cyan, marked with a floating sign) are the only safe upgrade
points. Brutes (bigger, red-lit eyes) need much faster rams.

## Layout

- `src/car.rs` — arcade vehicle wrapper delegating to the engine `VehicleController` (boost/fuel gating + crash-severity reporting on top)
- `src/zombies.rs` — zombie pool AI states (asleep/alive/dying/gone)
- `src/upgrades.rs` — garage tracks, costs, derived car stats
- `src/world.rs` — procedural city/scene building on the engine scene graph
- `src/game.rs` — orchestration: phases, spawner, pickups, saves, visuals sync
- `src/main.rs` — winit window + wgpu renderer loop (modeled on `nex-player`),
  engine chase camera with impact shake, on-screen HUD text (`draw_hud`),
  headless `--smoke` demo driver

## Status & engine gaps

v0.1: full loop playable and headless-verified (14 unit tests; 60 s smoke
run reaches kills/scrap/fuel/HP dynamics). Mechanical/visual tuning and a
windowed playtest pass are next. What the exercise revealed about missing
engine pieces is recorded in [`GAPS.md`](GAPS.md).

//! DeadWheels — zombie car survival on Nex Studio.
//!
//! You drive the car: ram zombies for scrap, grab fuel/repairs, stop at
//! garage pads to upgrade engine/armor/spikes/tank, and don't run dry.
//! Loop modeled on `nex-player`: winit window, wgpu `Renderer::draw_scene`,
//! engine HUD text (`draw_hud`) plus a title-bar summary.

mod car;
mod game;
mod upgrades;
mod world;
mod zombies;

use car::CarInput;
use game::{Game, Phase};
use nex_engine::{Camera, Renderer, Vec3, ViewportRect};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;
use upgrades::Track;
use winit::application::ApplicationHandler;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::Window;

const USAGE: &str = "\
DeadWheels — zombie car survival (Nex Studio)

Usage:
  deadwheels [options]

Options:
  --seed N           World seed (default 42)
  --save PATH        Save file (default: deadwheels-save.json next to cwd)
  --smoke N          Headless: simulate N frames with a demo driver, print summary, exit
  --screenshot PATH  Save the first rendered frame as a PNG
  --novsync          Disable VSync
  --nofxaa           Skip the FXAA pass
  -h, --help         Show this help

Controls: W/S throttle+reverse · A/D steer · Shift boost · Space handbrake ·
P pause · R restart run · F6 save · F8 load · Esc quit
Garage: stop on a cyan pad, then 1 Engine / 2 Armor / 3 Spikes / 4 Tank, W or Esc to leave.
";

#[derive(Debug, Default)]
struct Args {
    seed: u64,
    smoke: Option<u32>,
    save: Option<PathBuf>,
    screenshot: Option<PathBuf>,
    novsync: bool,
    nofxaa: bool,
}

fn parse_args<I: Iterator<Item = String>>(mut iter: I) -> Result<Args, String> {
    let mut args = Args {
        seed: 42,
        ..Default::default()
    };
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--seed" => {
                let v = iter.next().ok_or("--seed needs a value")?;
                args.seed = v
                    .parse()
                    .map_err(|_| format!("--seed: '{v}' is not a number"))?;
            }
            "--smoke" => {
                let v = iter.next().ok_or("--smoke needs a frame count")?;
                args.smoke = Some(
                    v.parse()
                        .map_err(|_| format!("--smoke: '{v}' is not a number"))?,
                );
            }
            "--save" => args.save = Some(PathBuf::from(iter.next().ok_or("--save needs a path")?)),
            "--screenshot" => {
                args.screenshot = Some(PathBuf::from(
                    iter.next().ok_or("--screenshot needs a path")?,
                ))
            }
            "--novsync" => args.novsync = true,
            "--nofxaa" => args.nofxaa = true,
            "-h" | "--help" => return Err("help".into()),
            other if other.starts_with("--") => return Err(format!("unknown option '{other}'")),
            other => return Err(format!("unexpected argument '{other}'")),
        }
    }
    Ok(args)
}

struct App {
    args: Args,
    game: Game,
    camera: Camera,
    window: Option<Arc<Window>>,
    renderer: Option<Renderer>,
    keys: HashSet<KeyCode>,
    shake: f32,
    prev_hp: f32,
    prev_kills: u32,
    audio: nex_audio::SharedMixer,
    audio_stream: Option<nex_audio::OutputStream>,
    engine_clip: Option<nex_audio::ClipId>,
    kill_clip: Option<nex_audio::ClipId>,
    engine_voice: Option<nex_audio::VoiceId>,
    last_frame: Instant,
    frames: u32,
    screenshot_done: bool,
}

impl App {
    fn input(&self) -> CarInput {
        let held = |c: KeyCode| self.keys.contains(&c);
        let throttle = (held(KeyCode::KeyW) || held(KeyCode::ArrowUp)) as i32
            - (held(KeyCode::KeyS) || held(KeyCode::ArrowDown)) as i32;
        let steer = (held(KeyCode::KeyA) || held(KeyCode::ArrowLeft)) as i32
            - (held(KeyCode::KeyD) || held(KeyCode::ArrowRight)) as i32;
        CarInput {
            throttle: throttle as f32,
            steer: steer as f32,
            handbrake: held(KeyCode::Space),
            boost: held(KeyCode::ShiftLeft) || held(KeyCode::ShiftRight),
        }
    }

    fn update_title(&self) {
        let Some(window) = &self.window else { return };
        let g = &self.game;
        let stats = g.stats();
        let hint = match g.phase {
            Phase::Driving => {
                if g.car.speed.abs() < 2.0 {
                    " · stop on a cyan pad to enter the garage".to_string()
                } else {
                    String::new()
                }
            }
            Phase::Garage => {
                let cost = |t: Track| match g.upgrades.cost(t) {
                    Some(c) => {
                        if g.scrap >= c {
                            format!("{c}¢")
                        } else {
                            format!("{c}¢ ✗")
                        }
                    }
                    None => "MAX".to_string(),
                };
                format!(
                    " · GARAGE [1]Engine {} [2]Armor {} [3]Spikes {} [4]Tank {} · W/Esc to leave",
                    cost(Track::Engine),
                    cost(Track::Armor),
                    cost(Track::Spikes),
                    cost(Track::Tank)
                )
            }
            Phase::Paused => " · PAUSED (P)".to_string(),
            Phase::GameOver => format!(
                " · {} — R restart (keep upgrades+scrap)",
                g.game_over_reason
            ),
        };
        window.set_title(&format!(
            "DeadWheels — {:.0} km/h · HP {:.0}/{:.0} · Fuel {:.0}/{:.0} · Scrap {} · Kills {} · {:.0}s · E{} A{} S{} T{}{}",
            g.car.speed_kmh(), g.hp, stats.max_hp, g.fuel, stats.fuel_max,
            g.scrap, g.kills, g.elapsed,
            g.upgrades.engine, g.upgrades.armor, g.upgrades.spikes, g.upgrades.tank,
            hint,
        ));
    }

    fn render_frame(&mut self) {
        let Some(window) = self.window.clone() else {
            return;
        };
        let dt = self.last_frame.elapsed().as_secs_f32().clamp(0.0, 0.05);
        self.last_frame = Instant::now();

        let input = self.input();
        self.game.update(dt, input);
        if let Ok(mut mixer) = self.audio.lock() {
            mixer.set_listener(
                self.game.car.pos + Vec3::new(0.0, 1.0, 0.0),
                self.game.car.forward(),
            );
            if let Some(voice) = self.engine_voice {
                let norm = (self.game.car.speed.abs() / self.game.stats().top_speed.max(1.0))
                    .clamp(0.0, 1.0);
                mixer.set_voice_pitch(voice, nex_audio::engine_pitch(norm));
            }
            if self.game.kills > self.prev_kills
                && let Some(clip) = self.kill_clip
            {
                let _ = mixer.play(
                    clip,
                    nex_audio::PlayOptions {
                        volume: 0.8,
                        position: Some(self.game.car.pos),
                        max_distance: 30.0,
                        looping: false,
                        pitch: 1.0,
                    },
                );
            }
        }

        // Engine chase camera (smooth lag) + shake on damage/kills.
        let dmg = (self.prev_hp - self.game.hp).max(0.0);
        self.prev_hp = self.game.hp;
        if dmg > 0.0 {
            self.shake = (self.shake + dmg * 0.015).min(0.5);
        }
        if self.game.kills > self.prev_kills {
            self.shake = (self.shake + 0.12).min(0.6);
            self.prev_kills = self.game.kills;
        }
        self.shake *= (-dt * 5.0).exp();
        let t = self.frames as f32 * 0.016;
        let jitter = Vec3::new(
            (t * 47.0).sin() * self.shake * 0.35,
            (t * 59.0).sin() * self.shake * 0.25,
            (t * 43.0).cos() * self.shake * 0.35,
        );
        let dist = 7.2 + self.game.car.speed.abs() * 0.06;
        self.camera.set_chase_smooth(
            self.game.car.pos + Vec3::new(0.0, 0.5, 0.0) + jitter,
            self.game.car.yaw_deg,
            dist,
            2.5,
            4.0,
            dt,
        );
        let target_fov = if input.boost && self.game.car.speed > 18.0 {
            82.0
        } else {
            75.0
        };
        self.camera.fov_deg += (target_fov - self.camera.fov_deg) * (dt * 8.0).min(1.0);

        let Some(renderer) = self.renderer.as_mut() else {
            return;
        };
        let output = match renderer.surface.get_current_texture() {
            Ok(o) => o,
            Err(_) => {
                window.request_redraw();
                return;
            }
        };
        let view = output
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = renderer
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("deadwheels frame"),
            });
        let rect = ViewportRect {
            x: 0.0,
            y: 0.0,
            width: renderer.config.width as f32,
            height: renderer.config.height as f32,
        };
        renderer.draw_scene(
            &mut encoder,
            &view,
            &self.game.scene,
            &self.camera,
            rect,
            &self.game.particles,
        );
        // In-engine HUD text: stats top-left, HP/fuel bars bottom-left,
        // speed bottom-right, phase banners centered.
        {
            let g = &self.game;
            let stats = g.stats();
            let bar = |frac: f32| {
                let n = (frac.clamp(0.0, 1.0) * 10.0).round() as usize;
                format!("[{}{}]", "#".repeat(n), "-".repeat(10 - n))
            };
            let hp_frac = g.hp / stats.max_hp.max(1.0);
            let hp_color = if hp_frac < 0.3 {
                [1.0, 0.35, 0.3, 0.95]
            } else {
                [0.55, 1.0, 0.7, 0.95]
            };
            let mut hud = vec![
                nex_engine::HudLine::new("DEADWHEELS", 12.0, 10.0, 2.0)
                    .with_color([1.0, 1.0, 1.0, 0.95]),
                nex_engine::HudLine::new(
                    format!("SCRAP {} · KILLS {} · {:.0}s", g.scrap, g.kills, g.elapsed),
                    12.0,
                    34.0,
                    1.75,
                )
                .with_color([0.85, 0.92, 1.0, 0.95]),
                nex_engine::HudLine::new(
                    format!("HP {} {:.0}", bar(hp_frac), g.hp),
                    12.0,
                    rect.height - 64.0,
                    1.75,
                )
                .with_color(hp_color),
                nex_engine::HudLine::new(
                    format!(
                        "FUEL {} {:.0}",
                        bar(g.fuel / stats.fuel_max.max(1.0)),
                        g.fuel
                    ),
                    12.0,
                    rect.height - 40.0,
                    1.75,
                )
                .with_color([1.0, 0.75, 0.4, 0.95]),
            ];
            let speed_text = format!("{:.0} KM/H", g.car.speed_kmh());
            let sw = nex_engine::hud::text_width(&speed_text, 3.0);
            hud.push(
                nex_engine::HudLine::new(
                    speed_text,
                    rect.width - sw - 12.0,
                    rect.height - 76.0,
                    3.0,
                )
                .with_color([1.0, 1.0, 1.0, 0.95]),
            );
            hud.push(
                nex_engine::HudLine::new("MAP", rect.width - 150.0, 64.0, 1.5)
                    .with_color([0.75, 0.85, 0.9, 0.85]),
            );
            for (i, row) in g.minimap_rows().iter().enumerate() {
                hud.push(
                    nex_engine::HudLine::new(
                        row.clone(),
                        rect.width - 150.0,
                        88.0 + i as f32 * 16.0,
                        1.35,
                    )
                    .with_color([0.75, 0.85, 0.9, 0.85]),
                );
            }
            let center = |text: &str, scale: f32, y: f32, color: [f32; 4]| {
                let w = nex_engine::hud::text_width(text, scale);
                nex_engine::HudLine::new(text.to_string(), (rect.width - w) * 0.5, y, scale)
                    .with_color(color)
            };
            match g.phase {
                Phase::Paused => hud.push(center(
                    "PAUSED",
                    4.0,
                    rect.height * 0.5 - 16.0,
                    [1.0, 1.0, 1.0, 0.95],
                )),
                Phase::Garage => {
                    hud.push(center(
                        "GARAGE",
                        3.0,
                        rect.height * 0.42,
                        [0.4, 0.9, 1.0, 0.95],
                    ));
                    let cost = |t: Track| match g.upgrades.cost(t) {
                        Some(c) => format!("{c}"),
                        None => "MAX".to_string(),
                    };
                    hud.push(center(
                        &format!(
                            "[1] ENGINE {} · [2] ARMOR {} · [3] SPIKES {} · [4] TANK {} · W/ESC LEAVE",
                            cost(Track::Engine),
                            cost(Track::Armor),
                            cost(Track::Spikes),
                            cost(Track::Tank)
                        ),
                        1.75,
                        rect.height * 0.42 + 34.0,
                        [0.9, 0.95, 1.0, 0.95],
                    ));
                }
                Phase::GameOver => {
                    hud.push(center(
                        &g.game_over_reason.to_uppercase(),
                        4.0,
                        rect.height * 0.5 - 32.0,
                        [1.0, 0.4, 0.35, 0.95],
                    ));
                    hud.push(center(
                        "R — RESTART (UPGRADES + SCRAP KEPT)",
                        2.0,
                        rect.height * 0.5 + 10.0,
                        [1.0, 1.0, 1.0, 0.9],
                    ));
                }
                Phase::Driving => {}
            }
            renderer.draw_hud(&mut encoder, &view, &hud);
        }
        renderer.queue.submit(std::iter::once(encoder.finish()));

        if let Some(path) = &self.args.screenshot
            && !self.screenshot_done
        {
            self.screenshot_done = true;
            let mut buf = Vec::new();
            let (w, h) = renderer.read_texture(&output.texture, &mut buf);
            if let Some(img) = image::RgbaImage::from_raw(w, h, buf) {
                let _ = img.save(path);
                println!("screenshot: {}", path.display());
            }
        }

        output.present();
        self.frames += 1;
        if self.frames.is_multiple_of(15) {
            self.update_title();
        }
        window.request_redraw();
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("DeadWheels — zombie car survival")
            .with_inner_size(winit::dpi::LogicalSize::new(1280.0, 720.0));
        let window = Arc::new(event_loop.create_window(attrs).unwrap());
        self.window = Some(window.clone());
        let mut renderer = match pollster::block_on(Renderer::new(window.clone())) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("deadwheels: failed to create renderer: {e}");
                event_loop.exit();
                return;
            }
        };
        if self.args.novsync {
            renderer.set_vsync(false);
        }
        if self.args.nofxaa {
            renderer.fxaa = false;
        }
        renderer.set_grid(false);
        self.renderer = Some(renderer);
        self.audio_stream = nex_audio::open_output(&self.audio);
        if let (Some(clip), Ok(mut mixer)) = (self.engine_clip, self.audio.lock()) {
            self.engine_voice = mixer.play(
                clip,
                nex_audio::PlayOptions {
                    volume: 0.45,
                    position: None,
                    max_distance: 0.0,
                    looping: true,
                    pitch: 0.6,
                },
            );
        }
        self.camera.set_chase(
            self.game.car.pos + Vec3::new(0.0, 0.5, 0.0),
            self.game.car.yaw_deg,
            7.2,
            2.5,
        );
        self.camera.fov_deg = 75.0;
        self.last_frame = Instant::now();
        println!(
            "DeadWheels: WASD drive · Shift boost · Space handbrake · stop on cyan pads to upgrade · P pause · R restart · F6/F8 save/load"
        );
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _id: winit::window::WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Some(r) = self.renderer.as_mut() {
                    r.resize(size.width, size.height);
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let PhysicalKey::Code(code) = event.physical_key else {
                    return;
                };
                match event.state {
                    ElementState::Pressed => {
                        self.keys.insert(code);
                        match code {
                            KeyCode::Escape => {
                                if self.game.phase == Phase::Garage {
                                    self.game.exit_garage();
                                } else {
                                    event_loop.exit();
                                }
                            }
                            KeyCode::KeyP => self.game.toggle_pause(),
                            KeyCode::KeyR => self.game.reset_run(),
                            KeyCode::F6 => match self.game.save() {
                                Ok(()) => println!("deadwheels: saved"),
                                Err(e) => eprintln!("deadwheels: save failed: {e}"),
                            },
                            KeyCode::F8 => {
                                if self.game.load_save() {
                                    println!("deadwheels: loaded");
                                }
                            }
                            KeyCode::Digit1 => {
                                self.game.buy(Track::Engine);
                            }
                            KeyCode::Digit2 => {
                                self.game.buy(Track::Armor);
                            }
                            KeyCode::Digit3 => {
                                self.game.buy(Track::Spikes);
                            }
                            KeyCode::Digit4 => {
                                self.game.buy(Track::Tank);
                            }
                            _ => {}
                        }
                    }
                    ElementState::Released => {
                        self.keys.remove(&code);
                    }
                }
            }
            WindowEvent::RedrawRequested => self.render_frame(),
            _ => {}
        }
    }
}

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    if argv.iter().any(|a| a == "-h" || a == "--help") {
        print!("{USAGE}");
        return;
    }
    let args = match parse_args(argv.into_iter()) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("deadwheels: {e}\n\n{USAGE}");
            std::process::exit(2);
        }
    };
    let save_path = args
        .save
        .clone()
        .unwrap_or_else(|| PathBuf::from("deadwheels-save.json"));

    if let Some(frames) = args.smoke {
        let mut game = Game::new(args.seed);
        game.set_save_path(save_path);
        let debug = std::env::var_os("DEADWHEELS_DEBUG").is_some();
        let mut stuck_frames = 0u32;
        let mut reverse_until = 0u32;
        let mut recoveries = 0u32;
        for i in 0..frames {
            let t = i as f32 / 60.0;
            if game.car.speed.abs() < 1.5 && game.fuel > 0.0 {
                stuck_frames += 1;
            } else {
                stuck_frames = 0;
            }
            if stuck_frames > 60 {
                reverse_until = i + 45;
                stuck_frames = 0;
                recoveries += 1;
            }
            // Demo driver: steer at the nearest live zombie (fallback: weave).
            let steer = match game.zombies.iter().filter(|z| z.is_alive()).min_by(|a, b| {
                let da = (a.pos.x - game.car.pos.x).powi(2) + (a.pos.z - game.car.pos.z).powi(2);
                let db = (b.pos.x - game.car.pos.x).powi(2) + (b.pos.z - game.car.pos.z).powi(2);
                da.partial_cmp(&db).unwrap()
            }) {
                Some(z) => {
                    let dir = Vec3::new(z.pos.x - game.car.pos.x, 0.0, z.pos.z - game.car.pos.z);
                    let steered = game.steer(game.car.pos, dir, 5.0);
                    let desired = (-steered.x)
                        .atan2(-steered.z)
                        .to_degrees()
                        .rem_euclid(360.0);
                    let mut diff = desired - game.car.yaw_deg;
                    while diff > 180.0 {
                        diff -= 360.0;
                    }
                    while diff < -180.0 {
                        diff += 360.0;
                    }
                    (diff / 30.0).clamp(-1.0, 1.0)
                }
                None => (t * 0.35).sin(),
            };
            let reversing = i < reverse_until;
            let input = CarInput {
                throttle: if reversing { -0.8 } else { 1.0 },
                // Alternate the reverse-steer sign so repeated wall bumps
                // walk the car around the obstacle instead of into it again.
                steer: if reversing {
                    if recoveries.is_multiple_of(2) {
                        1.0
                    } else {
                        -1.0
                    }
                } else {
                    steer
                },
                handbrake: false,
                boost: (i % 600) < 180 && !reversing,
            };
            game.update(1.0 / 60.0, input);
            if debug && i % 180 == 0 {
                let alive = game.zombies.iter().filter(|z| z.is_alive()).count();
                eprintln!(
                    "smoke t={t:.0}s pos=({:.1},{:.1}) speed={:.1} kills={} scrap={} hp={:.0} fuel={:.0} alive={alive}",
                    game.car.pos.x,
                    game.car.pos.z,
                    game.car.speed,
                    game.kills,
                    game.scrap,
                    game.hp,
                    game.fuel
                );
            }
        }
        println!("{}", game.smoke_summary());
        return;
    }

    let mut game = Game::new(args.seed);
    game.set_save_path(save_path);
    if game.load_save() {
        println!("deadwheels: save loaded");
    }
    let mut camera = Camera::default();
    camera.set_chase(game.car.pos + Vec3::new(0.0, 0.5, 0.0), 0.0, 9.5, 3.2);

    let audio = nex_audio::Mixer::shared(48_000);
    let (engine_clip, kill_clip) = {
        let mut mixer = audio.lock().unwrap();
        (
            Some(mixer.register_clip(nex_audio::synth_engine_loop(55.0, 2.0, 48_000, 0.5))),
            Some(mixer.register_clip(nex_audio::synth_tone(85.0, 140, 48_000, 0.8))),
        )
    };
    let mut app = App {
        args,
        game,
        camera,
        window: None,
        renderer: None,
        keys: HashSet::new(),
        shake: 0.0,
        prev_hp: 100.0,
        prev_kills: 0,
        last_frame: Instant::now(),
        frames: 0,
        screenshot_done: false,
        audio,
        audio_stream: None,
        engine_clip,
        kill_clip,
        engine_voice: None,
    };
    let event_loop = EventLoop::new().unwrap();
    if let Err(e) = event_loop.run_app(&mut app) {
        eprintln!("deadwheels: event loop error: {e}");
    }
}

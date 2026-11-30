//! Particles + Physics editor panels.

use egui::{Color32, RichText};
use nex_engine::{ParticleSystem, PhysicsWorld};

/// Draw the particle emitter controls.
pub fn draw_particles(ui: &mut egui::Ui, ps: &mut ParticleSystem) {
    let e = &mut ps.emitter;
    ui.horizontal(|ui| {
        ui.label("Rate");
        ui.add(egui::Slider::new(&mut e.rate, 0.0..=200.0).text("/s"));
    });
    ui.horizontal(|ui| {
        ui.label("Speed");
        ui.add(egui::Slider::new(&mut e.speed, 0.0..=20.0));
    });
    ui.horizontal(|ui| {
        ui.label("Spread");
        ui.add(egui::Slider::new(&mut e.spread, 0.0..=90.0).text("°"));
    });
    ui.horizontal(|ui| {
        ui.label("Gravity");
        ui.add(egui::Slider::new(&mut e.gravity, -30.0..=30.0));
    });
    ui.horizontal(|ui| {
        ui.label("Life");
        ui.add(egui::Slider::new(&mut e.start_life, 0.1..=5.0).text("s"));
    });
    ui.horizontal(|ui| {
        ui.label("Size");
        ui.add(egui::Slider::new(&mut e.size, 0.01..=1.0));
    });
    ui.horizontal(|ui| {
        ui.label("Color");
        ui.color_edit_button_rgb(&mut e.color);
    });
    ui.separator();
    ui.label(
        RichText::new(format!("live particles: {}", ps.particles.len()))
            .color(Color32::from_gray(160)),
    );
    if ui.button("Clear").clicked() {
        ps.particles.clear();
    }
}

/// Draw physics world controls + body list.
pub fn draw_physics(ui: &mut egui::Ui, world: &mut PhysicsWorld) {
    ui.horizontal(|ui| {
        ui.label("Gravity");
        ui.add(egui::Slider::new(&mut world.gravity, -30.0..=30.0));
    });
    ui.separator();
    ui.label(RichText::new(format!("bodies: {}", world.bodies.len())).strong());
    for (i, b) in world.bodies.iter().enumerate() {
        ui.label(
            RichText::new(format!(
                "  {i}: pos ({:.1}, {:.1}, {:.1}) vel.y {:.1}{}",
                b.position.x,
                b.position.y,
                b.position.z,
                b.velocity.y,
                if b.grounded { " · grounded" } else { "" }
            ))
            .monospace()
            .size(11.0),
        );
    }
    ui.horizontal(|ui| {
        if ui.button("Add falling body").clicked() {
            world.add_body(nex_engine::RigidBody::new(
                nex_engine::Vec3::new(0.0, 5.0, 0.0),
                nex_engine::Vec3::splat(0.5),
            ));
        }
        if ui.button("Add ground box").clicked() {
            world.add_collider(nex_engine::Collider {
                center: nex_engine::Vec3::new(0.0, 0.5, 0.0),
                half: nex_engine::Vec3::new(3.0, 0.5, 3.0),
            });
        }
        if ui.button("Clear").clicked() {
            world.bodies.clear();
            world.colliders.clear();
        }
    });
}

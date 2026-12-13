//! Input mapping for gameplay: rebindable keyboard bindings (stored by
//! winit `KeyCode` *name* so projects stay portable) and gamepad polling
//! (gilrs, behind the `gamepad` feature; runtimes degrade to keyboard-only
//! when no pad exists).

use crate::game::PlayerInput;
use serde::{Deserialize, Serialize};
use winit::keyboard::KeyCode;

/// Keyboard bindings for the first-person controller, persisted in the
/// project `World`. Names are winit `KeyCode` variant names (`"KeyW"`,
/// `"ArrowUp"`, `"ShiftLeft"`, `"Space"`, `"F6"`, …).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyBindings {
    pub forward: String,
    pub back: String,
    pub left: String,
    pub right: String,
    pub sprint: String,
    pub jump: String,
    pub pause: String,
    pub restart: String,
    pub save: String,
    pub load: String,
}

impl Default for KeyBindings {
    fn default() -> Self {
        Self {
            forward: "KeyW".to_string(),
            back: "KeyS".to_string(),
            left: "KeyA".to_string(),
            right: "KeyD".to_string(),
            sprint: "ShiftLeft".to_string(),
            jump: "Space".to_string(),
            pause: "KeyP".to_string(),
            restart: "KeyR".to_string(),
            save: "F6".to_string(),
            load: "F8".to_string(),
        }
    }
}

/// Binding field names accepted by [`KeyBindings::set`] / `get`.
pub const BINDING_FIELDS: [&str; 10] = [
    "forward", "back", "left", "right", "sprint", "jump", "pause", "restart", "save", "load",
];

impl KeyBindings {
    pub fn get(&self, field: &str) -> Option<&str> {
        Some(match field {
            "forward" => &self.forward,
            "back" => &self.back,
            "left" => &self.left,
            "right" => &self.right,
            "sprint" => &self.sprint,
            "jump" => &self.jump,
            "pause" => &self.pause,
            "restart" => &self.restart,
            "save" => &self.save,
            "load" => &self.load,
            _ => return None,
        })
    }

    pub fn set(&mut self, field: &str, name: &str) -> bool {
        let slot = match field {
            "forward" => &mut self.forward,
            "back" => &mut self.back,
            "left" => &mut self.left,
            "right" => &mut self.right,
            "sprint" => &mut self.sprint,
            "jump" => &mut self.jump,
            "pause" => &mut self.pause,
            "restart" => &mut self.restart,
            "save" => &mut self.save,
            "load" => &mut self.load,
            _ => return false,
        };
        *slot = name.to_string();
        true
    }

    /// Human-readable duplicate warnings ("KeyP" bound twice, …).
    pub fn conflicts(&self) -> Vec<String> {
        let values: Vec<&str> = BINDING_FIELDS.iter().filter_map(|f| self.get(f)).collect();
        let mut out: Vec<String> = Vec::new();
        for (i, a) in values.iter().enumerate() {
            if values[..i].contains(a) && !out.iter().any(|m| m.contains(a)) {
                out.push(format!("'{a}' is bound more than once"));
            }
        }
        out
    }

    /// Resolve a field's key name to a `KeyCode`.
    pub fn code(&self, field: &str) -> Option<KeyCode> {
        self.get(field).and_then(keycode_from_name)
    }
}

/// Map a canonical binding name to a winit `KeyCode` (letters, digits row
/// F-keys, arrows, space/shift/escape and a few common keys).
pub fn keycode_from_name(name: &str) -> Option<KeyCode> {
    Some(match name {
        "Space" => KeyCode::Space,
        "Escape" => KeyCode::Escape,
        "Enter" => KeyCode::Enter,
        "ShiftLeft" => KeyCode::ShiftLeft,
        "ShiftRight" => KeyCode::ShiftRight,
        "ArrowUp" => KeyCode::ArrowUp,
        "ArrowDown" => KeyCode::ArrowDown,
        "ArrowLeft" => KeyCode::ArrowLeft,
        "ArrowRight" => KeyCode::ArrowRight,
        "Tab" => KeyCode::Tab,
        _ => {
            if let Some(letter) = name.strip_prefix("Key").and_then(|s| {
                let mut c = s.chars();
                match (c.next(), c.next()) {
                    (Some(ch), None) if ch.is_ascii_uppercase() => Some(ch),
                    _ => None,
                }
            }) {
                match letter {
                    'A' => KeyCode::KeyA,
                    'B' => KeyCode::KeyB,
                    'C' => KeyCode::KeyC,
                    'D' => KeyCode::KeyD,
                    'E' => KeyCode::KeyE,
                    'F' => KeyCode::KeyF,
                    'G' => KeyCode::KeyG,
                    'H' => KeyCode::KeyH,
                    'I' => KeyCode::KeyI,
                    'J' => KeyCode::KeyJ,
                    'K' => KeyCode::KeyK,
                    'L' => KeyCode::KeyL,
                    'M' => KeyCode::KeyM,
                    'N' => KeyCode::KeyN,
                    'O' => KeyCode::KeyO,
                    'P' => KeyCode::KeyP,
                    'Q' => KeyCode::KeyQ,
                    'R' => KeyCode::KeyR,
                    'S' => KeyCode::KeyS,
                    'T' => KeyCode::KeyT,
                    'U' => KeyCode::KeyU,
                    'V' => KeyCode::KeyV,
                    'W' => KeyCode::KeyW,
                    'X' => KeyCode::KeyX,
                    'Y' => KeyCode::KeyY,
                    'Z' => KeyCode::KeyZ,
                    _ => return None,
                }
            } else {
                let num = name.strip_prefix('F').and_then(|s| s.parse::<u32>().ok())?;
                match num {
                    1 => KeyCode::F1,
                    2 => KeyCode::F2,
                    3 => KeyCode::F3,
                    4 => KeyCode::F4,
                    5 => KeyCode::F5,
                    6 => KeyCode::F6,
                    7 => KeyCode::F7,
                    8 => KeyCode::F8,
                    9 => KeyCode::F9,
                    10 => KeyCode::F10,
                    11 => KeyCode::F11,
                    12 => KeyCode::F12,
                    _ => return None,
                }
            }
        }
    })
}

/// Short display label for a binding name (`"KeyW"` → `"W"`,
/// `"ShiftLeft"` → `"Shift"`).
pub fn binding_label(name: &str) -> String {
    match name {
        "ShiftLeft" | "ShiftRight" => "Shift".to_string(),
        "Space" => "Space".to_string(),
        "Escape" => "Esc".to_string(),
        _ => name.strip_prefix("Key").unwrap_or(name).to_string(),
    }
}

/// One frame of gamepad-derived input.
#[derive(Clone, Copy, Debug, Default)]
pub struct PadFrame {
    pub input: PlayerInput,
    /// Look rotation speed in degrees/second (right stick).
    pub look_deg_per_sec: (f32, f32),
    /// Edge-triggered Start/pause button this frame.
    pub pause_pressed: bool,
}

fn deadzone(v: f32) -> f32 {
    if v.abs() < 0.15 { 0.0 } else { v }
}

/// Pure mapping from raw pad axes/buttons to gameplay input, kept separate
/// from gilrs so it is unit-testable without hardware: left stick moves
/// (push up = forward), right stick looks, South = jump (edge), East /
/// triggers = sprint (held), Start = pause (edge).
#[allow(clippy::too_many_arguments)]
pub fn pad_frame(
    left_x: f32,
    left_y: f32,
    right_x: f32,
    right_y: f32,
    jump_held: bool,
    jump_prev: bool,
    sprint_held: bool,
    pause_held: bool,
    pause_prev: bool,
) -> PadFrame {
    const LOOK_SPEED: f32 = 300.0;
    PadFrame {
        input: PlayerInput {
            move_forward: -deadzone(left_y),
            move_right: deadzone(left_x),
            sprint: sprint_held,
            jump_pressed: jump_held && !jump_prev,
        },
        look_deg_per_sec: (
            deadzone(right_x) * LOOK_SPEED,
            -deadzone(right_y) * LOOK_SPEED,
        ),
        pause_pressed: pause_held && !pause_prev,
    }
}

#[cfg(feature = "gamepad")]
pub struct Gamepad {
    inner: gilrs::Gilrs,
    jump_prev: bool,
    pause_prev: bool,
}

#[cfg(feature = "gamepad")]
impl Gamepad {
    /// Open the gilrs runtime; `None` when gamepads are unavailable.
    pub fn new() -> Option<Self> {
        gilrs::Gilrs::new().ok().map(|inner| Self {
            inner,
            jump_prev: false,
            pause_prev: false,
        })
    }

    /// Poll the first connected gamepad (south = jump, east/triggers =
    /// sprint, Start = pause, sticks = move/look).
    pub fn poll(&mut self) -> PadFrame {
        // gilrs 0.10 refreshes state by draining its event queue.
        while self.inner.next_event().is_some() {}
        use gilrs::{Axis, Button};
        if let Some((_, pad)) = self.inner.gamepads().next() {
            let axis = |a: Axis| pad.axis_data(a).map(|d| d.value()).unwrap_or(0.0);
            let jump = pad.is_pressed(Button::South);
            let sprint = pad.is_pressed(Button::East)
                || pad.is_pressed(Button::LeftTrigger2)
                || pad.is_pressed(Button::RightTrigger2);
            let pause = pad.is_pressed(Button::Start);
            let frame = pad_frame(
                axis(Axis::LeftStickX),
                axis(Axis::LeftStickY),
                axis(Axis::RightStickX),
                axis(Axis::RightStickY),
                jump,
                self.jump_prev,
                sprint,
                pause,
                self.pause_prev,
            );
            self.jump_prev = jump;
            self.pause_prev = pause;
            return frame;
        }
        PadFrame::default()
    }
}

#[cfg(not(feature = "gamepad"))]
pub struct Gamepad;

#[cfg(not(feature = "gamepad"))]
impl Gamepad {
    pub fn new() -> Option<Self> {
        None
    }

    pub fn poll(&mut self) -> PadFrame {
        PadFrame::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_resolve_and_roundtrip_fields() {
        let b = KeyBindings::default();
        assert_eq!(b.code("forward"), Some(KeyCode::KeyW));
        assert_eq!(b.code("jump"), Some(KeyCode::Space));
        assert_eq!(b.code("save"), Some(KeyCode::F6));
        let mut b = b;
        assert!(b.set("forward", "ArrowUp"));
        assert_eq!(b.get("forward"), Some("ArrowUp"));
        assert!(!b.set("nope", "KeyW"));
        assert_eq!(binding_label("KeyW"), "W");
        assert_eq!(binding_label("ShiftLeft"), "Shift");
        assert_eq!(keycode_from_name("KeyQ"), Some(KeyCode::KeyQ));
        assert_eq!(keycode_from_name("F12"), Some(KeyCode::F12));
        assert_eq!(keycode_from_name("Banana"), None);
    }

    #[test]
    fn conflicts_are_reported() {
        let mut b = KeyBindings::default();
        assert!(b.conflicts().is_empty());
        b.set("back", "KeyW");
        let conflicts = b.conflicts();
        assert_eq!(conflicts.len(), 1);
        assert!(conflicts[0].contains("KeyW"));
    }

    #[test]
    fn pad_mapping_deadzone_edges_and_look() {
        // Inside deadzone: nothing.
        let f = pad_frame(0.1, -0.1, 0.0, 0.0, false, false, false, false, false);
        assert_eq!(f.input.move_forward, 0.0);
        assert_eq!(f.input.move_right, 0.0);

        // Push left stick up + right, hold South from prev=false: edge jump.
        let f = pad_frame(0.5, -0.8, 1.0, 0.5, true, false, true, true, false);
        assert!((f.input.move_forward - 0.8).abs() < 1e-6); // up = forward
        assert!((f.input.move_right - 0.5).abs() < 1e-6);
        assert!(f.input.jump_pressed);
        assert!(f.input.sprint);
        assert!(f.pause_pressed);
        assert_eq!(f.look_deg_per_sec, (300.0, -150.0));

        // Held buttons do not re-edge.
        let f2 = pad_frame(0.5, -0.8, 1.0, 0.5, true, true, true, true, true);
        assert!(!f2.input.jump_pressed);
        assert!(!f2.pause_pressed);
    }

    #[test]
    fn look_degrees_matches_pixel_look() {
        let mut p = crate::game::PlayerController::new(crate::math::Vec3::ZERO, 0.0);
        p.add_look_degrees(90.0, 0.0);
        assert_eq!(p.yaw_deg, 270.0);
        let mut q = crate::game::PlayerController::new(crate::math::Vec3::ZERO, 0.0);
        q.add_look(500.0, 0.0); // 500px * 0.18deg = 90deg
        assert!((q.yaw_deg - p.yaw_deg).abs() < 1e-4);
    }
}

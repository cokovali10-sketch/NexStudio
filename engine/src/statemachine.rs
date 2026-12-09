//! Animation state machine with crossfade blending.
//!
//! A state machine holds named animation states (each an `AnimationClip`) and
//! transitions between them. On transition it crossfades from the current
//! sampled pose to the new state's pose over `fade` seconds.

use crate::animation::AnimationClip;
use crate::scene::Transform;
use std::collections::HashMap;

/// A transition: when `time` exceeds `at`, move to `to` state.
#[derive(Clone, Debug)]
pub struct Transition {
    pub to: String,
    /// Normalized time threshold (0..1 of the source clip) to trigger.
    pub at: f32,
}

/// A state: a clip + outgoing transitions.
#[derive(Clone, Debug)]
pub struct State {
    pub clip: AnimationClip,
    pub transitions: Vec<Transition>,
    pub speed: f32,
}

/// The state machine.
#[derive(Clone, Debug, Default)]
pub struct StateMachine {
    pub states: HashMap<String, State>,
    pub current: String,
    /// Crossfade remaining (seconds).
    fade_left: f32,
    fade_total: f32,
    /// Pose captured when the fade started.
    fade_from: Option<Transform>,
    time: f32,
}

impl StateMachine {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_state(&mut self, name: impl Into<String>, clip: AnimationClip) {
        self.states.insert(
            name.into(),
            State {
                clip,
                transitions: Vec::new(),
                speed: 1.0,
            },
        );
    }

    pub fn add_transition(&mut self, from: &str, to: impl Into<String>, at: f32) {
        if let Some(s) = self.states.get_mut(from) {
            s.transitions.push(Transition { to: to.into(), at });
        }
    }

    /// Enter a state with an optional crossfade duration.
    pub fn enter(&mut self, name: &str, fade: f32, from_pose: Option<Transform>) {
        if !self.states.contains_key(name) {
            return;
        }
        self.current = name.to_string();
        self.time = 0.0;
        self.fade_total = fade;
        self.fade_left = fade;
        self.fade_from = from_pose;
    }

    /// Advance the machine, returning the blended world pose.
    pub fn update(&mut self, dt: f32) -> Option<Transform> {
        let state = self.states.get(&self.current)?;
        let dur = state.clip.duration.max(1e-4);
        let speed = state.speed;
        self.time += dt * speed;

        // Check transitions (normalized time).
        let norm = (self.time / dur).clamp(0.0, 1.0);
        let mut next: Option<String> = None;
        for tr in &state.transitions {
            if norm >= tr.at {
                next = Some(tr.to.clone());
                break;
            }
        }
        if let Some(to) = next {
            let pose = self.sample_current();
            self.enter(&to, 0.2, pose);
        }

        let target = self.sample_current()?;
        if self.fade_left > 0.0 {
            self.fade_left -= dt;
            let f = 1.0 - (self.fade_left / self.fade_total.max(1e-4)).clamp(0.0, 1.0);
            if let Some(from) = self.fade_from {
                return Some(blend(from, target, f));
            }
        }
        Some(target)
    }

    fn sample_current(&self) -> Option<Transform> {
        let state = self.states.get(&self.current)?;
        let dur = state.clip.duration.max(1e-4);
        let t = self.time.min(dur);
        Some(state.clip.sample(t))
    }
}

fn blend(a: Transform, b: Transform, f: f32) -> Transform {
    // Shared with clip sampling: quaternion slerp for rotation.
    crate::animation::lerp_transform(a, b, f)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;

    fn clip(name: &str, from: f32, to: f32) -> AnimationClip {
        let mut c = AnimationClip::new(name);
        c.add_keyframe(
            0.0,
            Transform {
                position: Vec3::new(from, 0.0, 0.0),
                ..Default::default()
            },
        );
        c.add_keyframe(
            1.0,
            Transform {
                position: Vec3::new(to, 0.0, 0.0),
                ..Default::default()
            },
        );
        c
    }

    #[test]
    fn samples_current_state() {
        let mut sm = StateMachine::new();
        sm.add_state("walk", clip("walk", 0.0, 10.0));
        sm.enter("walk", 0.0, None);
        let pose = sm.update(0.5).unwrap();
        assert!((pose.position.x - 5.0).abs() < 1e-3);
    }

    #[test]
    fn transition_switches_state() {
        let mut sm = StateMachine::new();
        sm.add_state("a", clip("a", 0.0, 1.0));
        sm.add_state("b", clip("b", 100.0, 200.0));
        sm.add_transition("a", "b", 0.9);
        sm.enter("a", 0.0, None);
        // Advance past 0.9 of clip a.
        sm.update(1.0);
        assert_eq!(sm.current, "b");
    }

    #[test]
    fn crossfade_blends_poses() {
        let mut sm = StateMachine::new();
        sm.add_state("a", clip("a", 0.0, 0.0));
        sm.add_state("b", clip("b", 10.0, 10.0));
        // Start in b with a fade from pose at 0.
        let from = Transform {
            position: Vec3::ZERO,
            ..Default::default()
        };
        sm.enter("b", 1.0, Some(from));
        let mid = sm.update(0.5).unwrap();
        // Halfway between 0 and 10.
        assert!((mid.position.x - 5.0).abs() < 0.5);
    }

    #[test]
    fn crossfade_rotation_takes_shortest_path() {
        let a = Transform {
            rotation: Vec3::new(0.0, 0.0, 350.0),
            ..Default::default()
        };
        let b = Transform {
            rotation: Vec3::new(0.0, 0.0, 10.0),
            ..Default::default()
        };
        let mid = blend(a, b, 0.5);
        let q = crate::math::Quat::from_euler_deg(mid.rotation);
        assert!(
            q.dot(crate::math::Quat::IDENTITY).abs() > 0.999,
            "crossfade midpoint should be ~0°, got euler {:?}",
            mid.rotation
        );
    }
}

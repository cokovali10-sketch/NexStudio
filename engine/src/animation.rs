//! Animation system: keyframes, clips, and a player.
//!
//! A clip animates a single entity's transform (position, rotation, scale) over
//! time. Keyframes are interpolated linearly (Lerp for position/scale, shortest-
//! arc for rotation). The player is driven by the editor timeline or, later, by
//! NEX scripts calling `play(clip)`.

use crate::scene::Transform;
use serde::{Deserialize, Serialize};

/// A single keyframe at time `t` (seconds).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Keyframe {
    pub t: f32,
    pub transform: Transform,
}

/// A named marker at time `t` (seconds), fired when playback crosses it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnimEvent {
    pub t: f32,
    pub label: String,
}

/// An animation clip: a sorted list of keyframes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AnimationClip {
    pub name: String,
    pub keyframes: Vec<Keyframe>,
    /// Total duration in seconds (max keyframe time).
    pub duration: f32,
    /// Interpolation mode: false = linear, true = smoothstep.
    #[serde(default)]
    pub smooth: bool,
    /// Hermite tension for smooth interpolation (0 = linear-ish, 1 = strong ease).
    #[serde(default = "default_tension")]
    pub tension: f32,
    /// Named markers fired when playback crosses their time.
    #[serde(default)]
    pub events: Vec<AnimEvent>,
}

impl AnimationClip {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            keyframes: Vec::new(),
            duration: 0.0,
            smooth: false,
            tension: default_tension(),
            events: Vec::new(),
        }
    }

    /// Add a named event marker at `t` (seconds, clamped to the clip range).
    pub fn add_event(&mut self, t: f32, label: impl Into<String>) {
        let t = t.clamp(0.0, self.duration.max(0.0));
        self.events.push(AnimEvent {
            t,
            label: label.into(),
        });
        self.events.sort_by(|a, b| a.t.total_cmp(&b.t));
    }

    /// Event labels crossed while playing from `from` to `to` seconds.
    /// `to < from` means playback looped: events after `from` (up to the
    /// clip end) and events up to `to` are reported, in clip order from
    /// the wrap point.
    pub fn crossed_events(&self, from: f32, to: f32) -> Vec<&str> {
        let crossed = |t: f32| {
            if to >= from {
                t > from && t <= to
            } else {
                t > from || t <= to
            }
        };
        let mut hits: Vec<&AnimEvent> = self.events.iter().filter(|e| crossed(e.t)).collect();
        if to < from {
            hits.sort_by(|a, b| {
                let rank = |t: f32| if t > from { t - self.duration } else { t };
                rank(a.t).total_cmp(&rank(b.t))
            });
        }
        hits.into_iter().map(|e| e.label.as_str()).collect()
    }

    /// Add a keyframe, keeping the list sorted by time. Returns true if added.
    pub fn add_keyframe(&mut self, t: f32, transform: Transform) -> bool {
        let t = t.max(0.0);
        // Replace existing keyframe at (nearly) the same time.
        if let Some(k) = self.keyframes.iter_mut().find(|k| (k.t - t).abs() < 1e-4) {
            k.transform = transform;
            self.recompute_duration();
            return false;
        }
        self.keyframes.push(Keyframe { t, transform });
        self.keyframes.sort_by(|a, b| a.t.total_cmp(&b.t));
        self.recompute_duration();
        true
    }

    /// Remove the keyframe at `t` (within epsilon). Returns true if removed.
    pub fn remove_keyframe(&mut self, t: f32) -> bool {
        let before = self.keyframes.len();
        self.keyframes.retain(|k| (k.t - t).abs() >= 1e-4);
        let removed = self.keyframes.len() < before;
        if removed {
            self.recompute_duration();
        }
        removed
    }

    fn recompute_duration(&mut self) {
        self.duration = self.keyframes.iter().map(|k| k.t).fold(0.0f32, f32::max);
    }

    /// Sample the clip at time `t`, returning the interpolated transform.
    pub fn sample(&self, t: f32) -> Transform {
        if self.keyframes.is_empty() {
            return Transform::default();
        }
        if self.keyframes.len() == 1 {
            return self.keyframes[0].transform;
        }
        // Clamp to the keyframe range (no extrapolation outside the clip).
        if t <= self.keyframes[0].t {
            return self.keyframes[0].transform;
        }
        let last = &self.keyframes[self.keyframes.len() - 1];
        if t >= last.t {
            return last.transform;
        }

        // Find surrounding keyframes.
        let mut prev = &self.keyframes[0];
        let mut next = last;
        for i in 0..self.keyframes.len() - 1 {
            let a = &self.keyframes[i];
            let b = &self.keyframes[i + 1];
            if t >= a.t && t <= b.t {
                prev = a;
                next = b;
                break;
            }
        }

        let span = next.t - prev.t;
        let mut f = if span > 1e-6 {
            (t - prev.t) / span
        } else {
            0.0
        };
        if self.smooth {
            // Cubic Hermite with tension tangents (smooth ease in/out).
            let m = self.tension;
            let f2 = f * f;
            let f3 = f2 * f;
            let h10 = f3 - 2.0 * f2 + f;
            let h01 = -2.0 * f3 + 3.0 * f2;
            let h11 = f3 - f2;
            f = h10 * m + h01 + h11 * m;
        }
        lerp_transform(prev.transform, next.transform, f)
    }
}

fn default_tension() -> f32 {
    0.5
}

/// Blend two transforms: linear position/scale, quaternion-slerp rotation.
pub(crate) fn lerp_transform(a: Transform, b: Transform, f: f32) -> Transform {
    Transform {
        position: a.position.lerp(b.position, f),
        // Rotation goes through quaternions: a naive Euler lerp spins the long
        // way around (350° -> 10° sweeps -340° instead of +20°).
        rotation: crate::math::Quat::slerp(
            crate::math::Quat::from_euler_deg(a.rotation),
            crate::math::Quat::from_euler_deg(b.rotation),
            f,
        )
        .to_euler_deg(),
        scale: a.scale.lerp(b.scale, f),
    }
}

/// Per-entity animation state: which clip is playing and at what time.
#[derive(Clone, Debug)]
pub struct AnimationState {
    pub clip: Option<AnimationClip>,
    pub time: f32,
    pub playing: bool,
    pub r#loop: bool,
    /// Playback speed multiplier.
    pub speed: f32,
    /// Entity index the clip animates (set by the editor when playback starts).
    pub target: Option<usize>,
}

impl Default for AnimationState {
    fn default() -> Self {
        Self {
            clip: None,
            time: 0.0,
            playing: false,
            r#loop: true,
            target: None,
            speed: 1.0,
        }
    }
}

impl AnimationState {
    pub fn new(clip: AnimationClip) -> Self {
        Self {
            clip: Some(clip),
            time: 0.0,
            playing: false,
            r#loop: true,
            target: None,
            speed: 1.0,
        }
    }

    /// Advance the playhead by `dt` seconds. Returns true if the transform changed.
    pub fn advance(&mut self, dt: f32) -> bool {
        let Some(clip) = &self.clip else {
            return false;
        };
        if !self.playing || clip.duration <= 0.0 {
            return false;
        }
        self.time += dt * self.speed;
        if self.r#loop {
            self.time %= clip.duration;
        } else if self.time >= clip.duration {
            self.time = clip.duration;
            self.playing = false;
        }
        true
    }

    /// Sample the current transform at the playhead.
    pub fn sample(&self) -> Option<Transform> {
        self.clip.as_ref().map(|c| c.sample(self.time))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;

    fn trs(x: f32, y: f32, z: f32) -> Transform {
        Transform {
            position: Vec3::new(x, y, z),
            ..Default::default()
        }
    }

    #[test]
    fn clip_sorts_keyframes() {
        let mut c = AnimationClip::new("walk");
        c.add_keyframe(2.0, trs(2.0, 0.0, 0.0));
        c.add_keyframe(0.0, trs(0.0, 0.0, 0.0));
        c.add_keyframe(1.0, trs(1.0, 0.0, 0.0));
        assert_eq!(c.duration, 2.0);
        assert_eq!(c.keyframes[0].t, 0.0);
        assert_eq!(c.keyframes[2].t, 2.0);
    }

    #[test]
    fn sample_interpolates_position() {
        let mut c = AnimationClip::new("move");
        c.add_keyframe(0.0, trs(0.0, 0.0, 0.0));
        c.add_keyframe(1.0, trs(10.0, 0.0, 0.0));
        let mid = c.sample(0.5);
        assert!((mid.position.x - 5.0).abs() < 1e-4);
        let start = c.sample(0.0);
        assert!((start.position.x).abs() < 1e-4);
        let end = c.sample(1.0);
        assert!((end.position.x - 10.0).abs() < 1e-4);
    }

    #[test]
    fn sample_clamps_beyond_range() {
        let mut c = AnimationClip::new("move");
        c.add_keyframe(0.0, trs(0.0, 0.0, 0.0));
        c.add_keyframe(1.0, trs(10.0, 0.0, 0.0));
        let over = c.sample(5.0);
        assert!((over.position.x - 10.0).abs() < 1e-4);
    }

    #[test]
    fn sample_clamps_before_first_key() {
        let mut c = AnimationClip::new("move");
        c.add_keyframe(1.0, trs(10.0, 0.0, 0.0));
        c.add_keyframe(2.0, trs(20.0, 0.0, 0.0));
        // t before the first keyframe must clamp to the first, not extrapolate.
        let before = c.sample(0.0);
        assert!((before.position.x - 10.0).abs() < 1e-4);
    }

    #[test]
    fn remove_keyframe_works() {
        let mut c = AnimationClip::new("move");
        c.add_keyframe(0.0, trs(0.0, 0.0, 0.0));
        c.add_keyframe(1.0, trs(10.0, 0.0, 0.0));
        assert!(!c.remove_keyframe(0.5)); // not present
        assert!(c.remove_keyframe(1.0));
        assert_eq!(c.keyframes.len(), 1);
        assert_eq!(c.duration, 0.0);
    }

    #[test]
    fn player_advances_and_loops() {
        let mut c = AnimationClip::new("spin");
        c.add_keyframe(0.0, trs(0.0, 0.0, 0.0));
        c.add_keyframe(1.0, trs(1.0, 0.0, 0.0));
        let mut state = AnimationState::new(c);
        state.playing = true;
        assert!(state.advance(0.5));
        assert!((state.time - 0.5).abs() < 1e-4);
        assert!(state.advance(0.6)); // wraps past 1.0
        assert!(state.time < 1.0);
    }

    #[test]
    fn empty_clip_samples_default() {
        let c = AnimationClip::new("empty");
        let t = c.sample(0.5);
        assert_eq!(t.position, Vec3::ZERO);
    }

    #[test]
    fn smoothstep_eases_midpoint_below_linear() {
        let mut c = AnimationClip::new("move");
        c.add_keyframe(0.0, trs(0.0, 0.0, 0.0));
        c.add_keyframe(1.0, trs(10.0, 0.0, 0.0));
        c.smooth = true;
        // Hermite eases in: at f=0.25 the value is below linear (0.25).
        let quarter = c.sample(0.25);
        assert!(
            quarter.position.x < 2.5,
            "hermite eases in: {}",
            quarter.position.x
        );
    }

    #[test]
    fn rotation_sample_takes_shortest_path() {
        // 350° -> 10° about Z must pass through ~0°, not sweep -340°.
        let mut c = AnimationClip::new("spin");
        c.add_keyframe(
            0.0,
            Transform {
                rotation: Vec3::new(0.0, 0.0, 350.0),
                ..Default::default()
            },
        );
        c.add_keyframe(
            1.0,
            Transform {
                rotation: Vec3::new(0.0, 0.0, 10.0),
                ..Default::default()
            },
        );
        let mid = c.sample(0.5);
        let q = crate::math::Quat::from_euler_deg(mid.rotation);
        assert!(
            q.dot(crate::math::Quat::IDENTITY).abs() > 0.999,
            "mid rotation should be ~0°, got euler {:?}",
            mid.rotation
        );
    }

    #[test]
    fn crossed_events_reports_in_order_including_wrap() {
        let mut c = AnimationClip::new("walk");
        c.add_keyframe(0.0, Transform::default());
        c.add_keyframe(2.0, Transform::default());
        c.add_event(0.5, "step_l");
        c.add_event(1.5, "step_r");
        assert_eq!(c.crossed_events(0.0, 0.4), Vec::<&str>::new());
        assert_eq!(c.crossed_events(0.4, 0.6), vec!["step_l"]);
        assert_eq!(c.crossed_events(0.4, 1.6), vec!["step_l", "step_r"]);
        // Looping from 1.6 back to 0.6 crosses step_l (after wrap), in order.
        assert_eq!(c.crossed_events(1.6, 0.6), vec!["step_l"]);
        assert_eq!(c.crossed_events(1.6, 1.6), Vec::<&str>::new());
        assert_eq!(c.crossed_events(0.4, 2.0), vec!["step_l", "step_r"]);
    }
}

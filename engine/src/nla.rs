//! NLA (Non-Linear Animation) stack.
//!
//! Tracks hold animation clips with a weight and start offset; `evaluate`
//! blends the sampled transforms of all active tracks at a given time. This is
//! the animation-pro layer on top of the basic timeline/clip.

use crate::animation::AnimationClip;
use crate::math::{Quat, Vec3};
use crate::scene::Transform;

/// How a track's sampled pose combines with the rest of the stack.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BlendMode {
    /// Tracks in this mode are weighted-averaged into the base pose.
    #[default]
    Replace,
    /// The track's offset from its clip's rest pose (first keyframe) is
    /// added on top of the Replace base pose.
    Additive,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NlaTrack {
    pub name: String,
    pub clip: AnimationClip,
    pub weight: f32,
    pub start: f32,
    pub blend_mode: BlendMode,
}

impl NlaTrack {
    pub fn new(name: impl Into<String>, clip: AnimationClip) -> Self {
        Self {
            name: name.into(),
            clip,
            weight: 1.0,
            start: 0.0,
            blend_mode: BlendMode::Replace,
        }
    }

    pub fn with_weight(mut self, w: f32) -> Self {
        self.weight = w;
        self
    }
    pub fn with_start(mut self, s: f32) -> Self {
        self.start = s;
        self
    }
    pub fn with_blend_mode(mut self, mode: BlendMode) -> Self {
        self.blend_mode = mode;
        self
    }

    /// Sample the track's clip at `time` (respecting start offset), blended by weight.
    pub fn sample(&self, time: f32) -> Option<(Transform, f32)> {
        let local = time - self.start;
        if local < 0.0 {
            return None;
        }
        let t = self.clip.sample(local);
        Some((t, self.weight))
    }
}

/// A stack of NLA tracks blended together.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NlaStack {
    pub tracks: Vec<NlaTrack>,
}

impl NlaStack {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_track(&mut self, track: NlaTrack) {
        self.tracks.push(track);
    }

    pub fn remove_track(&mut self, index: usize) {
        if index < self.tracks.len() {
            self.tracks.remove(index);
        }
    }

    /// Evaluate all tracks at `time`.
    ///
    /// Replace tracks are weighted-averaged into the base pose (rotation in
    /// quaternion space, sign-aligned so opposing tracks cannot cancel or
    /// spin the long way around). Additive tracks contribute their offset
    /// from their clip's rest pose on top of that base.
    /// Returns None when no track contributes.
    pub fn evaluate(&self, time: f32) -> Option<Transform> {
        let mut pos = Vec3::ZERO;
        let mut rot_sum = Quat::new(0.0, 0.0, 0.0, 0.0);
        let mut rot_ref: Option<Quat> = None;
        let mut scale = Vec3::ZERO;
        let mut total_w = 0.0f32;

        let mut add_pos = Vec3::ZERO;
        let mut add_scale = Vec3::ZERO;
        let mut add_rot = Quat::new(0.0, 0.0, 0.0, 0.0);
        let mut add_ref: Option<Quat> = None;
        let mut add_w = 0.0f32;

        for track in &self.tracks {
            let Some((t, w)) = track.sample(time) else {
                continue;
            };
            match track.blend_mode {
                BlendMode::Replace => {
                    total_w += w;
                    pos += t.position * w;
                    let mut q = Quat::from_euler_deg(t.rotation);
                    let reference = *rot_ref.get_or_insert(q);
                    if q.dot(reference) < 0.0 {
                        q = q.negated();
                    }
                    rot_sum.x += q.x * w;
                    rot_sum.y += q.y * w;
                    rot_sum.z += q.z * w;
                    rot_sum.w += q.w * w;
                    scale += t.scale * w;
                }
                BlendMode::Additive => {
                    add_w += w;
                    let rest = track.clip.sample(0.0);
                    add_pos += (t.position - rest.position) * w;
                    add_scale += (t.scale - rest.scale) * w;
                    let delta = Quat::from_euler_deg(t.rotation)
                        * Quat::from_euler_deg(rest.rotation).inverse();
                    let mut q = delta;
                    let reference = *add_ref.get_or_insert(q);
                    if q.dot(reference) < 0.0 {
                        q = q.negated();
                    }
                    add_rot.x += q.x * w;
                    add_rot.y += q.y * w;
                    add_rot.z += q.z * w;
                    add_rot.w += q.w * w;
                }
            }
        }
        if total_w <= 1e-6 && add_w <= 1e-6 {
            return None;
        }

        let base = if total_w > 1e-6 {
            Transform {
                position: pos / total_w,
                rotation: rot_sum.normalized().to_euler_deg(),
                scale: scale / total_w,
            }
        } else {
            Transform::default()
        };

        let rotation = if add_w > 1e-6 {
            let q_delta = add_rot.normalized();
            (q_delta * Quat::from_euler_deg(base.rotation)).to_euler_deg()
        } else {
            base.rotation
        };
        let scale = base.scale + add_scale;
        Some(Transform {
            position: base.position + add_pos,
            rotation,
            scale: Vec3::new(scale.x.max(1e-4), scale.y.max(1e-4), scale.z.max(1e-4)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::scene::Transform;

    fn clip() -> AnimationClip {
        let mut c = AnimationClip::new("move");
        c.add_keyframe(0.0, Transform::default());
        c.add_keyframe(
            1.0,
            Transform {
                position: Vec3::new(10.0, 0.0, 0.0),
                ..Default::default()
            },
        );
        c
    }

    #[test]
    fn evaluate_blank_stack_is_none() {
        let stack = NlaStack::new();
        assert!(stack.evaluate(0.0).is_none());
    }

    #[test]
    fn evaluate_single_track() {
        let mut stack = NlaStack::new();
        stack.add_track(NlaTrack::new("walk", clip()));
        let t = stack.evaluate(0.5).unwrap();
        // Halfway between 0 and 10 on X.
        assert!((t.position.x - 5.0).abs() < 1e-3);
        assert!((t.position.y - 0.0).abs() < 1e-3);
    }

    #[test]
    fn evaluate_before_start_is_none() {
        let mut stack = NlaStack::new();
        stack.add_track(NlaTrack::new("walk", clip()).with_start(5.0));
        assert!(stack.evaluate(1.0).is_none());
    }

    #[test]
    fn weight_zero_contributes_nothing() {
        let mut stack = NlaStack::new();
        stack.add_track(NlaTrack::new("walk", clip()).with_weight(0.0));
        assert!(stack.evaluate(0.5).is_none());
    }

    #[test]
    fn remove_track_empties() {
        let mut stack = NlaStack::new();
        stack.add_track(NlaTrack::new("walk", clip()));
        stack.remove_track(0);
        assert!(stack.tracks.is_empty());
        assert!(stack.evaluate(0.5).is_none());
    }

    fn rot_clip(name: &str, z_deg: f32) -> AnimationClip {
        let mut c = AnimationClip::new(name);
        c.add_keyframe(
            0.0,
            Transform {
                rotation: Vec3::new(0.0, 0.0, z_deg),
                ..Default::default()
            },
        );
        c.add_keyframe(1.0, c.keyframes[0].transform);
        c
    }

    #[test]
    fn rotation_blend_takes_shortest_path_in_quaternion_space() {
        // Two tracks at 350° and 10° about Z must blend to ~0°, whereas a
        // naive Euler average would produce 180°.
        let mut stack = NlaStack::new();
        stack.add_track(NlaTrack::new("a", rot_clip("a", 350.0)));
        stack.add_track(NlaTrack::new("b", rot_clip("b", 10.0)));
        let t = stack.evaluate(0.5).unwrap();
        let q = crate::math::Quat::from_euler_deg(t.rotation);
        let straight = q.dot(crate::math::Quat::IDENTITY).abs();
        assert!(
            straight > 0.999,
            "blended rotation should be ~0°, got euler {:?}",
            t.rotation
        );
    }

    #[test]
    fn additive_track_offsets_the_replace_base() {
        // Replace base at t=0.5 sits at x=5; the same clip as an additive
        // track adds its rest-relative delta (+5) on top -> x=10.
        let mut stack = NlaStack::new();
        stack.add_track(NlaTrack::new("base", clip()));
        stack.add_track(NlaTrack::new("add", clip()).with_blend_mode(BlendMode::Additive));
        let t = stack.evaluate(0.5).unwrap();
        assert!((t.position.x - 10.0).abs() < 1e-3, "got {}", t.position.x);

        // Additive-only stack: base pose is the identity transform.
        let mut only = NlaStack::new();
        only.add_track(NlaTrack::new("add", clip()).with_blend_mode(BlendMode::Additive));
        let t = only.evaluate(0.5).unwrap();
        assert!((t.position.x - 5.0).abs() < 1e-3, "got {}", t.position.x);
    }

    #[test]
    fn additive_rotation_delta_applies_over_base() {
        // Additive clip rotates 0° -> 90° about Z; at t=0.5 the delta from
        // rest is 45°, applied over an identity replace base.
        let mut spin = AnimationClip::new("spin");
        spin.add_keyframe(
            0.0,
            Transform {
                rotation: Vec3::ZERO,
                ..Default::default()
            },
        );
        spin.add_keyframe(
            1.0,
            Transform {
                rotation: Vec3::new(0.0, 0.0, 90.0),
                ..Default::default()
            },
        );
        let mut stack = NlaStack::new();
        stack.add_track(NlaTrack::new("add", spin).with_blend_mode(BlendMode::Additive));
        let t = stack.evaluate(0.5).unwrap();
        assert!(
            (t.rotation.z - 45.0).abs() < 0.5,
            "got euler {:?}",
            t.rotation
        );
    }
}

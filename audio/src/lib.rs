//! `nex-audio` — the runtime mixer for Nex Studio games.
//!
//! [`Clip`]s are decoded WAVs (PCM8/16 or float32, mono/stereo) or synth
//! tones. A [`Mixer`] plays registered clips as voices with per-voice
//! volume, optional spatial attenuation/panning against a listener, looping
//! and a master bus (volume + mute) with soft clipping. Rendering is plain
//! interleaved `f32` — [`output::open_output`] feeds it from a cpal output
//! stream when a device exists and silently does nothing when it does not,
//! so headless CI and the editor never fail over audio.

pub mod output;

pub use output::{OutputStream, open_output};

use nex_engine::math::Vec3;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

/// Mixer shared between the game thread and the audio callback.
pub type SharedMixer = Arc<Mutex<Mixer>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ClipId(u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct VoiceId(u32);

/// A decoded (or synthesized) audio clip, interleaved by channel.
#[derive(Clone, Debug)]
pub struct Clip {
    samples: Vec<f32>,
    channels: u16,
    sample_rate: u32,
}

impl Clip {
    pub fn new(samples: Vec<f32>, channels: u16, sample_rate: u32) -> Self {
        let channels = channels.clamp(1, 2);
        let usable = samples.len() - (samples.len() % channels as usize);
        Self {
            samples: samples[..usable].to_vec(),
            channels,
            sample_rate: sample_rate.max(1),
        }
    }

    pub fn channels(&self) -> u16 {
        self.channels
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Frames per channel.
    pub fn frames(&self) -> usize {
        self.samples.len() / self.channels.max(1) as usize
    }

    pub fn duration_secs(&self) -> f32 {
        self.frames() as f32 / self.sample_rate as f32
    }

    pub fn load_wav(path: &Path) -> Result<Self, String> {
        let bytes =
            std::fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        Self::from_wav_bytes(&bytes).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Parse a RIFF/WAVE buffer (PCM8/PCM16/float32, mono or stereo).
    pub fn from_wav_bytes(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
            return Err("not a WAV file".to_string());
        }
        let mut format: Option<(u16, u16, u32, u16)> = None; // (kind, channels, rate, bits)
        let mut data: Option<&[u8]> = None;
        let mut offset = 12usize;
        while offset + 8 <= bytes.len() {
            let id = &bytes[offset..offset + 4];
            let size =
                u32::from_le_bytes(bytes[offset + 4..offset + 8].try_into().unwrap()) as usize;
            let start = offset + 8;
            let end = (start + size).min(bytes.len());
            match id {
                b"fmt " if end - start >= 16 => {
                    let raw = &bytes[start..end];
                    format = Some((
                        u16::from_le_bytes(raw[0..2].try_into().unwrap()),
                        u16::from_le_bytes(raw[2..4].try_into().unwrap()),
                        u32::from_le_bytes(raw[4..8].try_into().unwrap()),
                        u16::from_le_bytes(raw[14..16].try_into().unwrap()),
                    ));
                }
                b"data" => data = Some(&bytes[start..end]),
                _ => {}
            }
            offset = start + size + (size % 2);
        }
        let (kind, channels, sample_rate, bits) = format.ok_or("WAV missing fmt chunk")?;
        let data = data.ok_or("WAV missing data chunk")?;
        let channels = channels.clamp(1, 2);
        let mut samples = Vec::new();
        match (kind, bits) {
            (1, 16) => {
                for pair in data.as_chunks::<2>().0 {
                    samples.push(i16::from_le_bytes(*pair) as f32 / 32768.0);
                }
            }
            (1, 8) => {
                for &b in data {
                    samples.push((b as f32 - 128.0) / 128.0);
                }
            }
            (3, 32) => {
                for quad in data.as_chunks::<4>().0 {
                    samples.push(f32::from_le_bytes(*quad));
                }
            }
            _ => return Err(format!("unsupported WAV format {kind} with {bits} bits")),
        }
        Ok(Self::new(samples, channels, sample_rate))
    }

    fn sample_at(&self, pos: f64, looping: bool) -> [f32; 2] {
        let frames = self.frames();
        if frames == 0 {
            return [0.0, 0.0];
        }
        let i0 = (pos.floor() as usize).min(frames - 1);
        let frac = (pos - i0 as f64) as f32;
        let i1 = if i0 + 1 >= frames {
            if looping { 0 } else { i0 }
        } else {
            i0 + 1
        };
        let ch = self.channels as usize;
        let at = |i: usize, c: usize| self.samples[i * ch + c.min(ch - 1)];
        let mix = |c: usize| at(i0, c) * (1.0 - frac) + at(i1, c) * frac;
        if ch == 1 {
            let m = mix(0);
            [m, m]
        } else {
            [mix(0), mix(1)]
        }
    }
}

/// A decaying sine tone, handy for UI/game sound effects without assets.
pub fn synth_tone(freq: f32, duration_ms: u32, sample_rate: u32, volume: f32) -> Clip {
    let frames = (sample_rate as usize * duration_ms as usize) / 1000;
    let mut samples = Vec::with_capacity(frames);
    for i in 0..frames {
        let t = i as f32 / sample_rate as f32;
        let total = frames.max(1) as f32 / sample_rate as f32;
        let attack = (t / 0.005).min(1.0);
        let decay = (-3.0 * t / total.max(0.001)).exp();
        let phase = 2.0 * std::f32::consts::PI * freq * t;
        samples.push(volume * attack * decay * (phase.sin() + 0.3 * (2.0 * phase).sin()) * 0.8);
    }
    Clip::new(samples, 1, sample_rate)
}

/// A short melody of `(frequency Hz, duration ms)` notes, one tone each.
pub fn synth_melody(notes: &[(f32, u32)], sample_rate: u32, volume: f32) -> Clip {
    let mut all = Vec::new();
    for &(freq, ms) in notes {
        all.extend(synth_tone(freq, ms, sample_rate, volume).samples);
    }
    Clip::new(all, 1, sample_rate)
}

/// Seamlessly-looping engine hum: additive harmonics over an integer
/// number of fundamental cycles, so the clip wraps without clicks. Pair
/// with [`PlayOptions::pitch`] / [`Mixer::set_voice_pitch`] driven by
/// [`engine_pitch`].
pub fn synth_engine_loop(base_freq: f32, seconds: f32, sample_rate: u32, volume: f32) -> Clip {
    let frames = ((sample_rate as f32 * seconds).round() as usize).max(1);
    let cycles = (base_freq * seconds).round().max(1.0);
    let mut samples = Vec::with_capacity(frames);
    for i in 0..frames {
        let phase = std::f32::consts::TAU * cycles * i as f32 / frames as f32;
        let mut v = 0.0f32;
        for k in 1..=4u32 {
            v += (phase * k as f32).sin() / k as f32;
        }
        samples.push(volume * v * 0.7);
    }
    Clip::new(samples, 1, sample_rate)
}

/// Playback-rate multiplier for a vehicle engine voice from normalized
/// speed (0 = idle rumble 0.6×, 1 = full throttle 2.3×).
pub fn engine_pitch(speed_norm: f32) -> f32 {
    0.6 + 1.7 * speed_norm.clamp(0.0, 1.0)
}

/// How a voice is played.
#[derive(Clone, Copy, Debug)]
pub struct PlayOptions {
    pub volume: f32,
    /// World position for spatial attenuation/panning; `None` = non-spatial.
    pub position: Option<Vec3>,
    /// Distance at which spatial voices reach silence.
    pub max_distance: f32,
    pub looping: bool,
    /// Playback rate multiplier (pitch + speed): 1.0 natural, 2.0 octave
    /// up at double speed. Clamped to 0.25..4.0.
    pub pitch: f32,
}

impl Default for PlayOptions {
    fn default() -> Self {
        Self {
            volume: 1.0,
            position: None,
            max_distance: 30.0,
            looping: false,
            pitch: 1.0,
        }
    }
}

struct Voice {
    id: VoiceId,
    clip: Arc<Clip>,
    pos: f64,
    volume: f32,
    position: Option<Vec3>,
    max_distance: f32,
    looping: bool,
    pitch: f32,
    playing: bool,
}

/// Stereo sample mixer. Feed it via [`Mixer::render_into`] from any source
/// (cpal callback, tests, offline bounce).
pub struct Mixer {
    output_rate: u32,
    master_volume: f32,
    muted: bool,
    listener_pos: Vec3,
    listener_forward: Vec3,
    clips: HashMap<u32, Arc<Clip>>,
    voices: Vec<Voice>,
    next_clip: u32,
    next_voice: u32,
}

impl Mixer {
    pub fn new(output_rate: u32) -> Self {
        Self {
            output_rate: output_rate.max(1),
            master_volume: 0.8,
            muted: false,
            listener_pos: Vec3::ZERO,
            listener_forward: Vec3::new(0.0, 0.0, -1.0),
            clips: HashMap::new(),
            voices: Vec::new(),
            next_clip: 1,
            next_voice: 1,
        }
    }

    pub fn shared(output_rate: u32) -> SharedMixer {
        Arc::new(Mutex::new(Self::new(output_rate)))
    }

    pub fn set_output_rate(&mut self, rate: u32) {
        self.output_rate = rate.max(1);
    }

    pub fn master_volume(&self) -> f32 {
        self.master_volume
    }

    pub fn set_master_volume(&mut self, volume: f32) {
        self.master_volume = volume.clamp(0.0, 1.0);
    }

    pub fn muted(&self) -> bool {
        self.muted
    }

    pub fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
    }

    pub fn set_listener(&mut self, position: Vec3, forward: Vec3) {
        self.listener_pos = position;
        self.listener_forward = forward;
    }

    pub fn voice_count(&self) -> usize {
        self.voices.iter().filter(|v| v.playing).count()
    }

    pub fn register_clip(&mut self, clip: Clip) -> ClipId {
        let id = ClipId(self.next_clip);
        self.next_clip += 1;
        self.clips.insert(id.0, Arc::new(clip));
        id
    }

    pub fn register_wav(&mut self, path: &Path) -> Result<ClipId, String> {
        Ok(self.register_clip(Clip::load_wav(path)?))
    }

    pub fn play(&mut self, clip: ClipId, opts: PlayOptions) -> Option<VoiceId> {
        let clip = self.clips.get(&clip.0)?.clone();
        let id = VoiceId(self.next_voice);
        self.next_voice += 1;
        self.voices.push(Voice {
            id,
            clip,
            pos: 0.0,
            volume: opts.volume.clamp(0.0, 1.0),
            position: opts.position,
            max_distance: opts.max_distance.max(0.1),
            looping: opts.looping,
            pitch: opts.pitch.clamp(0.25, 4.0),
            playing: true,
        });
        Some(id)
    }

    /// Change a playing voice's playback rate (0.25..4.0); false if unknown.
    pub fn set_voice_pitch(&mut self, id: VoiceId, pitch: f32) -> bool {
        let Some(voice) = self.voices.iter_mut().find(|v| v.id == id) else {
            return false;
        };
        voice.pitch = pitch.clamp(0.25, 4.0);
        true
    }

    pub fn voice_pitch(&self, id: VoiceId) -> Option<f32> {
        self.voices.iter().find(|v| v.id == id).map(|v| v.pitch)
    }

    pub fn stop(&mut self, id: VoiceId) {
        self.voices.retain(|v| v.id != id);
    }

    pub fn stop_all(&mut self) {
        self.voices.clear();
    }

    fn spatial_gains(&self, voice: &Voice) -> (f32, f32) {
        let Some(pos) = voice.position else {
            return (1.0, 1.0);
        };
        let rel = pos - self.listener_pos;
        let dist = rel.length();
        if dist >= voice.max_distance {
            return (0.0, 0.0);
        }
        let attn = (1.0 - dist / voice.max_distance).powf(1.5);
        let right = self.listener_forward.cross(Vec3::new(0.0, 1.0, 0.0));
        let pan = if right.length() > 1e-4 && dist > 1e-4 {
            right.normalize().dot(rel.normalize()).clamp(-1.0, 1.0)
        } else {
            0.0
        };
        let angle = (pan + 1.0) * std::f32::consts::FRAC_PI_4;
        (attn * angle.cos(), attn * angle.sin())
    }

    /// Render `frames` stereo frames into `out` (interleaved; any channel
    /// count >= 1 is supported, extra channels get the mono sum).
    pub fn render_into_channels(&mut self, out: &mut [f32], channels: usize) {
        let channels = channels.max(1);
        let frames = out.len() / channels;
        let master = if self.muted { 0.0 } else { self.master_volume };
        let gains: Vec<(f32, f32)> = self.voices.iter().map(|v| self.spatial_gains(v)).collect();
        for f in 0..frames {
            let mut acc = [0.0f32, 0.0f32];
            for vi in 0..self.voices.len() {
                let voice = &mut self.voices[vi];
                if !voice.playing || voice.clip.frames() == 0 {
                    continue;
                }
                let (gl, gr) = gains[vi];
                if gl == 0.0 && gr == 0.0 {
                    continue;
                }
                let s = voice.clip.sample_at(voice.pos, voice.looping);
                acc[0] += s[0] * gl * voice.volume;
                acc[1] += s[1] * gr * voice.volume;
                let step =
                    voice.clip.sample_rate as f64 / self.output_rate as f64 * voice.pitch as f64;
                voice.pos += step;
                let len = voice.clip.frames() as f64;
                if voice.pos >= len {
                    if voice.looping {
                        voice.pos -= len;
                    } else {
                        voice.playing = false;
                    }
                }
            }
            let l = (acc[0] * master).tanh();
            let r = (acc[1] * master).tanh();
            for c in 0..channels {
                out[f * channels + c] = match c {
                    0 => l,
                    1 => r,
                    _ => (l + r) * 0.5,
                };
            }
        }
        self.voices.retain(|v| v.playing);
    }

    /// Render `frames` stereo frames (convenience over `render_into_channels`).
    pub fn render_into(&mut self, out: &mut [f32]) {
        self.render_into_channels(out, 2);
    }

    pub fn render(&mut self, frames: usize) -> Vec<f32> {
        let mut out = vec![0.0; frames * 2];
        self.render_into(&mut out);
        out
    }
}

impl Default for Mixer {
    fn default() -> Self {
        Self::new(48_000)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone_mixer() -> (Mixer, ClipId) {
        let mut m = Mixer::new(48_000);
        m.set_master_volume(1.0);
        let id = m.register_clip(synth_tone(440.0, 100, 48_000, 0.8));
        (m, id)
    }

    fn rms(samples: &[f32]) -> f32 {
        (samples.iter().map(|s| s * s).sum::<f32>() / samples.len().max(1) as f32).sqrt()
    }

    fn wav16_mono(samples: &[i16], rate: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        let data_len = (samples.len() * 2) as u32;
        bytes.extend(b"RIFF");
        bytes.extend((36 + data_len).to_le_bytes());
        bytes.extend(b"WAVEfmt ");
        bytes.extend(16u32.to_le_bytes());
        bytes.extend(1u16.to_le_bytes()); // PCM
        bytes.extend(1u16.to_le_bytes()); // mono
        bytes.extend(rate.to_le_bytes());
        bytes.extend((rate * 2).to_le_bytes());
        bytes.extend(2u16.to_le_bytes());
        bytes.extend(16u16.to_le_bytes());
        bytes.extend(b"data");
        bytes.extend(data_len.to_le_bytes());
        for s in samples {
            bytes.extend(s.to_le_bytes());
        }
        bytes
    }

    #[test]
    fn wav_loader_decodes_pcm16() {
        let bytes = wav16_mono(&[0, 16384, -16384, 32767], 44_100);
        let clip = Clip::from_wav_bytes(&bytes).unwrap();
        assert_eq!(clip.channels(), 1);
        assert_eq!(clip.sample_rate(), 44_100);
        assert_eq!(clip.frames(), 4);
        assert!((clip.samples[1] - 0.5).abs() < 0.001);
        assert!(Clip::from_wav_bytes(b"nope").is_err());
    }

    #[test]
    fn mixer_renders_tone_then_silence_after_stop() {
        let (mut m, id) = tone_mixer();
        let voice = m.play(id, PlayOptions::default()).unwrap();
        let out = m.render(480);
        assert!(rms(&out) > 0.05, "tone should be audible");
        m.stop(voice);
        assert_eq!(m.voice_count(), 0);
        assert!(rms(&m.render(480)) < 1e-6);
    }

    #[test]
    fn non_looping_voice_ends_and_loops_wrap() {
        let (mut m, id) = tone_mixer();
        m.play(id, PlayOptions::default()).unwrap();
        let _ = m.render(48_000); // 1s > 100ms clip
        assert_eq!(m.voice_count(), 0);

        let (mut m, id) = tone_mixer();
        m.play(
            id,
            PlayOptions {
                looping: true,
                ..Default::default()
            },
        )
        .unwrap();
        let _ = m.render(48_000);
        assert_eq!(m.voice_count(), 1, "looping voice survives past its end");
        assert!(rms(&m.render(480)) > 0.01);
    }

    #[test]
    fn spatial_attenuation_and_master_controls() {
        let render_at = |dist: f32| {
            let (mut m, id) = tone_mixer();
            m.set_listener(Vec3::ZERO, Vec3::new(0.0, 0.0, -1.0));
            m.play(
                id,
                PlayOptions {
                    position: Some(Vec3::new(0.0, 0.0, -dist)),
                    max_distance: 30.0,
                    ..Default::default()
                },
            )
            .unwrap();
            rms(&m.render(480))
        };
        let near = render_at(1.0);
        let far = render_at(25.0);
        assert!(near > far * 1.8, "near {near} should beat far {far}");

        let (mut m, id) = tone_mixer();
        m.set_master_volume(0.5);
        m.play(id, PlayOptions::default()).unwrap();
        let half = rms(&m.render(480));
        m.set_muted(true);
        assert!(rms(&m.render(480)) < 1e-6);
        assert!(half > 0.02);
    }

    #[test]
    fn many_loud_voices_stay_bounded() {
        let (mut m, id) = tone_mixer();
        for _ in 0..8 {
            m.play(id, PlayOptions::default()).unwrap();
        }
        let out = m.render(480);
        assert!(out.iter().all(|s| s.abs() <= 1.0));
        assert!(rms(&out) > 0.1);
    }

    #[test]
    fn pitch_changes_playback_speed_and_is_clamped() {
        // 100ms clip at pitch 2 finishes in ~50ms of output; pitch ignored = 100ms.
        let (mut m, id) = tone_mixer();
        m.play(
            id,
            PlayOptions {
                pitch: 2.0,
                ..Default::default()
            },
        )
        .unwrap();
        let _ = m.render(2_400);
        assert_eq!(m.voice_count(), 0, "double pitch ends in half the frames");

        let (mut m, id) = tone_mixer();
        let v = m.play(id, PlayOptions::default()).unwrap();
        assert_eq!(m.voice_pitch(v), Some(1.0));
        assert!(m.set_voice_pitch(v, 0.5));
        assert_eq!(m.voice_pitch(v), Some(0.5));
        assert!(m.set_voice_pitch(v, 99.0));
        assert_eq!(m.voice_pitch(v), Some(4.0), "clamped to 4x");
        assert!(!m.set_voice_pitch(VoiceId(999), 1.0));
        // At clamped 4x pitch, 600 output samples (12.5ms) consume 50ms of
        // the 100ms clip: still playing. Another 2400 samples finish it.
        let _ = m.render(600);
        assert_eq!(
            m.voice_count(),
            1,
            "clamped 4x pitch still playing at 12.5ms mark"
        );
        let _ = m.render(2_400);
        assert_eq!(
            m.voice_count(),
            0,
            "clamped 4x pitch finishes the 100ms clip"
        );
    }

    #[test]
    fn engine_loop_is_seamless_and_pitch_maps_speed() {
        let clip = synth_engine_loop(55.0, 0.5, 48_000, 0.8);
        assert_eq!(clip.frames(), 24_000);
        // Integer cycles: one frame past the end wraps to the start value.
        let first = clip.samples[0];
        let period = (55.0f32 * 0.5).round() as usize; // 28 cycles (rounded)
        let _ = period;
        let last_steps = clip.samples[clip.samples.len() - 2..]
            .iter()
            .map(|s| (s - first).abs())
            .sum::<f32>();
        assert!(
            last_steps < 0.05,
            "loop boundary continuity, got {last_steps}"
        );

        assert!((engine_pitch(0.0) - 0.6).abs() < 1e-6);
        assert!((engine_pitch(1.0) - 2.3).abs() < 1e-6);
        assert!((engine_pitch(5.0) - 2.3).abs() < 1e-6, "clamped");
        assert!((engine_pitch(-1.0) - 0.6).abs() < 1e-6, "clamped");
    }

    #[test]
    fn melody_and_resampling_lengths() {
        let clip = synth_melody(&[(440.0, 100), (880.0, 200)], 48_000, 0.5);
        assert_eq!(clip.frames(), 48_000 * 3 / 10);

        // A 24 kHz clip rendered at 48 kHz lasts twice as many output frames.
        let mut m = Mixer::new(48_000);
        m.set_master_volume(1.0);
        let id = m.register_clip(synth_tone(440.0, 100, 24_000, 0.8));
        m.play(id, PlayOptions::default()).unwrap();
        let _ = m.render(4_800); // exactly the 100 ms at 48 kHz
        assert_eq!(m.voice_count(), 0);
    }
}

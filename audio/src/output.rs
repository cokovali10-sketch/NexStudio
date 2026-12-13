//! cpal output stream glue. Opening output is best-effort: headless
//! machines (CI, servers) simply get `None` and stay silent.

use crate::SharedMixer;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

/// The live output stream; keep it alive or audio stops.
pub type OutputStream = cpal::Stream;

/// Open the default output device feeding from `engine` (stereo-mixed into
/// however many channels the device has). Returns `None` when no usable
/// device exists. The mixer's output rate is set from the device config.
pub fn open_output(engine: &SharedMixer) -> Option<OutputStream> {
    let host = cpal::default_host();
    let device = host.default_output_device()?;
    let supported = device
        .supported_output_configs()
        .ok()?
        .find(|c| c.sample_format() == cpal::SampleFormat::F32)?;
    let config = supported.with_max_sample_rate().config();
    let channels = config.channels as usize;
    {
        let mut mixer = engine.lock().ok()?;
        mixer.set_output_rate(config.sample_rate.0);
    }
    let engine_cb = engine.clone();
    let stream = device
        .build_output_stream(
            &config,
            move |data: &mut [f32], _| match engine_cb.lock() {
                Ok(mut mixer) => mixer.render_into_channels(data, channels),
                Err(_) => data.fill(0.0),
            },
            |e| eprintln!("nex-audio: output error: {e}"),
            None,
        )
        .ok()?;
    stream.play().ok()?;
    Some(stream)
}

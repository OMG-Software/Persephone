// PERSEPHONE PATCH (ADR-0062): the microphone gain and a report of the audio
// processing module. Not part of upstream libwebrtc.

use webrtc_sys::peer_connection_factory::ffi as sys_pcf;

/// The highest microphone gain, in percent (ADR-0062).
pub const MAX_CAPTURE_GAIN_PERCENT: u16 = 400;

/// Sets the microphone gain, in percent, for the audio processing module of
/// every peer connection factory, now and later: a linear gain on the
/// captured sound before any processing. 100 is no change. A gain over
/// [`MAX_CAPTURE_GAIN_PERCENT`] changes nothing and returns `false`. It is
/// also `false` when a live factory has no audio processing module to take
/// the gain; the gain is still kept for later factories.
pub fn set_capture_gain_percent(percent: u16) -> bool {
    if percent > MAX_CAPTURE_GAIN_PERCENT {
        return false;
    }
    sys_pcf::set_capture_gain_percent(percent)
}

/// PERSEPHONE PATCH (ADR-0062 amendment of 2026-12-05): turns the adaptive
/// digital gain controller (AGC2) on or off for the audio processing module
/// of every peer connection factory, now and later. It does the work of the
/// automatic level: WebRTC's own automatic gain control (AGC1) adds at most
/// 12 dB here, because the system microphone volume it asks for the rest is
/// never applied, and its digital stage is off in every factory. Off at the
/// start. `false` when a live factory has no audio processing module to take
/// it; the choice is still kept for later factories.
pub fn set_adaptive_level(on: bool) -> bool {
    sys_pcf::set_capture_adaptive_level(on)
}

/// One processing component as WebRTC reports it: what was asked and what
/// runs. `None` is unknown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Component {
    pub requested: Option<bool>,
    pub active: Option<bool>,
}

/// What the audio processing module of the oldest live peer connection
/// factory does now. In the call worker that is LiveKit's one runtime
/// factory, which every room shares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaptureProcessing {
    /// The microphone gain in percent that the module applies. 100 when the
    /// adjustment is off; `None` when the factory has no audio processing
    /// module of its own (its build failed), so no gain reaches the sound.
    pub gain_percent: Option<u32>,
    pub echo_cancellation: Component,
    pub noise_suppression: Component,
    pub auto_gain_control: Component,
    /// Whether the adaptive digital gain controller (AGC2) runs, and whether
    /// AGC1 compresses digitally; `None` when the factory has no audio
    /// processing module of its own.
    pub adaptive_level: Option<bool>,
    pub agc1_digital: Option<bool>,
    /// The audio device module: playout prepared, playout running and capture
    /// running.
    pub playout_initialized: bool,
    pub playing: bool,
    pub recording: bool,
}

fn tri(value: i8) -> Option<bool> {
    match value {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

/// The state of the oldest live factory, or `None` only when there is none.
/// A factory with no audio processing module of its own still reports, with
/// no gain. It reads the factory's worker thread and waits for it: call it
/// off an async runtime.
pub fn capture_processing() -> Option<CaptureProcessing> {
    let state = sys_pcf::capture_processing_state();
    state.found.then(|| CaptureProcessing {
        gain_percent: state.module.then_some(state.gain_percent),
        echo_cancellation: Component {
            requested: tri(state.echo_requested),
            active: tri(state.echo_active),
        },
        noise_suppression: Component {
            requested: tri(state.noise_requested),
            active: tri(state.noise_active),
        },
        auto_gain_control: Component {
            requested: tri(state.agc_requested),
            active: tri(state.agc_active),
        },
        adaptive_level: state.module.then_some(state.adaptive_level),
        agc1_digital: state.module.then_some(state.agc1_digital),
        playout_initialized: state.playout_initialized,
        playing: state.playing,
        recording: state.recording,
    })
}

// PERSEPHONE PATCH (ADR-0074): strong noise suppression with RNNoise, which
// each factory's audio processing module runs after its own processing.

/// What the RNNoise denoisers do now: the switch, the live denoisers (one for
/// each factory with its own audio processing module), the format the newest
/// initialization gave, and the channel frames denoised and passed through.
pub use webrtc_sys::denoise::State as NoiseSuppression;

/// The denoiser itself, for the lifecycle workload in the call worker only:
/// the crates that hold it are patch sources, whose own tests do not run.
#[doc(hidden)]
pub use webrtc_sys::denoise::{
    new_capture_denoiser, CaptureDenoiser, FRAME_SAMPLES, MAX_CHANNELS, SAMPLE_RATE_HZ,
};

/// Turns strong noise suppression on or off for every factory, now and
/// later; it takes effect at the next 10 ms frame. When it is off, only
/// WebRTC's own noise suppression runs. On at the start.
pub fn set_strong_noise_suppression(strong: bool) {
    webrtc_sys::denoise::set_strong(strong);
}

/// What the RNNoise denoisers do now. It reads atomics only: it does not
/// wait for any thread.
pub fn noise_suppression() -> NoiseSuppression {
    webrtc_sys::denoise::state()
}

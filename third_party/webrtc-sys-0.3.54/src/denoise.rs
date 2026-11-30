// PERSEPHONE PATCH (ADR-0074): RNNoise noise suppression for the microphone.
// Not part of upstream webrtc-sys.
//
// Each peer connection factory's audio processing module (APM) owns one
// `CaptureDenoiser`, through the C++ `RnnoiseCapturePostProcessor` in
// `peer_connection_factory.cpp`. The APM calls it on its capture thread after
// its own processing (echo cancellation, noise suppression and automatic gain
// control), once for each 10 ms frame. The denoiser runs only for 48 kHz
// frames of 480 samples, which is the frame RNNoise takes, and for at most
// `MAX_CHANNELS` channels. Any other format passes through unchanged, and the
// counters say so.
//
// Strong noise suppression is one process-wide switch. When it is off, the
// frames pass through unchanged; when it comes on again, the denoiser starts
// from a fresh state, so no sound from before the gap is mixed in.
//
// Nothing here may panic: a panic in a function that C++ calls aborts the
// process. Every slice is checked before it is used.
//
// This crate is a patch source, not a workspace member, so its own tests do
// not run. The checks are in `crates/call-worker/src/native_volume_tests.rs`,
// through `libwebrtc::native::capture_processing`.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use nnnoiseless::DenoiseState;

/// The sample rate that RNNoise takes.
pub const SAMPLE_RATE_HZ: i32 = 48_000;
/// The samples in one 10 ms frame at 48 kHz.
pub const FRAME_SAMPLES: usize = DenoiseState::FRAME_SIZE;
/// The most channels that are denoised. The APM processes one channel unless
/// multichannel capture is turned on, which the call worker does not do.
pub const MAX_CHANNELS: usize = 2;

static STRONG: AtomicBool = AtomicBool::new(true);
static LIVE: AtomicUsize = AtomicUsize::new(0);
static RATE_HZ: AtomicU32 = AtomicU32::new(0);
static CHANNELS: AtomicU32 = AtomicU32::new(0);
static DENOISED: AtomicU64 = AtomicU64::new(0);
static PASSED: AtomicU64 = AtomicU64::new(0);

/// Turns strong noise suppression on or off for every audio processing
/// module, now and later. It takes effect at the next 10 ms frame.
pub fn set_strong(strong: bool) {
    STRONG.store(strong, Ordering::Relaxed);
}

/// What the denoisers do now, for diagnostics and tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State {
    /// The switch: strong noise suppression asked for.
    pub strong: bool,
    /// The live denoisers: one for each live audio processing module.
    pub denoisers: usize,
    /// The sample rate and channel count that the newest
    /// initialization gave, or 0 before any.
    pub sample_rate_hz: u32,
    pub channels: u32,
    /// The channel frames that RNNoise processed since the process started.
    pub frames_denoised: u64,
    /// The channel frames that passed through unchanged while the switch was
    /// on, because their format was not one RNNoise takes.
    pub frames_passed: u64,
}

pub fn state() -> State {
    State {
        strong: STRONG.load(Ordering::Relaxed),
        denoisers: LIVE.load(Ordering::Relaxed),
        sample_rate_hz: RATE_HZ.load(Ordering::Relaxed),
        channels: CHANNELS.load(Ordering::Relaxed),
        frames_denoised: DENOISED.load(Ordering::Relaxed),
        frames_passed: PASSED.load(Ordering::Relaxed),
    }
}

/// The RNNoise state of one audio processing module, made by
/// `new_capture_denoiser` for the C++ post-processor.
pub struct CaptureDenoiser {
    /// One RNNoise state for each channel; empty when the format is not one
    /// RNNoise takes.
    channels: Vec<Box<DenoiseState<'static>>>,
    /// The switch as the last frame saw it.
    on: bool,
    /// The input of one frame: RNNoise reads its input and writes its output
    /// to different slices.
    input: [f32; FRAME_SAMPLES],
}

pub fn new_capture_denoiser() -> Box<CaptureDenoiser> {
    LIVE.fetch_add(1, Ordering::Relaxed);
    Box::new(CaptureDenoiser { channels: Vec::new(), on: false, input: [0.0; FRAME_SAMPLES] })
}

impl Drop for CaptureDenoiser {
    fn drop(&mut self) {
        LIVE.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Whether RNNoise takes this format.
fn supported(sample_rate_hz: i32, num_channels: i32) -> bool {
    sample_rate_hz == SAMPLE_RATE_HZ
        && usize::try_from(num_channels).is_ok_and(|n| (1..=MAX_CHANNELS).contains(&n))
}

fn fresh(count: usize) -> Vec<Box<DenoiseState<'static>>> {
    (0..count).map(|_| DenoiseState::new()).collect()
}

impl CaptureDenoiser {
    /// The APM (re)initializes its post-processor for a new format. A format
    /// that RNNoise does not take leaves no state, so its frames pass
    /// through.
    pub fn initialize(&mut self, sample_rate_hz: i32, num_channels: i32) {
        RATE_HZ.store(u32::try_from(sample_rate_hz).unwrap_or(0), Ordering::Relaxed);
        CHANNELS.store(u32::try_from(num_channels).unwrap_or(0), Ordering::Relaxed);
        self.channels = if supported(sample_rate_hz, num_channels) {
            // Checked above: 1 to MAX_CHANNELS.
            fresh(usize::try_from(num_channels).unwrap_or(0))
        } else {
            Vec::new()
        };
        self.on = false;
    }

    /// Called once before the channels of each frame. True when the
    /// channels are to be denoised. When the switch comes on, each channel
    /// starts from a fresh state.
    pub fn begin_frame(&mut self) -> bool {
        let strong = STRONG.load(Ordering::Relaxed);
        if strong && !self.on && !self.channels.is_empty() {
            self.channels = fresh(self.channels.len());
        }
        self.on = strong;
        strong
    }

    /// Denoises one channel of a frame in place, in WebRTC's float range
    /// (-32768 to 32767), which RNNoise takes. A channel or a length that
    /// does not match the format passes through unchanged.
    pub fn process_channel(&mut self, channel: usize, samples: &mut [f32]) {
        let Some(state) = self.channels.get_mut(channel) else {
            PASSED.fetch_add(1, Ordering::Relaxed);
            return;
        };
        if samples.len() != FRAME_SAMPLES {
            PASSED.fetch_add(1, Ordering::Relaxed);
            return;
        }
        self.input.copy_from_slice(samples);
        state.process_frame(samples, &self.input);
        DENOISED.fetch_add(1, Ordering::Relaxed);
    }
}

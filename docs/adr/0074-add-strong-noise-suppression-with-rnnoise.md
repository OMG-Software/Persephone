# Add strong noise suppression with RNNoise

* Status: proposed
* Deciders: project owner
* Date: 2026-11-30

Technical Story: on 30 November 2026 the owner asked for noise cancellation on
the microphone: "background noise should be eliminated". Asked how, the owner
chose RNNoise: "a 'Noise suppression: Standard / Strong' setting, with Strong
on by default. Needs a new vendored webrtc-sys patch and an ADR."

## Context and Problem Statement

The call worker sends the microphone through the voice engine's audio
processing module (APM) of the pinned libwebrtc (ADR-0043, ADR-0062). Its
noise suppression is on (`create_device_audio_track` asks for it). It is a
statistical suppressor: it lowers steady noise such as hiss well, and
changing noise such as typing, traffic, voices in the room or a fan that
changes speed much less. The user has no control over it.

How can a call remove more background noise, keep the microphone's sound in
the contained call worker, and add no new process, network access or
download at run time?

Facts from the source on 30 November 2026:

* The pinned libwebrtc (`a545de4`) has
  `BuiltinAudioProcessingBuilder::SetCapturePostProcessing`, which takes a
  `webrtc::CustomProcessing`. The APM calls its `Initialize` and `Process`
  under its capture lock, on its capture thread, after its own processing,
  once for each 10 ms frame. `AudioBuffer::channels()` gives the full-band
  samples as floats from -32768 to 32767.
* The factory patch of ADR-0062 already builds the APM with that builder.
* `nnnoiseless` 0.5.2 (BSD-3-Clause) is a pure Rust port of RNNoise with the
  model built in. It takes 480-sample frames at 48 kHz in the same float
  range. After the first frame on a thread, which sets up the FFT plans in
  thread-local caches, a frame allocates nothing. Without default features
  it adds 11 crates (FFT and small helpers), all under licences that
  `tools/about.toml` accepts.

## Decision Drivers

* Remove more background noise, as the owner asked.
* Keep the microphone's sound inside the call worker (ADR-0043). No new
  process, thread, file, network access or download at run time.
* Keep SDK-owned and libwebrtc-owned processing; add no custom cryptography
  and no server-specific path.
* Let the user go back to the old sound.
* Fail open for sound, never for containment: a format RNNoise does not take
  passes through unchanged and is counted.

## Considered Options

* RNNoise (`nnnoiseless`) as the APM's capture post-processor, switched by
  the user (Strong, the default, or Standard).
* Raise the APM's own noise suppression level (`kHigh` or `kVeryHigh`).
* A larger speech-enhancement model (for example DeepFilterNet) in the worker.
* No change.

## Decision Outcome

Chosen option: RNNoise as the APM's capture post-processor, because the owner
chose it, it runs inside the existing capture path with no new thread, and
its measured effect on room noise is large.

* `webrtc-sys` (patch, see its `PERSEPHONE-PATCH.md`): `src/denoise.rs` holds
  `CaptureDenoiser` (one RNNoise state for each channel, at most two) and a
  process-wide switch, on at the start. `RnnoiseCapturePostProcessor` in
  `peer_connection_factory.cpp` owns one denoiser and passes each channel of
  each frame to it. The factory gives it to `SetCapturePostProcessing`. Only
  48 kHz frames of 480 samples are denoised; any other format passes through
  unchanged and is counted. When the switch comes on again, each channel
  starts from a fresh state. No function that C++ calls may panic.
* `libwebrtc` (patch): `capture_processing::set_strong_noise_suppression` and
  `noise_suppression()`.
* Call protocol version 17: `Join` and `SetMicrophone` carry `strong_noise`.
  The worker applies it at the join, at each change and after each device
  change, and notes the switch, the live denoisers, the format and the frame
  counts in the diagnostic log (ADR-0058).
* Core: the call device record keeps `strong_noise` (missing reads as on).
  `call_microphone` takes `strong_noise` with the automatic level and the
  gain, saves it and then applies it to a running or joining call. A join
  that read the record before a change takes the change from the controller
  when it claims the call (the same numbering as the video effect's,
  ADR-0068), so a change made while the join waits for consent is not lost.
  This also covers the automatic level and the gain. `CallStatus` and
  `CallDevices` carry `strongNoise`. No new command or permission.
* Page: the main window's call settings have a "Noise suppression" menu,
  Strong or Standard, beside the automatic level. The call window's gain
  slider sends the call's current choice with each gain, so it never resets
  it.

Measured on 30 November 2026 with `nnnoiseless` alone, 48 kHz, five seconds
of synthetic noise, the reduction once RNNoise has adapted (after one
second):

| Noise | Reduction |
| --- | --- |
| Low-pass filtered noise, like a fan or traffic | 40 to 56 dB |
| Brown noise | 44 to 64 dB |
| A 120 Hz hum with a little noise | 2 dB at first, 11 to 23 dB after 3 to 5 seconds |
| Full-band white noise | 1 to 10 dB |

The call worker test
`given_steady_noise_when_denoised_then_it_is_quieter_and_other_formats_pass`
checks at least 20 dB on the filtered noise. White hiss stays for the APM's
own noise suppression, which stays on in both choices.

### Positive Consequences

* Much more room noise is removed by default, in the existing capture path.
* The user can go back to the old sound (Standard) at once, also during a
  call.
* No new thread, process, file, network access or run-time download. The
  ownership graph gains one leaf: the APM owns the post-processor, which owns
  the denoiser.

### Negative Consequences

* RNNoise can make a voice sound slightly processed, and it can lower quiet
  speech with loud noise. No speech sample is in the repository, so no test
  checks that speech stays clear. **A listening test by the owner is
  needed before acceptance.**
* It adds 10 ms of delay to the sent sound while it is on, and about 1 to 2
  percent of one core (not measured in a call).
* It denoises only 48 kHz frames. Which rate the APM processes at depends on
  the capture path and was not checked on each system; at a lower rate the
  frames pass through unchanged. The diagnostic note shows the format and
  the counts, so a live call can confirm it.
* Eleven more crates in the call worker's build, and one more vendored patch
  to carry through each LiveKit update.
* The first frame on the capture thread allocates the FFT plans.

## Pros and Cons of the Options

### RNNoise as the capture post-processor

* Good, because it removes changing noise that the APM's suppressor leaves.
* Good, because it runs in the APM's capture path, under its lock, with no
  new thread.
* Good, because it is pure Rust with the model in the crate.
* Bad, because it needs a vendored `webrtc-sys` change.
* Bad, because speech quality is not measured.

### A higher APM noise suppression level

* Good, because it is libwebrtc's own processing.
* Bad, because the voice engine writes the level again on each option change,
  so it needs the same marshalling as the gain (ADR-0062).
* Bad, because it is the same statistical method: it removes little changing
  noise.

### A larger speech-enhancement model

* Good, because such models remove more noise and keep more speech.
* Bad, because they need much more processing, often a thread pool, and much
  larger model files.

### No change

* Good, because nothing new is added.
* Bad, because it does not meet the owner's request.

## Links

* ADR-0043: audio calls in a contained call worker.
* ADR-0062: the microphone gain and the automatic level, whose APM patch
  this extends.
* ADR-0058: the diagnostic log.

# Persephone patch: libwebrtc 0.4.1 (ADR-0043)

Upstream: crates.io `libwebrtc` 0.4.1, Apache-2.0. The published crate has no
license file; `LICENSE-APACHE` is the standard Apache-2.0 text, copied from the
`serde` 1.0.229 crate. Used through `[patch.crates-io]` in the root
`Cargo.toml`. Reapply this patch for each LiveKit update.

## `src/native/frame_cryptor.rs`

- `MAX_KEY_RING_SIZE` is 256, not 255, so the key ring can have 256 slots and
  key index 255 (used by Element Call) is valid. The unit test checks 256.

The same change is needed in `webrtc-sys` (see its PERSEPHONE-PATCH.md): that
crate clamps the ring size again in C++. The prebuilt libwebrtc allows 256
(`MAX_KEYRING_SIZE` in `api/crypto/frame_crypto_transformer.h`).

## Remote audio volume (ADR-0055)

- `src/native/audio_track.rs` and `src/audio_track.rs`:
  `RtcAudioTrack::set_volume(f64)` calls `webrtc-sys`'s
  `AudioTrack::set_volume`, which clamps to 0.0..1.0 (NaN becomes 0.0). The call worker uses
  it for the call volume and deafen of remote tracks.

Each change is marked `PERSEPHONE PATCH (ADR-0055)`.

## Device choice check (ADR-0043 amendment of 2026-12-05)

- `src/native/adm_device_choice.rs` (new, exported as
  `native::adm_device_choice` in `src/lib.rs`): `check()` runs the
  `webrtc-sys` check of `AdmProxy`'s device choice against a fake platform
  module and gives `Err` with the first failure. For tests only; see the
  `webrtc-sys` patch notes.

## Microphone gain and automatic gain control (ADR-0062)

- `src/native/audio_track.rs` and `src/audio_track.rs`:
  `RtcAudioTrack::set_auto_gain_control(bool) -> bool` calls `webrtc-sys`'s
  `AudioTrack::set_auto_gain_control`. It is true when WebRTC applied or
  stored the options. The call worker uses it for the automatic microphone
  level of the published track.
- `src/native/capture_processing.rs` (new, exported as
  `native::capture_processing`): `set_capture_gain_percent(u16) -> bool` (false
  over `MAX_CAPTURE_GAIN_PERCENT`, 400, checked here and again in C++, and
  false when a live factory has no audio processing module to take it) and
  `capture_processing() -> Option<CaptureProcessing>` (the oldest live
  factory, `None` only when there is none; its `gain_percent` is `None` when
  that factory has no audio processing module of its own; it waits for the
  worker thread) call the free functions of
  `webrtc-sys`. The call worker uses them for the manual
  microphone gain and for its diagnostic notes.
- Amendment of 2026-12-05: `set_adaptive_level(bool) -> bool` calls
  `webrtc-sys`'s `set_capture_adaptive_level`, the adaptive digital gain
  controller (AGC2) that the automatic level uses. `CaptureProcessing` has
  `adaptive_level` and `agc1_digital`, each `None` when the factory has no
  audio processing module of its own.

Each change is marked `PERSEPHONE PATCH (ADR-0062)`, the last one
`PERSEPHONE PATCH (ADR-0062 amendment of 2026-12-05)`.

## Strong noise suppression (ADR-0074)

- `src/native/capture_processing.rs`: `set_strong_noise_suppression(bool)`
  and `noise_suppression() -> NoiseSuppression` call `webrtc-sys`'s
  `denoise::set_strong` and `denoise::state`. The call worker uses them for
  the "Noise suppression: Standard / Strong" setting and for its diagnostic
  notes. The denoiser type and its constants are re-exported, hidden from the
  documentation, for the lifecycle workload in
  `crates/call-worker/src/native_volume_tests.rs`.

Each change is marked `PERSEPHONE PATCH (ADR-0074)`.

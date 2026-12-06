# Persephone patch: webrtc-sys 0.3.54 (ADR-0043)

Upstream: crates.io `webrtc-sys` 0.3.54, Apache-2.0 (see `NOTICE.md`).
`LICENSE-APACHE` is the standard Apache-2.0 text, copied from the `serde`
1.0.229 crate, because the published crate has none. Used through
`[patch.crates-io]` in the root `Cargo.toml`. Reapply this patch for each
LiveKit update.

## `src/frame_cryptor.cpp`

- `KeyProvider::KeyProvider` clamps the key ring size with
  `std::clamp(options.key_ring_size, 1, 256)` instead of `1, 255`. Without
  this, the Rust change in `libwebrtc` has no effect: a ring of 256 would be
  cut to 255 here and key index 255 would be refused.

## Remote audio volume (ADR-0055)

- `include/livekit/audio_track.h` and `src/audio_track.cpp`:
  `AudioTrack::set_volume(double) const` clamps the volume to 0.0..1.0 (NaN
  becomes 0.0) and calls `SetVolume` on the track's audio source on the
  signaling thread.
  For a remote track, WebRTC's `RemoteAudioSource` passes it to the
  receiver's `OnSetVolume`, which expects that thread. A local track's
  source ignores it.
- `src/audio_track.rs`: the cxx bridge declares `set_volume`.
- No native object, thread, callback or observer is added, so the strong
  reference graph does not change.
- The lifecycle workload this crate's `AGENTS.md` asks for is
  `crates/call-worker/src/native_volume_tests.rs`. These crates are patch
  sources, not workspace members, so their own tests do not run.

Each change is marked `PERSEPHONE PATCH (ADR-0055)`.

## No built-in echo canceller (ADR-0043)

- `src/adm_proxy.cpp`: `AdmProxy::BuiltInAECIsAvailable` returns `false`,
  and `AdmProxy::EnableBuiltInAEC(true)` returns `-1` without reaching the
  device. `EnableBuiltInAEC(false)` still reaches it.
- Why: `WebRtcVoiceEngine::ApplyOptions` turns the built-in echo canceller
  on whenever it is available and the track asks for echo cancellation,
  after LiveKit's `PlatformAudio` turned it off. On Windows that is the
  Voice Capture DMO. It gives no microphone audio unless playout runs
  first, so `StartRecording` failed for a member who joined before anybody
  else was heard, and capture stalled when playout stopped. With the patch
  the voice engine keeps WebRTC's software echo canceller (AEC3).
- No native object, thread, callback or observer is added. The lifecycle
  check is `platform_audio_offers_no_builtin_aec` in
  `crates/call-worker/src/native_volume_tests.rs`.

Each change is marked `PERSEPHONE PATCH (ADR-0043)`.

## A chosen device survives the voice engine's start (ADR-0043 amendment of 2026-12-05)

- Why: the voice engine starts when a factory gets its first peer
  connection (`ConnectionContext::AddRefMediaEngine`), and again after its
  last one closed. Each start runs `adm_helpers::Init`, which selects
  `kDefaultCommunicationDevice` on Windows and index 0 elsewhere, through
  the ADM's `SetPlayoutDevice` and `SetRecordingDevice`. The call worker
  selects its devices before it connects, so the engine replaced them.
- `include/livekit/adm_proxy.h`, `src/adm_proxy.cpp`: `AdmProxy` keeps
  `chosen_playout_device_` and `chosen_recording_device_`: the device's
  ID, its GUID. A device with no GUID has no ID: its name is no identity,
  because another device can have that name after it leaves, so it is
  never chosen. `FindPlayoutDevice` and `FindRecordingDevice` give the
  index of the one listed device with an ID, and none when no device or
  more than one has it. The new `ChoosePlayoutDevice` and
  `ChooseRecordingDevice` read the ID at the index and check that it names
  this one device; `ChoosePlayoutDeviceById` and `ChooseRecordingDeviceById`
  take the ID itself. Both keep the ID when `SelectPlayoutById` or
  `SelectRecordingById` (below) selects it. A choice fails (-1) when there
  is no platform module, the ID is empty, the device has no GUID, its GUID
  is not unique, or the module refuses the device; the earlier choice then
  stays.
  The platform modules of Linux (PulseAudio, ALSA) give no GUIDs, so no
  device is chosen through the proxy there; the call worker never chooses
  their `index:` IDs, and the controller (below) refuses them.
- After a choice, the four `SetPlayoutDevice`/`SetRecordingDevice`
  overrides, which the engine calls, ignore their argument and answer 0, so
  `adm_helpers::Init` goes on to the other device.
- The platform module of Windows selects by index and lists the endpoints
  again both in `SetPlayoutDevice(index)`/`SetRecordingDevice(index)` and
  in `InitPlayout`/`InitRecording` (`InitSpeakerLocked`,
  `InitMicrophoneLocked`); the init opens the device at the selected index
  in its own new list (libwebrtc source, not measured). It gives no way to
  read the GUID of the device it opens.
- `SelectPlayoutById` and `SelectRecordingById` find the ID in the current
  list, select that index, and then find the ID again: the one device with
  it must still be at that index. If not, the list changed during the
  selection or a second device got the ID: they select again, at most
  `kSelectionTries` (3) times, then fail. They give the selected index.
- `InitPlatformPlayout` and `InitPlatformRecording` initialize the
  platform stream on the chosen device: they select it through the above,
  initialize, and find the ID again. If the one device with it is not at
  the selected index, the module may have opened a stream on another
  device: initialized, not started. They stop that stream before anything
  starts it, and try again, at most 3 times, then fail. The Windows module
  starts its audio client only in the render and capture threads that
  `StartPlayout` and `StartRecording` begin (libwebrtc source), so nothing
  plays or records on the other device; whether Windows shows that device
  as in use while it is open was not measured. With no choice they call the
  module's own init. `InitPlayout`, `InitRecording`, `SwitchPlayoutMode` and
  `SwitchRecordingAdm` use them, and the switches start a stream only after
  a successful init. If the device is gone, not unique or refused, or the
  list changed at each try, no platform stream starts (fail closed): never
  the engine's default, and never the device that now has the old index. A
  list that changes and changes back between the module's listing in the
  init and the proxy's next listing is not seen, and another device can
  then stay open (ADR-0043, amendment of 2026-12-05).
- `SelectChosenPlayoutDevice` and `SelectChosenRecordingDevice` select the
  chosen ID for the engine's setters. A stream that is already initialized
  was opened through the check above, so it is left alone. The Windows
  module clears that state on each `StopPlayout` and `StopRecording`
  (libwebrtc source), so a stream that starts again is checked again.
- `AdmProxy`'s constructor takes an optional `PlatformAdmMaker`, which
  makes the platform module in place of `CreateAudioDeviceModule`. Only the
  check below passes one; the factory passes none.
- `src/audio_device_controller.cpp`: `set_playout_device_by_guid` and
  `set_recording_device_by_guid` take a GUID only and give it as it is to
  `ChoosePlayoutDeviceById` or `ChooseRecordingDeviceById`, which refuse a
  GUID that no device or more than one device has. They refuse an empty
  ID and an `index:` ID, and they no longer take a device's name: neither
  is an identity. Upstream took both and chose by index. On iOS and
  Android the upstream fallback to device 0 stays. A selection by index
  (`set_playout_device`, `set_recording_device`) calls
  `ChoosePlayoutDevice` or `ChooseRecordingDevice`.
- `src/adm_device_choice_check.cpp` (new, in `build.rs`), with
  `adm_device_choice_check()` in `include/livekit/audio_device_controller.h`
  and the bridge in `src/audio_device_controller.rs`: a check of the proxy
  against a fake platform module (`AudioDeviceModuleDefault` with a device
  list that the check changes, a silent `AudioTransport`, and its own
  worker thread). The fake clears its initialized state when a stream
  stops, as the Windows module does, and opens the device at the selected
  index in its current list. It can put a new device at the top of its list,
  or a given device at its end, during a selection or an open, as a list
  change during the Windows module's own listing would. It makes the voice
  engine's calls (`adm_helpers::Init`'s defaults, then the stream starts
  and a switch to the synthetic module and back) for ten cases: no platform
  module; a
  chosen speaker and microphone removed before the engine starts, then back
  at another index; refused; the identity (devices with no GUID and a GUID
  that two devices share cannot be chosen, two devices of one name with
  their own GUIDs are two devices, a chosen headset replaced by another of
  the same name opens nothing until it comes back, and a chosen GUID that a
  second device gets opens nothing until it is unique again); a chosen
  speaker and microphone removed after their streams stopped (nothing opens
  at the switch back or at the engine's next start, though the module's old
  index now names another device); a list that changes during the
  selection (an empty or unknown ID cannot be chosen, a choice by ID and a
  stream start with one change open the chosen device, and a change at each
  selection opens nothing); a list that changes during the init (one
  change still opens the chosen device, and a change at each init leaves
  nothing open or started: each init opens the device at the old index,
  and the proxy stops it before any start); a second device that gets the
  chosen GUID during a selection or an init (nothing is chosen, nothing
  stays open, and
  the chosen device opens when its GUID is unique again); a chosen
  microphone removed while it records
  (switching recording off and on, an engine start that fails, and the
  platform module released and taken again open nothing, though the
  module's old index now names another microphone; it opens when it comes
  back); and no choice. It returns the first failure.
  Nothing calls it except the call worker's tests.
- No native object, thread, callback or observer is added to the
  product's path: two `std::optional<std::string>` fields guarded by the
  worker thread, and an empty `std::function`. The check's thread, proxy,
  fake module and transport live inside one call of the check.
- Check, in `crates/call-worker/src/native_volume_tests.rs`:
  `given_a_chosen_device_that_is_gone_refused_or_ambiguous_when_the_engine_starts_then_no_stream_opens`
  runs the check (a warm-up and 24 rounds) and checks that native resources
  return to their level. With the guard in `InitPlayout` removed on
  purpose, it failed ("playout started with the chosen speaker gone"); with
  the name taken as the ID again, it failed ("a device with no GUID was
  chosen"). On 6 December 2026, on the source before the check after the
  init (`1f15abe`, `cfbdb2a`): with the re-read in `SelectPlayoutById`
  removed, it failed ("another speaker opened when the list changed during
  the selection"), and in `SelectRecordingById` the same for the
  microphone; with the check removed from `SwitchPlayoutMode`, it failed,
  also with only the restart case run ("playout started again with the
  chosen speaker gone"); with the fake keeping its initialized state after
  a stop, it failed the same way. With the check removed from
  `SwitchRecordingAdm`, it passed, also with the case of a microphone
  removed while it records: that branch is not reached with `recording_`
  set. `SwitchRecordingAdm` runs only when the recording module can change
  (`set_recording_enabled` with a new value, the first
  `AcquirePlatformAdm`, the last `ReleasePlatformAdm`). Each call that
  leaves the platform module unavailable for recording sets `recording_` to
  false, and `StartRecording` sets it only while the platform module is
  the recording module (also when the start fails, and a failed selection
  leaves it set). So a call that makes the platform module available again
  always finds it false, and the check there is a second guard. With both
  the check and the clearing removed, the new case failed; with only the
  clearing removed, it passed, because the check held. So no case tests
  that check alone, and none can through the proxy's calls: the
  microphone case checks that no switch opens a stream, and it fails only
  when both guards are gone. On the source with the check after the init:
  with that check removed from `InitPlatformPlayout`, it failed ("another
  speaker stayed open when the list changed during the init"), and from
  `InitPlatformRecording` the same for the microphone; with
  `SelectPlayoutById` or `SelectRecordingById` checking only the GUID at
  the index, it failed ("a device was chosen while a second device got its
  GUID"); with the check after the selection removed from
  `SelectPlayoutById`, it failed ("a stream opened on another device": the
  check after the init closed each wrong device again, but the case counts
  the opens).
  `given_chosen_devices_when_the_voice_engine_starts_and_stops_then_playout_opens_and_all_is_released`
  is the workload with the real platform module: three factories, an index
  past each list refused, a listed speaker and microphone chosen by ID (a
  device with no GUID refused), the engine started (twice) and stopped,
  playout opened on the kept choice and stopped, and the platform module
  released. It runs only where the platform module lists devices.
  `given_a_chosen_microphone_when_the_voice_engine_starts_then_recording_opens_on_it`
  is the same workload for recording (chosen by ID, the engine started,
  recording initialized, started and stopped). It is ignored, because it
  opens the microphone; run it by choice with
  `-- --ignored chosen_microphone`. The tests of that file run one at a
  time (`native_tests`), so no test counts another test's native objects.
  No API reads back the device that the
  real platform module uses: the endpoint that the stream opens on is a
  measurement (ADR-0043, amendment of 2026-12-05).

Each change is marked `PERSEPHONE PATCH (ADR-0043 amendment of 2026-12-05)`.

## Microphone gain and automatic gain control (ADR-0062)

- `include/livekit/peer_connection_factory.h`, `src/peer_connection_factory.cpp`
  and `.rs`: the factory builds its audio processing module (APM) with
  `BuiltinAudioProcessingBuilder().Build(env_)`, which is what the voice
  engine would have built, keeps a reference in `audio_processing_`, and
  gives it to the engine with `CustomAudioProcessing`. If the build returns
  nothing, the factory logs an error and the old builder is used; the gain
  cannot reach that engine's module. Check this against the libwebrtc
  `BuiltinAudioProcessingBuilder` for each update.
- `PeerConnectionFactory::apply_capture_settings(percent, adaptive_level)`
  (named `apply_capture_gain(percent)` before the amendment of 2026-12-05)
  posts a task to the worker thread that reads
  `AudioProcessing::GetConfig()`, sets `capture_level_adjustment.enabled` and
  `pre_gain_factor` (percent / 100) and the adaptive level (see the
  amendment below), and calls `ApplyConfig`:
  `WebRtcVoiceEngine::ApplyOptions` reads and writes the same configuration
  there, so neither loses the other's change. The task holds its own
  reference to the APM. A thread runs its tasks in order, so the newest
  settings win and a later read there sees them. It returns false when the
  factory has no APM of its own.
- The range: the pinned `capture_levels_adjuster.h` takes any `pre_gain`
  from 0 and multiplies each sample by it (clamped to 16 bits), so 0 to 99
  percent lowers the sound. The lifecycle test reads the configuration back
  at 0, 5, 50, 400 and 100 percent; that checks what `ApplyConfig` keeps,
  not the sound.
- A file-local registry (`CaptureGainRegistry`: a mutex, the live factories
  as raw pointers, the gain, 100 at the start, and the factory of each read
  in progress, with a condition variable) serves the free functions
  `set_capture_gain_percent(uint16_t)` (false for over 400, otherwise stores
  the gain and posts it to every live factory; false also when a live
  factory has no APM to take it) and
  `capture_processing_state()` (read only, for the oldest factory, which in
  the worker is LiveKit's one runtime factory: the gain
  the APM applies, whether AGC2 runs and AGC1 compresses digitally, and, for
  echo cancellation, noise suppression and
  automatic gain control, what was requested and what runs, from
  `GetAudioProcessingState()`, and whether the audio device module has
  playout prepared, playout running and capture running). `found` is false
  only with no live factory. A factory with no APM of its own is found with
  `module` false: its gain is unknown, and the rest is still read. The two
  per-factory members, `apply_capture_settings` and `capture_processing`,
  are private, with the registry's free functions as their only friends, so
  no caller can skip the registry's mutex or its read record. A factory
  joins the registry at the end of its constructor, takes the stored
  settings, and
  leaves it first in its destructor, so a gain change never reaches a
  factory that is going away. The mutex guards the registry's fields only:
  a read records the factory it picked, releases the mutex and then queries
  that factory, and a factory that leaves waits until no read of its own
  runs. A read of another factory does not hold it up.
- `AudioTrack::set_auto_gain_control` needs no marshalling: the track is
  WebRTC's `AudioTrack` proxy, which runs `SetAudioProcessingOptions` on
  the signaling thread.
  The registry holds no strong reference.
- `include/livekit/audio_track.h`, `src/audio_track.cpp` and `.rs`:
  `AudioTrack::set_auto_gain_control(bool)` calls `SetAudioProcessingOptions`
  with echo cancellation and noise suppression on (the options that
  `create_device_audio_track` sets) and automatic gain control as asked. It
  returns the `AudioProcessingOptionsResultCode` (pinned
  `api/audio/audio_processing_options_result.h`: 0 applied, 1 stored, 2 to
  5 refused), not an `RTCErrorType`.
- No native thread, callback or observer is added. The only new strong edge
  is the factory's reference to its APM, which the voice engine also holds.
- Lifecycle checks, in `crates/call-worker/src/native_volume_tests.rs`:
  `given_repeated_factories_when_the_gain_is_set_then_each_takes_it_and_resources_are_released`
  (repeated factories, gain changes and automatic gain control calls, with the
  handle count back at its level), `given_a_device_track_when_automatic_level_changes_then_webrtc_takes_it`
  and the ignored `loopback_automatic_level_follows_the_request_while_the_track_is_sent`
  (a real microphone track in a loopback pair: automatic gain control and the
  gain follow the requests, and capture runs with no playout).

Each change is marked `PERSEPHONE PATCH (ADR-0062)`.

### Amendment of 2026-12-05: the adaptive digital gain controller

For automatic gain control the voice engine turns on AGC1 in its adaptive
analog mode only, and never touches `gain_controller2`. AGC1's digital
compressor adds at most 12 dB, and the system microphone volume that it asks
for the rest is never applied: the device buffer passes the module no
volume. So the automatic level now uses AGC2's adaptive digital controller.

- `src/peer_connection_factory.cpp`: `initial_capture_config()` gives the
  APM's first configuration, through
  `BuiltinAudioProcessingBuilder(config)`: the default configuration with
  `gain_controller1.analog_gain_controller.enable_digital_adaptive = false`,
  so AGC1 never compresses. It is in the first configuration, so no AGC1
  manager is ever made with it on: `InitializeGainController1` reads the
  flag only when it makes that manager, and `WebRtcVoiceEngine::Init` turns
  AGC1 on each time a peer connection starts the engine
  (`ConnectionContext::AddRefMediaEngine`; a factory with no peer connection
  has not started it). Check both against the libwebrtc of each update.
- The registry also keeps `adaptive_level` (false at the start).
  `set_capture_adaptive_level(bool)` stores it and posts it to every live
  factory, as `set_capture_gain_percent` does; a new factory takes it. The
  task sets `gain_controller2.enabled` and `adaptive_digital.enabled` to it,
  and `input_volume_controller.enabled` to false, with libwebrtc's default
  AGC2 parameters.
- `CaptureProcessing` has `adaptive_level` (AGC2 and its adaptive digital
  controller run) and `agc1_digital` (AGC1 runs and compresses digitally),
  read from the configuration on the worker thread.
- `src/peer_connection_factory.rs`: the bridge declares
  `set_capture_adaptive_level` and the two fields.
- No native object, thread, callback or observer is added.
- Checks, in `crates/call-worker/src/native_volume_tests.rs`: `gain_round`
  also moves the adaptive level in each round of the lifecycle workload;
  `given_the_adaptive_level_when_a_factory_is_read_then_agc2_follows_it_and_agc1_never_compresses`
  checks a new factory, a change while it lives, and that AGC1 runs without
  its digital stage; the ignored loopback test checks both with a real
  microphone track.

Each change is marked `PERSEPHONE PATCH (ADR-0062 amendment of 2026-12-05)`.

## Strong noise suppression with RNNoise (ADR-0074)

- `Cargo.toml`: `nnnoiseless` `=0.5.2` (BSD-3-Clause, a pure Rust port of
  RNNoise with its model built in), with no default features: they add a
  command-line tool and its file and training dependencies.
- `src/denoise.rs` (new): `CaptureDenoiser`, one RNNoise state for each
  channel, and the process-wide switch `set_strong(bool)` (on at the start)
  with `state()`, which reads atomics only: the switch, the live denoisers,
  the newest format, and the channel frames denoised and passed through.
  It denoises only 48 kHz frames of 480 samples, for one or two channels,
  while the switch is on; any other format passes through unchanged and is
  counted. When the switch comes on again, each channel starts from a fresh
  state. No function there may panic, because C++ calls them; each slice is
  checked first. After the first frame on a thread, which sets up the FFT
  plans, a frame allocates nothing.
- `src/peer_connection_factory.rs`: an `extern "Rust"` block declares
  `CaptureDenoiser` and its functions, so `build.rs` needs no new bridge.
- `src/peer_connection_factory.cpp`: `RnnoiseCapturePostProcessor`, a
  `webrtc::CustomProcessing` that owns one `rust::Box<CaptureDenoiser>` and
  passes each channel of each frame to it. The factory gives it to
  `BuiltinAudioProcessingBuilder::SetCapturePostProcessing`, so the module
  runs it after echo cancellation, noise suppression and automatic gain
  control, under its capture lock. If the module cannot be built, the
  fallback builder has no RNNoise, and `state()` shows no live denoiser.
- Ownership: the module owns the post-processor, which owns the denoiser.
  The denoiser holds no reference, so no strong cycle is added. No thread,
  callback or observer is added.
- Lifecycle checks, in `crates/call-worker/src/native_volume_tests.rs`:
  repeated factories each add one live denoiser and release it when dropped,
  and a direct denoiser lowers the level of steady noise, passes other
  formats through and follows the switch.

Each change is marked `PERSEPHONE PATCH (ADR-0074)`.

`build.rs` is unchanged. Build with `LK_CUSTOM_WEBRTC` set to the verified
libwebrtc, so the build never downloads one.

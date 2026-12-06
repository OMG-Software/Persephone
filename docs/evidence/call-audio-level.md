# Call audio level

Checked 5 December 2026, after the owner reported that call sound is still
reduced on Windows and on Linux, for call voices and for other programs, in
calls between two Persephone clients. This record supports the amendments
of 2026-12-05 to
[ADR-0043](../adr/0043-make-audio-calls-through-matrixrtc-in-a-contained-call-worker.md)
and [ADR-0062](../adr/0062-set-the-microphone-gain-and-automatic-level-in-calls.md).
No full call was run. Each measurement runs the worker's audio stack in an
ignored test outside the call AppContainer.

**Result: the audio module did not make Windows lower other programs on the
owner's PC. The worker's device choice was lost when the voice engine
started, so call sound played on the communications default device (here a
virtual mixer); with the `webrtc-sys` change it opens on the chosen device.
On Linux, quiet speech (-40 dBFS RMS) arrived 8.4 dB louder with the
adaptive digital gain controller, and speech at -30 dBFS about as loud as
before.**

## Source

| Item | Value |
| --- | --- |
| Base | commit `3866b48` |
| Change | the uncommitted working tree of 5 December: the Linux runs applied its whole `git diff` (SHA-256 `3fe35d650b3b71ffe13472820eee9b35d5c5a1880527a63b3f45184ed89f8aa8`), the Windows run PA its vendored part (SHA-256 `4732fb7ff96868c255b1b725cd26a0e96ee278b80292b7da65e4835d7f747b87`). Later changes touch only `native_volume_tests.rs` and documents; the vendored code and `session.rs` are the same as measured |
| libwebrtc | LiveKit prebuilt `webrtc-a545de4`; source read at `webrtc-sdk/webrtc` a545de4 |
| Rust | 1.99.1; `persephone-call-worker` debug test binary, `--locked --offline`, `-C target-feature=+crt-static` on Windows |
| Raw output | ignored `.local/evidence/call-audio-2026-12-05/`: `windows/` (logs, the probe's source, the temporary test as a diff) and `linux/` (logs, scripts, the temporary test, the speech files) |

## Windows: other programs and the speaker endpoint

Windows 11 Pro x64 (build 26300), the owner's PC. Console default speaker
and microphone: a USB headset (Razer Kraken V4 X). Communications default
speaker: a Logitech MIXLINE virtual mixer. The communications default
microphone is the headset.

Method:

* A temporary ignored test (`duck_measure_real_stack`, not committed) makes
  a `PeerConnectionFactory`, acquires the platform audio module, turns on
  recording and playout, and selects the console default speaker and
  microphone by endpoint ID, as `select_devices` does. Then it sends a
  device microphone track through a loopback pair of peer connections, sets
  the remote track's volume to 0, and runs for about 17 s.
* A probe (`duckprobe`, Rust, WASAPI) plays a 1499 Hz tone at -40 dBFS from
  another process and reads its level from the loopback of an endpoint in
  250 ms windows (Goertzel). Nine seconds into the test it lists the audio
  sessions of each endpoint.
* Driver: `run.sh <tag> <DUCK_OPTOUT 0|1> [console|comms]`. `DUCK_OPTOUT=1`
  calls the worker's `ducking::opt_out` first.

Tone level (dBFS) before, while, and after the test recorded and played:

| Run | Source | Opt-out | Tone endpoint | Before | During | After |
| --- | --- | --- | --- | --- | --- | --- |
| A | base | no | console | -40.0 (19 windows) | -40.0 (63) | -40.0 (36) |
| B | base | yes | console | -40.0 (18) | -40.0 (64) | not tabulated |
| CA | base | no | communications | -40.0 (22) | -40.0 (64) | -40.0 (33) |
| CB | base | yes | communications | -40.0 (19) | -40.0 (65) | -40.0 (36) |
| PA | change | no | console | -40.0 (17) | -40.0 (65) | -40.0 (38) |

* A repeat of run A varied by at most 0.02 dB.
* Control: in an earlier probe of the same day (another build of the
  probe, not rerun for this record), a WASAPI stream of the Communications
  category lowered the tone by 18 dB.

Speaker session of the test process, from the session list:

| Run | Source | Console speaker (headset) | Communications speaker (mixer) |
| --- | --- | --- | --- |
| A, CB | base | no session | active, volume 1.0 |
| PA | change | active, volume 1.0 | no active session |

In every run the selection calls returned success. The microphone session
was on the headset, which is both microphone defaults here; its session
volume read 0.4, as did another program's session on the same microphone.
That value was not traced.

Observed facts:

* The tone kept its level in every run, with and without the opt-out.
* At base, the speaker stream opened on the communications default although
  the console default was selected. With the change it opened on the
  selected console default.

Inference:

* The audio module does not trigger Windows' ducking on this PC. The report
  of quieter programs is not reproduced, and its cause is not known.
* Cause of the lost selection, from source: the first peer connection
  starts the voice engine (`ConnectionContext::AddRefMediaEngine`), whose
  `adm_helpers::Init` selects `kDefaultCommunicationDevice` (index 0 on
  other systems) after the selection. This matches the base runs; the
  change, which keeps a chosen device in `AdmProxy`, moved the stream.

## Linux: sent speech level

Test VM: Linux Mint 22.3, PipeWire 1.0.5 (`pipewire-pulse`), no
microphone. Clone of `3866b48` (the bundle of this checkout), base build
first, then the same clone with the working-tree patch. Rust 1.99.1 with
`CC=clang-21 CXX=clang++-21`; libwebrtc `webrtc-a545de4` linux-x64 from
`python3 tools/dev.py webrtc` (size and SHA-256 checked). Build
`cargo +1.99.1 test --locked -p persephone-call-worker --no-run`: exit 0
for both.

Method:

* Input: about 26.5 s of synthetic English speech (Windows System.Speech,
  48 kHz, mono, 16 bit), scaled to an RMS of -30.00 and -40.00 dBFS over
  the 20 ms frames above -60 dBFS (peaks -15.94 and -26.29 dBFS). Each run
  loads a null sink `agc_in`, makes its monitor the default source, and
  plays the file in a loop into it.
* A temporary ignored test (`agc_measure_received_level`, not committed)
  makes a factory with the platform module, recording on, playout off and
  no device chosen, sends a device microphone track with automatic gain
  control on through a loopback pair of peer connections, waits 8 s, then
  reads the receiver's `totalAudioEnergy` and `totalSamplesDuration` once a
  second for 12 s. The level is `10*log10(dEnergy/dDuration)`. The patched
  build differs in one line: `set_adaptive_level(true)` before the peer
  connections, as the worker does.
* WebRTC computes that energy from a peak-hold level (the largest sample
  over about 110 ms, `audio/audio_level.cc`), not from RMS. So the levels
  below are about 6 to 7 dB above the input's RMS for the same sound. They
  compare builds and inputs; they are not RMS levels.

Mean received level over 12 s (each run exit 0, 12 windows):

| Build | Input (RMS) | RNNoise | Automatic level | Received |
| --- | --- | --- | --- | --- |
| base | -30 | on | on | -12.2 (first series -11.4) |
| base | -40 | on | on | -23.0 (first series -23.2) |
| base | -40 | off | on | -23.6 (first series -22.8) |
| base | -30 | on | off | -23.2 (first series -23.1) |
| base | -40 | on | off | -34.4 (first series -34.7) |
| change | -30 | on | on | -13.4 |
| change | -40 | on | on | -14.6 |
| change | -40 | off | on | -14.0 |

* The audio processing report in every run with the change read
  `adaptive_level: Some(true), agc1_digital: Some(false)`.
* The sender's own level agreed with the receiver within 0.5 dB. The
  source volume read 100 percent in every run: nothing changed it.
* Some windows fall to about -35 dBFS where the file's loop restarts.
* A first measuring run used a wrong test name and ran no test; it is kept
  with the raw output and is not a result.

Observed facts:

* The level follows the input when the automatic level is off (an 11 dB
  step for a 10 dB input step), so the chain detects level changes.
* Base: the automatic level adds about 11 dB at both input levels.
* With the change, both inputs arrive near -14 dBFS: 8.4 dB louder than
  base at -40 dBFS (9.6 dB with RNNoise off), 1.2 dB quieter at -30 dBFS.

Inference:

* The base gain of about 11 dB fits AGC1's digital compressor limit of 12 dB
  and a system microphone volume that never changes.
* The change helps a microphone whose speech is quieter than about -30 dBFS
  RMS. One speech file, one patched series and no input quieter than
  -40 dBFS were measured.

## Automated checks

Windows, from the repository root, with `CARGO_HOME` and `CARGO_TARGET_DIR`
under `.local`, `LK_CUSTOM_WEBRTC` set to the prebuilt archive, and
`RUSTFLAGS=-C target-feature=+crt-static`:

| Command | Exit | Result |
| --- | --- | --- |
| `cargo fmt --all -- --check` | 0 | no change |
| `cargo test --locked --offline -p persephone-call-worker`, six runs in a row | 0 each | 349 passed, 3 ignored (they record from the microphone) |
| `cargo clippy --locked --offline -p persephone-call-worker --all-targets -- -D warnings` | 0 | no warning |

Earlier forms of the new test
`given_the_adaptive_level_when_a_factory_is_read_then_agc2_follows_it_and_agc1_never_compresses`
failed in 2 of 4 full runs: it read the oldest live factory, which can be
another test's. It now checks only what holds for every factory, and then
passed the six runs above. The ignored loopback test, which checks the
adaptive level with a real microphone track, was not run on Windows.

## Limits

* No call between two clients was run, and nothing was judged by ear.
* The Windows runs used the owner's devices and ran outside the call
  AppContainer. macOS was not tested.
* No API reads back the device that the platform module uses, so no
  automated test covers the kept device choice.

# Call audio level

Checked 5 December 2026, after the owner reported that call sound is still
reduced on Windows and on Linux, for call voices and for other programs, in
calls between two Persephone clients. This record supports the amendments
of 2026-12-05 to
[ADR-0043](../adr/0043-make-audio-calls-through-matrixrtc-in-a-contained-call-worker.md)
and [ADR-0062](../adr/0062-set-the-microphone-gain-and-automatic-level-in-calls.md).
No full call was run. Each measurement runs the worker's audio stack in an
ignored test outside the call AppContainer. After the review of 6 December
2026, the ducking control and one Windows run (PB, with the device choice
kept by its ID) were run again; those parts are labelled.

**Result: the audio module did not make Windows lower other programs on the
owner's PC. The worker's device choice was lost when the voice engine
started, so call sound played on the communications default device (here a
virtual mixer); with the `webrtc-sys` change it opens on the chosen device.
On Linux, quiet speech (-40 dBFS RMS) arrived 8.4 dB louder than with the
base build, and speech at -30 dBFS about as loud as before.**

## Source

| Item | Value |
| --- | --- |
| Base | commit `3866b48` |
| Change, 5 December | the uncommitted working tree: the Linux runs applied its whole `git diff` (SHA-256 `3fe35d650b3b71ffe13472820eee9b35d5c5a1880527a63b3f45184ed89f8aa8`), the Windows run PA its vendored part (SHA-256 `4732fb7ff96868c255b1b725cd26a0e96ee278b80292b7da65e4835d7f747b87`). On 6 December both were applied to `3866b48` again: the seven vendored code files are byte for byte the files of commit `908edd8`, and so are the other code files of the whole diff, except other tests in `native_volume_tests.rs`. The whole diff is kept as [linux/measured-change.diff](call-audio-level/linux/measured-change.diff) |
| Change, 6 December (run PB) | commit `b0cece8` with the device choice kept by its ID: `src/adm_proxy.cpp` SHA-256 `d8a482bc880356cd705cc178d96440eba9b6fe5d93d05d74285d18430790f94f`, `include/livekit/adm_proxy.h` SHA-256 `79056235d3e0f3722771eaea1eb8cb5a38adb81849d8fe44c9c9a79f95841c2e`, the files of commit `d0a95b2`. The later rule for an ID that two devices share was checked by the tests below, not by another run on devices |
| libwebrtc | LiveKit prebuilt `webrtc-a545de4`; source read at `webrtc-sdk/webrtc` a545de4 |
| Rust | 1.99.1; `persephone-call-worker` debug test binary, `--locked --offline`, `-C target-feature=+crt-static` on Windows |
| Measuring code | kept in [call-audio-level/](call-audio-level/linux/measure.sh) as records of the runs, not as maintained tools. Windows: [`duckprobe`](call-audio-level/windows/duckprobe/src/main.rs) (its own crate and lock file, not a workspace member; stored with LF line ends, the built source had CRLF, SHA-256 `440c0468c315a60a0c091afd77bcc18bd69d64263c976d14db14f7cdf85150d3`), `measuring-test.diff` (the temporary test `duck_measure_real_stack`; it applies to `3866b48`, `908edd8` and `d0a95b2`), `run.sh` (the driver, with the machine's paths replaced by variables; corrected after the runs, see the second correction below) and `an.py` (the before, during and after table). Linux: `agc_measure_received_level.rs` (the temporary test, which `build.sh` appends to `native_volume_tests.rs`), `env.sh`, `build.sh`, `measure.sh` and `calib.sh` (these three corrected after the runs, `measure.sh` three times and `calib.sh` four times; see the corrections below), `gen.ps1` (the speech text), `scale.py` (the level scaling) and `measured-change.diff` (the whole diff of 5 December: 29 empty context lines lost their trailing space, which `git apply` reads the same; it applies to `3866b48`; SHA-256 of the original `3fe35d650b3b71ffe13472820eee9b35d5c5a1880527a63b3f45184ed89f8aa8`) |
| Raw output | ignored `.local/evidence/` of the measuring machines: `call-audio-2026-12-05/windows/` (logs, the probe's source, the temporary test as a diff), `call-audio-2026-12-05/linux/` (logs, scripts, the temporary test, the speech files) and `call-audio-2026-12-06-control/` (the control and run PB) |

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
* Driver: `run.sh <tag> <DUCK_OPTOUT 0|1> [console|comms]`: start
  `duckprobe watch 32 <endpoint>`, wait 5 s, start the test
  (`--ignored --exact native_volume_tests::duck_measure_real_stack
  --nocapture`), wait 9 s, run `duckprobe sessions`. `DUCK_OPTOUT=1` calls
  the worker's `ducking::opt_out` first. Run PB used the same steps
  (`run_pb.sh`) with a test binary built from the PB source.

Tone level (dBFS) before, while, and after the test recorded and played:

| Run | Source | Opt-out | Tone endpoint | Before | During | After |
| --- | --- | --- | --- | --- | --- | --- |
| A | base | no | console | -40.0 (19 windows) | -40.0 (63) | -40.0 (36) |
| B | base | yes | console | -40.0 (18) | -40.0 (64) | not tabulated |
| CA | base | no | communications | -40.0 (22) | -40.0 (64) | -40.0 (33) |
| CB | base | yes | communications | -40.0 (19) | -40.0 (65) | -40.0 (36) |
| PA | change | no | console | -40.0 (17) | -40.0 (65) | -40.0 (38) |
| PB (6 December) | change, ID kept | no | console | -40.0 (19) | -40.0 (64) | -40.0 (35) |

* A repeat of run A varied by at most 0.02 dB.
* Control, run on 6 December 2026 with the same probe build:
  `duckprobe g`, `duckprobe p` and `duckprobe g` again, each exit 0. With
  the probe's own speaker stream (scenario g) the other process's tone read
  -40.0 dBFS before and after. While that stream had the Communications
  category (scenario p), the tone read -57.8 dBFS. So the probe detects
  ducking, here 17.8 dB. An earlier probe of 5 December had shown 18 dB.

Speaker session of the test process, from the session list:

| Run | Source | Console speaker (headset) | Communications speaker (mixer) |
| --- | --- | --- | --- |
| A, CB | base | no session | active, volume 1.0 |
| PA | change | active, volume 1.0 | no active session |
| PB (6 December) | change, ID kept | active, volume 1.0 | no session |

In every run the selection calls returned success. The microphone session
was on the headset, which is both microphone defaults here; its session
volume read 0.4, as did another program's session on the same microphone.
That value was not traced.

Observed facts:

* The tone kept its level in every run, with and without the opt-out.
* At base, the speaker stream opened on the communications default although
  the console default was selected. With the change it opened on the
  selected console default, in run PA and in run PB, which keeps the choice
  by its ID.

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

The scripts read their inputs from `~/agc` and use the clone
`~/Persephone-agc`. Under the names the runs used, from
`call-audio-level/linux/` (added on 6 December 2026, after the review of
commit `00183ca`; the commands below were not run again as written):

```sh
git clone <a git bundle of 3866b48> ~/Persephone-agc
(cd ~/Persephone-agc && python3 tools/dev.py webrtc)
mkdir -p ~/agc
cp env.sh build.sh measure.sh calib.sh ~/agc/
cp agc_measure_received_level.rs ~/agc/agc_test.rs
cp measured-change.diff ~/agc/work-1205.patch
cp <speech folder>/speech_30.wav <speech folder>/speech_40.wav ~/agc/
bash ~/agc/build.sh base && bash ~/agc/measure.sh base > measure_base.log
bash ~/agc/build.sh patched && bash ~/agc/measure.sh patched > measure_patched.log
bash ~/agc/calib.sh > calib.log
```

The speech folder holds `speech_raw.wav` from `gen.ps1` (PowerShell on
Windows, with `$env:OUT` set to the folder) and the two files that
`python scale.py <speech folder>` writes from it. The `agc_test.rs` of the
runs has the same SHA-256 as `agc_measure_received_level.rs`
(`aafae0423ed2963754c226250ddadcb657ab936743e3e3855d7782c0de98f9b5`).

Method:

* Input: about 26.5 s of synthetic English speech (Windows System.Speech,
  48 kHz, mono, 16 bit, `SpeechSynthesizer` at rate 0 reading a fixed
  69-word weather text, `gen.ps1`), scaled to an RMS of -30.00 and
  -40.00 dBFS over the 20 ms frames above -60 dBFS (peaks -15.94 and
  -26.29 dBFS): `scale.py` repeats a gain step of `target - measured` 20
  times. SHA-256: `speech_30.wav`
  `39a4297c48e98791858805389281f6386a41640b4091b25a6696f8be47a3ad3e`,
  `speech_40.wav`
  `2c3291c97a35b2a16eacd414124191d6deac6ee2c1b400d4a64598150f1962ef`. The
  voice differs between Windows installations, so a file made again can
  differ; the scaling gives it the same levels.
* Each run: `pactl load-module module-null-sink sink_name=agc_in` and
  `sink_name=agc_out`, `pactl set-default-source agc_in.monitor`,
  `pactl set-default-sink agc_out`, a loop of `paplay --device=agc_in
  <file>`, then `cargo +1.99.1 test --locked -p persephone-call-worker --
  --ignored --exact --nocapture
  native_volume_tests::agc_measure_received_level` (with
  `AGC_NO_RNNOISE=1` or `AGC_OFF=1` for those rows), then both modules are
  unloaded.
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
* With the change, speech at -40 dBFS RMS arrived 8.4 dB louder than with
  the base build. Only two input levels (-30 and -40 dBFS RMS), one speech
  file and one patched series were measured; no input quieter than
  -40 dBFS.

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
adaptive level with a real microphone track, was not run on Windows on
5 December.

Rerun on 6 December 2026, after the review, with the device choice kept by
its ID and the loopback test corrected to move both automatic level
switches together:

| Command | Exit | Result |
| --- | --- | --- |
| `cargo fmt --all -- --check` | 0 | no change |
| `cargo test --locked --offline -p persephone-call-worker` | 0 | 351 passed, 3 ignored |
| `cargo clippy --locked --offline -p persephone-call-worker --all-targets -- -D warnings` | 0 | no warning |
| the same test command with `-- --ignored --exact native_volume_tests::loopback_automatic_level_follows_the_request_while_the_track_is_sent --nocapture` | 0 | 1 passed: automatic gain control read inactive with both switches off, active with both on, and `agc1_digital` read `Some(false)` throughout |

The new device test
`given_chosen_devices_when_the_voice_engine_starts_and_stops_then_playout_opens_and_all_is_released`
found 3 speakers and 3 microphones in each of its 3 rounds on this PC. The
new test
`given_a_chosen_device_that_is_gone_refused_or_ambiguous_when_the_engine_starts_then_no_stream_opens`
runs the proxy against a fake platform module (`webrtc-sys`
`adm_device_choice_check.cpp`). Control: with the guard in
`AdmProxy::InitPlayout` removed on purpose, it failed with "playout
started with the chosen speaker gone"; the file was then restored (same
SHA-256 as before).

Second rerun on 6 December 2026, after the review of commit `9d383ca`: a
device with no GUID was chosen by its name, and another device could take
that name after it left. The change takes the GUID as the only ID, so such
a device cannot be chosen, and the fake-module check now covers a chosen
headset replaced by another of the same name. Source: `src/adm_proxy.cpp`
SHA-256 `2da6d566cf3d4d97494f99cbc6bc2148946d07c2893a3f488c530ba2b0e59f49`,
`src/adm_device_choice_check.cpp` SHA-256
`0e53108f7f6184cebc67d4b4249a3e958beb8c86559065fab30440df0a43b9f9`,
`crates/call-worker/src/native_volume_tests.rs` SHA-256
`a4cc8db6339468bfc622029955057f355562d7d0915c5c1c2505d1723c410ab9`.

Two test faults came up during these checks; both are in test code:

* The check's `SilentTransport` cleared `samples * bytes_per_sample *
  channels` bytes. The synthetic module, like WebRTC's `AudioDeviceBuffer`,
  passes the size of one frame (all channels) as `bytes_per_sample`, so
  each 10 ms request wrote 1920 bytes past its 1920-byte buffer. With every
  lock of `native_volume_tests.rs` taken out, the module's tests ended with
  `STATUS_HEAP_CORRUPTION` (0xc0000374) in 2 of 12 runs; in 40 runs each,
  4 or 5 crashed while the fake-module test ran beside the others, and none
  without it. With the size corrected, the unlocked build gave no crash in 40
  runs. No other `AudioTransport` in the vendored code is affected: the
  product uses WebRTC's own.
* The tests that count the process's native resources counted the
  factories, platform modules and threads of tests that ran beside them.
  With the corrected transport and the old locks, the fake-module test went
  past `ALLOWED_GROWTH` in 5 of 6 runs that were read (for example "native
  resources grew from 310 to 400 over 24 rounds"); with
  `-- --test-threads=1`, before the transport was corrected, the module
  passed 3 of 3 runs. All tests in `native_volume_tests.rs` now hold one
  lock (`native_tests`), so they run one at a time.

Final checks on the source above, with the commands of the table before:

| Command | Exit | Result |
| --- | --- | --- |
| `cargo fmt --all -- --check` | 0 | no change |
| the test command, five runs | 0 | 351 passed, 3 ignored each time |
| the test command with the filter `native_volume_tests`, twenty runs | 0 | 9 passed, 1 ignored each time |
| the clippy command | 0 | no warning |

Control, run before the transport was corrected: with the name taken as
the ID again (the rule of `9d383ca`), the fake-module test failed at its
warm-up with "a device with no GUID was chosen"; `src/adm_proxy.cpp` was
then restored (same SHA-256 as above). A first try of this control did not
compile (the edit put a NUL byte in the source) and gave no result. The
device test, which now expects a device with no GUID (an `index:` ID) to
be refused, was not run on Linux.

Correction of 6 December 2026, after the review of commit `335f4e6`
(scripts only; no measurement was rerun): the Linux scripts `build.sh`,
`measure.sh` and `calib.sh` exited 0 after a failed build, run or
capture, stopped every process whose command line held
`paplay --device=agc_in`, and left the sound server's saved default sink
and source on the removed test sinks. They now exit with the failure's
status, stop only their own playback, and put the old defaults back. What
they measure is unchanged. The runs above used the earlier scripts:
SHA-256 `ed1d7f29c59138ec1f39dcd89595de9bef210415d46c1b12dd8a2b10f197bb67`
(`build.sh`), `445a57af72e1e55f26831e69d7adc3fd58d6906b301a11ce927113be13d912f2`
(`measure.sh`) and `416b5a2be7773cb8821e187ece85fa77595dffae44b2f7d09f82448f0e1fb019`
(`calib.sh`). Commit `335f4e6` holds them with one trailing space removed
from `build.sh` and from `measure.sh`. The corrected scripts as checked:
SHA-256 `a080c3b37d2e344572567af65660b78cf201cdd37aaf94a4a60b1402e498cfb5`
(`build.sh`), `27b84bbaf93eabce09e36eb985bc4cbbf864cb6ee9e0a20a02ea341c284a64fb`
(`measure.sh`) and `85d528c949557fe897c15d79949499986038a9f941b167cf2f94c1b4d1330ef4`
(`calib.sh`).

Check on the Linux test VM (Linux Mint 22.3, PipeWire 1.0.5), with a stub
`cargo` that exits 1 or 0, a sleeping process whose command line starts
with `paplay --device=agc_in`, and the saved defaults read with
`pw-metadata 0` (the script and its output are in the ignored
`call-audio-2026-12-06-control/`, `vm-fixtest.sh` and
`vm-script-test.log`):

| Scripts | `build.sh base`, stub exits 1 | `measure.sh base`, stub exits 1 | Saved defaults after `measure.sh` | Other process |
| --- | --- | --- | --- | --- |
| as run | exit 0 | exit 0 | `agc_out`, `agc_in` | killed |
| corrected | exit 1 | exit 1 | `auto_null`, as before | alive |

With the stub exiting 0, both sets exit 0. `calib.sh` gave the same levels
with both sets (active RMS -29.3 and -39.4 dBFS). With no speech files, the
earlier `calib.sh` printed `CALIB_DONE` and exited 0; the corrected one
exited 3 (`CALC_FAILED`). That check did not cover `measure.sh` without
speech files, which still exited 0; see the second correction below. No
test process or test sink was left. The runs
of 5 December had left the VM's saved defaults on `agc_out` and `agc_in`;
the check set them back to `auto_null`.

Third check on 6 December 2026, after the review of commit `335f4e6`: the
device test exercised playout only. A new ignored test,
`given_a_chosen_microphone_when_the_voice_engine_starts_then_recording_opens_on_it`,
chooses the last listed microphone by its GUID, starts the voice engine
and initializes, starts and stops recording, three times. It is ignored
because it opens the microphone. Run on the owner's Windows PC
(`native_volume_tests.rs` SHA-256
`87db8d6bcb2af2da021f919b7975ba768c3946c2ba40e70a46ebe5257b0dc443`):

| Command | Exit | Result |
| --- | --- | --- |
| `cargo fmt --all -- --check` | 0 | no change |
| the test command with `-- --ignored --exact native_volume_tests::given_a_chosen_microphone_when_the_voice_engine_starts_then_recording_opens_on_it --nocapture` | 0 | 1 passed; recording opened in each of 3 rounds, 3 microphones listed |
| the test command | 0 | 351 passed, 4 ignored |
| the clippy command | 0 | no warning |

No API reads back which endpoint recording opened on, and no negative
control was run for this test; the fake-module test checks that a gone,
refused or replaced microphone opens nothing.

Second correction of 6 December 2026, after the review of commit
`00183ca` (scripts only; no measurement was rerun):

* `measure.sh` and `calib.sh` started `paplay` again at once when it
  failed, for example with no speech file, and did not report it;
  `measure.sh` then exited 0. Now the loop stops when `paplay` fails, and
  the run stops with `PLAYBACK_FAILED` and exit 3.
* The volume sample of `measure.sh` (`vol_<tag>_<run>.txt`, taken 14 s
  after the test starts) was not stopped with its run, so after a shorter
  run it could record the next one. Now each run stops it before it
  removes its sinks. Each recorded run took 20 or 21 s, so each recorded
  sample was taken during its own run.
* The temporary test passes also when no window had sound, for example
  when ICE does not connect. Now `measure.sh` fails a run
  (`NO_VALID_WINDOWS`, exit 4) unless the receiver and the sender source
  both had a valid window. Each of the 8 recorded runs printed
  `AGC valid windows: receiver 12 source 12`.
* The Windows `run.sh` did not quote its paths, opened the watcher's log
  relative to the start folder but the other two relative to `CHECKOUT`,
  and exited 0 when a step failed. Now it quotes the paths, makes `OUT`
  absolute first, runs the test in a subshell in `CHECKOUT`, and exits 1
  when the watcher, the test or the session list fails. The drivers of the
  runs used absolute paths with no spaces. The driver of run PB recorded
  the exit of the test and of the watcher: 0 and 0.

As committed at `00183ca`: SHA-256
`27b84bbaf93eabce09e36eb985bc4cbbf864cb6ee9e0a20a02ea341c284a64fb`
(`measure.sh`), `85d528c949557fe897c15d79949499986038a9f941b167cf2f94c1b4d1330ef4`
(`calib.sh`) and `e9d00a99b3efadc0b549c59d14f0d0d0e228fba0dcc2b4de68b0e1486c363118`
(`run.sh`). Corrected: SHA-256
`57388c4f5b516209c4b8456f4b3f880061738f565e5bd3bf096a22b60eee3364`
(`measure.sh`), `c1075a6381b267b61b47f471b02ed804d23bfeef1def4476035ec0a0f4765c61`
(`calib.sh`) and `5065a0a9181de44bcad7ad9f93663ffa05436c4e7c657c6b1366315e8c83b6de`
(`run.sh`).

Check on the Linux test VM, with a stub `cargo` that prints a windows line
or not and exits 0 or 1, and a stub `paplay` that can fail after a delay
(the scripts and their output are in the ignored
`call-audio-2026-12-06-control/`: `vm-fixtest2.sh`, `vm-fixtest3.sh` and
`vm-script-test-2.log`):

| Case | As committed at `00183ca` | Corrected |
| --- | --- | --- |
| `measure.sh base`, test passes with 12 windows | exit 0 | exit 0 |
| `measure.sh base`, test passes with no windows line | exit 0 | exit 4, `NO_VALID_WINDOWS` |
| `measure.sh base`, test passes with 0 windows | exit 0 | exit 4, `NO_VALID_WINDOWS` |
| `measure.sh base`, test fails | exit 1 | exit 1 |
| `measure.sh base`, no speech files | exit 0 | exit 3, `PLAYBACK_FAILED`, no test started |
| `measure.sh base`, `paplay` fails after 3 s | exit 0 | exit 3, `PLAYBACK_FAILED` |
| volume samples written after their run, of 5, in each `measure.sh` case | 5 | 0 |
| `calib.sh` | `CALIB_DONE`, exit 0 | `CALIB_DONE`, exit 0, the same levels (active RMS -29.3 and -39.4 dBFS) |
| `calib.sh`, no speech files | exit 3, `CALC_FAILED` | exit 3, `PLAYBACK_FAILED` |
| `calib.sh`, `paplay` fails after 3 s | exit 3, `CALC_FAILED` | exit 3, `PLAYBACK_FAILED` |
| `calib.sh`, `paplay` fails after 0.2 s | exit 3, `CALC_FAILED` | exit 3, `PLAYBACK_FAILED` |

After every case the saved defaults were `auto_null`, no test `paplay`
or test sink was left, and, in `vm-fixtest2.sh`, the unrelated process
stayed alive. The stub `paplay` plays nothing before it fails, so the
earlier `calib.sh` failed on the silent capture too. In `vm-fixtest2.sh`
the stub was not on the `PATH` of `calib.sh`, which does not read
`env.sh`; the two `calib.sh` rows with a failing `paplay` come from
`vm-fixtest3.sh` (`vm-script-test-3.log`), which puts it there.

Check of `run.sh` on Windows (Git Bash), with stub programs in place of
`duckprobe` and the test binary (output in the ignored
`call-audio-2026-12-06-control/runsh-stub-test.log`):

| Case | As committed at `00183ca` | Corrected |
| --- | --- | --- |
| spaces in `PROBE`, `CHECKOUT` and the relative `OUT`; every step exits 0 | exit 0, no log written (`ambiguous redirect`) | exit 0, the three logs in `OUT` |
| the same; the test exits 101 | exit 0, no log written | exit 1 |
| the same; the session list exits 2 | exit 0, no log written | exit 1 |
| the same; the watcher exits 1 | exit 0, no log written | exit 1 |
| no spaces, relative `OUT`; the test exits 101 | exit 0; the watcher's log in the start folder's `OUT`, the other two in `CHECKOUT`'s | exit 1, the three logs in `OUT` |
| `OUT` empty; `OUT` missing | not checked | exit 1; exit 3 |

The review also found limits in the measuring code. That code stays as it
ran, because this report records it and its hashes. What the raw logs
show for each limit:

* `duckprobe` prints a failed setup step (`!! ... failed: HRESULT`) and
  goes on: the Communications category of scenario `p`, and the start of a
  render, capture or loopback stream. None of the 20 logs of the runs and
  the control has that line. Inference: the category of scenario `p` was
  set, because the tone fell by 17.8 dB only while `p` played.
* The loopback decoder reads 32-bit samples as float and other widths as
  16-bit PCM; it does not read the format's subtype or block size. All 11
  watch and control logs show `ch=2 rate=48000 bits=32 tag=0xFFFE`; the
  subtype was not printed. Inference, not checked: the format was 32-bit
  float, because integer samples read as float would not give the steady
  -40.0 dBFS of the runs and of scenario `g`.
* Scenario `p2` sets only the category, as `p` does, so it repeats `p`.
  Scenario `abc` does not check that its capture started. Neither was
  used: the runs used `watch` and `sessions`, the control `g` and `p`.
* `measuring-test.diff` ignores the result of `ducking::opt_out` and does
  not fail when recording and playout never ran together. Both opt-out
  runs (B and CB) logged `DUCK opt_out returned None`, which means that
  nothing failed or that nothing applied; the result cannot tell these
  apart. The tone kept its level also in the runs without the opt-out
  (A and CA), so the conclusion does not depend on it. All six test logs
  have `DUCK recording=true playing=true`, `seen_both=true` and
  `test result: ok`; `an.py` stops with an error when the first line is
  missing.
* `agc_measure_received_level.rs` passes with no valid window; the
  corrected `measure.sh` checks the windows instead (above).

Third correction of 6 December 2026, after the review of commit
`2ef8f15` (scripts only; no measurement was rerun): when `paplay` failed
after the 2 s check, `calib.sh` let its capture run to the 12 s timeout
and `measure.sh` let the test finish; both failed only at cleanup. A stop
signal to `measure.sh` also waited for the test. Now both scripts run the
capture or the test under `timeout`, in the background, and stop it as
soon as the playback loop stops; `timeout` passes the signal to the whole
process group of the step. The status of a stopped step is 3. The test of
`measure.sh` also stops after 300 s. As committed at `2ef8f15`, the
scripts had the corrected hashes of the second correction. Corrected:
SHA-256 `118138949635ef20fb871a044db4c562effaa2c7dcf7a46f0a9e0b9bfac11a52`
(`measure.sh`) and `25cf5dbdf520989c158e61a85ab00e040e1ecc4fa04b2799931eeaf664573c09`
(`calib.sh`).

Check on the Linux test VM, with the stubs of the second correction and a
stub test that takes 20.5 s (`vm-fixtest4.sh`, output in
`vm-script-test-4.log`, both in the ignored
`call-audio-2026-12-06-control/`):

| Case | As committed at `2ef8f15` | Corrected |
| --- | --- | --- |
| `measure.sh base`, test passes with 12 windows | exit 0, 15.3 s | exit 0, 15.3 s |
| `measure.sh base`, `paplay` fails 3 s after it starts | exit 3, `PLAYBACK_FAILED`; each test ran to its end (20 or 21 s); 112.7 s in all | exit 3, `PLAYBACK_FAILED`; each test stopped after 1 or 2 s; 16.3 s in all |
| `measure.sh base`, TERM 7 s after the start | exit 130, 15.6 s after TERM | exit 130, 0.1 s after TERM |
| `calib.sh` | `CALIB_DONE`, exit 0, 28.2 s | `CALIB_DONE`, exit 0, 28.3 s, the same levels |
| `calib.sh`, `paplay` fails 3 s after it starts | exit 3, `PLAYBACK_FAILED`, 14.0 s | exit 3, `PLAYBACK_FAILED`, 3.2 s |

After every case no test `paplay`, stub test, `parec` or test sink was
left, and the saved defaults were `auto_null`. A test that runs past
300 s was not tried.

Fourth correction of 6 December 2026, after the review of commit
`3fccbaf` (`calib.sh` only; no measurement was rerun): `calib.sh` ignored
the status of the capture, so a `parec` that wrote enough data and then
failed gave `CALIB_DONE`. A capture that works ends only by its 12 s
timeout, with status 124. Now any other status fails the calibration
(`CAPTURE_FAILED`, exit 3). As committed at `3fccbaf`: SHA-256
`25cf5dbdf520989c158e61a85ab00e040e1ecc4fa04b2799931eeaf664573c09`.
Corrected: SHA-256
`5b6794e60c9f9cdaced9fef68a09cff0aaa360b44b3d7f04e99b2253a91c8fd3`.

Check on the Linux test VM, with a stub `parec` that writes 1000000 bytes
of noise and then exits (`vm-fixtest5.sh`, output in
`vm-script-test-5.log`, both in the ignored
`call-audio-2026-12-06-control/`):

| Case | As committed at `3fccbaf` | Corrected |
| --- | --- | --- |
| the real `parec` | `CALIB_DONE`, exit 0 (active RMS -29.3 and -39.4 dBFS) | the same |
| stub `parec` exits 1 | `CALIB_DONE`, exit 0, a level of -4.8 dBFS from the noise | exit 3, `CAPTURE_FAILED`, status 1 |
| stub `parec` exits 0 before the timeout | `CALIB_DONE`, exit 0, -4.8 dBFS | exit 3, `CAPTURE_FAILED`, status 0 |

After every case no test `paplay`, `parec` or test sink was left, and the
saved defaults were `auto_null`.

Third rerun on 6 December 2026, after the review of commit `62c6997`
(device choice only; no measurement was rerun). Two findings:

* A stream that the proxy found initialized skipped the check of the
  chosen device. libwebrtc's Windows module (`webrtc-sdk/webrtc` a545de4,
  `audio_device_core_win.cc`) clears that state on each `StopPlayout` and
  `StopRecording`, so a stream that starts again is checked again; the
  proxy got only a comment for this. The fake module clears the state
  in the same way, and a new case removes a chosen device after its stream
  stopped, with a third device at the old index.
* The Windows module lists the endpoints again when it selects an index,
  so a list change after the proxy's reading could open another device.
  The proxy now reads the GUID at the selected index again and selects
  again, at most three times, and a choice by GUID goes to the proxy as
  the GUID (`ChoosePlayoutDeviceById`, `ChooseRecordingDeviceById`). A list
  that changes and changes back between the two readings is still not
  seen (ADR-0043 records this limit).

Source: `third_party/webrtc-sys-0.3.54/src/adm_proxy.cpp` SHA-256
`d464891cb77b95d6818caccb8e338e1f29a9d17858ebc1e2afcfebc9e3c5cf9a`,
`third_party/webrtc-sys-0.3.54/include/livekit/adm_proxy.h` SHA-256
`afcb6fe00880d4fbaca69c8480ba4b6b3f36faac95b312f3fdefe97d1ac410c6`,
`third_party/webrtc-sys-0.3.54/src/audio_device_controller.cpp` SHA-256
`ab2067ac4fbad509706b158dedc7352eced87804c2bf9c72c5bdd5f06b1e5da7`,
`third_party/webrtc-sys-0.3.54/src/adm_device_choice_check.cpp` SHA-256
`0e5b435a2a264b58a24b768e1111fdc820ea91b646f26c280a9920ef421cbae4`,
`crates/call-worker/src/native_volume_tests.rs` SHA-256
`54e128a4e88dea2748e38ec702244281e229e543c801da57109a0cf0208f5932`.
Logs `fix-retry-*.log` and `control-*.log` are in the ignored
`call-audio-2026-12-06-control/`.

With the commands of the first table:

| Command | Exit | Result |
| --- | --- | --- |
| `cargo fmt --all -- --check` | 0 | no change |
| the test command, three runs | 0 | 351 passed, 4 ignored each time |
| the clippy command | 0 | no warning |
| the test command with `-- --ignored chosen_microphone --nocapture` (opens the microphone) | 0 | 1 passed: recording opened in each of 3 rounds, of 3 microphones |

The device test with the real platform module, which chooses a speaker
and a microphone by their GUIDs and so goes through the new choice by ID,
passed in each of the three runs.

Controls, each with one line changed on purpose and the file restored
after it (same SHA-256 as above), with the filter
`given_a_chosen_device_that_is_gone`:

| Change | Exit | Result |
| --- | --- | --- |
| no re-read in `SelectPlayoutById` | 101 | failed at the warm-up: "another speaker opened when the list changed during the selection" |
| no re-read in `SelectRecordingById` | 101 | failed at the warm-up: "another microphone opened when the list changed during the selection" |
| the fake keeps its initialized state after a stop | 101 | failed at the warm-up: "playout started again with the chosen speaker gone" |
| no check in `SwitchPlayoutMode` | 101 | failed at the warm-up: "a stream opened on another device" (an older case, at the release and acquire of the platform module) |
| the same, with only the new restart case in the check's list | 101 | failed at the warm-up: "playout started again with the chosen speaker gone" |
| no check in `SwitchRecordingAdm` | 0 | passed (see below) |

Superseded by the correction below; kept as written at `1f15abe`. The
last control cannot fail through the proxy's calls: `recording_` is
set only while the platform module records, and each switch that makes it
unavailable sets `recording_` to false, so no switch that brings it back
reaches the checked branch. The check there is defensive. After the
controls, the check passed again on the source above.

Correction of 6 December 2026, after the review of commit `1f15abe`: the
explanation of the last control above is not exact. `StartRecording` sets
`recording_` whenever the platform module is the recording module, also
when the start fails (a chosen microphone that is gone), and a failed
selection in `SwitchRecordingAdm` leaves it set. The result holds for
another reason. `SwitchRecordingAdm` runs only when the recording module
can change: `set_recording_enabled` with a new value, the first
`AcquirePlatformAdm` and the last `ReleasePlatformAdm`. Each call that
leaves the platform module unavailable for recording sets `recording_` to
false, and `StartRecording` cannot set it while the module is unavailable,
so a call that makes the module available again always finds it false.
The check in that branch is a second guard.

A new case, `MicrophoneGoneWhileRecording`, removes the chosen microphone
while it records, switches recording off and on, lets the engine's next
start fail (which leaves `recording_` set), releases and takes the
platform module again, and switches recording off and on again. Nothing
opens, although the module's old index now names another microphone, and
the microphone opens again when it comes back. Source:
`third_party/webrtc-sys-0.3.54/src/adm_device_choice_check.cpp` SHA-256 `3ee9e4d45d86fabbe201a4b8522917ac4c9dba178e9d1ae5b2b035dbce72f7a0`,
`crates/call-worker/src/native_volume_tests.rs` SHA-256 `d7c48aca7d319707d1593b67b5b4c0b60eb8449a0d19192e2346e3844469c629`; the
other files as above.

With the commands of the first table:

| Command | Exit | Result |
| --- | --- | --- |
| `cargo fmt --all -- --check` | 0 | no change |
| the test command, three runs | 0 | 351 passed, 4 ignored each time |
| the clippy command | 0 | no warning |

The ignored microphone tests were not run again: this change adds a case
to the fake-module check only.

Controls with the filter `given_a_chosen_device_that_is_gone`, each with
`third_party/webrtc-sys-0.3.54/src/adm_proxy.cpp` changed on purpose and restored after it (same
SHA-256 as above; logs `control2-*.log`):

| Change | Exit | Result |
| --- | --- | --- |
| none, before the controls | 0 | passed |
| no check in `SwitchRecordingAdm` | 0 | passed: the branch is not reached with `recording_` set |
| no clearing of `recording_` in `SwitchRecordingAdm` | 0 | passed: the check held |
| neither the check nor the clearing | 101 | failed at the warm-up: "recording started again with the chosen microphone gone" |
| none, after the controls | 0 | passed |

Added after the review of `cfbdb2a`: so the new case does not test the
check in `SwitchRecordingAdm` alone. No call of the proxy reaches that
branch with `recording_` set, so no case can; the case fails only when
the check and the clearing are both gone.

Fourth rerun on 6 December 2026, after the review of commit `cfbdb2a`
(device choice only; no measurement was rerun). Correction of the third
rerun and of the ADR-0043 text: they said that the init opens the device
that the selection keeps. The libwebrtc source (`webrtc-sdk/webrtc`
a545de4, `audio_device_core_win.cc`) shows that `InitPlayout` and
`InitRecording` call `InitSpeakerLocked` and `InitMicrophoneLocked`, which
list the endpoints again and open the device at the selected index in that
new list. So one list change between the proxy's re-read and the init
could open another device. Also, the re-read compared only the GUID at the
index, so a second device that got the chosen GUID during the selection
was not seen. The proxy now:

* finds the chosen GUID again after each selection: the one device with it
  must be at the selected index, so a second device with the GUID fails
  the selection;
* finds it again after each init (`InitPlatformPlayout`,
  `InitPlatformRecording`); if the one device with it is not at the
  selected index, it stops the stream, which clears the init before
  anything plays or records, and selects and initializes again, at most
  three times.

A list that changes and changes back between the init's listing and the
proxy's next listing is still not seen (ADR-0043 records this limit).

Source: `third_party/webrtc-sys-0.3.54/src/adm_proxy.cpp` SHA-256
`4bd0bb9f61b9d659eea5015406d2812369a012d3359d8acd0c3c5d7794ce0d7f`,
`third_party/webrtc-sys-0.3.54/include/livekit/adm_proxy.h` SHA-256
`725d2cdd19a37fadb81d879d53b4420f7cfacba7eb3e73283a2d20d2e1c0b749`,
`third_party/webrtc-sys-0.3.54/src/adm_device_choice_check.cpp` SHA-256
`dea05231d46ede481f0d2beb6ed5c6c218949c365704a1a9567a717254d9927a`,
`crates/call-worker/src/native_volume_tests.rs` SHA-256
`77c87781e9092b684b2935d9671d5349add544a85cd3e04462f0ef8c1d09d1b2`;
`third_party/webrtc-sys-0.3.54/src/audio_device_controller.cpp` as above.
Logs `fix4-*.log` and `control3-*.log` are in the ignored
`call-audio-2026-12-06-control/`.

Two cases were added to the fake-module check. In
`ListChangesDuringTheInit` a device comes while the module opens a stream: with one change the chosen
device opens, and with a change at each init nothing stays open or starts.
(Clarified after the review of `3ae3372`, see the fifth rerun: each of
those inits opens the device at the old index, and the proxy stops it
before any start.)
In `SecondDeviceGetsTheChosenGuid` a second device gets the chosen GUID
during a selection or an init: nothing is chosen and nothing stays open,
also when the module opened the chosen device itself, and the chosen
device opens when its GUID is unique again. With the commands of the
first table:

| Command | Exit | Result |
| --- | --- | --- |
| `cargo fmt --all -- --check` | 0 | no change |
| the test command, three runs | 0 | 351 passed, 4 ignored each time |
| the clippy command | 0 | no warning |
| the test command with the filter `given_chosen_devices_when_the_voice_engine` and `--nocapture` | 0 | 1 passed: 3 speakers and 3 microphones in each of 3 rounds |
| the test command with `-- --ignored chosen_microphone --nocapture` (opens the microphone) | 0 | 1 passed: recording opened in each of 3 rounds, of 3 microphones |

Controls with the filter `given_a_chosen_device_that_is_gone`, each with
`third_party/webrtc-sys-0.3.54/src/adm_proxy.cpp` changed on purpose and
restored after it (same SHA-256 as above):

| Change | Exit | Result |
| --- | --- | --- |
| no check after the init in `InitPlatformPlayout` | 101 | failed at the warm-up: "another speaker stayed open when the list changed during the init" |
| no check after the init in `InitPlatformRecording` | 101 | failed at the warm-up: "another microphone stayed open when the list changed during the init" |
| `SelectPlayoutById` checks only the GUID at the index | 101 | failed at the warm-up: "a device was chosen while a second device got its GUID" |
| `SelectRecordingById` checks only the GUID at the index | 101 | failed at the warm-up: "a device was chosen while a second device got its GUID" |
| no check after the selection in `SelectPlayoutById` | 101 | failed at the warm-up: "a stream opened on another device" (`ListChangesDuringTheSelection`: the check after the init closed each wrong device again, but the case counts the opens) |
| none, after the controls | 0 | passed |

The controls of the third rerun and of its correction ran on the earlier
source, before the check after the init.

Fifth rerun on 6 December 2026, after the review of commit `3ae3372`
(device choice only; no measurement was rerun). One clarification, one
correction of ADR-0043 and one code change:

* Clarification of the fourth rerun: "nothing stays open or starts" is the
  state at the end of the case. When the list changes during an init,
  that init has already opened a stream on the device at the old index:
  `InitPlayout` and `InitRecording` call `IAudioClient::Initialize` on it
  (`webrtc-sdk/webrtc` a545de4, `audio_device_core_win.cc` lines 1966 and
  2253). They do not start it: the module calls `Start` on the audio
  client only in `DoRenderThread` and `DoCaptureThread` (lines 2751 and
  3161), which `StartPlayout` and `StartRecording` begin. The proxy stops
  a stream that fails the check before `InitPlatformPlayout` or
  `InitPlatformRecording` returns, and the module refuses `StartPlayout`
  and `StartRecording` for a stream that is not initialized (lines 2478
  and 2326), so no sound plays or is recorded on that device. In the
  fake check, each such init opens the other device, and the case checks
  the state at its end. Whether Windows shows the other device as in use
  during that open (for example its microphone indicator) was not
  measured. ADR-0043 and the patch notes now say this.
* Correction of ADR-0043: a Consequences sentence could be read as call
  sound moving to the communications device. With no choice the call uses
  the console default; a user who wants the communications device chooses
  it.
* `set_playout_device_by_guid` and `set_recording_device_by_guid`
  (`third_party/webrtc-sys-0.3.54/src/audio_device_controller.cpp`) also
  took an `index:` ID and a device name, and chose by index through
  `ChoosePlayoutDevice` or `ChooseRecordingDevice`. So a caller that kept
  such an ID could choose another device after a list change. They now
  take a GUID only and give it as it is to `ChoosePlayoutDeviceById` or
  `ChooseRecordingDeviceById`; they refuse an empty ID, an `index:` ID and
  a name. A selection by index stays with `set_playout_device` and
  `set_recording_device`. The call worker sent neither to them: LiveKit
  0.11.0's `PlatformAudio` sends a listed `index:` ID to the by-index
  setters, and the worker chooses only listed IDs, which are GUIDs on
  Windows; on Linux it makes no choice through libwebrtc.

The real-device test `given_chosen_devices_when_the_voice_engine_starts_and_stops_then_playout_opens_and_all_is_released`
now also checks that `index:0` and the name of the first device are
refused as IDs while devices are listed.

Source: `third_party/webrtc-sys-0.3.54/src/audio_device_controller.cpp`
SHA-256
`ac531cdf3d1fb22fb278fd0e8c1044883eec1506c81b86129e5bc5b01b5b48e5`,
`crates/call-worker/src/native_volume_tests.rs` SHA-256
`58bcae3344b34ce9a3ddd3c6255adfede31b1712766950eabb840630f3f2db2b`;
`third_party/webrtc-sys-0.3.54/src/adm_proxy.cpp` unchanged (SHA-256 as
in the fourth rerun). Logs `fix5-*.log` and `control5-*.log` are in the
ignored `call-audio-2026-12-06-control/`. With the commands of the first
table:

| Command | Exit | Result |
| --- | --- | --- |
| `cargo fmt --all -- --check` | 0 | no change |
| the test command, three runs | 0 | 351 passed, 4 ignored each time |
| the clippy command | 0 | no warning |
| the test command with the filter `given_chosen_devices_when_the_voice_engine` and `--nocapture` | 0 | 1 passed: 3 speakers and 3 microphones in each of 3 rounds |
| the test command with `-- --ignored chosen_microphone --nocapture` (opens the microphone) | 0 | 1 passed: recording opened in each of 3 rounds, of 3 microphones |

A first run of these checks found the new assertions not formatted
(`cargo fmt` exit 1; the other checks passed). The logs of that run are
in `fix5-first/`; the table above is the run after `cargo fmt --all`.
These checks ran on Windows only; Linux was not rerun.

Controls with the filter `given_chosen_devices_when_the_voice_engine`,
each with `third_party/webrtc-sys-0.3.54/src/audio_device_controller.cpp`
replaced on purpose and restored after it (same SHA-256 as above):

| Change | Exit | Result |
| --- | --- | --- |
| the controller of `3ae3372` | 101 | failed: "speaker index:0" (`index:0` was taken) |
| the controller of `3ae3372` with its `index:` branch refusing, so only its name fallback is left | 101 | failed: "speaker 0 by name" (the name was taken) |
| none, after the controls | 0 | passed |

## Limits

* No call between two clients was run, and nothing was judged by ear.
* The Windows runs used the owner's devices and ran outside the call
  AppContainer. macOS was not tested.
* No API reads back the device that the platform module uses. The device
  test checks that playout opens on the kept choice after the engine's
  start, not on which endpoint; the endpoint comes from runs PA and PB.
  The fail-closed path is tested against a fake platform module only; no
  real device was removed during a run, and no real device list changed
  during a selection or an init, so the checks after a selection and after
  an init were not tried on real endpoints.

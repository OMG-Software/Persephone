# Add background blur, backgrounds, colour filters and a mirrored preview to call video

* Status: proposed
* Deciders: project owner
* Date: 2026-11-26

Technical Story: on 26 November 2026 the owner asked for background blurring
and effects on the call video, and chose the options recorded under "Owner
choices" below.

## Context and Problem Statement

The call worker reads the camera, makes one I420 picture of at most 640x360
from each camera frame, and gives that picture to the own preview (tile 0)
and to the SFU (ADR-0048, `CameraFeed::frame` in
`crates/call-worker/src/session.rs`). The page never has the camera stream.
It gets bounded RGBA pictures only, and it decodes no video (ADR-0003,
ADR-0004). Browser features that process a camera track in the web view
therefore cannot be used.

Background blur and background replacement need a person mask for each
picture. That needs a segmentation model. Nothing in `Cargo.lock` does
segmentation.

Facts on 26 November 2026:

* `tract-tflite` describes itself as "unimplemented". tract reads ONNX and
  NNEF. A TFLite model must be converted to ONNX before tract can load it.
* Google's MediaPipe Selfie Segmenter has a square (256x256) and a landscape
  (144x256) model. Its model card gives the licence as Apache-2.0.
* `onnx-community/mediapipe_selfie_segmentation_landscape` on Hugging Face
  has `onnx/model.onnx` (float32, 462 kB) and smaller float16 and quantized
  copies. It is tagged Apache-2.0. Its input is 256x144 pixels scaled to 0..1,
  and its output is called `alphas`. The page does not state the source file
  or the conversion tool.
* The owner did not yet allow the download of the model or of the tract
  crates. Nothing in this change measures tract, the model, or their speed.

Where do the effects run? How does the preview match what others see? How
does the client fail when an effect cannot run?

## Decision Drivers

* Others see exactly what the own preview shows.
* An effect that cannot run never sends the background that the user chose to
  hide.
* The page stays keyless and decodes nothing. The worker gets no new
  authority: no file, network or device access for the effects.
* Bounded memory and work per picture. No new thread and no new queue.
* Closed sets and bounded values, checked in every process that receives
  them.
* The same behaviour on Windows, Linux and macOS.

## Considered Options

* Process the I420 picture in the call worker, before the preview and the SFU
  get it.
* Process the pictures in the page.
* Use the operating system's camera effects only (Windows Studio Effects,
  macOS Video Effects).
* For segmentation: tract with an ONNX model embedded in the worker;
  ONNX Runtime through `ort`; own inference code for one fixed model.

## Decision Outcome

Proposed option: "Process the I420 picture in the call worker", with tract and
an embedded ONNX model as the later segmenter (owner choice).

### Effects

* **Background**: one of
  * none;
  * blur behind the person, with a strength from 10 to 100 percent in steps
    of 10 (owner choice: a slider). The page offers 50 percent first;
  * one of four pictures: Dusk, Sea, Forest and Studio. The worker draws them
    from code (gradients and soft shapes). They are not image files, so no
    image decoding and no picture licence is needed.
* **Colour filter**: none, greyscale, warm, cool or brighten (lifts dark
  parts of the picture).
* **Mirror own preview**: the page shows tile 0 mirrored, with CSS only.
  Others see the picture as it is. The page mirrors tile 0 already
  (`tileLayout` in `frontend/src/video.ts`), so the choice is on by default
  and the current preview does not change; the user can turn it off.
* The background applies first, then the colour filter. Both work on the I420
  picture after it is scaled to fit 640x360. The worker converts that same
  picture for tile 0 and sends it to the SFU.

### Segmenter

* `crates/call-worker/src/segmenter.rs` is the interface: one person mask for
  one picture, 0 for background and 255 for the person, at most 640x360.
  `effects.rs` scales the mask to the picture and composites. Neither has
  LiveKit or OS types.
* The first change had no segmenter: `segmenter::available()` was `false`, so
  blur and pictures could not run. The amendment of 30 November 2026 adds one.
* `FromWorker::Devices` ends with `background_effects`. The page offers blur
  and pictures only when it is `true`. Otherwise it says why.

### Failing closed

* A camera start with an effect that needs the mask, while no segmenter is
  available, leaves the camera off. The worker reports
  `CameraState::EffectUnavailable`. Audio goes on.
* A `SetVideoEffect` that the worker cannot apply is refused. The old effect
  stays, and the worker answers `VideoEffect { effect: <old>, refused: true }`.
* For the later segmenter: a picture without a mask is dropped, so the remote
  members keep the last processed picture. After 15 pictures without a mask
  in a row (about one second) the worker stops the camera as for a camera
  failure, with `EffectUnavailable`.
* A picture larger than 640x360 is refused by the effects code itself. This
  repeats the scaling limit.
* With no effect, a picture goes out as it is and does not pass through the
  effects code. So a picture that the effects code does not take (a side of 1
  pixel after scaling) is still sent then. With an effect, it is dropped.

### Limits and cost

* Only the own camera picture is processed. Remote video and the screen share
  are not.
* The blur is a box blur of three passes in each direction, so its cost does
  not depend on the strength. The radius is `strength x width / 3200` pixels:
  2 to 20 pixels at 640 wide.
* The worker keeps its scratch planes and the drawn background for the
  current picture size, at most about 1.4 MB, and makes them again only when
  the size changes.
* The effect is shared with the capture thread through one atomic value. The
  frame callback reads it for each picture. No lock and no queue are added.

### Protocol (wire version 15)

* A video effect is three bytes: the background kind (0 none, 1 blur,
  2 picture), its value (0 for none, the strength for blur, the picture
  number 1 to 4) and the filter (0 to 4). Decoding refuses any other value.
* `Join` ends with the video effect.
* `ToWorker::TestDevice` ends with the video effect that a camera test starts
  with. The worker sets it before the camera opens and answers
  `FromWorker::VideoEffect` then. When the worker accepts it, the first
  picture has it; when the worker refuses it, the test starts without an
  effect (see below). A sound test must send no effect; decoding refuses
  another.
* `ToWorker::SetVideoEffect` (tag 19) changes it in a running call or in a
  camera test. The worker answers `FromWorker::VideoEffect` (tag 24) with the
  effect in use and whether the request was refused.
* In a call, a full worker queue does not end the call: the core keeps the
  newest effect and sends it again later, and the mirror changes at once. A
  camera-on, also after a portal request, first sends the newest effect: one
  that the call task has not read yet, or one that waits for room. When it
  still cannot go, the call ends, so the camera never starts before an effect
  that was asked earlier.
* `CameraState::EffectUnavailable` is 4.
* `FromWorker::Devices` ends with `background_effects` (one byte, 0 or 1).

### Core, host and page

* The effect and the mirror choice are part of the call device record
  (`persephone.call_devices.v1`, fields `effect` and `mirror`). A record
  without them reads as no effect and a mirrored preview.
* The command `call_video_effect` sets the background, the blur strength, the
  filter, the mirror, or any of them (the amendment of 30 November 2026 split
  the effect into three fields; at first the effect was one value). A field
  that is not sent keeps its saved value. Each window sends only the field
  that the user changed, so its own copy of the other fields, which the other
  window may have changed since, is never sent. The core saves the
  change for later calls, then applies the saved effect and mirror to a
  running or joining call and to a running camera test. It refuses a value
  outside the closed sets and a command with neither field, and a failed
  save changes nothing; both windows then put their controls back to the
  saved values. The call window's panel takes the newest answer for each
  part apart, so a failed effect goes back also when a mirror change was
  sent after it. The main window and the call window may call it; the call
  window's device panel (ADR-0065) shows the same controls as the settings.
* The core numbers each effect request. A join reads that number before it
  reads the record, and an effect asked after that read replaces the saved
  one, also when it was asked before the join took the call slot (for
  example during the proxy question). So no change is lost during a join.
* A camera test starts with the saved effect in `TestDevice`, so the settings
  preview never shows a picture without an effect that can run. Later
  changes go as `SetVideoEffect`. When the worker refuses the saved effect
  (it needs the person mask), the test shows the camera without an effect
  and its status says why. A join keeps the camera off in that case, because
  others would see the picture; the test publishes no track, its pictures
  go only to the local preview, and it is there to check the camera.
* The call status carries `effectRefused` (the worker refused the newest
  effect change of this call) and `mirror` (from the record at the join, then
  each change). The device test status carries `effectRefused` too, while a
  camera test runs. The worker answers after the command's reply, so the page
  shows a refusal from these statuses, never from the reply. The main window
  and the call window show the own tile from `mirror`, so neither reads the
  record during a call.
* The page offers blur and the pictures only when the device list's
  `backgroundEffects` is true. It was false until the segmenter step, and the
  page then showed a note in their place; it is `true` since the amendment of
  30 November 2026. The call window's effect saves go into the same
  queue as its device saves, because both change the same record.

### Later step: the segmenter

Owner choice: tract with the MediaPipe Selfie Segmenter (landscape) in ONNX
form, embedded in the worker binary, so the worker opens no file for it. That
step needs, before any code:

* the owner's approval to download the model and the tract crates;
* the model's source: convert Google's file with a recorded tool and version,
  or record why the `onnx-community` copy is used, and pin its SHA-256;
* a measurement on each OS: model load time, operator support, and the time
  for one mask at 256x144 on the capture thread at 15 pictures per second;
* the tract dependency tree through the dependency audit and the licence
  list, and the model's Apache-2.0 notice in the third-party notices;
* a containment check on each OS: whether tract starts threads or makes
  calls that the call profiles refuse;
* a rule for a change of one field of the effect. The effect part of
  `call_video_effect` sends the background, the blur and the filter
  together. So a window with an old copy that changes only the filter sends
  its old background again, and can undo a background chosen in the other
  window. Send each field alone, or read the record before an effect save.
  This build offers only no background, so it cannot happen yet. (Done: each
  field is sent alone, see the amendment of 30 November 2026.)

This record is then amended with the results.

### Amendment, 30 November 2026: the segmenter

The status stays proposed. The project owner approved two downloads in chat on
30 November 2026: `tract-onnx` with the crates that it needs, and the one file
`onnx/model.onnx` of
`onnx-community/mediapipe_selfie_segmentation_landscape`. Nothing else was
downloaded. This amendment records what was built, what was measured on
Windows and what is still open. It replaces "This change has no segmenter" in
the Segmenter section: `segmenter::available()` is now `true` when the model
loads, and `segmenter::open()` gives a segmenter.

**Dependency.** `crates/call-worker` has `tract-onnx =0.23.10` with
`default-features = false`, and no other crate has it.

* 0.23.10 was published on 5 November 2026. It is the newest release that is at
  least 14 days old on 30 November 2026 (0.23.11 came on 27 November). Its
  `rust-version` is 1.91; the workspace has 1.99.
* No optional feature is on, so none needs a reason.
  * `tract-onnx` has `transformers` (language-model operators, default) and
    `getrandom-js` (browser only). The model needs neither.
  * `tract-core` has `deploy` (reads a configuration file), `complex` and
    `paranoid_assertions`. All are off.
  * `tract-linalg` has `multithread-mm`, which adds `rayon` and a thread pool.
    It stays off on purpose (ADR driver: no new thread). `rayon` is not in the
    worker's dependency tree.
* A dev-dependency `sha2 =0.11.1` (no default features) checks the model's
  SHA-256 in a test. `persephone-core` has the same version, so it adds no
  crate.
* A smaller entry point was considered: convert the model once to NNEF and load
  it with `tract-nnef`. It saves about two of the 37 new crates (`tract-onnx` and
  `tract-hir`), because `tract-onnx` needs `tract-nnef` and the ONNX operators in
  NNEF may need `tract-onnx-opl` anyway. It also needs a conversion run with a
  recorded tool, and a second file whose hash must be kept. It was not done.
* `Cargo.lock` gains 41 packages. 37 of them are in the build on Windows;
  `borsh`, `borsh-derive`, `crunchy` and `xattr` are in the lock only. No
  existing package changed its version (checked package by package against the
  lock before the change). Three crates now have a second version next to an
  existing one: `bit-set` 0.11.1, `bit-vec` 0.10.2 and `string-interner` 0.20.0.
  Three existing lock lines changed only to name the version they use.
* Two of the new crates have a build script: `tract-linalg` (it makes kernels
  with `minijinja`, a build dependency only) and `matrixmultiply`. Neither calls
  a program or the network.
* Licences: every new crate offers MIT or Apache-2.0 (`anymap3` also offers
  BlueOak-1.0.0; `borsh-derive` and `minijinja` are Apache-2.0 only). Both are
  in `tools/about.toml`, so it needs no change. `cargo about` was not installed
  on the machine, so the release run has not been tried.

**Model.** `third_party/mediapipe-selfie-segmenter/model.onnx` (462338 bytes,
SHA-256 `7a0adcfd…872d24`, Apache-2.0 by the model card). The README there has
the full URL with the commit `2497d5bec26c626c7b3c4edc6e1fefc21b64f6c3`, the
date, the licence text and the reason for the `onnx-community` copy: converting
Google's TFLite file needs a download and a tool chain that the owner did not
approve. The repository does not say which converter made the file, and no
output was compared with Google's file.

* Input `pixel_values`, `[batch_size, 3, 144, 256]`, float32, RGB planar, 0 to 1.
* Output `alphas` (graph node `/Sigmoid_2`), `[batch_size, 1, 144, 256]`,
  float32, 0 to 1. The model card's example keeps the person where the value is
  high.
* The file names its batch size `batch_size`. The worker sets it to 1 when it
  loads the model, so all shapes are fixed and tract plans every buffer then.
* The worker embeds the file with `include_bytes!`. A test checks its SHA-256.
  The worker opens no file for it.

**Segmenter.** `segmenter.rs` makes one mask in four steps on the capture
thread. It scales the I420 picture to 256x144 (bilinear, edges repeated, aspect
ratio not kept), converts it to RGB (BT.601, limited range, the inverse of the
conversion in `effects.rs`), runs the plan, checks the answer (one input-sized
shape, every value finite) and writes it into `Mask` as 0 to 255. Any other
result gives `false`, so the picture is dropped. `effects::Planes` has read-only
accessors for its size and planes; its write access is still private.

* The plan is parsed and optimised once for the process (`OnceLock`), which also
  keeps a failure. Each feed has its own state and its own input tensor. tract
  allocates inside a run (activations and the output); that was not removed.
  The segmenter's own tensor is not made again for a picture.
* The model loads before each worker mode's event loop, on a blocking thread
  (`segmenter::prepare`): at the join, at the start of a camera test, and
  beside the camera list in `ListDevices`. It takes about 50 to 80 ms on the
  measured machine. `segmenter::available()` is whether it loaded, so a model
  that does not load refuses blur and the pictures, `Devices` reports no
  background effects, and a camera that needs one stays off
  (`EffectUnavailable`). The load also makes one feed state and input tensor
  and counts as failed without them. `begin_camera` on the event loop only
  checks `available()`. When the camera's effect needs a mask, the camera's
  open thread makes the feed's state and tensor (not timed) before the
  camera starts, and the open fails with `EffectUnavailable` without them. A
  camera with another effect makes no segmenter at its start. Its feed opens
  one on the capture thread at the first picture whose effect needs a mask
  (a later `SetVideoEffect`), and tries once: after a failed open it drops
  each picture that needs a mask.
* After 15 pictures in a row that needed a mask and got none (a failed open
  or failed masks), the feed tells the event loop once, on the channel that
  a capture failure uses. The event loop stops the camera as for a capture
  failure and reports `EffectUnavailable`. A mask, or an effect that needs
  none, starts the count again. The camera test does not use this rule: its
  pictures go only to the local preview, and it ends after 30 s.

**Threads, files and the network.** The worker's code path was read in the
sources of `tract-core`, `tract-data`, `tract-linalg`, `tract-hir`,
`tract-onnx`, `tract-onnx-opl`, `tract-nnef` and `tract-extra` 0.23.10.

| Item | Finding |
| --- | --- |
| Threads | tract starts a thread only in `tract-core/src/lanes.rs` (`LanedRunnable::wrap`, thread `tract-lanes`) and in the `multithread-mm` pool of `tract-linalg`. The worker uses neither. The default executor is single-threaded. A run of the measurement test, sampled every 20 ms, showed at most 2 threads (the test's main thread and its test thread), so tract started none. |
| `rayon` | Not in the dependency tree. |
| Files | `model_for_read` on the embedded bytes opens no file. `tract-onnx` maps a file only for a model path or an external data file, and this model has none. `tract-linalg/src/cache.rs` reads CPU cache sizes on the first matrix product: Linux reads `/sys/devices/system/cpu/cpu0/{cache,topology}`, and `/proc/device-tree` or `/sys/firmware/devicetree/base` when there is no L3 cache; Linux on aarch64 also reads `/proc/cpuinfo`; macOS calls `sysctlbyname("hw.…")`. Every failure is ignored and uses a default. |
| Processes | On Windows, the same cache probe starts `wmic` (`std::process::Command`). `wmic.exe` is not on the Windows 11 build that was measured (so it was not seen to run), but it is on older builds. The call profiles must refuse that start, and the probe must treat the refusal as a missing value; this is not tested. See "To check on each OS". |
| Network | None in any of the crates read. |
| Environment | tract reads `TRACT_*` variables (cache size and similar) through `tract-data` knobs, and `TRACT_CONFIG` only with the `deploy` feature. The worker sets none of them. |

**Measurement on Windows, 30 November 2026.** Release profile (`cargo test
--release -p persephone-call-worker -- --ignored --nocapture measure_mask_time`,
an ignored test in `segmenter.rs`). AMD Ryzen 7 9800X3D (8 cores), Windows 11
build 26300, rustc 1.99.1. 600 pictures of 640x360 (changing content), the first
one counted apart. The mask step includes the scaling and conversion, the run
and the write into `Mask`.

| Run | Model load | First mask | Mean | p50 | p95 | Max |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | 54.8 ms | 9.4 ms | 4.55 ms | 4.29 ms | 5.96 ms | 16.97 ms |
| 2 | 53.9 ms | 9.5 ms | 4.26 ms | 4.13 ms | 5.51 ms | 8.18 ms |
| 3 | 48.7 ms | 9.8 ms | 4.39 ms | 4.24 ms | 5.73 ms | 7.64 ms |
| 4 (same build, with the blur step added to the test) | 52.3 ms | 8.9 ms | 6.56 ms | 6.50 ms | 9.35 ms | 14.80 ms |
| 5 | 88.6 ms | 16.4 ms | 6.88 ms | 6.82 ms | 9.06 ms | 14.59 ms |
| 6 | 48.9 ms | 8.7 ms | 6.81 ms | 6.75 ms | 8.74 ms | 11.55 ms |
| earlier, while a build ran on the same machine | 83.0 ms | 16.4 ms | 9.98 ms | 9.09 ms | 16.00 ms | 30.65 ms |

Runs 4 to 6 also timed `Effects::apply` for a 50 percent blur and the warm
filter on the same pictures: mean 3.99 to 4.09 ms, p95 5.09 to 5.36 ms. The
mask and the blur together take about 11 ms on average. The runs differ by up
to 1.5 times for the same code (runs 1 to 3 against 4 to 6); the cause was not
found (other work on the machine is likely). A first mask costs about twice a
later one, which includes the lazy cache probe of tract-linalg.

The limit for turning the segmenter on was a p95 of 30 ms for one mask. It is
met: the p95 was 5.5 to 9.4 ms in six runs, and 16 ms while a build ran on the
machine. At 15 pictures a second the capture thread has 66 ms for each
picture. The numbers are from one fast machine. Slower machines (laptops, Arm
Macs, older x86-64) were not measured, and neither was any other OS. The mean
and the p95 must be measured on each OS before the segmenter is trusted
there.

**To check on each OS** (not done here; the lead agent checks Linux on a VM).

* Linux stage 2 (seccomp kill rules, Landlock): run a mask inside the contained
  worker, on x86-64 and on aarch64. Look for a killed worker (`SIGSYS`), a
  refused `openat` of `/sys/devices/system/cpu`, `/proc/device-tree`,
  `/sys/firmware/devicetree/base` or `/proc/cpuinfo`, and any thread start
  (`clone3` returns `ENOSYS`). A denied read must give a default, not an error
  that ends the worker. Run the first mask before and after stage 2.
* macOS Seatbelt: the cache probe calls `sysctlbyname` for `hw.*` values. Check
  that the profile allows it or that a refusal gives a default.
* Windows AppContainer and job: check that the start of `wmic` is refused and
  that the first mask still works. If the worker's job allows one more process,
  `wmic` would run. Prefer a patch of `tract-linalg` (`third_party/` with a
  `PERSEPHONE-PATCH.md`, as for LiveKit) that removes the call, if the probe is
  not refused.

**One-field race.** The effect part of `call_video_effect` no longer sends the
background, the blur strength and the filter together. The command takes four
optional fields: `background`, `blur`, `filter` and `mirror`. A window sends
only the field that the user changed. A field that is not sent keeps its saved
value in the core, as the mirror did. At least one field is needed. A blur
strength that is sent must be 10 to 100 in steps of 10; the host, the core
protocol limits and the core each check it, and each closed set is a type. The
page's parts are `background`, `blur`, `filter` and `mirror`. The saved record
(`persephone.call_devices.v1`) did not change. Without a profile the core merges
a field into the effect asked last (`devices::call_effect`).

**Notices.** `tools/release.py append-notice` writes the Apache-2.0 text of
`third_party/mediapipe-selfie-segmenter/LICENSE` into every platform's notices,
before the libwebrtc texts, and refuses a missing or empty file. That file is
the standard text copied from the `tract-onnx` crate. The model card gives no
copyright line and the repository has no NOTICE file, so none is shown; this
should be checked against Google's own release.

**Open risks.**

* No test shows that the mask follows a real person. The tests check the
  scaling, the colours, the shapes and the checks of the answer. The model card's
  example keeps the person where the value is high. Look at a real camera
  picture before anyone relies on the blur.
* The rule "after 15 pictures without a mask in a row the worker stops the
  camera" in "Failing closed" is built and has a unit test for the count.
  The stop itself goes through the capture failure path, and no test drives
  it with a real camera.
* The model's origin is the `onnx-community` copy; its converter is unknown.
* `wmic` and the file reads above (containment).
* A person at the edge of the picture, several people, a poor light and a
  picture that is not 16:9 were not tried. The segmenter stretches a picture
  that is not 16:9 to 256x144.
* The mask is a privacy aid, not a security control (see "Negative
  Consequences").

### Owner choices

* Effects: background blur, bundled backgrounds, colour and light filters,
  and a mirrored own preview.
* Segmentation: tract with the MediaPipe model.
* Blur control: a slider.
* Control: saved with the call devices, and changeable from the call window.
* Downloads: not yet. Build the parts that need no model first, behind a
  segmenter interface.
* A camera test whose effect the worker refuses: show the camera without an
  effect. The test publishes no track, so only this device shows it.

### Positive Consequences

* Colour filters and the mirror work now on every OS that has a camera.
* The preview is the picture that others get.
* No new secret, process, thread or authority.

### Negative Consequences

* Blur and backgrounds do not work until the segmenter step.
* A new wire version. The core and the worker must come from the same build,
  as before.
* Processing adds work on the camera's capture thread for each picture.
* The effect is a privacy aid, not a security control. A compromised worker
  can send the camera without it. A blurred background can still show light,
  colours and large shapes, and the mask can miss parts of the background.
* Not verified live.

## Pros and Cons of the Options

### Process in the call worker

* Good, because the preview and the SFU get the same picture.
* Good, because the page and the core do not change their media handling.
* Bad, because the work adds to the worker's capture thread.

### Process in the page

* Bad, because the page does not have the camera stream (ADR-0048), and the
  SFU would still get the unprocessed picture.

### Operating system effects only

* Good, because no code is needed.
* Bad, because there is nothing on Linux, no control in the app, and the
  owner asked for effects in the app.

### tract with an embedded ONNX model

* Good, because it is pure Rust, builds from source, and needs no download at
  build time.
* Bad, because it adds a dependency tree to audit.

### ONNX Runtime through `ort`

* Bad, because it takes a prebuilt native library, and the build must never
  download native code.

### Own inference code

* Good, because it adds no crate.
* Bad, because it is a large amount of numeric code to write, test and keep.

## Links

* [ADR-0003](0003-run-untrusted-media-decoding-in-a-webassembly-sandbox.md)
* [ADR-0004](0004-separate-the-key-holding-core-from-the-web-view-process.md)
* [ADR-0048](0048-add-camera-video-to-calls-in-the-call-worker.md)
* [ADR-0059](0059-test-call-devices-show-each-participants-level-and-switch-devices-during-a-call.md)
* [ADR-0060](0060-show-calls-in-a-separate-call-window.md)
* [ADR-0062](0062-set-the-microphone-gain-and-automatic-level-in-calls.md)
* [ADR-0065](0065-choose-the-large-video-and-change-devices-in-the-call-window.md)
* [MediaPipe image segmenter models](https://developers.google.com/edge/mediapipe/solutions/vision/image_segmenter)
* [onnx-community/mediapipe_selfie_segmentation_landscape](https://huggingface.co/onnx-community/mediapipe_selfie_segmentation_landscape)

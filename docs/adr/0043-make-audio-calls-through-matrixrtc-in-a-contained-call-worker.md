# Make audio calls through MatrixRTC in a contained call worker

* Status: proposed
* Deciders: project owner
* Date: 2026-11-16

Technical Story: on 16 November 2026 the owner asked for TURN and MatrixRTC
calls, including group calls. The owner chose audio-only calls first, a
separate call worker, MatrixRTC only, and the answers recorded under
"Owner choices" below.

## Context and Problem Statement

Matrix group calls use MatrixRTC (MSC4143) with a LiveKit SFU (MSC4195).
The SFU ends each DTLS-SRTP connection, so end-to-end encryption needs a
second layer: each sender encrypts every media frame with its own key and
sends that key to the other members as an Olm-encrypted to-device message.
[The standards research](../research/matrixrtc-call-standards.md) records
the status of these proposals.

A call needs a WebRTC engine. The pinned Matrix SDK has none. A WebRTC engine
decodes audio from other members in native code, and it must hold the frame
keys. The core holds sessions and keys (ADR-0004). The web view is keyless
(ADR-0004). Received media is decoded in a bounded guest (ADR-0003). Where
does the engine run, which secrets does it get, and how does it meet the
TLS and proxy rules?

## Decision Drivers

* The Matrix access token, the Olm and Megolm keys and the stores stay in
  the core (ADR-0004).
* The web view stays keyless.
* Untrusted media is not decoded in the core or the web view.
* Interoperate with current Element Call and Element X calls.
* TLS 1.3 with certificate checks on every TLS connection.
* Fail closed when a call cannot be set up as designed.

## Considered Options

* A contained call worker that runs LiveKit's Rust SDK and libwebrtc.
* WebRTC in the web view.
* WebRTC in the core.
* Element Call in an embedded web view, driven by the SDK's widget API.

## Decision Outcome

Proposed option: "a contained call worker".

### Processes and secrets

* The core does the Matrix side of a call: transport discovery, membership,
  the delayed leave, the OpenID token, the SFU token request, and the frame
  key exchange.
* The core starts one call worker process for each active call. The worker
  runs LiveKit's `Room` with WebRTC's own audio device module
  (`PlatformAudio`) for the microphone and speakers.
* The core gives the worker only: the SFU URL, the SFU access token (a
  LiveKit JWT scoped to one SFU room and one participant, valid for at most
  one hour), the TURN servers and their short-lived credentials, and the
  frame keys of the call. The Matrix access token and the Matrix
  cryptographic keys never leave the core.
* The worker and the core use the bounded frame protocol of the media
  worker, with a new set of control messages. The worker reports only
  bounded, content-free events: connected, participant joined or left,
  speaking, muted, failed.
* The web view gets content-free call state through the core's event
  stream. It never receives a token, a key, or audio.

### Containment

* Windows: an AppContainer with the `internetClient` and `microphone`
  capabilities only, in a Job with a memory limit and kill-on-close, and the
  media worker's mitigation policy where audio still works. Each mitigation
  that audio needs to turn off is measured and recorded. The worker checks
  its own containment and refuses to start a call when a control is missing.
* The AppContainer does not deny network access; the worker needs the
  network. The containment limits file system, registry, process and
  window-system access, not the destinations the worker can reach.
* Linux and macOS: calls are refused until each OS has its own reviewed
  profile and recorded checks.

### Matrix side

* Membership: the legacy `org.matrix.msc3401.call.member` state event,
  which Element Call writes and reads in its default compatibility mode,
  with the LiveKit focus. The core schedules a delayed leave (MSC4140) and
  restarts it while the call runs, so a crash ends the membership.
* The member event follows what matrix-js-sdk writes (read 16 November
  2026): state key `_{user}_{device}_m.call`, `application` `m.call`,
  empty `call_id`, `scope` `m.room`, `expires` 4 hours, `focus_active`
  `{"type":"livekit","focus_selection":"multi_sfu"}`, one
  `foci_preferred` entry with this homeserver's LiveKit service URL,
  `membershipID` `{user}:{device}`, and `m.call.intent` `audio`. The
  LiveKit participant identity is `{user}:{device}`. The delayed leave
  is 8 seconds, restarted every 5 seconds. Leaving writes `{}`.
* Each member publishes to the SFU named first in its own
  `foci_preferred` ("multi-SFU"). This first version connects only to
  the SFU of this homeserver. Members who publish to another SFU are shown
  as not reachable. Connecting to more than one SFU is later work.
  Amendment, 19 November 2026: [ADR-0054](0054-connect-to-call-members-on-other-sfus.md)
  adds subscribe-only connections to other SFUs, after the user agrees for
  each server. A member is shown as not reachable only while no such
  connection is up.
* Only memberships whose state key names the event's sender, whose
  service URL is `https://`, and that have not expired are used. At most
  32 members are kept.
* Sticky `m.rtc.member` events (MSC4354) are not written. The pinned SDK
  does not compile them. Reading them is later work.
* SFU discovery: `discover_rtc_transports()` (the unstable
  `rtc/transports` path, then the `.well-known` `rtc_foci` fallback).
  TURN credentials: `GET /_matrix/client/v3/voip/turnServer`.
  Amendment, 2026-11-19: Synapse 1.161 and later deprecate
  `{"type":"livekit","livekit_service_url":U}` in favour of
  `{"type":"m.livekit","url":U}`. The core accepts both forms in discovery
  and in other members' `foci_preferred`, and uses the first acceptable
  entry in the sender's order. The same checks apply to both: `https://`
  only (loopback `http://` only with the `dev-disposable-servers` feature),
  no user information, and the length limit. The advertised string is kept
  byte for byte. The core still writes the legacy form in its own
  membership, because Element Call's compatibility mode reads that form.
  Replaced in part by
  [ADR-0056](0056-get-call-tokens-from-the-homeserver-when-it-issues-them.md):
  a `url` transport names the SFU (`wss://`), and its token comes from the
  homeserver. An `https://` `url` is no longer accepted. The core reads the
  transports with its own requests, not with `discover_rtc_transports()`.
* SFU token: an OpenID token from the homeserver, sent to the
  transport's `/sfu/get`. The response URL must be `wss://`.
* Frame keys: a new 32-byte random key for each rotation, with indices
  `(i + 1) mod 256`. Rotate when a member leaves. Share the current key
  with new members when it is less than 10 s old, else rotate. Use a new
  key 1 s after it is sent.
* "Use" means two steps in the worker: store the key at its index, then
  set the sender's frame cryptor to that index. Native libwebrtc keeps the
  sender's index apart from the key store, at 0 until it is set. The live
  test of 16 November 2026 found the second step missing: every frame went
  out under the first key, so later joiners heard nothing and a rotation
  did not take effect.
* Keys are sent as `io.element.call.encryption_keys` to-device events,
  encrypted with Olm, only to devices that are in the call and are signed by
  their owner's cross-signing identity (ADR-0005). Keys are accepted only
  from such devices, and only when the event arrived encrypted. A member
  whose device is not cross-signed cannot hear this user, and this user
  cannot hear them; the page says so.
* Sending Olm-encrypted custom to-device events needs the
  `experimental-send-custom-to-device` feature of `matrix-sdk`. The
  version does not change.

### Audio devices

* Owner request, 16 November 2026: choose the microphone and the speaker
  in Persephone. A camera choice waits for video calls, which are not
  approved.
* The core never opens an audio device. To list devices, it starts a
  contained call worker through the same host and `Ready` check as a call
  and sends `ListDevices` as the first message. The worker replies once
  with at most 32 microphones and 32 speakers, then exits. It does not
  record, play or connect.
* A device is the libwebrtc device ID (on Windows the endpoint ID) and the
  OS name. IDs that LiveKit makes from a list position (`index:N`) are not
  listed, because a hot-plug can move them to another device. On Linux,
  where libwebrtc has only such IDs, the worker lists sound server names
  instead (`pulse:` IDs, ADR-0049). Names are
  untrusted text: the worker removes control characters and cuts them to
  256 bytes, the core normalizes them like display names (control and
  bidirectional formatting characters become U+FFFD), and the page shows
  them as plain text.
* A list request during a call is allowed. Its worker creates WebRTC's
  audio device module and enumerates devices, but never starts recording
  or playout, so it does not compete with the call for a device. This was
  read from LiveKit 0.11's `PlatformAudio::new`, not measured.
* The choice is a profile record in the encrypted store, like the proxy.
  It applies from the next call. `Join` carries the chosen IDs; none means
  the system default.
* A chosen device that is not connected stops the join with
  `DeviceNotFound`. The worker never falls back to another device, because
  that device could be a microphone the user did not choose. A record that
  cannot be read stops the join too. On Linux the worker checks the device
  before audio starts; if it goes away after that check or during the
  call, the sound server moves the stream to its default, which the worker
  cannot see (ADR-0049). On the other systems the worker checks the device
  when it selects it, before the call connects; the amendment of
  2026-12-05 describes a device that leaves after that check.
* The same record keeps the call volume, which applies at once to a
  running call. Deafen and the volume are in [ADR-0055](0055-add-deafen-and-a-call-volume-to-calls.md).
* Amendment, 2026-11-23: echo cancellation is WebRTC's software echo
  canceller (AEC3) only. The vendored `webrtc-sys` reports no built-in
  echo canceller and refuses to turn one on. Without this, libwebrtc's
  voice engine turned on the Windows Voice Capture DMO after LiveKit's
  `PlatformAudio` had turned it off. The DMO gives no microphone audio
  unless playout runs first, so a member who joined before anybody else
  was heard sent no audio: a diagnostic log of 23 November showed
  `StartRecording` failing with "Playout must be started before recording
  when using the built-in AEC".
* Amendment, 2026-11-24: "System default" is the system's default device
  for media. On Windows, libwebrtc otherwise opens the default
  *communications* endpoint (`adm_helpers::Init` selects
  `kDefaultCommunicationDevice`), which can be another device. A diagnostic
  log of 24 November showed remote sound played (`PLAY` level above 0) while
  the owner heard nothing: Windows' default speaker was a headset, but its
  default communications speaker was a virtual mixer. With no choice, the
  worker now reads the console default endpoints through MMDevice
  (`crates/call-worker/src/sound_defaults.rs`) and selects each one that
  libwebrtc lists, by the same endpoint ID. A default that is not listed or
  cannot be read leaves libwebrtc's own choice. A chosen device is never
  replaced by the default. Other systems read nothing: their default stream
  already is the system default. Verified on Windows 11 with the worker's
  test `given_windows_devices_then_the_media_defaults_are_listed_ones`, run
  outside the AppContainer; not yet run in a live call.

### Session lifecycle

* A running call holds no Matrix client. Each SDK operation of the call
  (a delayed-leave restart, a membership refresh, a member read, a key
  send, the leave) takes its own session lease, like the sync loop. It is
  refused when the call stopped, when the session admits no more work, or
  when the session generation changed.
* The proxy question is asked under no lease, so a lock never waits for an
  answer. The join itself runs under one lease.
* Lock, idle lock, sign-out, a session the homeserver ended, and exit stop
  the call when admission closes: the core kills the worker at once, so
  audio stops, and sends no Matrix leave. The delayed leave ends the
  membership on the server within about 8 seconds.
* A leave during a join cancels the join, which undoes its steps.

### Owner choices

* TLS: `livekit-net` compiles TLS 1.2 in and has no setting to turn it
  off. A vendored copy under `third_party/`, used through
  `[patch.crates-io]`, builds a TLS 1.3-only rustls configuration with
  certificate checks. The vendored Rust `libwebrtc` crate raises the
  frame key ring from 255 to 256 slots, so that Element Call's key index
  255 works. The vendored `webrtc-sys` hides the built-in echo canceller
  (amendment of 2026-11-23 under "Audio devices"). Each patch is small
  and is reapplied for each LiveKit update.
  Amendment, 2026-11-19: Persephone enforces the TLS 1.3 rule on the
  core's homeserver client, the core's `/sfu/get` request and the
  worker's LiveKit signalling. Persephone cannot enforce it on two
  connections that libwebrtc makes, and neither is shown to meet it:
  * Media: DTLS-SRTP to the SFU. libwebrtc's own BoringSSL negotiates the
    DTLS version, and Persephone has no setting for it. The version that
    the pinned build uses is not measured; DTLS 1.2 is assumed. The SFU
    ends DTLS, so DTLS never protected the media from the SFU. The frame
    encryption does that. A weaker DTLS exposes only what the network
    path can already see: addresses, timing and the sizes of encrypted
    frames.
  * TURN over TLS (`turns:` URIs from the homeserver). libwebrtc makes
    this TLS connection with its own stack, so Persephone's TLS version
    and certificate rules do not apply to it. Its negotiated TLS version
    and its certificate checks are not measured. A `turns:` connection
    with an encrypted, certificate-checked TLS 1.2 session still protects
    the TURN exchange from the path; it breaks only the TLS 1.3 rule.
    Plain `turn:` over UDP or TCP has no TLS at all, so the path sees the
    TURN username and the relay allocation. With Synapse's shared-secret
    TURN credentials the username contains the Matrix user ID. TURN sends
    a message integrity value, not the password. The relayed packets
    are DTLS-SRTP with frame encryption in every case.
  * This is a recorded gap, not an approved exception. The owner decision
    of 20 October 2026 (`docs/planning/project-plan.md`) requires TLS 1.3
    on every network connection, and no owner decision approves these two
    connections. The requirement stays in force and is unmet for them.
    The gap stays open until a live run records
    the negotiated DTLS and `turns:` TLS versions with a packet capture,
    and a test records whether `turns:` refuses a bad certificate. Then a
    decision either accepts it or restricts it, for example by passing
    the worker only `turns:` URIs, or no TURN URIs.
* libwebrtc: `tools/dev.py` downloads the pinned prebuilt archive into
  `.local/`, checks its SHA-256 against a committed value, and gives its
  path to the build in `LK_CUSTOM_WEBRTC`. A wrong hash stops the build.
  The build script's own unchecked download is not used. The committed
  values are the SHA-256 digests that GitHub reported for the
  `webrtc-a545de4` release assets on 16 November 2026. They detect a
  changed archive after that date; they do not prove who built it.
* Proxy: WebRTC media and LiveKit signalling cannot use a SOCKS5 proxy.
  When the profile has a proxy, the core asks in its own window before a
  call: the call connects directly, and the SFU and TURN server see this
  computer's IP address. No call connects directly without that
  confirmation. This is an exception to ADR-0028.
* Audio only. Video and screen sharing are later decisions.

### Positive Consequences

* Audio decoding, network-facing WebRTC code and the frame keys run in a
  process that holds no Matrix credentials and no Matrix keys.
* The frame keys follow the same device-trust rule as room keys.
* One protocol and one SFU path for one-to-one and group calls.

### Negative Consequences

* A large native dependency: Google's WebRTC through LiveKit's fork, as a
  prebuilt static library. Its security fixes reach Persephone only through
  LiveKit releases.
* DTLS-SRTP and TURN over TLS are made by libwebrtc and are not shown to
  meet the TLS 1.3 requirement, which stays unmet for them (the recorded
  gap in the amendment of 2026-11-19 under "Owner choices"; no owner
  decision approves it). Their versions are not measured.
* The worker can reach any network address. A compromised worker could
  send the call's audio and keys anywhere.
* Opus audio is decoded in native code, outside the WebAssembly guest of
  ADR-0003. ADR-0003 keeps governing images.
* Two vendored patches to maintain. [ADR-0055](0055-add-deafen-and-a-call-volume-to-calls.md) adds a remote
  audio volume to `libwebrtc` and `webrtc-sys`.
* The SFU and TURN operators see who is in a call, when, from which IP
  address, and the size and timing of the packets. They do not see the
  audio.
* Calls interoperate only with clients and servers that support the legacy
  membership event and delayed events.
* No call on Linux or macOS until their profiles exist.

## Pros and Cons of the Options

### A contained call worker

* Good, because no Matrix secret reaches the code that handles media.
* Good, because a worker crash ends only the call.
* Bad, because it adds a new process, protocol and containment profile on
  each OS.

### WebRTC in the web view

* Good, because the web view already has WebRTC, capture and playback.
* Bad, because the frame keys would enter the web view, against ADR-0004.

### WebRTC in the core

* Good, because it needs the least plumbing.
* Bad, because the process with every secret would decode untrusted media.

### Element Call in an embedded web view

* Good, because it is the reference client.
* Bad, because it loads a remote or bundled web application with Matrix
  authority through the widget API, against ADR-0004 and the rule against
  external assets.

## Amendment of 2026-12-03: the call's sound is exempt from Windows ducking

Status of this amendment: proposed. On 3 December 2026 the owner reported
that call sound was very soft on Windows, and that other programs' sound
dropped when a call started.

Facts:

* Windows lowers every non-communication audio session while a
  communication stream is open, by the user's Sound > Communications choice
  ("Reduce the volume of other sounds by 80%" by default).
* libwebrtc's Windows audio module (prebuilt, `tools/webrtc.json`) sets no
  stream category and no ducking preference. Its streams join the process's
  default audio session on each endpoint.

Decision:

* Before the call's sound starts, the worker sets
  `IAudioSessionControl2::SetDuckingPreference(TRUE)` on its own default
  session on the chosen speaker, the console default speaker and the
  communications default speaker (`ducking.rs`). Before a speaker change
  during a call it sets it on the new speaker. Windows then does not lower
  the call's own sound. Every failure is ignored; the diagnostic log gets a
  fixed text and the HRESULT only.

Consequences:

* Other programs can still be lowered while a call runs. Only the stream
  category (`IAudioClient2::SetClientProperties`, for example
  `AudioCategory_GameChat`) set inside libwebrtc before `Initialize` could
  stop that, which needs a libwebrtc built from patched source instead of
  LiveKit's prebuilt archive. Until then the user's Windows setting ("Do
  nothing") decides.
* Not measured yet: that the opt-out lifts the reduction for the session
  libwebrtc uses, and that it works inside the call AppContainer.

## Amendment of 2026-12-05: the chosen device survives the voice engine's start

Status of this amendment: proposed, needs owner approval. On 5 December 2026
the owner reported that call sound is still reduced on Windows and on Linux,
for call voices and for other programs. The sent level is the subject of the
amendment of 2026-12-05 to
[ADR-0062](0062-set-the-microphone-gain-and-automatic-level-in-calls.md).
The runs are recorded in [call audio level](../evidence/call-audio-level.md).

Facts:

* Measured on the owner's Windows 11 PC, with an ignored test that runs
  libwebrtc's Windows audio module as the worker does (outside the
  AppContainer, not a full call): a 1499 Hz tone at -40 dBFS from another
  process kept its level within 0.02 dB while the module recorded and
  played. This held on the console and the communications default
  speaker, with and without the ducking opt-out. On 6 December 2026, with
  the same probe build, a WASAPI stream of the Communications category
  lowered the other process's tone from -40.0 to -57.8 dBFS (17.8 dB), and
  the tone stayed at -40.0 dBFS before and after without that category.
  So the method detects ducking, and the call's audio module did not make
  Windows lower other programs on this PC. The report of quieter programs
  is not reproduced.
* In the same run, the worker's selection of the console default speaker
  returned success, but the speaker stream opened on the communications
  default, a virtual mixer.
* Cause, from the libwebrtc source (`webrtc-sdk/webrtc` a545de4): the voice
  engine starts when a factory gets its first peer connection
  (`ConnectionContext::AddRefMediaEngine`), and again after its last one
  closed. Each start runs `adm_helpers::Init`, which selects
  `kDefaultCommunicationDevice` on Windows and index 0 elsewhere, for the
  speaker and the microphone. `select_devices` runs before `Room::connect`,
  so the engine replaced the selection. The amendment of 2026-11-24 had no
  effect at the join: a call played on the communications default speaker
  and recorded from the communications default microphone, and a device
  chosen for the join was not used on any system. A change during a call
  still applied, because it comes after the start.

Decision:

* `webrtc-sys` (`AdmProxy`): a selection through `AudioDeviceController`,
  which `PlatformAudio` uses, is the application's choice. The proxy keeps
  it by the device's ID, its GUID, which it reads when the device is
  chosen, not by its list index. A device with no GUID cannot be chosen:
  its name is no identity, because another device can have that name after
  it leaves. After a choice, the ADM setters that the engine calls ignore
  their argument. Before each platform stream starts (`InitPlayout`,
  `InitRecording`, and the switches between the platform and the synthetic
  module), the proxy finds the GUID in the current list and selects that
  device. A GUID that more than one listed device has identifies neither:
  such a device cannot be chosen, and a chosen device whose GUID another
  device also has starts no stream until the GUID is unique again.
* The choice fails closed. The rule above for a chosen device that is not
  connected is checked once, when `select_devices` makes the choice before
  `Room::connect`: a device that cannot be chosen then stops the join with
  `DeviceNotFound`. If the chosen device goes away after that check, or the
  platform module refuses it, the stream does not start: the proxy never
  selects the engine's default or the device that now has the old index
  (on Windows, see the limit below). This
  applies from the choice to the end of the call, also between the check
  and the first peer connection, which starts the voice engine. The worker
  is not told, so the call has no sound in that direction, as for a device
  lost during the call. Whether a device lost in that window must stop the
  join instead is an open owner decision (see Consequences). A choice also
  fails when the device has no GUID, or its GUID cannot be read or is not
  unique; the earlier choice then stays, and the join's choice fails with
  `DeviceNotFound`.
* Limit on Windows, read from the libwebrtc source (`webrtc-sdk/webrtc`
  a545de4, `modules/audio_device/win/audio_device_core_win.cc`), not
  measured: the platform module selects by index. It lists the endpoints
  again when it selects (`SetPlayoutDevice(index)`,
  `SetRecordingDevice(index)`) and again when it initializes the stream
  (`InitPlayout` and `InitRecording`, through `InitSpeakerLocked` and
  `InitMicrophoneLocked`), and the init opens the device at the selected
  index in its own new list. The module gives no way to read the GUID of
  the device it opens. So the proxy finds the chosen GUID again after the
  selection and again after the init (`PlayoutDeviceName` and
  `RecordingDeviceName` list the endpoints again too): the one device with
  it must be at the selected index. If it is not, the list changed or a
  second device got the GUID. After a selection the proxy selects again;
  after an init it stops the stream and selects and initializes again. It
  tries at most three times, and then no stream starts. Such an init has
  opened a stream on the other device (`IAudioClient::Initialize` ran on
  it) but has not started it: the module starts its audio client only in
  the render and capture threads that `StartPlayout` and `StartRecording`
  begin, and the proxy stops the stream before anything starts it. So no
  sound plays or is recorded there. Whether Windows shows that device as
  in use while the stream is open (for example its microphone indicator)
  was not measured. A choice by ID (`set_playout_device_by_guid`,
  `set_recording_device_by_guid`) takes a GUID only and gives it to the
  proxy, not an index; it refuses an `index:` ID and a device's name, and
  only a selection by index (`set_playout_device`, `set_recording_device`)
  takes an index. Added on 6 December 2026, after the review of `3ae3372`:
  the four sentences before this one; until then a choice by ID also took
  an `index:` ID or a name and chose by index. One gap stays: a list that
  changes and changes back between the module's listing in the init and
  the proxy's next listing (an endpoint added and removed again, or removed
  and added again) is not seen, and the device that the module opened
  stays open: the call then has sound on a device that was not chosen, not
  no sound.
  The window is one init; its length was not measured. So on Windows the
  choice fails closed unless the list changes twice in that window.
  Whether this gap is accepted is an open owner decision (see
  Consequences). Corrected on 6 December 2026, after the review of
  `cfbdb2a`: the earlier text said that the init opens the device that the
  selection keeps; the source shows that the init lists the endpoints
  again, so one change after the selection could open another device until
  the proxy checked after the init too.
* A stream that is initialized was opened through the check, so the proxy
  leaves it alone. libwebrtc's Windows module clears that state on each
  `StopPlayout` and `StopRecording` (same source), so a stream that starts
  again, at a switch back from the synthetic module or at the engine's next
  start, is checked again.
* On Linux, a `pulse:` choice opens through the sound server name
  (ADR-0049), and with no choice the worker reads no default. In both
  cases the worker makes no choice through the proxy, and libwebrtc's
  default stream goes where it went before. libwebrtc's own list has no
  GUIDs there, only `index:` IDs: the worker never chooses them, and the
  proxy refuses them.
* The worker does not change.
* The ducking opt-out of the amendment of 2026-12-03 stays.

Consequences:

* The call uses the chosen speaker and microphone from the join, and with
  no choice the console defaults, as the amendment of 2026-11-24 intended.
  On Windows this holds unless the device list changes and changes back
  during one init; that can open another device (see the limit in the
  Decision).
  On a PC whose communications default is not its console default, a call
  with no choice uses the console default, not the communications default
  that the engine selected before this amendment. A user who wants call
  sound on the communications device chooses that device. Corrected on
  6 December 2026, after the review of `3ae3372`: the earlier sentence
  could be read as call sound moving to the communications device.
* Measured after the change, in the same ignored test: the speaker stream
  opened on the console default speaker, not on the communications default.
  On 6 December 2026 the same run with the choice kept by its ID gave the
  same result (run PB). A unit test chooses a listed speaker and microphone
  by their IDs in three rounds, starts and stops the voice engine in two of
  them, and opens playout after each start. A second test runs the proxy
  against a fake platform module: a chosen speaker and microphone that are
  removed before the engine starts, refused, replaced by a device of the
  same name, or whose GUID another device also has open no stream, the
  engine's defaults never reach the module, and a device that comes back
  at another index opens there. A device with no GUID, or with a GUID that
  another device has, cannot be chosen. With the guard removed on purpose,
  that test failed; with the name taken as the ID again, it failed at the
  first choice of a device with no GUID. Two cases added on 6 December
  2026, after the review of `62c6997`: a chosen speaker and microphone
  removed after their streams stopped open nothing when the streams start
  again, and a list that changes during a selection still opens the chosen
  device, or nothing when it changes at each selection. With the re-read
  removed on purpose, that test failed (another speaker, and in a second
  run another microphone, opened). With the check removed from the switch
  back to the platform module, it failed, also with only the new restart
  case run. With a fake module that keeps its initialized state after a
  stop, it failed (playout started again on the removed speaker): the
  proxy relies on the Windows module clearing that state. Two more cases
  added after the review of `cfbdb2a`: a list that changes during the init
  still opens the chosen device, or nothing when it changes at each init,
  and a second device that gets the chosen GUID during a selection or an
  init leaves nothing chosen or open. With the check after the init
  removed on purpose, that test failed (another speaker, and in a second
  run another microphone, stayed open); with the selection checking only
  the GUID at the index, it failed (a device was chosen while a second
  device got its GUID). No real device was removed during a test, and no
  real list changed during a selection or an init.
* Where the platform module gives no GUIDs (Linux, and perhaps macOS), no
  device can be chosen through the proxy. On Linux the worker uses the
  sound server's names instead (ADR-0049). On macOS, whether libwebrtc
  gives GUIDs was not checked; without them, the worker lists no device to
  choose (`index:` IDs), as before this amendment. Not measured yet: a full
  call in the AppContainer, and a chosen device on macOS.
* Open owner decision: the join rule stops a join whose chosen device is
  not connected, but the worker checks that only when it selects the
  devices. A chosen device that leaves before the first peer connection
  starts the voice engine gives a call with no sound in that direction and
  no error. One option keeps this, as for a device lost during the call.
  The other makes the worker check, after the engine starts, that each
  chosen stream opened, and stop the join with `DeviceNotFound` if one did
  not; the worker does not make that check now. Until the owner decides,
  the Decision above describes what the code does, not an approved rule.
* Open owner decision: on Windows, a device list that changes and changes
  back during one init can still give sound on a device that was not
  chosen (see the limit in the Decision). The owner either accepts this
  gap, or asks for a change to libwebrtc's Windows module, which the
  project takes prebuilt, so that it selects by GUID. Until then the gap is
  recorded, not approved.
* The report of quieter programs stays open. A next step needs which
  programs got quieter, on which system, and the Windows Sound >
  Communications setting.

## Links

* [MatrixRTC call standards research](../research/matrixrtc-call-standards.md)
* [ADR-0003](0003-run-untrusted-media-decoding-in-a-webassembly-sandbox.md)
* [ADR-0004](0004-separate-the-key-holding-core-from-the-web-view-process.md)
* [ADR-0005](0005-share-room-keys-only-with-cross-signed-devices.md)
* [ADR-0028](0028-route-every-connection-through-the-profiles-socks5-proxy.md)
* [Windows sandbox evidence](../evidence/windows-sandbox.md)
* [Live call run with Element Call](../evidence/live-calls.md)
* [ADR-0055](0055-add-deafen-and-a-call-volume-to-calls.md)

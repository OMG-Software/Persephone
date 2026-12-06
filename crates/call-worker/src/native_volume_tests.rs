//! Native lifecycle workloads for the vendored patches: the remote audio
//! volume (ADR-0055), the hidden built-in echo canceller (ADR-0043), the
//! kept device choice (ADR-0043 amendment of 2026-12-05), the microphone
//! gain and automatic gain control (ADR-0062) and strong noise suppression
//! with RNNoise (ADR-0074).
//!
//! `third_party/webrtc-sys-0.3.54/AGENTS.md` asks every new C++-reachable
//! feature for a repeated initialize, use, disconnect or drop, and shutdown
//! workload. The vendored crates are patch sources, not workspace members,
//! so the workload runs here, through the same `livekit::webrtc` API the
//! worker uses. It needs no network: a loopback pair of peer connections
//! makes a real remote audio track as soon as the answer side sets the offer.

use livekit::webrtc::{
    audio_source::{AudioSourceOptions, native::NativeAudioSource},
    audio_track::RtcAudioTrack,
    media_stream_track::MediaStreamTrack,
    native::capture_processing,
    peer_connection::{AnswerOptions, OfferOptions, TrackEvent},
    peer_connection_factory::{
        PeerConnectionFactory, RtcConfiguration, native::PeerConnectionFactoryExt,
    },
    stats::RtcStats,
};
use std::sync::mpsc::{Receiver, sync_channel};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// Volumes in and out of range, and NaN, which the binding makes silent.
const VOLUMES: [f64; 8] = [0.0, 0.25, 1.0, -1.0, 2.0, 10.0, f64::NAN, 0.5];
/// Iterations measured after the warm-up.
const ROUNDS: usize = 24;
/// The growth in native resources that the whole measured run may show.
/// A leaked factory or peer connection costs threads, sockets and handles
/// on every round, so a leak passes this within a few rounds. The tests of
/// this module run one at a time (`native_tests`); tests in other modules
/// may add a little noise.
const ALLOWED_GROWTH: u64 = 40;

fn set_volumes(track: &RtcAudioTrack) {
    for volume in VOLUMES {
        track.set_volume(volume);
    }
}

fn local_track(factory: &PeerConnectionFactory) -> RtcAudioTrack {
    let source = NativeAudioSource::new(AudioSourceOptions::default(), 48_000, 1, 100);
    factory.create_audio_track("persephone-volume", source)
}

/// One round: a factory, a local track, a loopback pair and the remote
/// track; the volume is set on both tracks while connected, after the
/// remote track is disabled and enabled, and after both connections close.
/// Everything is dropped at the end, the factory last.
async fn round() {
    let factory = PeerConnectionFactory::default();

    // Partial start: a factory with a local track and no connection. A local
    // source ignores the volume; the call must still be safe.
    let unused = local_track(&factory);
    set_volumes(&unused);
    drop(unused);

    let sender = factory
        .create_peer_connection(RtcConfiguration::default())
        .expect("sending connection");
    let receiver = factory
        .create_peer_connection(RtcConfiguration::default())
        .expect("receiving connection");
    let (tracks, remote) = sync_channel::<MediaStreamTrack>(4);
    receiver.on_track(Some(Box::new(move |event: TrackEvent| {
        let _ = tracks.try_send(event.track);
    })));

    let local = local_track(&factory);
    sender
        .add_track(MediaStreamTrack::Audio(local.clone()), &["persephone"])
        .expect("audio track added");
    let offer = sender
        .create_offer(OfferOptions::default())
        .await
        .expect("offer");
    sender
        .set_local_description(offer.clone())
        .await
        .expect("local offer");
    receiver
        .set_remote_description(offer)
        .await
        .expect("remote offer");
    let answer = receiver
        .create_answer(AnswerOptions::default())
        .await
        .expect("answer");
    receiver
        .set_local_description(answer.clone())
        .await
        .expect("local answer");
    sender
        .set_remote_description(answer)
        .await
        .expect("remote answer");

    let remote = remote_audio(&remote);
    set_volumes(&remote);
    set_volumes(&local);
    remote.set_enabled(false);
    set_volumes(&remote);
    remote.set_enabled(true);
    remote.set_volume(0.75);

    // Disconnect, then use: a call after the receiver stopped must be safe,
    // because a track can outlive its room by a moment in the worker.
    receiver.on_track(None);
    sender.close();
    receiver.close();
    set_volumes(&remote);
    set_volumes(&local);

    drop(remote);
    drop(local);
    drop(receiver);
    drop(sender);
    drop(factory);
}

/// The remote audio track that the answer side made for the offer.
fn remote_audio(tracks: &Receiver<MediaStreamTrack>) -> RtcAudioTrack {
    match tracks
        .recv_timeout(Duration::from_secs(10))
        .expect("the answer side reports the remote track")
    {
        MediaStreamTrack::Audio(track) => track,
        MediaStreamTrack::Video(_) => panic!("an audio track was sent"),
    }
}

/// Native resources of this process that a leak would grow: handles on
/// Windows (threads, events, sockets), threads and descriptors on Linux.
#[cfg(windows)]
fn native_resources() -> Option<u64> {
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessHandleCount};
    let mut count = 0_u32;
    // SAFETY: the pseudo handle of this process needs no closing, and `count`
    // is a valid place for the answer.
    let ok = unsafe { GetProcessHandleCount(GetCurrentProcess(), &mut count) };
    (ok != 0).then_some(u64::from(count))
}

#[cfg(target_os = "linux")]
fn native_resources() -> Option<u64> {
    let threads = std::fs::read_dir("/proc/self/task").ok()?.count();
    let descriptors = std::fs::read_dir("/proc/self/fd").ok()?.count();
    u64::try_from(threads + descriptors).ok()
}

/// macOS: the workload runs, but no count is taken.
#[cfg(not(any(windows, target_os = "linux")))]
fn native_resources() -> Option<u64> {
    None
}

/// GIVEN the volume binding on local and remote audio tracks
/// WHEN a factory, a loopback call and its tracks are made, used with in and
/// out of range volumes (and NaN), disabled, closed, used again and dropped,
/// many times
/// THEN nothing crashes, and the process's native resources (handles on
/// Windows, threads and descriptors on Linux) return to their level after
/// the warm-up rounds.
#[test]
fn given_repeated_calls_when_the_volume_is_used_and_dropped_then_native_resources_are_released() {
    let _native = native_tests();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    runtime.block_on(async {
        // Warm-up: one-time native state (the WebRTC runtime, the log sink,
        // lazily made threads) is made here, outside the measurement.
        round().await;
        round().await;
        let before = native_resources();
        for _ in 0..ROUNDS {
            round().await;
        }
        let after = native_resources();
        if let (Some(before), Some(after)) = (before, after) {
            assert!(
                after <= before + ALLOWED_GROWTH,
                "native resources grew from {before} to {after} over {ROUNDS} rounds"
            );
        }
    });
}

/// GIVEN the worker's audio setup, which asks for echo cancellation
/// (ADR-0043 amendment of 2026-11-23)
/// WHEN the platform audio device module is made and configured, and is
/// then asked to prefer the operating system's processing
/// THEN it never offers a built-in echo canceller, so libwebrtc keeps its
/// software one and the microphone starts without waiting for playout.
/// A machine with no audio device has no platform module to check.
#[test]
fn platform_audio_offers_no_builtin_aec() {
    let _native = native_tests();
    use livekit::prelude::{AudioProcessingOptions, PlatformAudio};
    for _ in 0..3 {
        let Ok(audio) = PlatformAudio::new() else {
            return;
        };
        // With a module present, the worker's own setup must take it: a
        // refusal would fail every call with an audio device error.
        crate::session::configure_audio(&audio)
            .expect("the worker's audio setup takes the platform module");
        assert!(!audio.is_hardware_aec_available());
        audio
            .configure_audio_processing(AudioProcessingOptions {
                echo_cancellation: true,
                noise_suppression: true,
                auto_gain_control: true,
                prefer_hardware_processing: true,
            })
            .expect("configuring audio processing");
        assert!(!audio.is_hardware_aec_available());
        drop(audio);
    }
}

/// GIVEN a factory with the platform audio module (ADR-0043 amendment of
/// 2026-12-05)
/// WHEN a listed speaker and microphone are chosen by their IDs, the voice
/// engine starts at a peer connection, which selects its own default
/// devices, playout is initialized and stopped, the connection closes and
/// the factory drops, three times (once with no peer connection)
/// THEN an index past each list is refused, the ID `index:0` and the name of
/// the first device are refused as IDs, each listed device with a GUID is
/// taken and each one without (the `index:` IDs on Linux) is refused,
/// playout opens on the kept choice after the engine's start, and the
/// platform module is released. A machine with no audio device has no
/// platform module or no device to check. No sound is played or recorded.
#[test]
fn given_chosen_devices_when_the_voice_engine_starts_and_stops_then_playout_opens_and_all_is_released()
 {
    let _native = native_tests();
    for round in 0..3 {
        let factory = PeerConnectionFactory::default();
        if !factory.acquire_platform_adm() {
            return;
        }
        let speakers = u16::try_from(factory.playout_devices()).unwrap_or(0);
        let microphones = u16::try_from(factory.recording_devices()).unwrap_or(0);
        eprintln!("DEVICE CHOICE round {round}: {speakers} speakers, {microphones} microphones");
        // A device with no ID is never chosen, and one with no GUID has
        // only an `index:` ID here: its name is no identity.
        assert!(!factory.set_playout_device(speakers));
        assert!(!factory.set_recording_device(microphones));
        // A choice by ID takes a GUID only: an `index:` ID and a device's
        // name are refused, also while that device is listed.
        if speakers > 0 {
            assert!(
                !factory.set_playout_device_by_guid("index:0"),
                "speaker index:0"
            );
            let name = factory.playout_device_name(0);
            assert!(
                !factory.set_playout_device_by_guid(&name),
                "speaker 0 by name"
            );
        }
        if microphones > 0 {
            assert!(
                !factory.set_recording_device_by_guid("index:0"),
                "microphone index:0"
            );
            let name = factory.recording_device_name(0);
            assert!(
                !factory.set_recording_device_by_guid(&name),
                "microphone 0 by name"
            );
        }
        if let Some(last) = microphones.checked_sub(1) {
            let id = factory.recording_device_guid(last);
            let has_guid = !id.starts_with("index:");
            assert_eq!(
                factory.set_recording_device_by_guid(&id),
                has_guid,
                "microphone {last}"
            );
        }
        let mut speaker = None;
        if let Some(last) = speakers.checked_sub(1) {
            let id = factory.playout_device_guid(last);
            let has_guid = !id.starts_with("index:");
            assert_eq!(
                factory.set_playout_device_by_guid(&id),
                has_guid,
                "speaker {last}"
            );
            speaker = has_guid.then_some(last);
        }
        // Partial start: a choice and no peer connection.
        if round != 1 {
            let peer = factory
                .create_peer_connection(RtcConfiguration::default())
                .expect("peer connection");
            if speaker.is_some() {
                factory.set_adm_playout_enabled(true);
                // The chosen speaker is found again by its ID and opened,
                // not refused, after the engine selected its default.
                assert!(factory.init_playout(), "round {round}");
                assert!(factory.playout_is_initialized());
                assert!(factory.stop_playout());
                factory.set_adm_playout_enabled(false);
            }
            peer.close();
        }
        factory.release_platform_adm();
        assert_eq!(factory.platform_adm_ref_count(), 0);
        drop(factory);
    }
}

/// GIVEN a factory with the platform audio module and a listed microphone
/// with a GUID (ADR-0043 amendment of 2026-12-05)
/// WHEN that microphone is chosen by its ID, the voice engine starts at a
/// peer connection, which selects its own default devices, and recording is
/// initialized, started and stopped at once, three times
/// THEN recording opens on the kept choice after the engine's start, and the
/// platform module is released. Which endpoint opened is not read back (no
/// API gives it); the fake-module test checks that a gone, refused or
/// replaced microphone opens nothing.
///
/// Run by choice, as it opens the microphone and records for a moment
/// (a default-run test must not: on macOS a permission request ends a test
/// process outside an app bundle): `cargo test --locked -p
/// persephone-call-worker -- --ignored chosen_microphone`. A machine with
/// no microphone with a GUID (Linux) checks nothing.
#[test]
#[ignore = "records from the microphone"]
fn given_a_chosen_microphone_when_the_voice_engine_starts_then_recording_opens_on_it() {
    let _native = native_tests();
    for round in 0..3 {
        let factory = PeerConnectionFactory::default();
        if !factory.acquire_platform_adm() {
            return;
        }
        let microphones = u16::try_from(factory.recording_devices()).unwrap_or(0);
        let id = microphones
            .checked_sub(1)
            .map(|last| factory.recording_device_guid(last))
            .filter(|id| !id.starts_with("index:"));
        let Some(id) = id else {
            factory.release_platform_adm();
            return;
        };
        assert!(factory.set_recording_device_by_guid(&id), "round {round}");
        let peer = factory
            .create_peer_connection(RtcConfiguration::default())
            .expect("peer connection");
        factory.set_adm_recording_enabled(true);
        // The chosen microphone is found again by its ID and opened, not
        // refused, after the engine selected its default.
        assert!(factory.init_recording(), "round {round}");
        assert!(factory.recording_is_initialized());
        assert!(factory.start_recording(), "round {round}");
        assert!(factory.stop_recording());
        eprintln!("CHOSEN MICROPHONE round {round}: recording opened, of {microphones}");
        factory.set_adm_recording_enabled(false);
        peer.close();
        factory.release_platform_adm();
        assert_eq!(factory.platform_adm_ref_count(), 0);
        drop(factory);
    }
}

/// GIVEN the audio device module proxy with a fake platform module whose
/// device list changes (ADR-0043 amendment of 2026-12-05)
/// WHEN a chosen speaker and microphone are removed before the voice engine
/// starts, after their streams stopped or while the microphone records,
/// refused, replaced by a device of the same name, or share their GUID with
/// another device, or a device, or a second device with the chosen GUID,
/// comes during the module's selection or init, and the engine then selects
/// its defaults and starts its streams, or the proxy switches recording off
/// and on or releases and takes the platform module
/// THEN no stream opens on any device and the engine's defaults never reach
/// the platform module (fail closed); a device with no GUID, or with a GUID
/// that another device has, cannot be chosen; a chosen device that comes
/// back opens at its new index; a list that changed during one selection
/// still opens the chosen device, and one that changes during each
/// selection opens nothing; with no choice the engine's default applies.
/// Each round makes and drops its own threads and proxies, and the
/// process's native resources return to their level after the warm-up.
#[test]
fn given_a_chosen_device_that_is_gone_refused_or_ambiguous_when_the_engine_starts_then_no_stream_opens()
 {
    let _native = native_tests();
    use livekit::webrtc::native::adm_device_choice;
    adm_device_choice::check().expect("warm-up round");
    let before = native_resources();
    for round in 0..ROUNDS {
        if let Err(failure) = adm_device_choice::check() {
            panic!("round {round}: {failure}");
        }
    }
    let after = native_resources();
    if let (Some(before), Some(after)) = (before, after) {
        assert!(
            after <= before + ALLOWED_GROWTH,
            "native resources grew from {before} to {after} over {ROUNDS} rounds"
        );
    }
}

/// Every test in this module holds this lock for its whole run, so they run
/// one at a time, for two reasons:
///
/// * The microphone gain, the adaptive level (ADR-0062 amendment of
///   2026-12-05) and the strong noise suppression switch (ADR-0074) are each
///   one value for the whole process, so no other test changes what a test
///   reads between a set and the read that checks it. The worker's own
///   setters (`run` and `apply_microphone` in `session.rs`) are not reached
///   by unit tests.
/// * Four tests count the process's native resources, and the factories,
///   platform modules and threads of a test that ran beside them were
///   counted too: in parallel runs on 6 December 2026, most went past
///   `ALLOWED_GROWTH` (`docs/evidence/call-audio-level.md`).
static NATIVE_TESTS: Mutex<()> = Mutex::new(());

fn native_tests() -> MutexGuard<'static, ()> {
    // A test that failed while it held the lock leaves nothing to repair:
    // the next one sets the gain and the switch that it checks, and counts
    // from its own start.
    NATIVE_TESTS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One round of the microphone gain workload (ADR-0062): a factory made
/// while a gain is set, a gain change while it lives, the automatic gain
/// control call on a track, and the factory dropped. The caller holds
/// [`native_tests`].
///
/// The report is the oldest live factory's, which can be the factory of a
/// test that runs at the same time; the binding offers no read of one
/// chosen factory. Each read is still exact for the factory made here:
/// every live factory takes each gain that is set and a new factory takes
/// the gain set before it, so with the gain tests one at a time, all live
/// factories hold the gain set last. A read runs on the factory's worker
/// thread after the gain task posted before it. Only a live factory with no
/// audio processing module (its build failed) would report no gain, and
/// that fails this test as it should.
fn gain_round() {
    let factory = PeerConnectionFactory::default();
    let report = capture_processing::capture_processing().expect("a live factory reports");
    assert_eq!(
        report.gain_percent,
        Some(250),
        "a factory made after the gain was set takes it"
    );
    // The gain moves while the factory lives, also under 100 percent, which
    // must not be clamped; a gain over the limit changes nothing.
    let mut expected = 250;
    for (percent, accepted) in [
        (0, true),
        (5, true),
        (50, true),
        (400, true),
        (405, false),
        (100, true),
    ] {
        assert_eq!(
            capture_processing::set_capture_gain_percent(percent),
            accepted
        );
        if accepted {
            expected = u32::from(percent);
        }
        let read = capture_processing::capture_processing().expect("the factory is alive");
        assert_eq!(
            read.gain_percent,
            Some(expected),
            "after a gain of {percent}"
        );
    }
    // The adaptive level (amendment of 2026-12-05) goes through the same
    // registry and the same task as the gain, so it gets the same workload.
    for on in [true, false, true, false] {
        assert!(capture_processing::set_adaptive_level(on));
        let read = capture_processing::capture_processing().expect("the factory is alive");
        assert_eq!(read.adaptive_level, Some(on));
        assert_eq!(read.gain_percent, Some(expected), "the gain stays");
    }
    // A track that no device feeds may refuse the options. The call must be
    // safe either way, also after the factory's other tracks are dropped.
    let track = local_track(&factory);
    let _ = track.set_auto_gain_control(false);
    let _ = track.set_auto_gain_control(true);
    drop(track);
    assert!(capture_processing::set_capture_gain_percent(250));
    drop(factory);
}

/// GIVEN the adaptive level asked for, or not, before a peer connection
/// factory is made (ADR-0062 amendment of 2026-12-05)
/// WHEN the factory is read, a peer connection starts its voice engine, and
/// the choice changes while it lives
/// THEN the audio processing module runs the adaptive digital gain
/// controller (AGC2) exactly when it is asked for, and AGC1 never
/// compresses digitally, also after the engine's start turned AGC1 on: that
/// start makes AGC1's manager, which reads the flag only then.
///
/// The report is the oldest live factory's, which can be another test's
/// (see `gain_round`). Both checks hold for every live factory, so they are
/// exact for any of them. That AGC1 runs is read only when the reported
/// factory's engine has started and asks for gain control, as this
/// factory's does unless another test holds an older one.
#[test]
fn given_the_adaptive_level_when_a_factory_is_read_then_agc2_follows_it_and_agc1_never_compresses()
{
    let _native = native_tests();
    for on in [true, false] {
        assert!(capture_processing::set_adaptive_level(on));
        let factory = PeerConnectionFactory::default();
        let made = capture_processing::capture_processing().expect("a live factory reports");
        assert_eq!(
            made.adaptive_level,
            Some(on),
            "a factory made after the choice takes it: {made:?}"
        );
        assert_eq!(made.agc1_digital, Some(false), "{made:?}");
        let peer = factory
            .create_peer_connection(RtcConfiguration::default())
            .expect("a peer connection starts the voice engine");
        let started = capture_processing::capture_processing().expect("the factory is alive");
        if started.auto_gain_control.requested == Some(true) {
            // The reported engine has started and asks for gain control (a
            // local track of another test can ask for none): AGC1 or AGC2
            // runs; with the adaptive level off, that is AGC1.
            assert_eq!(started.auto_gain_control.active, Some(true), "{started:?}");
        }
        assert_eq!(started.adaptive_level, Some(on), "{started:?}");
        assert_eq!(
            started.agc1_digital,
            Some(false),
            "AGC1 never compresses digitally: {started:?}"
        );
        assert!(capture_processing::set_adaptive_level(!on));
        let changed = capture_processing::capture_processing().expect("the factory is alive");
        assert_eq!(changed.adaptive_level, Some(!on), "{changed:?}");
        assert_eq!(changed.agc1_digital, Some(false), "{changed:?}");
        peer.close();
        drop(peer);
        drop(factory);
    }
    assert!(capture_processing::set_adaptive_level(false));
}

/// GIVEN a microphone gain set before and while peer connection factories
/// exist
/// WHEN factories are made, read, changed, used for automatic gain control
/// and dropped, many times
/// THEN each new factory takes the gain that is set, one over 400 percent
/// changes nothing, a dropped factory is never reached, and the process's
/// native resources return to their level after the warm-up rounds. This is
/// the only test that sets the gain: it is one value for the whole process.
#[test]
fn given_repeated_factories_when_the_gain_is_set_then_each_takes_it_and_resources_are_released() {
    let _native = native_tests();
    assert!(capture_processing::set_capture_gain_percent(250));
    gain_round();
    gain_round();
    let before = native_resources();
    for _ in 0..ROUNDS {
        gain_round();
    }
    let after = native_resources();
    if let (Some(before), Some(after)) = (before, after) {
        assert!(
            after <= before + ALLOWED_GROWTH,
            "native resources grew from {before} to {after} over {ROUNDS} rounds"
        );
    }
    assert!(capture_processing::set_capture_gain_percent(100));
}

/// GIVEN a microphone track from the platform audio device module (a
/// machine with no audio device has none, and the test checks nothing there)
/// WHEN automatic gain control is turned off and on again while the track
/// exists, with no peer connection
/// THEN WebRTC takes each request. The gain is not set here: it is one value
/// for the whole process, and only the factory test above sets it.
#[test]
fn given_a_device_track_when_automatic_level_changes_then_webrtc_takes_it() {
    use livekit::prelude::{LocalAudioTrack, PlatformAudio};
    // The track's factory is LiveKit's runtime factory, often the oldest,
    // whose report the other gain tests read.
    let _native = native_tests();
    let Ok(audio) = PlatformAudio::new() else {
        return;
    };
    crate::session::configure_audio(&audio)
        .expect("the worker's audio setup takes the platform module");
    let track = LocalAudioTrack::create_audio_track("persephone-gain", audio.rtc_source());
    let rtc = track.rtc_track();
    for enabled in [false, true, false, true] {
        assert!(
            rtc.set_auto_gain_control(enabled),
            "WebRTC took automatic gain control {enabled}"
        );
    }
    drop(track);
    drop(audio);
}

/// GIVEN a microphone track from the platform audio device module, sent
/// through a loopback pair of peer connections (it records from the
/// microphone for a moment and sends the sound nowhere)
/// WHEN automatic gain control is turned off and on again, and the gain is
/// set, while the track is sent
/// THEN the audio processing module reports each change: the gain, and
/// automatic gain control as running or not (ADR-0062); and RNNoise
/// denoises the captured frames while strong noise suppression is on, and
/// not while it is off (ADR-0074).
///
/// Run by choice, alone, as it records: `cargo test --locked -p
/// persephone-call-worker -- --ignored loopback_automatic_level`.
#[test]
#[ignore = "records from the microphone"]
fn loopback_automatic_level_follows_the_request_while_the_track_is_sent() {
    use livekit::webrtc::peer_connection::{AnswerOptions, OfferOptions};
    let _native = native_tests();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    runtime.block_on(async {
        let factory = PeerConnectionFactory::default();
        if !factory.acquire_platform_adm() {
            return;
        }
        // As the worker does before the first sound (amendment of 2026-12-05).
        assert!(capture_processing::set_adaptive_level(true));
        factory.set_adm_recording_enabled(true);
        // The receiving side of the loopback must not play the microphone
        // through the speakers.
        factory.set_adm_playout_enabled(false);
        let sender = factory
            .create_peer_connection(RtcConfiguration::default())
            .expect("sending connection");
        let receiver = factory
            .create_peer_connection(RtcConfiguration::default())
            .expect("receiving connection");
        // The two connections trade their candidates, so the media path
        // comes up and the send stream starts, as it does in a call.
        let (to_receiver, from_sender) = sync_channel(64);
        let (to_sender, from_receiver) = sync_channel(64);
        sender.on_ice_candidate(Some(Box::new(move |candidate| {
            let _ = to_receiver.try_send(candidate);
        })));
        receiver.on_ice_candidate(Some(Box::new(move |candidate| {
            let _ = to_sender.try_send(candidate);
        })));
        let track = factory.create_device_audio_track("persephone-loopback");
        sender
            .add_track(MediaStreamTrack::Audio(track.clone()), &["persephone"])
            .expect("audio track added");
        let offer = sender
            .create_offer(OfferOptions::default())
            .await
            .expect("offer");
        sender
            .set_local_description(offer.clone())
            .await
            .expect("local offer");
        receiver
            .set_remote_description(offer)
            .await
            .expect("remote offer");
        let answer = receiver
            .create_answer(AnswerOptions::default())
            .await
            .expect("answer");
        receiver
            .set_local_description(answer.clone())
            .await
            .expect("local answer");
        sender
            .set_remote_description(answer)
            .await
            .expect("remote answer");

        for _ in 0..30 {
            while let Ok(candidate) = from_sender.try_recv() {
                let _ = receiver.add_ice_candidate(candidate).await;
            }
            while let Ok(candidate) = from_receiver.try_recv() {
                let _ = sender.add_ice_candidate(candidate).await;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let report = |what: &str| {
            let state = capture_processing::capture_processing().expect("a live factory");
            eprintln!("LOOPBACK {what}: {state:?}");
            state
        };
        tokio::time::sleep(Duration::from_millis(800)).await;
        // Capture runs with no playout and no built-in echo canceller
        // (ADR-0043 amendment of 2026-11-23): the source's sample time moves
        // and packets leave.
        let stats = sender.get_stats().await.expect("sender statistics");
        let seconds: f64 = stats
            .iter()
            .filter_map(|stat| match stat {
                RtcStats::MediaSource(source) if source.source.kind == "audio" => {
                    Some(source.audio.total_samples_duration)
                }
                _ => None,
            })
            .sum();
        let packets: u64 = stats
            .iter()
            .filter_map(|stat| match stat {
                RtcStats::OutboundRtp(out) => Some(out.sent.packets_sent),
                _ => None,
            })
            .sum();
        eprintln!("LOOPBACK capture with no playout: {seconds:.2} s of samples, {packets} packets");
        assert!(
            seconds > 1.0 && packets > 0,
            "{seconds} s, {packets} packets"
        );
        let sent = report("sent, automatic level on");
        assert_eq!(sent.auto_gain_control.active, Some(true), "{sent:?}");
        assert_eq!(sent.adaptive_level, Some(true), "{sent:?}");
        assert_eq!(sent.agc1_digital, Some(false), "{sent:?}");
        assert!(
            sent.recording,
            "the device module reports capture: {sent:?}"
        );
        // The automatic level moves both switches together, as the worker's
        // `apply_microphone` does: AGC2 alone keeps automatic gain control
        // active.
        assert!(track.set_auto_gain_control(false));
        assert!(capture_processing::set_adaptive_level(false));
        tokio::time::sleep(Duration::from_millis(300)).await;
        let off = report("automatic level off");
        assert_eq!(off.auto_gain_control.active, Some(false), "{off:?}");
        assert_eq!(off.adaptive_level, Some(false), "{off:?}");
        assert!(track.set_auto_gain_control(true));
        assert!(capture_processing::set_adaptive_level(true));
        tokio::time::sleep(Duration::from_millis(300)).await;
        let on = report("automatic level on again");
        assert_eq!(on.auto_gain_control.active, Some(true), "{on:?}");
        assert_eq!(on.adaptive_level, Some(true), "{on:?}");
        assert_eq!(on.agc1_digital, Some(false), "{on:?}");
        assert!(capture_processing::set_capture_gain_percent(250));
        tokio::time::sleep(Duration::from_millis(300)).await;
        let loud = report("gain 250");
        assert_eq!(loud.gain_percent, Some(250));
        assert_eq!(
            loud.auto_gain_control.active,
            Some(true),
            "the voice engine keeps the gain and the automatic level together"
        );
        // A later automatic level change makes the voice engine read and
        // write the configuration again: the gain must survive it.
        assert!(track.set_auto_gain_control(false));
        assert!(capture_processing::set_adaptive_level(false));
        tokio::time::sleep(Duration::from_millis(300)).await;
        let kept = report("gain 250, automatic level off");
        assert_eq!(kept.gain_percent, Some(250), "{kept:?}");
        assert_eq!(kept.auto_gain_control.active, Some(false), "{kept:?}");
        assert_eq!(kept.adaptive_level, Some(false), "{kept:?}");
        assert!(capture_processing::set_capture_gain_percent(100));
        // Strong noise suppression (ADR-0074).
        capture_processing::set_strong_noise_suppression(true);
        let first = capture_processing::noise_suppression();
        tokio::time::sleep(Duration::from_millis(300)).await;
        let running = capture_processing::noise_suppression();
        eprintln!("LOOPBACK strong noise suppression on: {running:?}");
        assert!(
            running.frames_denoised > first.frames_denoised,
            "{running:?}"
        );
        capture_processing::set_strong_noise_suppression(false);
        tokio::time::sleep(Duration::from_millis(50)).await;
        let stopped = capture_processing::noise_suppression();
        tokio::time::sleep(Duration::from_millis(300)).await;
        let still = capture_processing::noise_suppression();
        eprintln!("LOOPBACK strong noise suppression off: {still:?}");
        assert_eq!(still.frames_denoised, stopped.frames_denoised);
        capture_processing::set_strong_noise_suppression(true);
        assert!(capture_processing::set_adaptive_level(false));
        sender.close();
        receiver.close();
        drop(track);
        drop(factory);
    });
}

/// One round of the noise suppression workload (ADR-0074): a factory, whose
/// audio processing module owns one RNNoise denoiser while it lives, a local
/// track, the switch turned off and on, and the factory dropped.
fn denoiser_round() {
    let factory = PeerConnectionFactory::default();
    assert!(
        capture_processing::noise_suppression().denoisers >= 1,
        "a live factory's audio processing module owns a denoiser"
    );
    let track = local_track(&factory);
    capture_processing::set_strong_noise_suppression(false);
    capture_processing::set_strong_noise_suppression(true);
    drop(track);
    drop(factory);
}

/// GIVEN strong noise suppression, which each peer connection factory's
/// audio processing module runs through a denoiser that it owns
/// WHEN factories are made, used and dropped many times
/// THEN no denoiser outlives its factory, and the process's native
/// resources return to their level after the warm-up rounds.
///
/// Other tests in this process can hold a factory at the same time (the
/// LiveKit runtime keeps one for the process), so the count of live
/// denoisers may differ by those few; a denoiser leaked in each round would
/// add one for each of the rounds.
#[test]
fn given_repeated_factories_when_dropped_then_their_denoisers_are_released() {
    let _native = native_tests();
    denoiser_round();
    denoiser_round();
    let before = capture_processing::noise_suppression().denoisers;
    let resources = native_resources();
    for _ in 0..ROUNDS {
        denoiser_round();
    }
    let after = capture_processing::noise_suppression().denoisers;
    assert!(
        after <= before + 3,
        "live denoisers went from {before} to {after} over {ROUNDS} rounds"
    );
    if let (Some(before), Some(after)) = (resources, native_resources()) {
        assert!(
            after <= before + ALLOWED_GROWTH,
            "native resources grew from {before} to {after} over {ROUNDS} rounds"
        );
    }
    assert!(capture_processing::noise_suppression().strong);
}

/// Steady room noise in WebRTC's float range, like a fan or traffic: white
/// noise from a fixed linear congruential generator, so every run gets the
/// same sound, through a one-pole low-pass filter (most of its energy is
/// under about 400 Hz at 48 kHz).
struct RoomNoise {
    seed: u32,
    filtered: f32,
}

impl RoomNoise {
    fn frame(&mut self, amplitude: f32) -> [f32; capture_processing::FRAME_SAMPLES] {
        let mut frame = [0.0; capture_processing::FRAME_SAMPLES];
        for sample in &mut frame {
            self.seed = self
                .seed
                .wrapping_mul(1_664_525)
                .wrapping_add(1_013_904_223);
            // The top 16 bits, as a value from -1.0 to just under 1.0.
            let unit = f32::from(u16::try_from(self.seed >> 16).unwrap_or(0)) / 32_768.0 - 1.0;
            self.filtered = 0.95 * self.filtered + 0.05 * unit;
            *sample = self.filtered * amplitude;
        }
        frame
    }
}

fn energy(frame: &[f32]) -> f64 {
    frame.iter().map(|&s| f64::from(s) * f64::from(s)).sum()
}

/// GIVEN a denoiser made as the audio processing module makes it
/// WHEN steady room noise goes through it at 48 kHz, with the switch on,
/// off and on again, and frames of other formats go through it
/// THEN the noise is at least 20 dB quieter once RNNoise has adapted, a
/// frame passes through unchanged while the switch is off, and a format or
/// a channel that RNNoise does not take passes through unchanged and is
/// counted.
///
/// RNNoise lowers noise like this by 40 to 60 dB, measured on 30 November
/// 2026. It lowers full-band white hiss by only 1 to 10 dB; WebRTC's own
/// noise suppression, which stays on, is the part that handles steady hiss
/// (ADR-0074). Whether speech stays clear needs a listening test: no speech
/// sample is in the repository.
#[test]
fn given_steady_noise_when_denoised_then_it_is_quieter_and_other_formats_pass() {
    let _native = native_tests();
    capture_processing::set_strong_noise_suppression(true);
    let mut denoiser = capture_processing::new_capture_denoiser();
    denoiser.initialize(capture_processing::SAMPLE_RATE_HZ, 1);
    let mut noise = RoomNoise {
        seed: 7,
        filtered: 0.0,
    };
    let (mut input, mut output) = (0.0, 0.0);
    // Two seconds: the first second lets RNNoise adapt to the noise.
    for index in 0..200 {
        let original = noise.frame(4000.0);
        let mut frame = original;
        assert!(denoiser.begin_frame());
        denoiser.process_channel(0, &mut frame);
        assert!(frame.iter().all(|s| s.is_finite()));
        if index >= 100 {
            input += energy(&original);
            output += energy(&frame);
        }
    }
    let reduction_db = 10.0 * (input / output.max(f64::MIN_POSITIVE)).log10();
    assert!(
        reduction_db >= 20.0,
        "steady room noise was lowered by {reduction_db:.1} dB"
    );

    // Off: the frame passes through unchanged.
    capture_processing::set_strong_noise_suppression(false);
    let original = noise.frame(4000.0);
    let mut frame = original;
    assert!(!denoiser.begin_frame());
    assert_eq!(frame, original);
    // On again: RNNoise runs from a fresh state.
    capture_processing::set_strong_noise_suppression(true);
    let denoised = capture_processing::noise_suppression().frames_denoised;
    assert!(denoiser.begin_frame());
    denoiser.process_channel(0, &mut frame);
    assert!(capture_processing::noise_suppression().frames_denoised > denoised);

    // A channel past the format's, or a short frame, passes and is counted.
    let passed = capture_processing::noise_suppression().frames_passed;
    let mut extra = original;
    denoiser.process_channel(1, &mut extra);
    assert_eq!(extra, original);
    let mut short = [1000.0_f32; 160];
    denoiser.process_channel(0, &mut short);
    assert!(short.iter().all(|&s| s == 1000.0));
    assert!(capture_processing::noise_suppression().frames_passed >= passed + 2);

    // Formats RNNoise does not take pass through unchanged.
    for (rate, channels) in [
        (16_000, 1),
        (32_000, 1),
        (44_100, 1),
        (48_000, 0),
        (48_000, 3),
        (-1, 1),
    ] {
        denoiser.initialize(rate, channels);
        let mut frame = original;
        denoiser.begin_frame();
        denoiser.process_channel(0, &mut frame);
        assert_eq!(frame, original, "{rate} Hz, {channels} channels");
    }
    // Stereo at 48 kHz: both channels are denoised.
    denoiser.initialize(capture_processing::SAMPLE_RATE_HZ, 2);
    let denoised = capture_processing::noise_suppression().frames_denoised;
    for channel in 0..capture_processing::MAX_CHANNELS {
        let mut frame = original;
        denoiser.process_channel(channel, &mut frame);
    }
    assert!(capture_processing::noise_suppression().frames_denoised >= denoised + 2);
    drop(denoiser);
}

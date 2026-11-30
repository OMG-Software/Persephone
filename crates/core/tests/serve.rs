//! The core's request loop, driven over in-memory streams.

use persephone_contracts::AppStatus;
use persephone_core::{Core, MILESTONE, REVISION, ServeEnd, views::Fixtures};
use persephone_core_protocol::{
    Call, CoreMessage, ErrorCode, Event, MAX_SUBSCRIPTIONS, Outcome, Reply, Request, receive, send,
};
use persephone_media_protocol::{FrameHeader, FrameKind, ResourceBudgets};
use std::io::Cursor;

mod common;

fn requests(ids: &[u32]) -> Vec<u8> {
    let mut wire = Vec::new();
    for &id in ids {
        send(
            &mut wire,
            &Request {
                id,
                call: Call::AppStatus {},
            },
        )
        .unwrap();
    }
    wire
}

fn serve(input: Vec<u8>, output: &mut Vec<u8>) -> ServeEnd {
    persephone_core::serve(&Core::default(), Cursor::new(input), output)
}

fn messages(wire: Vec<u8>) -> Vec<CoreMessage> {
    let budgets = ResourceBudgets::default();
    let mut reader = Cursor::new(wire);
    std::iter::from_fn(|| receive::<_, CoreMessage>(&mut reader, &budgets).ok()).collect()
}

fn replies(wire: Vec<u8>) -> Vec<Reply> {
    messages(wire)
        .into_iter()
        .map(|message| match message {
            CoreMessage::Reply(reply) => reply,
            CoreMessage::Event(event) => panic!("unexpected event {event:?}"),
        })
        .collect()
}

fn raw_frame(kind: FrameKind, body: &[u8]) -> Vec<u8> {
    let mut wire = FrameHeader {
        kind,
        length: body.len() as u64,
        width: 0,
        height: 0,
    }
    .encode()
    .to_vec();
    wire.extend_from_slice(body);
    wire
}

#[test]
fn given_requests_then_each_gets_a_matching_typed_reply_until_the_ui_closes() {
    let mut output = Vec::new();
    assert_eq!(serve(requests(&[1, 2, 9]), &mut output), ServeEnd::UiClosed);
    let replies = replies(output);
    assert_eq!(replies.iter().map(|r| r.id).collect::<Vec<_>>(), [1, 2, 9]);
    for reply in replies {
        let Outcome::Ok(value) = reply.outcome else {
            panic!("app_status failed: {reply:?}");
        };
        let status: AppStatus = serde_json::from_value(value).unwrap();
        assert_eq!(status.milestone, MILESTONE);
        assert_eq!(status.version, env!("CARGO_PKG_VERSION"));
        assert_eq!(status.revision, REVISION);
    }
}

/// GIVEN a core built from this Git checkout
/// WHEN its revision is read
/// THEN it is the checked-out commit, shortened; outside this checkout (no
/// Git, or another repository around a source archive) it is "unknown" or a
/// commit ID from CI, never another repository's commit.
#[test]
fn given_a_build_then_the_revision_names_the_checked_out_commit() {
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_COMMON_DIR")
            .arg("-C")
            .arg(env!("CARGO_MANIFEST_DIR"))
            .args(args)
            .output()
            .ok()
            .filter(|output| output.status.success())
            .map(|output| String::from_utf8(output.stdout).unwrap().trim().to_owned())
    };
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let own = git(&["rev-parse", "--show-toplevel"])
        .and_then(|top| std::fs::canonicalize(top).ok())
        .is_some_and(|top| Some(top) == std::fs::canonicalize(root).ok());
    match git(&["rev-parse", "HEAD"]).filter(|_| own) {
        Some(head) => assert_eq!(REVISION, &head[..12]),
        None => assert!(
            REVISION == "unknown"
                || (REVISION.len() == 12
                    && REVISION
                        .bytes()
                        .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))),
            "{REVISION}"
        ),
    }
}

/// Anything a correct UI never sends ends the session: earlier requests are
/// answered, the bad one and everything after it are not.
#[test]
fn given_a_protocol_violation_then_the_core_stops_serving_without_replying_to_it() {
    for bad in [
        raw_frame(
            FrameKind::Control,
            br#"{"id":5,"call":{"command":"export_keys"}}"#,
        ),
        raw_frame(FrameKind::Control, b"\xff\xfe not json"),
        raw_frame(FrameKind::EncodedImage, b"{}"),
        // A header announcing 64 MiB: refused from the header alone.
        FrameHeader {
            kind: FrameKind::Control,
            length: 64 * 1024 * 1024,
            width: 0,
            height: 0,
        }
        .encode()
        .to_vec(),
        vec![99; 17],
    ] {
        let mut input = requests(&[1]);
        input.extend(bad);
        input.extend(requests(&[2]));
        let mut output = Vec::new();
        assert_eq!(serve(input, &mut output), ServeEnd::ProtocolViolation);
        let replies = replies(output);
        assert_eq!(replies.iter().map(|r| r.id).collect::<Vec<_>>(), [1]);
    }
}

fn paste(id: u32, length: u32) -> Request {
    Request {
        id,
        call: Call::PasteImage {
            room_id: "!r:s".into(),
            length,
        },
    }
}

/// GIVEN no signed-in account WHEN an image is pasted THEN it is answered
/// `not_found` like a pick, its bytes are read with it, and the next request
/// is still answered.
#[test]
fn given_a_pasted_image_without_an_account_then_it_is_refused_and_the_channel_stays_in_step() {
    let mut input = Vec::new();
    persephone_core_protocol::send_pasted_image(&mut input, &paste(1, 4), b"PNG!").unwrap();
    input.extend(requests(&[2]));
    let mut output = Vec::new();
    assert_eq!(serve(input, &mut output), ServeEnd::UiClosed);
    let replies = replies(output);
    assert_eq!(replies.iter().map(|r| r.id).collect::<Vec<_>>(), [1, 2]);
    assert_eq!(replies[0].outcome, Outcome::Error(ErrorCode::NotFound));
    assert!(matches!(replies[1].outcome, Outcome::Ok(_)));
}

/// GIVEN a paste request WHEN its image frame is missing, of another length
/// or another kind THEN the core stops serving without answering it.
#[test]
fn given_a_paste_without_its_exact_image_then_the_core_stops_serving() {
    for image in [
        requests(&[2]),
        raw_frame(FrameKind::EncodedImage, b"abc"),
        raw_frame(FrameKind::Control, b"abcd"),
    ] {
        let mut input = requests(&[1]);
        send(&mut input, &paste(5, 4)).unwrap();
        input.extend(image);
        let mut output = Vec::new();
        assert_eq!(serve(input, &mut output), ServeEnd::ProtocolViolation);
        assert_eq!(
            replies(output).iter().map(|r| r.id).collect::<Vec<_>>(),
            [1]
        );
    }
}

#[test]
fn given_truncated_frame_then_it_counts_as_the_ui_closing() {
    let mut input = requests(&[1]);
    let partial = requests(&[2]);
    input.extend(&partial[..partial.len() - 3]);
    let mut output = Vec::new();
    assert_eq!(serve(input, &mut output), ServeEnd::UiClosed);
    assert_eq!(replies(output).len(), 1);
}

/// Walks a room of large messages through the real frame writer and reader:
/// every page must fit one control frame. Invalid arguments get error replies
/// and the session continues.
#[test]
fn given_large_history_then_every_page_fits_a_control_frame_and_bad_arguments_get_errors() {
    use persephone_contracts::TimelinePage;
    let mut cursor: Option<String> = None;
    let mut pages = 0;
    loop {
        let mut input = Vec::new();
        send(
            &mut input,
            &Request {
                id: pages,
                call: Call::TimelinePage {
                    room_id: "!long:example.invalid".into(),
                    cursor: cursor.clone(),
                },
            },
        )
        .unwrap();
        let mut output = Vec::new();
        assert_eq!(serve(input, &mut output), ServeEnd::UiClosed);
        assert!(
            output.len() <= 17 + 128 * 1024,
            "reply frame {} bytes",
            output.len()
        );
        let reply = replies(output).pop().expect("a page reply");
        let Outcome::Ok(value) = reply.outcome else {
            panic!("{reply:?}");
        };
        let page: TimelinePage = serde_json::from_value(value).unwrap();
        pages += 1;
        match page.next_cursor {
            Some(next) => cursor = Some(next),
            None => break,
        }
    }
    assert!(
        pages >= 4,
        "60 messages of 8 KiB need several pages, got {pages}"
    );

    let mut input = Vec::new();
    for (id, room, cursor) in [
        (1, "!missing:example.invalid", None),
        (2, "!planning:example.invalid", Some("t1.0".to_string())),
    ] {
        send(
            &mut input,
            &Request {
                id,
                call: Call::TimelinePage {
                    room_id: room.into(),
                    cursor,
                },
            },
        )
        .unwrap();
    }
    input.extend(requests(&[3]));
    let mut output = Vec::new();
    assert_eq!(serve(input, &mut output), ServeEnd::UiClosed);
    let outcomes: Vec<Outcome> = replies(output).into_iter().map(|r| r.outcome).collect();
    assert_eq!(outcomes[0], Outcome::Error(ErrorCode::NotFound));
    assert_eq!(outcomes[1], Outcome::Error(ErrorCode::InvalidArgument));
    assert!(matches!(outcomes[2], Outcome::Ok(_)), "session continued");
}

fn call(id: u32, call: Call) -> Request {
    Request { id, call }
}

fn subscribe(room: &str) -> Call {
    Call::Subscribe {
        room_id: room.into(),
    }
}

#[test]
fn given_subscriptions_then_bad_rooms_and_too_many_are_refused() {
    let core = Core::default();
    let ok = Outcome::Ok(serde_json::Value::Null);
    assert_eq!(
        core.handle(&call(1, subscribe("!planning:example.invalid")))
            .outcome,
        ok
    );
    // Subscribing twice is not an error and takes no extra slot.
    assert_eq!(
        core.handle(&call(2, subscribe("!planning:example.invalid")))
            .outcome,
        ok
    );
    assert_eq!(
        core.handle(&call(3, subscribe("!missing:example.invalid")))
            .outcome,
        Outcome::Error(ErrorCode::NotFound)
    );
    for bad in ["planning", &format!("!{}", "x".repeat(255))] {
        assert_eq!(
            core.handle(&call(4, subscribe(bad))).outcome,
            Outcome::Error(ErrorCode::InvalidArgument)
        );
    }

    let core = Core::new(Fixtures::default().with_empty_rooms(MAX_SUBSCRIPTIONS));
    for n in 0..MAX_SUBSCRIPTIONS {
        let room = format!("!empty-{n}:example.invalid");
        assert_eq!(core.handle(&call(5, subscribe(&room))).outcome, ok);
    }
    let room = "!planning:example.invalid";
    assert_eq!(
        core.handle(&call(6, subscribe(room))).outcome,
        Outcome::Error(ErrorCode::LimitExceeded)
    );
    // Freeing a slot makes room again.
    core.handle(&call(
        7,
        Call::Unsubscribe {
            room_id: "!empty-0:example.invalid".into(),
        },
    ));
    assert_eq!(core.handle(&call(8, subscribe(room))).outcome, ok);
}

#[test]
fn given_many_changes_before_the_ui_reads_then_one_notification_is_pending_per_room() {
    let core = Core::default();
    core.handle(&call(1, subscribe("!planning:example.invalid")));
    for n in 0..10_000 {
        assert!(core.post_message(
            "!planning:example.invalid",
            "@a:example.invalid",
            format!("m{n}")
        ));
    }
    // Unsubscribed rooms change silently.
    assert!(core.post_message("!bidi:example.invalid", "@a:example.invalid", "x".into()));
    assert!(!core.post_message("!missing:example.invalid", "@a:example.invalid", "x".into()));
    assert_eq!(core.pending_notifications(), 1);

    core.handle(&call(
        2,
        Call::Unsubscribe {
            room_id: "!planning:example.invalid".into(),
        },
    ));
    assert_eq!(
        core.pending_notifications(),
        0,
        "unsubscribing drops pending"
    );
}

#[test]
fn given_a_subscribed_room_changes_while_serving_then_the_ui_gets_an_event_and_the_new_message() {
    use persephone_contracts::{TimelineItem, TimelinePage};
    use std::io::{PipeReader, PipeWriter};

    let core = Core::default();
    let (from_ui, mut to_core): (PipeReader, PipeWriter) = std::io::pipe().unwrap();
    let (mut from_core, to_ui) = std::io::pipe().unwrap();
    let budgets = ResourceBudgets::default();
    std::thread::scope(|scope| {
        let server = scope.spawn(|| persephone_core::serve(&core, from_ui, to_ui));
        send(
            &mut to_core,
            &call(1, subscribe("!planning:example.invalid")),
        )
        .unwrap();
        let Ok(CoreMessage::Reply(reply)) = receive(&mut from_core, &budgets) else {
            panic!("subscribe reply");
        };
        assert_eq!(reply.outcome, Outcome::Ok(serde_json::Value::Null));

        core.post_message(
            "!planning:example.invalid",
            "@a:example.invalid",
            "fresh".into(),
        );
        let Ok(CoreMessage::Event(Event::RoomChanged { room_id })) =
            receive::<_, CoreMessage>(&mut from_core, &budgets)
        else {
            panic!("room changed event");
        };
        assert_eq!(room_id, "!planning:example.invalid");

        send(
            &mut to_core,
            &call(
                2,
                Call::TimelinePage {
                    room_id,
                    cursor: None,
                },
            ),
        )
        .unwrap();
        let Ok(CoreMessage::Reply(Reply {
            id: 2,
            outcome: Outcome::Ok(value),
        })) = receive(&mut from_core, &budgets)
        else {
            panic!("page reply");
        };
        let page: TimelinePage = serde_json::from_value(value).unwrap();
        let Some(TimelineItem::Message { body, event_id, .. }) = page.items.last() else {
            panic!("message");
        };
        assert_eq!((body.as_str(), event_id.as_str()), ("fresh", "$live-250"));

        drop(to_core);
        assert_eq!(server.join().unwrap(), ServeEnd::UiClosed);
    });
    assert!(
        !core.wait_running(std::time::Duration::from_secs(5)),
        "closed after serving"
    );
}

/// Over real pipes, with a profile and no account: views are empty (never the
/// synthetic fixtures); locking tells the UI and refuses views; unlocking
/// tells the UI again and views return.
#[test]
fn given_a_profile_when_the_ui_locks_and_unlocks_then_views_follow_the_session() {
    use persephone_contracts::StoreState;
    use std::io::{PipeReader, PipeWriter};

    let dir = tempfile::TempDir::new().unwrap();
    let core = Core::default().with_session(common::open_session(dir.path()));
    let (from_ui, mut to_core): (PipeReader, PipeWriter) = std::io::pipe().unwrap();
    let (mut from_core, to_ui) = std::io::pipe().unwrap();
    let budgets = ResourceBudgets::default();
    // Sends one call and returns its outcome and any events read before it.
    let mut ask = move |id: u32, call: Call| -> (Outcome, Vec<Event>) {
        send(&mut to_core, &self::call(id, call)).unwrap();
        let mut events = Vec::new();
        loop {
            match receive::<_, CoreMessage>(&mut from_core, &budgets).unwrap() {
                CoreMessage::Event(event) => events.push(event),
                CoreMessage::Reply(reply) => {
                    assert_eq!(reply.id, id);
                    return (reply.outcome, events);
                }
            }
        }
    };
    let state = |outcome: Outcome| match outcome {
        Outcome::Ok(value) => serde_json::from_value::<StoreState>(value).unwrap(),
        other => panic!("{other:?}"),
    };

    std::thread::scope(|scope| {
        let server = scope.spawn(|| persephone_core::serve(&core, from_ui, to_ui));
        let empty = Outcome::Ok(serde_json::json!({"rooms": [], "truncated": false}));
        assert_eq!(
            ask(1, Call::RoomList {}).0,
            empty,
            "no fixtures with a profile"
        );
        assert_eq!(
            ask(2, subscribe("!planning:example.invalid")).0,
            Outcome::Error(ErrorCode::NotFound)
        );

        let (outcome, mut events) = ask(3, Call::LockSession {});
        assert_eq!(state(outcome), StoreState::Locked);
        // The event may be written just before or just after the reply.
        events.extend(match ask(4, Call::AppStatus {}) {
            (Outcome::Ok(value), more) => {
                let status: AppStatus = serde_json::from_value(value).unwrap();
                assert_eq!(status.store, StoreState::Locked);
                more
            }
            other => panic!("{other:?}"),
        });
        assert_eq!(events, [Event::SessionChanged {}]);

        for (id, call) in [
            (5, Call::RoomList {}),
            (
                6,
                Call::TimelinePage {
                    room_id: "!planning:example.invalid".into(),
                    cursor: None,
                },
            ),
            (7, subscribe("!planning:example.invalid")),
        ] {
            assert_eq!(ask(id, call).0, Outcome::Error(ErrorCode::Locked));
        }

        // The passphrase is asked on a worker thread: the reply comes at once,
        // and the result follows as a session change.
        let (outcome, mut events) = ask(8, Call::UnlockSession {});
        assert_eq!(state(outcome), StoreState::Unlocking);
        let mut id = 9;
        loop {
            let (outcome, more) = ask(id, Call::AppStatus {});
            events.extend(more);
            let Outcome::Ok(value) = outcome else {
                panic!("{outcome:?}");
            };
            let status: AppStatus = serde_json::from_value(value).unwrap();
            if status.store == StoreState::Protected {
                break;
            }
            assert_eq!(status.store, StoreState::Unlocking);
            assert!(id < 2000, "the unlock never finished");
            id += 1;
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(!events.is_empty());
        assert!(
            events
                .iter()
                .all(|event| *event == Event::SessionChanged {})
        );
        assert_eq!(ask(id + 1, Call::RoomList {}).0, empty);

        // Closes the UI's ends of both pipes.
        drop(ask);
        assert_eq!(server.join().unwrap(), ServeEnd::UiClosed);
    });
    let (state, _) = core
        .session()
        .lock(std::time::Duration::from_secs(30), || {});
    assert_eq!(state, StoreState::Locked);
}

/// GIVEN a UI connection that subscribed and then ended WHEN the core is
/// reopened for a new UI THEN the new connection is served from a clean
/// start: not ready until it sends a request, and with no old subscription.
#[test]
fn given_a_replaced_ui_then_the_reopened_core_serves_the_new_one_from_a_clean_start() {
    use std::io::{PipeReader, PipeWriter};

    let core = Core::default();
    let budgets = ResourceBudgets::default();
    let room = "!planning:example.invalid";
    assert!(!core.ui_ready(), "nothing has reached the core yet");
    std::thread::scope(|scope| {
        let (from_ui, mut to_core): (PipeReader, PipeWriter) = std::io::pipe().unwrap();
        let (mut from_core, to_ui) = std::io::pipe().unwrap();
        let server = scope.spawn(|| persephone_core::serve(&core, from_ui, to_ui));
        send(&mut to_core, &call(1, subscribe(room))).unwrap();
        let Ok(CoreMessage::Reply(_)) = receive::<_, CoreMessage>(&mut from_core, &budgets) else {
            panic!("subscribe reply");
        };
        assert!(core.ui_ready(), "the first request marks the page as ready");
        drop(to_core);
        assert_eq!(server.join().unwrap(), ServeEnd::UiClosed);
    });

    core.reopen();
    assert!(!core.ui_ready(), "readiness belongs to one connection");
    assert!(core.post_message(room, "@a:example.invalid", "x".into()));
    assert_eq!(
        core.pending_notifications(),
        0,
        "the old subscription is gone"
    );
    assert!(
        core.wait_running(std::time::Duration::from_millis(10)),
        "open for the new connection"
    );

    let mut output = Vec::new();
    assert_eq!(
        persephone_core::serve(&core, Cursor::new(requests(&[7])), &mut output),
        ServeEnd::UiClosed
    );
    assert_eq!(replies(output)[0].id, 7, "the new UI is answered");
}

/// The reply to `call` as its typed value, or its error code.
fn answer<T: serde::de::DeserializeOwned>(core: &Core, call: Call) -> Result<T, ErrorCode> {
    match core.handle(&Request { id: 1, call }).outcome {
        Outcome::Ok(value) => Ok(serde_json::from_value(value).unwrap()),
        Outcome::Error(code) => Err(code),
    }
}

/// GIVEN a core with no call WHEN the page asks for the call status, leaves,
/// mutes, deafens or sets the volume THEN each is answered with an idle
/// status and no error, and nothing crosses but codes; a volume over 100
/// percent is refused.
#[test]
fn given_no_call_then_status_leave_and_mute_answer_idle() {
    use persephone_contracts::CallStatus;
    let core = Core::default();
    for call in [
        Call::CallStatus {},
        Call::CallLeave {},
        Call::CallMute { muted: true },
        Call::CallMute { muted: false },
        Call::CallDeafen { deafened: true },
        Call::CallDeafen { deafened: false },
        Call::CallVolume { percent: 0 },
        Call::CallVolume { percent: 100 },
    ] {
        assert_eq!(
            answer::<CallStatus>(&core, call.clone()),
            Ok(CallStatus::idle()),
            "{call:?}"
        );
    }
    for percent in [101, 255] {
        assert_eq!(
            answer::<CallStatus>(&core, Call::CallVolume { percent }),
            Err(ErrorCode::InvalidArgument)
        );
    }
}

/// GIVEN an open profile WHEN the page sets the call volume THEN it is saved
/// in the call device record and kept when the devices are saved again, and
/// the volume keeps the saved devices; no call is not an error.
#[test]
fn given_a_profile_when_the_call_volume_is_set_then_it_is_saved_with_the_devices() {
    use persephone_contracts::CallStatus;
    use persephone_core::calls::devices::{Selection, load};
    let dir = tempfile::TempDir::new().unwrap();
    let core = Core::default().with_session(common::open_session(dir.path()));
    let saved = |core: &Core| -> Selection {
        let lease = core.session().admit().unwrap();
        lease.stores().block_on(load(lease.stores())).unwrap()
    };
    assert_eq!(saved(&core).volume(), 100, "no record is full volume");
    assert_eq!(
        answer::<CallStatus>(&core, Call::CallVolume { percent: 40 }),
        Ok(CallStatus::idle())
    );
    assert_eq!(saved(&core).volume, Some(40));
    assert_eq!(
        answer::<serde_json::Value>(
            &core,
            Call::SetCallDevices {
                recording: Some("mic".into()),
                playout: None,
                camera: None,
            },
        ),
        Ok(serde_json::Value::Null)
    );
    let record = saved(&core);
    assert_eq!(
        record.volume,
        Some(40),
        "saving the devices keeps the volume"
    );
    assert_eq!(record.recording.as_deref(), Some("mic"));
    assert_eq!(
        answer::<CallStatus>(&core, Call::CallVolume { percent: 0 }),
        Ok(CallStatus::idle())
    );
    let record = saved(&core);
    assert_eq!(record.volume, Some(0));
    assert_eq!(
        record.recording.as_deref(),
        Some("mic"),
        "the volume keeps the devices"
    );
}

/// GIVEN an open profile WHEN the page sets the camera send resolution THEN
/// it is saved in the call device record, kept when the devices or the video
/// effect are saved, and the devices and the effect keep it; no record reads
/// as Auto, and no call is not an error (ADR-0070).
#[test]
fn given_a_profile_when_the_video_quality_is_set_then_it_is_saved_with_the_devices() {
    use persephone_contracts::{CallStatus, CallVideoQuality};
    use persephone_core::calls::devices::{Selection, load};
    let dir = tempfile::TempDir::new().unwrap();
    let core = Core::default().with_session(common::open_session(dir.path()));
    let saved = |core: &Core| -> Selection {
        let lease = core.session().admit().unwrap();
        lease.stores().block_on(load(lease.stores())).unwrap()
    };
    assert_eq!(
        saved(&core).video_quality(),
        CallVideoQuality::Auto,
        "no record is Auto"
    );
    for quality in [
        CallVideoQuality::P1080,
        CallVideoQuality::P480,
        CallVideoQuality::Auto,
        CallVideoQuality::P1440,
    ] {
        assert_eq!(
            answer::<CallStatus>(&core, Call::CallVideoQuality { quality }),
            Ok(CallStatus::idle()),
            "{quality:?}"
        );
        assert_eq!(saved(&core).video_quality(), quality);
    }
    assert_eq!(
        answer::<serde_json::Value>(
            &core,
            Call::SetCallDevices {
                recording: Some("mic".into()),
                playout: None,
                camera: Some("cam".into()),
            },
        ),
        Ok(serde_json::Value::Null)
    );
    let record = saved(&core);
    assert_eq!(
        record.video_quality(),
        CallVideoQuality::P1440,
        "saving the devices keeps the resolution"
    );
    assert_eq!(record.camera.as_deref(), Some("cam"));
    assert_eq!(
        answer::<CallStatus>(
            &core,
            Call::CallVideoEffect {
                background: None,
                blur: None,
                filter: None,
                mirror: Some(false),
            },
        ),
        Ok(CallStatus::idle())
    );
    assert_eq!(
        saved(&core).video_quality(),
        CallVideoQuality::P1440,
        "saving the effect keeps the resolution"
    );
    assert_eq!(
        answer::<CallStatus>(
            &core,
            Call::CallVideoQuality {
                quality: CallVideoQuality::P720
            }
        ),
        Ok(CallStatus::idle())
    );
    let record = saved(&core);
    assert_eq!(record.video_quality(), CallVideoQuality::P720);
    assert_eq!(
        (record.camera.as_deref(), record.mirror),
        (Some("cam"), Some(false)),
        "the resolution keeps the devices and the mirror"
    );
}

/// GIVEN an open profile WHEN the page sets the video effect and the mirror
/// THEN all are saved in the call device record, kept when the devices are
/// saved again, and the effect keeps the devices; WHEN it sends only one
/// field (background, blur, filter or mirror) THEN the others keep their
/// saved values; no call is not an error, and
/// a blur off the 10 percent steps or a command with neither is refused
/// before anything is saved (ADR-0068).
#[test]
fn given_a_profile_when_the_video_effect_is_set_then_it_is_saved_with_the_devices() {
    use persephone_contracts::{CallBackground, CallColourFilter, CallStatus, CallVideoEffect};
    use persephone_core::calls::devices::{Selection, load};
    let dir = tempfile::TempDir::new().unwrap();
    let core = Core::default().with_session(common::open_session(dir.path()));
    let saved = |core: &Core| -> Selection {
        let lease = core.session().admit().unwrap();
        lease.stores().block_on(load(lease.stores())).unwrap()
    };
    assert_eq!(
        (saved(&core).effect(), saved(&core).mirror()),
        (CallVideoEffect::default(), true),
        "no record is no effect and a mirrored preview"
    );
    let sea = CallVideoEffect {
        background: CallBackground::Sea,
        blur: 30,
        filter: CallColourFilter::Cool,
    };
    // One command, with every field set.
    let effect = |background, blur, filter, mirror| Call::CallVideoEffect {
        background,
        blur,
        filter,
        mirror,
    };
    assert_eq!(
        answer::<CallStatus>(
            &core,
            effect(
                Some(CallBackground::Sea),
                Some(30),
                Some(CallColourFilter::Cool),
                Some(true)
            ),
        ),
        Ok(CallStatus::idle())
    );
    assert_eq!(
        (saved(&core).effect, saved(&core).mirror),
        (Some(sea), Some(true))
    );
    assert_eq!(
        answer::<serde_json::Value>(
            &core,
            Call::SetCallDevices {
                recording: Some("mic".into()),
                playout: None,
                camera: None,
            },
        ),
        Ok(serde_json::Value::Null)
    );
    let record = saved(&core);
    assert_eq!(
        (record.effect, record.mirror),
        (Some(sea), Some(true)),
        "saving the devices keeps the effect"
    );
    let plain = CallVideoEffect::default();
    assert_eq!(
        answer::<CallStatus>(
            &core,
            effect(
                Some(CallBackground::None),
                Some(plain.blur),
                Some(CallColourFilter::None),
                Some(false)
            ),
        ),
        Ok(CallStatus::idle())
    );
    let record = saved(&core);
    assert_eq!((record.effect, record.mirror), (Some(plain), Some(false)));
    assert_eq!(
        record.recording.as_deref(),
        Some("mic"),
        "the effect keeps the devices"
    );
    // Each field alone changes only itself. A window with an old copy of the
    // other fields never brings them back (ADR-0068).
    let alone = |core: &Core, call: Call| {
        assert_eq!(answer::<CallStatus>(core, call), Ok(CallStatus::idle()));
        let record = saved(core);
        (record.effect(), record.mirror())
    };
    assert_eq!(
        alone(&core, effect(Some(CallBackground::Sea), None, None, None)),
        (
            CallVideoEffect {
                background: CallBackground::Sea,
                ..plain
            },
            false
        ),
        "a background alone keeps the blur, the filter and the mirror"
    );
    assert_eq!(
        alone(
            &core,
            effect(None, None, Some(CallColourFilter::Cool), None)
        ),
        (
            CallVideoEffect {
                background: CallBackground::Sea,
                filter: CallColourFilter::Cool,
                ..plain
            },
            false
        ),
        "a filter alone keeps the background"
    );
    assert_eq!(
        alone(&core, effect(None, Some(30), None, None)),
        (sea, false),
        "a blur alone keeps the background and the filter"
    );
    assert_eq!(
        alone(&core, effect(None, None, None, Some(true))),
        (sea, true),
        "a mirror alone keeps the whole effect"
    );
    assert_eq!(
        alone(&core, effect(Some(CallBackground::Blur), None, None, None)),
        (
            CallVideoEffect {
                background: CallBackground::Blur,
                ..sea
            },
            true
        ),
        "a background alone keeps the saved blur strength"
    );
    let before = saved(&core);
    assert_eq!(
        answer::<CallStatus>(&core, effect(None, None, None, None)),
        Err(ErrorCode::InvalidArgument),
        "a command that changes nothing is refused"
    );
    for blur in [0, 55, 110] {
        assert_eq!(
            answer::<CallStatus>(
                &core,
                effect(Some(CallBackground::Blur), Some(blur), None, Some(false)),
            ),
            Err(ErrorCode::InvalidArgument),
            "{blur}"
        );
    }
    let after = saved(&core);
    assert_eq!(
        (after.effect, after.mirror),
        (before.effect, before.mirror),
        "a refused effect saves nothing"
    );
}

/// GIVEN a malformed room ID WHEN the page asks for readiness or a join THEN
/// the core refuses it before any other work; a valid ID without a homeserver
/// is not found.
#[test]
fn given_call_commands_then_room_ids_are_checked_and_synthetic_data_has_no_call() {
    use persephone_contracts::CallReadiness;
    let core = Core::default();
    for room_id in ["", "not-a-room", &format!("!{}:s", "r".repeat(300))] {
        for call in [
            Call::CallReadiness {
                room_id: room_id.into(),
            },
            Call::CallJoin {
                room_id: room_id.into(),
                video: false,
            },
            Call::CallJoin {
                room_id: room_id.into(),
                video: true,
            },
        ] {
            assert_eq!(
                answer::<serde_json::Value>(&core, call),
                Err(ErrorCode::InvalidArgument),
                "{room_id:?}"
            );
        }
    }
    for call in [
        Call::CallReadiness {
            room_id: "!r:example.invalid".into(),
        },
        Call::CallJoin {
            room_id: "!r:example.invalid".into(),
            video: true,
        },
    ] {
        assert_eq!(
            answer::<CallReadiness>(&core, call),
            Err(ErrorCode::NotFound)
        );
    }
}

/// GIVEN a profile WHEN it is locked THEN every call command is refused as
/// `locked`, but turning the statistics off still works; WHEN it is open and
/// has no account THEN status, leave and mute answer idle, and readiness has
/// no homeserver to ask.
#[test]
fn given_a_profile_then_call_commands_follow_the_session() {
    use persephone_contracts::{CallReadiness, CallStatus};
    let dir = tempfile::TempDir::new().unwrap();
    let core = Core::default().with_session(common::open_session(dir.path()));
    let room = "!r:example.invalid";
    assert_eq!(
        answer::<CallStatus>(&core, Call::CallStatus {}),
        Ok(CallStatus::idle())
    );
    assert_eq!(
        answer::<CallStatus>(&core, Call::CallLeave {}),
        Ok(CallStatus::idle())
    );
    assert_eq!(
        answer::<CallStatus>(&core, Call::CallMute { muted: true }),
        Ok(CallStatus::idle())
    );
    assert_eq!(
        answer::<CallReadiness>(
            &core,
            Call::CallReadiness {
                room_id: room.into()
            }
        ),
        Err(ErrorCode::NotFound),
        "no account, no homeserver"
    );
    match answer::<CallStatus>(
        &core,
        Call::CallJoin {
            room_id: room.into(),
            video: true,
        },
    ) {
        // Where call containment is not implemented, the refusal comes first.
        Ok(status) => assert_eq!(
            status.join_error,
            Some(persephone_contracts::CallJoinError::UnsupportedPlatform)
        ),
        Err(code) => assert_eq!(code, ErrorCode::NotFound),
    }

    let (state, _) = core
        .session()
        .lock(std::time::Duration::from_secs(30), || {});
    assert_eq!(state, persephone_contracts::StoreState::Locked);
    for call in [
        Call::CallStatus {},
        Call::CallLeave {},
        Call::CallMute { muted: true },
        Call::CallDeafen { deafened: true },
        Call::CallVolume { percent: 50 },
        Call::CallVideoEffect {
            background: Some(persephone_contracts::CallBackground::None),
            blur: None,
            filter: None,
            mirror: Some(false),
        },
        Call::CallVideoQuality {
            quality: persephone_contracts::CallVideoQuality::P720,
        },
        Call::CallReadiness {
            room_id: room.into(),
        },
        Call::CallJoin {
            room_id: room.into(),
            video: false,
        },
        Call::CallCamera { on: true },
        Call::CallStats { on: true },
    ] {
        assert_eq!(
            answer::<serde_json::Value>(&core, call.clone()),
            Err(ErrorCode::Locked),
            "{call:?}"
        );
    }
    // Turning the statistics off always works, so a closed panel or window
    // never leaves them reading.
    assert_eq!(
        answer::<serde_json::Value>(&core, Call::CallStats { on: false }),
        Ok(serde_json::Value::Null)
    );
}

/// GIVEN no call WHEN the page turns the camera on or off THEN the core
/// refuses it as `unavailable`: there is no connected call to change.
#[test]
fn given_no_call_then_the_camera_command_is_refused() {
    let core = Core::default();
    for on in [true, false] {
        assert_eq!(
            answer::<serde_json::Value>(&core, Call::CallCamera { on }),
            Err(ErrorCode::Unavailable),
            "{on}"
        );
    }
}

/// GIVEN video frame requests with and without a call WHEN served THEN every
/// tile below six answers `ok(null)` (no picture), a tile, `after` or
/// `stream` out of bounds is an invalid argument, and the loop stays in step
/// for the next request.
#[test]
fn given_video_frame_requests_then_no_picture_is_null_and_bad_bounds_are_refused() {
    let mut wire = Vec::new();
    let frame = |tile, after, stream| Call::CallVideoFrame {
        tile,
        after,
        stream,
    };
    let calls = [
        (1, frame(0, 0, 0)),
        (2, frame(5, 7, 3)),
        (3, frame(6, 0, 0)),
        (4, frame(255, 0, 0)),
        (5, frame(1, 9_007_199_254_740_992, 0)),
        (6, frame(1, 9_007_199_254_740_991, 9_007_199_254_740_991)),
        (8, frame(1, 0, 9_007_199_254_740_992)),
    ];
    for (id, request) in calls {
        send(&mut wire, &call(id, request)).unwrap();
    }
    send(&mut wire, &call(7, Call::AppStatus {})).unwrap();
    let mut output = Vec::new();
    assert_eq!(serve(wire, &mut output), ServeEnd::UiClosed);
    let outcomes: Vec<(u32, Outcome)> = replies(output)
        .into_iter()
        .map(|reply| (reply.id, reply.outcome))
        .collect();
    assert_eq!(outcomes[0], (1, Outcome::Ok(serde_json::Value::Null)));
    assert_eq!(outcomes[1], (2, Outcome::Ok(serde_json::Value::Null)));
    assert_eq!(outcomes[2], (3, Outcome::Error(ErrorCode::InvalidArgument)));
    assert_eq!(outcomes[3], (4, Outcome::Error(ErrorCode::InvalidArgument)));
    assert_eq!(outcomes[4], (5, Outcome::Error(ErrorCode::InvalidArgument)));
    assert_eq!(outcomes[5], (6, Outcome::Ok(serde_json::Value::Null)));
    assert_eq!(outcomes[6], (8, Outcome::Error(ErrorCode::InvalidArgument)));
    assert!(matches!(outcomes[7], (7, Outcome::Ok(_))));
}

/// GIVEN a camera ID that is empty, too long or has a control character WHEN
/// the page saves the call devices THEN the core refuses it before any
/// storage; a valid or absent camera passes the argument check.
#[test]
fn given_a_bad_camera_id_then_saving_the_call_devices_is_refused() {
    let core = Core::default();
    let save = |camera: Option<String>| {
        answer::<serde_json::Value>(
            &core,
            Call::SetCallDevices {
                recording: None,
                playout: None,
                camera,
            },
        )
    };
    for bad in [
        String::new(),
        "c".repeat(513),
        "a
b"
        .to_owned(),
    ] {
        assert_eq!(save(Some(bad.clone())), Err(ErrorCode::InvalidArgument));
    }
    // Argument checks pass; without a profile the save is `unavailable`.
    for fine in [None, Some("cam".to_owned()), Some("c".repeat(512))] {
        assert_eq!(save(fine), Err(ErrorCode::Unavailable));
    }
}

/// GIVEN an open profile without a passphrase WHEN the UI sends
/// `set_profile_passphrase` THEN the reply is a status at once, the core's own
/// prompts (not the UI) supply the passphrase, and the change arrives as a
/// security event and a status that reports the passphrase on.
#[test]
fn given_a_set_profile_passphrase_call_then_the_core_asks_and_announces_the_result() {
    use persephone_contracts::{SecurityOperation, SecurityStatus};
    use std::io::{PipeReader, PipeWriter};

    let dir = tempfile::TempDir::new().unwrap();
    let prompts = common::Script::new([]);
    let core = Core::default()
        .with_credentials(prompts.clone())
        .with_session(common::open_session(dir.path()));
    let (from_ui, mut to_core): (PipeReader, PipeWriter) = std::io::pipe().unwrap();
    let (mut from_core, to_ui) = std::io::pipe().unwrap();
    let budgets = ResourceBudgets::default();
    let mut ask = move |id: u32, call: Call| -> (SecurityStatus, Vec<Event>) {
        send(&mut to_core, &self::call(id, call)).unwrap();
        let mut events = Vec::new();
        loop {
            match receive::<_, CoreMessage>(&mut from_core, &budgets).unwrap() {
                CoreMessage::Event(event) => events.push(event),
                CoreMessage::Reply(reply) => {
                    assert_eq!(reply.id, id);
                    let Outcome::Ok(value) = reply.outcome else {
                        panic!("{:?}", reply.outcome);
                    };
                    return (serde_json::from_value(value).unwrap(), events);
                }
            }
        }
    };
    std::thread::scope(|scope| {
        let server = scope.spawn(|| persephone_core::serve(&core, from_ui, to_ui));
        let (status, mut events) = ask(1, Call::SecurityStatus {});
        assert!(!status.profile_passphrase);
        let (status, more) = ask(2, Call::SetProfilePassphrase { on: true });
        events.extend(more);
        assert!(status.operation != SecurityOperation::Working);
        let mut id = 3;
        loop {
            let (status, more) = ask(id, Call::SecurityStatus {});
            events.extend(more);
            if status.operation == SecurityOperation::Idle {
                assert!(status.profile_passphrase);
                assert_eq!(status.error, None);
                break;
            }
            assert!(id < 2000, "the switch never finished");
            id += 1;
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(events.contains(&Event::SecurityChanged {}), "{events:?}");
        drop(ask);
        assert_eq!(server.join().unwrap(), ServeEnd::UiClosed);
    });
    assert_eq!(
        prompts.seen(),
        ["NewPassphrase(TurnOn)", "NewPassphrase(Confirm)"]
    );
    let (state, _) = core
        .session()
        .lock(std::time::Duration::from_secs(30), || {});
    assert_eq!(state, persephone_contracts::StoreState::Locked);
}

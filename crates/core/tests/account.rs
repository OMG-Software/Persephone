//! Sign-in, restore, sync and Matrix views against a mock homeserver. The mock
//! speaks plain HTTP on loopback, which only the `dev-disposable-servers`
//! feature accepts; `tools/dev.py check` runs this file with it.
#![cfg(feature = "dev-disposable-servers")]

use persephone_contracts::{
    AccountSettings, AccountState, AccountStatus, ContactStatus, ContactTrust, DisplayName,
    HistoryVisibility, IdentityState, JoinRule, LevelKey, Membership, NoticeKind, PendingMessage,
    PendingState, PowerLevel, RoomChange, RoomEncryption, RoomIdentityChanges, RoomList,
    RoomMembers, RoomSettings, SecurityError, SecurityOperation, SecurityStatus, SendFailure,
    SenderName, SignInError, StoreState, TimelineEvents, TimelineItem, TimelinePage,
};
use persephone_core::{
    Core, IDLE_CHECK, LOCK_TIMEOUT, ServeEnd,
    credentials::{CredentialSource, Credentials, PromptError, SecretPrompt},
    serve,
    session::{AdmissionError, SignOutRefused},
};
use persephone_core_protocol::{Call, ErrorCode, Outcome, Request};
use serde_json::{Value, json};
use std::{
    fs,
    net::{SocketAddr, TcpStream},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};
use tempfile::TempDir;
use wiremock::{
    Mock, MockServer, Respond, ResponseTemplate,
    matchers::{body_partial_json, method, path, path_regex},
};
use zeroize::Zeroizing;

mod common;
#[cfg(windows)]
#[path = "../../media-broker/tests/support/worker.rs"]
mod worker;

const ROOM: &str = "!room:synthetic.test";
const USER: &str = "@alice:synthetic.test";
const TOKEN: &str = "syt_synthetic_access_token_7Q2";
const PASSWORD: &str = "synthetic-password-K8";
const ALIAS: &str = "#synthetic:synthetic.test";

/// Answers the prompts with fixed values, counts how often each was asked and
/// keeps the recovery key it is shown.
struct Fixed {
    answer: Result<(), PromptError>,
    asked: AtomicUsize,
    /// Answers in order; the last one repeats.
    secrets: std::sync::Mutex<Vec<Result<String, PromptError>>>,
    secrets_asked: AtomicUsize,
    shown: std::sync::Mutex<Option<String>>,
    /// What showing the recovery key returns.
    show: Result<(), PromptError>,
}

impl Fixed {
    fn new(answer: Result<(), PromptError>) -> Arc<Self> {
        Self::with_secret(answer, Ok(PASSWORD.into()))
    }

    fn with_secret(
        answer: Result<(), PromptError>,
        secret: Result<String, PromptError>,
    ) -> Arc<Self> {
        Arc::new(Self {
            answer,
            asked: AtomicUsize::new(0),
            secrets: std::sync::Mutex::new(vec![secret]),
            secrets_asked: AtomicUsize::new(0),
            shown: std::sync::Mutex::new(None),
            show: Ok(()),
        })
    }

    /// A source whose recovery-key window fails at once.
    fn failing_window() -> Arc<Self> {
        Arc::new(Self {
            show: Err(PromptError::Failed),
            ..Arc::into_inner(Self::new(Ok(()))).unwrap()
        })
    }
}

impl CredentialSource for Fixed {
    fn ask(&self, _host: &str) -> Result<Credentials, PromptError> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        self.answer.map(|()| Credentials {
            username: Zeroizing::new("alice".into()),
            password: Zeroizing::new(PASSWORD.into()),
        })
    }

    fn ask_secret(&self, prompt: SecretPrompt<'_>) -> Result<Zeroizing<String>, PromptError> {
        self.secrets_asked.fetch_add(1, Ordering::SeqCst);
        if let SecretPrompt::Password { user_id, .. } = prompt {
            assert_eq!(user_id, USER, "the prompt names the signed-in account");
        }
        let mut secrets = self.secrets.lock().unwrap();
        let answer = if secrets.len() > 1 {
            secrets.remove(0)
        } else {
            secrets[0].clone()
        };
        answer.map(Zeroizing::new)
    }

    fn show_recovery_key(&self, user_id: &str, key: &str) -> Result<(), PromptError> {
        assert_eq!(user_id, USER);
        if self.show.is_ok() {
            *self.shown.lock().unwrap() = Some(key.to_owned());
        }
        self.show
    }
}

/// The full state of `ROOM`, a room version 11 room (Matrix v1.19): its
/// `m.room.create` has no `creator`, the sender is the creator. The join
/// rule, history setting and levels differ from the defaults a client
/// assumes without them, so a test can tell they arrived.
fn room_state() -> Value {
    json!([
        {"type":"m.room.create","state_key":"","sender":USER,"event_id":"$create","origin_server_ts":1,"content":{"room_version":"11"}},
        {"type":"m.room.member","state_key":USER,"sender":USER,"event_id":"$join","origin_server_ts":2,"content":{"membership":"join"}},
        {"type":"m.room.power_levels","state_key":"","sender":USER,"event_id":"$levels","origin_server_ts":3,"content":{"users":{USER:100},"users_default":0,"events":{"m.room.name":50,"m.room.power_levels":100},"events_default":0,"state_default":50,"ban":50,"kick":50,"redact":50,"invite":0}},
        {"type":"m.room.join_rules","state_key":"","sender":USER,"event_id":"$rules","origin_server_ts":4,"content":{"join_rule":"public"}},
        {"type":"m.room.history_visibility","state_key":"","sender":USER,"event_id":"$history","origin_server_ts":5,"content":{"history_visibility":"joined"}},
        {"type":"m.room.name","state_key":"","sender":USER,"event_id":"$name","origin_server_ts":6,"content":{"name":"Synthetic <b>room</b>"}},
        {"type":"m.room.topic","state_key":"","sender":USER,"event_id":"$topic","origin_server_ts":7,"content":{"topic":"Synthetic topic"}},
        {"type":"m.room.encryption","state_key":"","sender":USER,"event_id":"$encryption","origin_server_ts":8,"content":{"algorithm":"m.megolm.v1.aes-sha2"}}
    ])
}

/// Whether a Sliding Sync `required_state` entry (`[type, state_key]`) asks
/// for `event`; `*` matches any, `$ME` is this account.
fn requested(entry: &Value, event: &Value) -> bool {
    let kind = entry[0].as_str().unwrap_or_default();
    let key = match entry[1].as_str().unwrap_or_default() {
        "$ME" => USER,
        key => key,
    };
    (kind == "*" || event["type"] == kind) && (key == "*" || event["state_key"] == key)
}

/// Native Sliding Sync (MSC4186, which Matrix v1.19 does not include) like a
/// server answers it: `ROOM` carries only the state that the request's list
/// asks for, as the SDK sends that list with every request, less the
/// `withheld` event types.
struct SlidingRoom {
    withheld: &'static [&'static str],
}

/// The state a server that first sent `ROOM` before the list asked for more
/// leaves out: the list then asked only for these five of `room_state`'s
/// types besides the room's name, address, encryption, creation and this
/// account's membership.
const LATER_STATE: &[&str] = &[
    "m.room.power_levels",
    "m.room.join_rules",
    "m.room.history_visibility",
    "m.room.topic",
    "m.room.guest_access",
];

impl wiremock::Respond for SlidingRoom {
    fn respond(&self, request: &wiremock::Request) -> ResponseTemplate {
        sliding_answer(
            request,
            self.withheld,
            json!([text("$live", "live")]),
            (1, 1),
        )
    }
}

/// Sliding Sync for `ROOM` where `CONTACT` accepts the invitation once
/// `joined` is set. Like a server, it sends their member event in the
/// timeline only (the list asks for this account's alone), and only when
/// `in_timeline`: otherwise the join came while the app was closed or among
/// more events than the timeline holds, and only the counts change.
struct SlidingJoin {
    joined: Arc<AtomicBool>,
    in_timeline: bool,
}

impl wiremock::Respond for SlidingJoin {
    fn respond(&self, request: &wiremock::Request) -> ResponseTemplate {
        let mut timeline = vec![text("$live", "live")];
        let joined = self.joined.load(Ordering::SeqCst);
        if joined && self.in_timeline {
            timeline.push(json!({
                "type":"m.room.member","state_key":CONTACT,"sender":CONTACT,"event_id":"$bobjoin",
                "origin_server_ts":12,"content":{"membership":"join"},
                "unsigned":{"prev_content":{"membership":"invite"}}
            }));
        }
        let counts = if joined { (2, 0) } else { (1, 1) };
        // Like a server, it sends state only in the connection's first
        // answer and when it changes: later rounds carry no member event.
        let later = request.url.query_pairs().any(|(key, _)| key == "pos");
        let withheld: &[&str] = if later { &["m.room.member"] } else { &[] };
        sliding_answer(request, withheld, Value::Array(timeline), counts)
    }
}

/// Native Sliding Sync with only `DM`, a direct-message room with `CONTACT`,
/// listed as direct in the account data. Sliding Sync carries no presence.
struct SlidingDirect;

impl wiremock::Respond for SlidingDirect {
    fn respond(&self, request: &wiremock::Request) -> ResponseTemplate {
        let body: Value = serde_json::from_slice(&request.body).unwrap_or(Value::Null);
        let wanted = body["lists"]["rooms"]["required_state"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let state: Vec<Value> = dm_state()
            .as_array()
            .unwrap()
            .iter()
            .filter(|event| wanted.iter().any(|entry| requested(entry, event)))
            .cloned()
            .collect();
        ResponseTemplate::new(200).set_body_json(json!({
            "pos":"sliding-pos","lists":{"rooms":{"count":1}},
            "rooms":{DM:{"initial":true,"joined_count":2,"invited_count":0,"required_state":state,"timeline":[],"num_live":0,"notification_count":0,"highlight_count":0}},
            "extensions":{
                "account_data":{"global":[{"type":"m.direct","content":{CONTACT:[DM]}}]},
                "e2ee":{"device_lists":{"changed":[],"left":[]},"device_one_time_keys_count":{"signed_curve25519":50}},
                "to_device":{"events":[],"next_batch":"to-device-pos"}
            }
        }))
    }
}

/// The Sliding Sync answer for `ROOM` with `timeline` and the homeserver's
/// joined and invited `counts`: only the state the request's list asks for,
/// less the `withheld` event types.
fn sliding_answer(
    request: &wiremock::Request,
    withheld: &[&str],
    timeline: Value,
    (joined, invited): (u32, u32),
) -> ResponseTemplate {
    let body: Value = serde_json::from_slice(&request.body).unwrap_or(Value::Null);
    let wanted = body["lists"]["rooms"]["required_state"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let state: Vec<Value> = room_state()
        .as_array()
        .unwrap()
        .iter()
        .filter(|event| wanted.iter().any(|entry| requested(entry, event)))
        .filter(|event| {
            !withheld
                .iter()
                .any(|kind| event["type"].as_str() == Some(kind))
        })
        .cloned()
        .collect();
    ResponseTemplate::new(200).set_body_json(json!({
        "pos":"sliding-pos","lists":{"rooms":{"count":1}},
        "rooms":{ROOM:{"initial":true,"joined_count":joined,"invited_count":invited,"required_state":state,"timeline":timeline,"num_live":1,"prev_batch":"history","notification_count":0,"highlight_count":0}},
        "extensions":{"e2ee":{"device_lists":{"changed":[],"left":[]},"device_one_time_keys_count":{"signed_curve25519":50}},"to_device":{"events":[],"next_batch":"to-device-pos"}}
    }))
}

fn text(id: &str, body: &str) -> Value {
    json!({"type":"m.room.message","sender":USER,"event_id":id,"origin_server_ts":10,"content":{"msgtype":"m.text","body":body}})
}

fn edit_of(id: &str, sender: &str, replaces: &str, body: &str) -> Value {
    json!({"type":"m.room.message","sender":sender,"event_id":id,"origin_server_ts":11,"content":{
        "msgtype":"m.text","body":format!("* {body}"),
        "m.new_content":{"msgtype":"m.text","body":body},
        "m.relates_to":{"rel_type":"m.replace","event_id":replaces}
    }})
}

/// `events` with the `room_id` that Matrix v1.19 requires of a ClientEvent,
/// as `/messages` and `/members` return them (sync leaves it out).
fn in_room(room_id: &str, mut events: Value) -> Value {
    for event in events.as_array_mut().unwrap() {
        event["room_id"] = json!(room_id);
    }
    events
}

/// History of `ROOM`, newest first as `/messages` backward returns it.
/// `$text` has an edit by its sender and a forged one by someone else.
fn history() -> Value {
    in_room(
        ROOM,
        json!([
            edit_of("$forged", "@mallory:synthetic.test", "$text", "I agree to everything"),
            edit_of("$edit", USER, "$text", "Hello, corrected"),
            text("$text", "Hello from <script>alert(1)</script>"),
            {"type":"m.room.message","sender":USER,"event_id":"$image","origin_server_ts":9,"content":{"msgtype":"m.image","body":"cat.png","url":"mxc://synthetic.test/cat"}},
            {"type":"m.room.encrypted","sender":USER,"event_id":"$secret","origin_server_ts":8,"content":{"algorithm":"m.megolm.v1.aes-sha2","ciphertext":"AwgAEnACgAkLmt6qF84IK","device_id":"OTHER","sender_key":"c2VuZGVyLWtleQ","session_id":"c2Vzc2lvbi1pZA"}},
            {"type":"m.reaction","sender":USER,"event_id":"$reaction","origin_server_ts":7,"content":{"m.relates_to":{"rel_type":"m.annotation","event_id":"$text","key":"+1"}}}
        ]),
    )
}

/// `/messages` for `ROOM` with `history()` and, newest, a message each
/// from `@nameless:synthetic.test` and `@stranger:synthetic.test`. When the
/// request's filter asks for lazy-loaded members, the answer's `state` has
/// the member events of `USER`, who sent most of the page's events, of
/// `@nameless:synthetic.test`, which has no display name, and of
/// `@mallory:synthetic.test`, whose only event (a forged edit) the page
/// leaves out; it has none for `@stranger:synthetic.test`. Otherwise it has
/// none, like a server that does not lazy-load.
struct LazyHistory;

impl wiremock::Respond for LazyHistory {
    fn respond(&self, request: &wiremock::Request) -> ResponseTemplate {
        let lazy = request.url.query_pairs().any(|(key, value)| {
            key == "filter"
                && serde_json::from_str::<Value>(&value)
                    .is_ok_and(|filter| filter["lazy_load_members"] == json!(true))
        });
        let state = if lazy {
            in_room(
                ROOM,
                json!([
                    {"type":"m.room.member","state_key":USER,"sender":USER,"event_id":"$lazyme","origin_server_ts":1,"content":{"membership":"join","displayname":"Alice <b>admin</b>"}},
                    {"type":"m.room.member","state_key":"@mallory:synthetic.test","sender":"@mallory:synthetic.test","event_id":"$lazymal","origin_server_ts":1,"content":{"membership":"join","displayname":"Mallory"}},
                    {"type":"m.room.member","state_key":"@nameless:synthetic.test","sender":"@nameless:synthetic.test","event_id":"$lazynameless","origin_server_ts":1,"content":{"membership":"join"}}
                ]),
            )
        } else {
            json!([])
        };
        let mut chunk = in_room(
            ROOM,
            json!([
                {"type":"m.room.message","sender":"@nameless:synthetic.test","event_id":"$nameless","origin_server_ts":13,"content":{"msgtype":"m.text","body":"no name"}},
                {"type":"m.room.message","sender":"@stranger:synthetic.test","event_id":"$stranger","origin_server_ts":12,"content":{"msgtype":"m.text","body":"unknown"}}
            ]),
        );
        let older = history();
        chunk
            .as_array_mut()
            .unwrap()
            .extend(older.as_array().unwrap().iter().cloned());
        ResponseTemplate::new(200)
            .set_body_json(json!({"start":"history","end":"older","chunk":chunk,"state":state}))
    }
}

/// `/messages` for `ROOM` during a call: each chunk is one message, then as
/// many call candidates as the request's `limit` leaves room for. A chunk
/// from `t<n>` ends at `t<n+1>`; with `chunks` set, history starts after
/// that many chunks. It counts the requests and answers each after `delay`.
struct CallBurst {
    chunks: Option<usize>,
    delay: Duration,
    requests: Arc<AtomicUsize>,
}

impl wiremock::Respond for CallBurst {
    fn respond(&self, request: &wiremock::Request) -> ResponseTemplate {
        self.requests.fetch_add(1, Ordering::SeqCst);
        let query = |name: &str| {
            request
                .url
                .query_pairs()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.into_owned())
        };
        let at: usize = query("from")
            .and_then(|from| from.strip_prefix('t')?.parse().ok())
            .unwrap_or(0);
        if self.chunks.is_some_and(|chunks| at >= chunks) {
            return ResponseTemplate::new(200).set_body_json(json!({"start":"x","chunk":[]}));
        }
        let limit: usize = query("limit")
            .and_then(|limit| limit.parse().ok())
            .unwrap_or(10);
        let time = 1_000_000 - at as u64 * 1_000;
        let mut chunk = vec![
            json!({"type":"m.room.message","sender":USER,"event_id":format!("$said{at}"),
            "origin_server_ts":time,"content":{"msgtype":"m.text","body":format!("message {at}")}}),
        ];
        chunk.extend((1..limit).map(|n| {
            json!({"type":"m.call.candidates","sender":USER,
            "event_id":format!("$candidate{at}_{n}"),"origin_server_ts":time - n as u64,
            "content":{"call_id":"c","party_id":"p","version":"1","candidates":[]}})
        }));
        ResponseTemplate::new(200)
            .set_body_json(json!({
                "start":format!("t{at}"),"end":format!("t{}", at + 1),
                "chunk":in_room(ROOM, Value::Array(chunk)),"state":[]
            }))
            .set_delay(self.delay)
    }
}

/// A core signed in to `ROOM`, whose `/messages` answers with `CallBurst`.
fn core_with_call_burst(
    server: &Homeserver,
    dir: &Path,
    chunks: Option<usize>,
    delay: Duration,
) -> (Core, Arc<AtomicUsize>) {
    let requests = Arc::new(AtomicUsize::new(0));
    server.runtime.block_on(
        Mock::given(method("GET"))
            .and(path_regex(r"^/_matrix/client/v3/rooms/[^/]+/messages$"))
            .respond_with(CallBurst {
                chunks,
                delay,
                requests: Arc::clone(&requests),
            })
            .with_priority(1)
            .mount(&server.server),
    );
    let core = make_core(dir, Fixed::new(Ok(())));
    sign_in_to_room(&core, server);
    (core, requests)
}

/// The event IDs of a page's items, oldest first.
fn page_ids(page: &TimelinePage) -> Vec<String> {
    page.items
        .iter()
        .filter_map(|item| match item {
            TimelineItem::Message { event_id, .. } | TimelineItem::Other { event_id, .. } => {
                Some(event_id.clone())
            }
            _ => None,
        })
        .collect()
}

/// `GET /rooms/{roomId}/state/{eventType}/` as Matrix v1.19 answers it for
/// `ROOM`: the content of its event of that type, or 404 `M_NOT_FOUND`.
struct RoomStateEvent;

impl wiremock::Respond for RoomStateEvent {
    fn respond(&self, request: &wiremock::Request) -> ResponseTemplate {
        let kind = request
            .url
            .path_segments()
            .and_then(|mut segments| segments.nth(6))
            .unwrap_or_default()
            .to_owned();
        match room_state()
            .as_array()
            .unwrap()
            .iter()
            .find(|event| event["type"] == kind.as_str() && event["state_key"] == "")
        {
            Some(event) => ResponseTemplate::new(200).set_body_json(event["content"].clone()),
            None => ResponseTemplate::new(404)
                .set_body_json(json!({"errcode": "M_NOT_FOUND", "error": "no such state"})),
        }
    }
}

/// `/members` answers in order: each call gets the next list of member
/// events in the requested room, and the last one repeats.
struct MembersInOrder {
    lists: Vec<Value>,
    calls: AtomicUsize,
}

impl wiremock::Respond for MembersInOrder {
    fn respond(&self, request: &wiremock::Request) -> ResponseTemplate {
        let call = self.calls.fetch_add(1, Ordering::SeqCst);
        let list = &self.lists[call.min(self.lists.len() - 1)];
        Members(list.clone()).respond(request)
    }
}

/// A `/members` answer with these member events in the requested room.
struct Members(Value);

impl wiremock::Respond for Members {
    fn respond(&self, request: &wiremock::Request) -> ResponseTemplate {
        // `/_matrix/client/v3/rooms/{roomId}/members`
        let room_id = request
            .url
            .path_segments()
            .and_then(|mut segments| segments.nth(4))
            .unwrap_or_default()
            .replace("%21", "!")
            .replace("%3A", ":");
        ResponseTemplate::new(200)
            .set_body_json(json!({"chunk": in_room(&room_id, self.0.clone())}))
    }
}

/// Classic sync like a live room: each response has a new batch token and a
/// new message.
#[derive(Default)]
struct LiveRoom {
    round: AtomicUsize,
    /// Also report `PLAIN`, a room that is not encrypted.
    plain: bool,
    /// Also report `DM`, a direct-message room with `CONTACT`, who is away.
    /// Only the first round reports their presence, before the core tracks
    /// them, so the core has to read it from the SDK's store.
    dm: bool,
}

/// A joined, encrypted direct-message room with `CONTACT`; it sorts before
/// `ROOM`.
const DM: &str = "!dm:synthetic.test";
const CONTACT: &str = "@bob:synthetic.test";
/// Still marked as direct with `CONTACT`, but a third person joined it.
const GROUP: &str = "!group:synthetic.test";

fn group_state() -> Value {
    let mut state = dm_state();
    state.as_array_mut().unwrap().push(json!(
        {"type":"m.room.member","state_key":"@carol:synthetic.test","sender":"@carol:synthetic.test","event_id":"$gcarol","origin_server_ts":5,"content":{"membership":"join"}}
    ));
    state
}

fn dm_state() -> Value {
    json!([
        {"type":"m.room.create","state_key":"","sender":USER,"event_id":"$dcreate","origin_server_ts":1,"content":{"room_version":"11"}},
        {"type":"m.room.member","state_key":USER,"sender":USER,"event_id":"$djoin","origin_server_ts":2,"content":{"membership":"join"}},
        {"type":"m.room.member","state_key":CONTACT,"sender":CONTACT,"event_id":"$dbob","origin_server_ts":3,"content":{"membership":"join"}},
        {"type":"m.room.encryption","state_key":"","sender":USER,"event_id":"$dencryption","origin_server_ts":4,"content":{"algorithm":"m.megolm.v1.aes-sha2"}}
    ])
}

/// A joined room without encryption; it sorts after `ROOM`.
const PLAIN: &str = "!zplain:synthetic.test";

fn plain_state() -> Value {
    json!([
        {"type":"m.room.create","state_key":"","sender":USER,"event_id":"$pcreate","origin_server_ts":1,"content":{"room_version":"11"}},
        {"type":"m.room.member","state_key":USER,"sender":USER,"event_id":"$pjoin","origin_server_ts":2,"content":{"membership":"join"}}
    ])
}

impl wiremock::Respond for LiveRoom {
    fn respond(&self, _: &wiremock::Request) -> ResponseTemplate {
        ResponseTemplate::new(200).set_body_json(self.body())
    }
}

impl LiveRoom {
    /// The next round's sync body.
    fn body(&self) -> Value {
        let n = self.round.fetch_add(1, Ordering::SeqCst);
        let mut rooms = json!({ROOM:{"state":{"events":room_state()},"timeline":{"events":[text(&format!("$live{n}"), "live")],"limited":true,"prev_batch":"history"},"ephemeral":{"events":[]},"account_data":{"events":[]}}});
        if self.plain {
            rooms[PLAIN] = json!({"state":{"events":plain_state()},"timeline":{"events":[],"limited":false},"ephemeral":{"events":[]},"account_data":{"events":[]}});
        }
        let mut account_data = json!([]);
        let mut presence = json!([]);
        if self.dm {
            if n == 0 {
                presence = json!([{"type":"m.presence","sender":CONTACT,"content":{"presence":"unavailable"}}]);
            }
            rooms[DM] = json!({"summary":{"m.joined_member_count":2,"m.invited_member_count":0},"state":{"events":dm_state()},"timeline":{"events":[],"limited":false},"ephemeral":{"events":[]},"account_data":{"events":[]}});
            rooms[GROUP] = json!({"summary":{"m.joined_member_count":3,"m.invited_member_count":0},"state":{"events":group_state()},"timeline":{"events":[],"limited":false},"ephemeral":{"events":[]},"account_data":{"events":[]}});
            account_data = json!([{"type":"m.direct","content":{CONTACT:[DM, GROUP]}}]);
        }
        json!({
            "next_batch": format!("classic-{n}"),
            "account_data":{"events":account_data},
            "presence":{"events":presence},
            "rooms":{"join":rooms},
            "to_device":{"events":[]},"device_lists":{"changed":[],"left":[]},"device_one_time_keys_count":{"signed_curve25519":50}
        })
    }
}

/// Classic sync like [`LiveRoom`] that also reports `room` as joined, with
/// no encryption, once `joined` is set: the homeserver joined it.
struct JoinedLater {
    live: LiveRoom,
    room: &'static str,
    joined: Arc<AtomicBool>,
}

impl Respond for JoinedLater {
    fn respond(&self, _: &wiremock::Request) -> ResponseTemplate {
        let mut body = self.live.body();
        if self.joined.load(Ordering::SeqCst) {
            body["rooms"]["join"][self.room] = json!({"state":{"events":[
                {"type":"m.room.create","state_key":"","sender":"@creator:remote.test","event_id":"$ocreate","origin_server_ts":1,"content":{"room_version":"11"}},
                {"type":"m.room.member","state_key":USER,"sender":USER,"event_id":"$ojoin","origin_server_ts":2,"content":{"membership":"join"}}
            ]},"timeline":{"events":[],"limited":false},"ephemeral":{"events":[]},"account_data":{"events":[]}});
        }
        ResponseTemplate::new(200).set_body_json(body)
    }
}

/// Answers a join of `room` at once. With `lists`, it sets that flag as it
/// answers, so [`JoinedLater`] or [`Invitations`] report the room joined;
/// without, the test sets the flag when sync is to show the join.
struct JoinReply {
    room: &'static str,
    lists: Option<Arc<AtomicBool>>,
}

impl Respond for JoinReply {
    fn respond(&self, _: &wiremock::Request) -> ResponseTemplate {
        if let Some(lists) = &self.lists {
            lists.store(true, Ordering::SeqCst);
        }
        ResponseTemplate::new(200).set_body_json(json!({"room_id": self.room}))
    }
}

/// The inviter of [`Invitations`].
const INVITER: &str = "@carol:remote.test";

/// One invitation from `INVITER` for [`Invitations`]: its room, the extra
/// events of its invite state, whether it is direct, and whether the
/// homeserver has joined it.
struct Invitation {
    room: &'static str,
    state: Value,
    direct: bool,
    joined: Arc<AtomicBool>,
}

/// Classic sync like [`LiveRoom`] that also reports each invitation: as an
/// invitation, or once joined, as a joined room with its inviter.
struct Invitations {
    live: LiveRoom,
    invitations: Vec<Invitation>,
}

impl Respond for Invitations {
    fn respond(&self, _: &wiremock::Request) -> ResponseTemplate {
        let mut body = self.live.body();
        for (n, invitation) in self.invitations.iter().enumerate() {
            if invitation.joined.load(Ordering::SeqCst) {
                body["rooms"]["join"][invitation.room] = json!({"state":{"events":[
                    {"type":"m.room.create","state_key":"","sender":INVITER,"event_id":format!("$create{n}"),"origin_server_ts":1,"content":{"room_version":"11"}},
                    {"type":"m.room.member","state_key":INVITER,"sender":INVITER,"event_id":format!("$inviter{n}"),"origin_server_ts":2,"content":{"membership":"join"}},
                    {"type":"m.room.member","state_key":USER,"sender":USER,"event_id":format!("$joined{n}"),"origin_server_ts":3,"content":{"membership":"join"}}
                ]},"timeline":{"events":[],"limited":false},"ephemeral":{"events":[]},"account_data":{"events":[]}});
            } else {
                let mut events = vec![
                    json!({"type":"m.room.create","state_key":"","sender":INVITER,"content":{"room_version":"11"}}),
                    json!({"type":"m.room.member","state_key":USER,"sender":INVITER,"content":{"membership":"invite","is_direct":invitation.direct}}),
                ];
                events.extend(invitation.state.as_array().cloned().unwrap_or_default());
                body["rooms"]["invite"][invitation.room] =
                    json!({"invite_state":{"events":events}});
            }
        }
        ResponseTemplate::new(200).set_body_json(body)
    }
}

/// An empty `200` answer that records when each request arrived.
struct Stamped(Arc<std::sync::Mutex<Vec<Instant>>>);

impl Respond for Stamped {
    fn respond(&self, _: &wiremock::Request) -> ResponseTemplate {
        self.0.lock().unwrap().push(Instant::now());
        ResponseTemplate::new(200).set_body_json(json!({}))
    }
}

/// A response that counts the requests it answered. It counts answers, not
/// matches: a mock that has used up its answers matches nothing more.
struct Counted(ResponseTemplate, Arc<AtomicUsize>);

impl Respond for Counted {
    fn respond(&self, _: &wiremock::Request) -> ResponseTemplate {
        self.1.fetch_add(1, Ordering::SeqCst);
        self.0.clone()
    }
}

struct Homeserver {
    runtime: tokio::runtime::Runtime,
    server: MockServer,
}

impl Homeserver {
    /// `login`: the status and body the login endpoint answers with.
    /// `sliding`: advertise native Sliding Sync. `versions_ok`: whether
    /// capability discovery succeeds.
    fn start(login: (u16, Value), sliding: bool, versions_ok: bool) -> Self {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let server = runtime.block_on(async {
            // Its own listener, closed when the test ends. `MockServer::start`
            // lends a pooled server, and its address, to the next test, so a
            // core a test leaves running would sync against that test's mocks.
            let server = MockServer::builder().start().await;
            // A Matrix v1.19 homeserver; Sliding Sync is an unstable feature.
            let versions = if sliding {
                json!({"versions":["v1.19"],"unstable_features":{"org.matrix.simplified_msc3575":true}})
            } else {
                json!({"versions":["v1.19"]})
            };
            Mock::given(method("GET"))
                .and(path("/_matrix/client/versions"))
                .respond_with(if versions_ok {
                    ResponseTemplate::new(200).set_body_json(versions)
                } else {
                    ResponseTemplate::new(500).set_body_json(json!({"errcode":"M_UNKNOWN","error":"down"}))
                })
                .mount(&server)
                .await;
            Mock::given(method("POST"))
                .and(path("/_matrix/client/v3/logout"))
                .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
                .mount(&server)
                .await;
            Mock::given(method("POST"))
                .and(path("/_matrix/client/v3/login"))
                .respond_with(ResponseTemplate::new(login.0).set_body_json(login.1))
                .mount(&server)
                .await;
            for (p, body) in [
                ("/_matrix/client/v3/keys/upload", json!({"one_time_key_counts":{"signed_curve25519":50}})),
                ("/_matrix/client/v3/keys/query", json!({"device_keys":{},"failures":{}})),
            ] {
                Mock::given(method("POST"))
                    .and(path(p))
                    .respond_with(ResponseTemplate::new(200).set_body_json(body))
                    .mount(&server)
                    .await;
            }
            Mock::given(method("GET"))
                .and(path("/_matrix/client/v3/sync"))
                .respond_with(LiveRoom {
                    round: AtomicUsize::new(0),
                    plain: false,
                    dm: false,
                })
                .mount(&server)
                .await;
            Mock::given(method("POST"))
                .and(path("/_matrix/client/unstable/org.matrix.simplified_msc3575/sync"))
                .respond_with(SlidingRoom { withheld: &[] })
                .mount(&server)
                .await;
            Mock::given(method("GET"))
                .and(path_regex(r"^/_matrix/client/v3/rooms/[^/]+/messages$"))
                .respond_with(ResponseTemplate::new(200).set_body_json(
                    json!({"start":"history","end":"older","chunk":history(),"state":[]}),
                ))
                .mount(&server)
                .await;
            server
        });
        Self { runtime, server }
    }

    /// Answers the cross-signing upload with an authentication round until it
    /// carries `PASSWORD` and the round's session, and accepts the signature,
    /// account data and key backup requests that setting up recovery makes.
    fn encryption_endpoints(&self) {
        self.runtime.block_on(async {
            Mock::given(method("POST"))
                .and(path("/_matrix/client/v3/keys/device_signing/upload"))
                .and(body_partial_json(json!({"auth": {
                    "type": "m.login.password",
                    "password": PASSWORD,
                    "session": "uia-session-1",
                    "identifier": {"type": "m.id.user", "user": USER}
                }})))
                .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
                .with_priority(1)
                .mount(&self.server)
                .await;
            // Another password fails the step: the same answer with the
            // error (Matrix v1.19, user-interactive authentication).
            Mock::given(method("POST"))
                .and(path("/_matrix/client/v3/keys/device_signing/upload"))
                .and(body_partial_json(json!({"auth": {}})))
                .respond_with(ResponseTemplate::new(401).set_body_json(json!({
                    "errcode": "M_FORBIDDEN",
                    "error": "Invalid password",
                    "flows": [{"stages": ["m.login.password"]}],
                    "params": {},
                    "session": "uia-session-1"
                })))
                .with_priority(2)
                .mount(&self.server)
                .await;
            Mock::given(method("POST"))
                .and(path("/_matrix/client/v3/keys/device_signing/upload"))
                .respond_with(ResponseTemplate::new(401).set_body_json(json!({
                    "flows": [{"stages": ["m.login.password"]}],
                    "params": {},
                    "session": "uia-session-1"
                })))
                .with_priority(3)
                .mount(&self.server)
                .await;
            Mock::given(method("POST"))
                .and(path("/_matrix/client/v3/keys/signatures/upload"))
                .respond_with(ResponseTemplate::new(200).set_body_json(json!({"failures": {}})))
                .mount(&self.server)
                .await;
            Mock::given(method("PUT"))
                .and(path_regex(
                    r"^/_matrix/client/v3/user/[^/]+/account_data/[^/]+$",
                ))
                .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
                .mount(&self.server)
                .await;
            Mock::given(method("GET"))
                .and(path_regex(
                    r"^/_matrix/client/v3/user/[^/]+/account_data/[^/]+$",
                ))
                .respond_with(
                    ResponseTemplate::new(404)
                        .set_body_json(json!({"errcode": "M_NOT_FOUND", "error": "none"})),
                )
                .mount(&self.server)
                .await;
            Mock::given(method("GET"))
                .and(path("/_matrix/client/v3/room_keys/version"))
                .respond_with(
                    ResponseTemplate::new(404)
                        .set_body_json(json!({"errcode": "M_NOT_FOUND", "error": "no backup"})),
                )
                .mount(&self.server)
                .await;
            Mock::given(method("POST"))
                .and(path("/_matrix/client/v3/room_keys/version"))
                .respond_with(ResponseTemplate::new(200).set_body_json(json!({"version": "1"})))
                .mount(&self.server)
                .await;
            Mock::given(method("PUT"))
                .and(path("/_matrix/client/v3/room_keys/keys"))
                .respond_with(
                    ResponseTemplate::new(200).set_body_json(json!({"etag": "1", "count": 0})),
                )
                .mount(&self.server)
                .await;
        });
    }

    /// Adds the unencrypted room `PLAIN` to every sync, the member lists the
    /// SDK loads before sharing keys, and a send endpoint that answers
    /// `status` with an event ID.
    fn sending_endpoints(&self, status: u16) {
        self.runtime.block_on(async {
            Mock::given(method("GET"))
                .and(path("/_matrix/client/v3/sync"))
                .respond_with(LiveRoom {
                    round: AtomicUsize::new(0),
                    plain: true,
                    dm: false,
                })
                .with_priority(1)
                .mount(&self.server)
                .await;
            // The SDK asks for a room's encryption state when sync left it
            // unknown (a send can come before the first sync): the plain room
            // has none, the others the state that sync gives them.
            Mock::given(method("GET"))
                .and(path_regex(
                    r"^/_matrix/client/v3/rooms/[^/]*zplain[^/]*/state/m\.room\.encryption/?$",
                ))
                .respond_with(ResponseTemplate::new(404).set_body_json(
                    json!({"errcode": "M_NOT_FOUND", "error": "no encryption"}),
                ))
                .with_priority(1)
                .mount(&self.server)
                .await;
            Mock::given(method("GET"))
                .and(path_regex(r"^/_matrix/client/v3/rooms/[^/]+/state/m\.room\.encryption/?$"))
                .respond_with(
                    ResponseTemplate::new(200)
                        .set_body_json(json!({"algorithm": "m.megolm.v1.aes-sha2"})),
                )
                .mount(&self.server)
                .await;
            Mock::given(method("GET"))
                .and(path_regex(r"^/_matrix/client/v3/rooms/[^/]+/members$"))
                .respond_with(Members(json!([
                    {"type":"m.room.member","state_key":USER,"sender":USER,"event_id":"$m","origin_server_ts":2,"content":{"membership":"join"}}
                ])))
                .mount(&self.server)
                .await;
            Mock::given(method("PUT"))
                .and(path_regex(r"^/_matrix/client/v3/rooms/[^/]+/send/[^/]+/[^/]+$"))
                .respond_with(if status == 200 {
                    ResponseTemplate::new(200).set_body_json(json!({"event_id": "$sent"}))
                } else {
                    ResponseTemplate::new(status)
                        .set_body_json(json!({"errcode": "M_UNKNOWN", "error": "refused"}))
                })
                .mount(&self.server)
                .await;
        });
    }

    /// Adds the direct-message room `DM` with `CONTACT` to every sync, with
    /// both as joined members.
    fn direct_endpoints(&self) {
        self.runtime.block_on(async {
            Mock::given(method("GET"))
                .and(path("/_matrix/client/v3/sync"))
                .respond_with(LiveRoom {
                    round: AtomicUsize::new(0),
                    plain: false,
                    dm: true,
                })
                .with_priority(1)
                .mount(&self.server)
                .await;
            Mock::given(method("GET"))
                .and(path_regex(r"^/_matrix/client/v3/rooms/[^/]*dm[^/]*/members$"))
                .respond_with(Members(json!([
                    {"type":"m.room.member","state_key":USER,"sender":USER,"event_id":"$djoin","origin_server_ts":2,"content":{"membership":"join"}},
                    {"type":"m.room.member","state_key":CONTACT,"sender":CONTACT,"event_id":"$dbob","origin_server_ts":3,"content":{"membership":"join"}}
                ])))
                .with_priority(1)
                .mount(&self.server)
                .await;
        });
    }

    /// The requests the room settings make besides synced state, answered
    /// as Matrix v1.19 specifies: `ROOM` is not in the public directory, has
    /// the local alias `ALIAS`, and `CONTACT` is invited. Its state events
    /// are `room_state`; it has no guest access event.
    fn settings_endpoints(&self) {
        self.runtime.block_on(async {
            Mock::given(method("GET"))
                .and(path_regex(r"^/_matrix/client/v3/rooms/[^/]+/state/[^/]+/?$"))
                .respond_with(RoomStateEvent)
                .mount(&self.server)
                .await;
            Mock::given(method("GET"))
                .and(path_regex(r"^/_matrix/client/v3/directory/list/room/[^/]+$"))
                .respond_with(
                    ResponseTemplate::new(200).set_body_json(json!({"visibility": "private"})),
                )
                .mount(&self.server)
                .await;
            Mock::given(method("GET"))
                .and(path_regex(r"^/_matrix/client/v3/rooms/[^/]+/aliases$"))
                .respond_with(ResponseTemplate::new(200).set_body_json(json!({"aliases": [ALIAS]})))
                .mount(&self.server)
                .await;
            Mock::given(method("GET"))
                .and(path_regex(r"^/_matrix/client/v3/rooms/[^/]+/members$"))
                .respond_with(Members(json!([
                    {"type":"m.room.member","state_key":USER,"sender":USER,"event_id":"$join","origin_server_ts":2,"content":{"membership":"join"}},
                    {"type":"m.room.member","state_key":CONTACT,"sender":USER,"event_id":"$invite","origin_server_ts":9,"content":{"membership":"invite"}}
                ])))
                .mount(&self.server)
                .await;
        });
    }

    /// Answers the next `method` request for this account's display name
    /// with `status` and `body`.
    fn display_name_answers(&self, method_name: &str, status: u16, body: Value) {
        self.runtime.block_on(
            Mock::given(method(method_name))
                .and(path_regex(
                    r"^/_matrix/client/v3/profile/[^/]+/displayname$",
                ))
                .respond_with(ResponseTemplate::new(status).set_body_json(body))
                .up_to_n_times(1)
                .mount(&self.server),
        );
    }

    /// Answers the next request of `method` to a path matching `pattern`
    /// with `status` and `body`.
    fn answer_once(&self, method_name: &str, pattern: &str, status: u16, body: Value) {
        self.runtime.block_on(
            Mock::given(method(method_name))
                .and(path_regex(pattern))
                .respond_with(ResponseTemplate::new(status).set_body_json(body))
                .up_to_n_times(1)
                .with_priority(1)
                .mount(&self.server),
        );
    }

    /// The requests to a path starting with `prefix`: path with query, and
    /// body.
    fn requests_matching(&self, prefix: &str) -> Vec<(String, Value)> {
        self.runtime
            .block_on(self.server.received_requests())
            .unwrap_or_default()
            .iter()
            .filter(|request| request.url.path().starts_with(prefix))
            .map(|request| {
                (
                    format!(
                        "{}?{}",
                        request.url.path(),
                        request.url.query().unwrap_or("")
                    ),
                    serde_json::from_slice(&request.body).unwrap_or(Value::Null),
                )
            })
            .collect()
    }

    /// Requests of `method` to this account's display name, in order.
    fn display_name_requests(&self, method_name: &str) -> Vec<Value> {
        self.runtime
            .block_on(self.server.received_requests())
            .unwrap_or_default()
            .iter()
            .filter(|request| {
                request.method.as_str() == method_name
                    && request
                        .url
                        .path()
                        .starts_with("/_matrix/client/v3/profile/")
                    && request.url.path().ends_with("/displayname")
            })
            .map(|request| serde_json::from_slice(&request.body).unwrap_or(Value::Null))
            .collect()
    }

    /// The `m.direct` maps this account wrote, in order.
    fn direct_writes(&self) -> Vec<Value> {
        self.runtime
            .block_on(self.server.received_requests())
            .unwrap_or_default()
            .iter()
            .filter(|request| {
                request.method.as_str() == "PUT"
                    && request.url.path().starts_with("/_matrix/client/v3/user/")
                    && request.url.path().ends_with("/account_data/m.direct")
            })
            .map(|request| serde_json::from_slice(&request.body).unwrap_or(Value::Null))
            .collect()
    }

    /// Answers sends with 200 from now on.
    fn accept_sends(&self) {
        self.runtime.block_on(
            Mock::given(method("PUT"))
                .and(path_regex(
                    r"^/_matrix/client/v3/rooms/[^/]+/send/[^/]+/[^/]+$",
                ))
                .respond_with(
                    ResponseTemplate::new(200).set_body_json(json!({"event_id": "$sent"})),
                )
                .with_priority(1)
                .mount(&self.server),
        );
    }

    /// Paths of the send requests, in order.
    fn sends(&self) -> Vec<String> {
        self.runtime
            .block_on(self.server.received_requests())
            .unwrap_or_default()
            .iter()
            .filter(|request| {
                request.method.as_str() == "PUT" && request.url.path().contains("/send/")
            })
            .map(|request| request.url.path().to_owned())
            .collect()
    }

    /// Bodies of the requests made to `endpoint`, in order.
    fn bodies_to(&self, endpoint: &str) -> Vec<Value> {
        self.runtime
            .block_on(self.server.received_requests())
            .unwrap_or_default()
            .iter()
            .filter(|request| request.url.path() == endpoint)
            .map(|request| serde_json::from_slice(&request.body).unwrap_or(Value::Null))
            .collect()
    }

    fn signed_in() -> Self {
        Self::start(
            (
                200,
                json!({"user_id":USER,"access_token":TOKEN,"device_id":"PERSEPHONE1"}),
            ),
            false,
            true,
        )
    }

    /// Makes logout fail from now on (the server cannot revoke).
    fn fail_logout(&self) {
        self.runtime.block_on(
            Mock::given(method("POST"))
                .and(path("/_matrix/client/v3/logout"))
                .respond_with(
                    ResponseTemplate::new(500)
                        .set_body_json(json!({"errcode":"M_UNKNOWN","error":"down"})),
                )
                .with_priority(1)
                .mount(&self.server),
        );
    }

    /// Makes logout answer only after `delay`, so a test can look at the
    /// profile while the request is in flight.
    fn slow_logout(&self, delay: Duration) {
        self.runtime.block_on(
            Mock::given(method("POST"))
                .and(path("/_matrix/client/v3/logout"))
                .respond_with(
                    ResponseTemplate::new(200)
                        .set_body_json(json!({}))
                        .set_delay(delay),
                )
                .with_priority(1)
                .mount(&self.server),
        );
    }

    /// Refuses the access token in sync from now on, as a homeserver does
    /// once the device was signed out elsewhere or the account was reset or
    /// removed; `soft_logout` as the spec's soft logout. `whoami_too`:
    /// whether `whoami` refuses it as well, or still answers.
    fn refuse_token(&self, soft_logout: bool, whoami_too: bool) {
        let refused = ResponseTemplate::new(401).set_body_json(json!({
            "errcode": "M_UNKNOWN_TOKEN",
            "error": "Unknown access token",
            "soft_logout": soft_logout
        }));
        self.runtime.block_on(async {
            Mock::given(method("GET"))
                .and(path("/_matrix/client/v3/sync"))
                .respond_with(refused.clone())
                .with_priority(1)
                .mount(&self.server)
                .await;
            Mock::given(method("GET"))
                .and(path("/_matrix/client/v3/account/whoami"))
                .respond_with(if whoami_too {
                    refused
                } else {
                    ResponseTemplate::new(200)
                        .set_body_json(json!({"user_id": USER, "device_id": "PERSEPHONE1"}))
                })
                .with_priority(1)
                .mount(&self.server)
                .await;
        });
    }

    /// Refuses every refresh token from now on, as a homeserver does once it
    /// ended the session.
    fn refuse_refresh(&self) {
        self.runtime.block_on(
            Mock::given(method("POST"))
                .and(path("/_matrix/client/v3/refresh"))
                .respond_with(ResponseTemplate::new(401).set_body_json(json!({
                    "errcode": "M_UNKNOWN_TOKEN",
                    "error": "Unknown refresh token",
                    "soft_logout": false
                })))
                .mount(&self.server),
        );
    }

    /// Refuses the access token without soft logout in one sync round and
    /// its `whoami`, then answers as before. `whoami` is refused first, so a
    /// sync refused at once finds it ready. Returns how many times each of
    /// `whoami` and sync was refused.
    fn refuse_token_once(&self) -> [Arc<AtomicUsize>; 2] {
        let refused = ResponseTemplate::new(401).set_body_json(json!({
            "errcode": "M_UNKNOWN_TOKEN",
            "error": "Unknown access token",
            "soft_logout": false
        }));
        let counts = [(); 2].map(|()| Arc::new(AtomicUsize::new(0)));
        self.runtime.block_on(async {
            for (endpoint, count) in [
                "/_matrix/client/v3/account/whoami",
                "/_matrix/client/v3/sync",
            ]
            .into_iter()
            .zip(&counts)
            {
                Mock::given(method("GET"))
                    .and(path(endpoint))
                    .respond_with(Counted(refused.clone(), Arc::clone(count)))
                    .up_to_n_times(1)
                    .with_priority(1)
                    .mount(&self.server)
                    .await;
            }
        });
        counts
    }

    fn uri(&self) -> String {
        self.server.uri()
    }

    fn address(&self) -> SocketAddr {
        *self.server.address()
    }

    fn requests_to(&self, endpoint: &str) -> usize {
        self.runtime
            .block_on(self.server.received_requests())
            .unwrap_or_default()
            .iter()
            .filter(|request| request.url.path() == endpoint)
            .count()
    }

    /// Requests for a state event of type `kind` of any room.
    fn state_requests(&self, kind: &str) -> usize {
        self.runtime
            .block_on(self.server.received_requests())
            .unwrap_or_default()
            .iter()
            .filter(|request| {
                request.method.as_str() == "GET"
                    && request.url.path_segments().is_some_and(|segments| {
                        let segments: Vec<_> = segments.collect();
                        segments.get(5) == Some(&"state") && segments.get(6) == Some(&kind)
                    })
            })
            .count()
    }

    /// Sliding Sync like a server that sent `ROOM` on this connection before
    /// the list asked for `LATER_STATE`, and does not send it now: per room
    /// it sends only state that changed since.
    fn withhold_later_state(&self) {
        self.runtime.block_on(
            Mock::given(method("POST"))
                .and(path(
                    "/_matrix/client/unstable/org.matrix.simplified_msc3575/sync",
                ))
                .respond_with(SlidingRoom {
                    withheld: LATER_STATE,
                })
                .with_priority(1)
                .mount(&self.server),
        );
    }

    /// Sliding Sync where `CONTACT` joins `ROOM` once the returned flag is
    /// set, with the join in the timeline when `in_timeline` (see
    /// [`SlidingJoin`]), and `/members` answers that first list `CONTACT` as
    /// invited, then as joined.
    fn invited_contact_joins(&self, in_timeline: bool) -> Arc<AtomicBool> {
        let joined = Arc::new(AtomicBool::new(false));
        let own = json!({"type":"m.room.member","state_key":USER,"sender":USER,"event_id":"$join","origin_server_ts":2,"content":{"membership":"join"}});
        self.runtime.block_on(async {
            Mock::given(method("POST"))
                .and(path(
                    "/_matrix/client/unstable/org.matrix.simplified_msc3575/sync",
                ))
                .respond_with(SlidingJoin {
                    joined: joined.clone(),
                    in_timeline,
                })
                .with_priority(1)
                .mount(&self.server)
                .await;
            Mock::given(method("GET"))
                .and(path_regex(r"^/_matrix/client/v3/rooms/[^/]+/members$"))
                .respond_with(MembersInOrder {
                    lists: vec![
                        json!([own, {"type":"m.room.member","state_key":CONTACT,"sender":USER,"event_id":"$invite","origin_server_ts":9,"content":{"membership":"invite"}}]),
                        json!([own, {"type":"m.room.member","state_key":CONTACT,"sender":CONTACT,"event_id":"$bobjoin","origin_server_ts":12,"content":{"membership":"join"}}]),
                    ],
                    calls: AtomicUsize::new(0),
                })
                .with_priority(1)
                .mount(&self.server)
                .await;
        });
        joined
    }

    /// Sliding Sync whose counts still show `CONTACT` as invited, as a
    /// server's can trail its state, while `/members` already lists them as
    /// joined.
    fn counts_trail_members(&self) {
        let own = json!({"type":"m.room.member","state_key":USER,"sender":USER,"event_id":"$join","origin_server_ts":2,"content":{"membership":"join"}});
        self.runtime.block_on(async {
            Mock::given(method("POST"))
                .and(path(
                    "/_matrix/client/unstable/org.matrix.simplified_msc3575/sync",
                ))
                .respond_with(SlidingJoin {
                    joined: Arc::new(AtomicBool::new(false)),
                    in_timeline: false,
                })
                .with_priority(1)
                .mount(&self.server)
                .await;
            Mock::given(method("GET"))
                .and(path_regex(r"^/_matrix/client/v3/rooms/[^/]+/members$"))
                .respond_with(Members(json!([own, {"type":"m.room.member","state_key":CONTACT,"sender":CONTACT,"event_id":"$bobjoin","origin_server_ts":12,"content":{"membership":"join"}}])))
                .with_priority(1)
                .mount(&self.server)
                .await;
        });
    }

    /// Requests for a room's member list.
    fn members_requests(&self) -> usize {
        self.runtime
            .block_on(self.server.received_requests())
            .unwrap_or_default()
            .iter()
            .filter(|request| request.url.path().ends_with("/members"))
            .count()
    }

    /// Accepts every state event sent to a room.
    fn state_events_accepted(&self) {
        self.runtime.block_on(
            Mock::given(method("PUT"))
                .and(path_regex(
                    r"^/_matrix/client/v3/rooms/[^/]+/state/[^/]+/?$",
                ))
                .respond_with(
                    ResponseTemplate::new(200).set_body_json(json!({"event_id": "$sent"})),
                )
                .mount(&self.server),
        );
    }

    /// The content of the last power levels sent to a room.
    fn sent_power_levels(&self) -> Value {
        let requests = self
            .runtime
            .block_on(self.server.received_requests())
            .unwrap_or_default();
        let sent = requests
            .iter()
            .rev()
            .find(|request| {
                request.method.as_str() == "PUT"
                    && request.url.path().contains("/state/m.room.power_levels")
            })
            .expect("power levels were sent");
        serde_json::from_slice(&sent.body).unwrap()
    }

    /// Answers at most the next two requests for `ROOM`'s `kind` state
    /// event (a settings and a members read) with `status` and `body`, ahead
    /// of `settings_endpoints`.
    fn state_answers(&self, kind: &str, status: u16, body: Value) {
        self.runtime.block_on(
            Mock::given(method("GET"))
                .and(path_regex(format!(
                    r"^/_matrix/client/v3/rooms/[^/]+/state/{}/?$",
                    kind.replace('.', r"\.")
                )))
                .respond_with(ResponseTemplate::new(status).set_body_json(body))
                .with_priority(1)
                .up_to_n_times(2)
                .mount(&self.server),
        );
    }
}

fn make_core(dir: &Path, source: Arc<dyn CredentialSource>) -> Core {
    Core::default()
        .with_credentials(source)
        .with_session(common::open_session(dir))
}

fn call(core: &Core, call: Call) -> Outcome {
    core.handle(&Request { id: 1, call }).outcome
}

fn value<T: serde::de::DeserializeOwned>(outcome: Outcome) -> T {
    match outcome {
        Outcome::Ok(value) => serde_json::from_value(value).unwrap(),
        other => panic!("{other:?}"),
    }
}

fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn sign_in(core: &Core, homeserver: &str) -> AccountStatus {
    value(call(
        core,
        Call::SignIn {
            homeserver: homeserver.into(),
        },
    ))
}

/// A core signed in to `server`, once `ROOM` is listed with its name.
fn core_with_room(server: &Homeserver, dir: &Path) -> Core {
    let core = make_core(dir, Fixed::new(Ok(())));
    sign_in_to_room(&core, server);
    core
}

/// Signs `core` in to `server` and waits until `ROOM` is listed with its
/// name. A test that guards the core with `LockOnDrop` first stops the sync
/// loop even when this times out.
fn sign_in_to_room(core: &Core, server: &Homeserver) {
    sign_in(core, &server.uri());
    // The SDK lists a room before it has computed its name; wait for both.
    wait_for("the room", || {
        value::<RoomList>(call(core, Call::RoomList {}))
            .rooms
            .first()
            .is_some_and(|room| room.display_name.is_some())
    });
}

fn files_contain(root: &Path, needle: &[u8]) -> Vec<String> {
    let mut hits = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pending.push(path);
            } else if fs::read(&path)
                .unwrap()
                .windows(needle.len())
                .any(|w| w == needle)
            {
                hits.push(path.display().to_string());
            }
        }
    }
    hits
}

#[test]
fn given_valid_credentials_then_rooms_and_history_come_from_the_homeserver_and_survive_a_restart() {
    let server = Homeserver::signed_in();
    let dir = TempDir::new().unwrap();
    let source = Fixed::new(Ok(()));
    {
        let core = make_core(dir.path(), source.clone());
        let status = sign_in(&core, &server.uri());
        assert_eq!(status.state, AccountState::SigningIn);
        wait_for("sign-in", || {
            core.session().account_status().state == AccountState::SignedIn
        });
        assert_eq!(
            core.session().account_status().user_id.as_deref(),
            Some(USER)
        );
        assert_eq!(source.asked.load(Ordering::SeqCst), 1);
        assert_eq!(server.requests_to("/_matrix/client/v3/login"), 1);

        // The SDK lists a room before it has computed its name; wait for both.
        wait_for("the first sync", || {
            value::<RoomList>(call(&core, Call::RoomList {}))
                .rooms
                .first()
                .is_some_and(|room| room.display_name.is_some())
        });
        // A homeserver that answers at once (this mock does not long-poll)
        // must not make the core spin: rounds start at most every 500 ms.
        let before = server.requests_to("/_matrix/client/v3/sync");
        std::thread::sleep(Duration::from_secs(2));
        let rounds = server.requests_to("/_matrix/client/v3/sync") - before;
        assert!(rounds <= 5, "{rounds} sync rounds in 2 s");
        let rooms: RoomList = value(call(&core, Call::RoomList {}));
        assert_eq!(rooms.rooms[0].room_id, ROOM);
        assert_eq!(
            rooms.rooms[0].display_name.as_deref(),
            Some("Synthetic <b>room</b>")
        );

        let page: TimelinePage = value(call(
            &core,
            Call::TimelinePage {
                room_id: ROOM.into(),
                cursor: None,
            },
        ));
        // Oldest first; nothing is hidden silently. The reaction names the
        // message it reacts to. Only the sender's own edit is an edit: the
        // forged one, by someone else, is left out.
        let shown: Vec<String> = page
            .items
            .iter()
            .map(|item| match item {
                TimelineItem::Message { event_id, body, .. } => format!("{event_id}={body}"),
                TimelineItem::Notice {
                    event_id, notice, ..
                } => format!("{event_id}:{notice:?}"),
                TimelineItem::Image {
                    event_id,
                    name,
                    encrypted,
                    ..
                } => format!("{event_id}:image:{name}:{encrypted}"),
                TimelineItem::Gap { .. } => "gap".into(),
                TimelineItem::Edit {
                    event_id,
                    replaces,
                    body,
                    ..
                } => format!("{event_id}:edit:{replaces}={body}"),
                TimelineItem::State { event_id, .. } => format!("{event_id}:state"),
                TimelineItem::File { event_id, name, .. } => format!("{event_id}:file:{name}"),
                TimelineItem::Reaction {
                    event_id,
                    reacts_to,
                    key,
                    ..
                } => format!("{event_id}:reacts:{reacts_to}:{key}"),
                TimelineItem::Redaction {
                    event_id, redacts, ..
                } => format!("{event_id}:redacts:{redacts}"),
                TimelineItem::Other {
                    event_id,
                    event_type,
                    ..
                } => format!("{event_id}:other:{event_type}"),
            })
            .collect();
        assert_eq!(
            shown,
            [
                "$reaction:reacts:$text:+1".to_string(),
                format!("$secret:{:?}", NoticeKind::Undecryptable),
                "$image:image:cat.png:false".to_string(),
                "$text=Hello from <script>alert(1)</script>".to_string(),
                "$edit:edit:$text=Hello, corrected".to_string(),
            ]
        );
        assert_eq!(page.next_cursor.as_deref(), Some("m1.0"));
        let older: TimelinePage = value(call(
            &core,
            Call::TimelinePage {
                room_id: ROOM.into(),
                cursor: Some("m1.0".into()),
            },
        ));
        assert_eq!(older.next_cursor.as_deref(), Some("m1.1"));
        assert_eq!(
            call(
                &core,
                Call::TimelinePage {
                    room_id: ROOM.into(),
                    cursor: Some("m1.99".into())
                }
            ),
            Outcome::Error(ErrorCode::NotFound)
        );

        // Sync rounds that touch a subscribed room become one coalesced event.
        assert_eq!(
            call(
                &core,
                Call::Subscribe {
                    room_id: ROOM.into()
                }
            ),
            Outcome::Ok(Value::Null)
        );
        let deadline = Instant::now() + Duration::from_secs(20);
        while core.pending_notifications() != 1 {
            assert!(
                Instant::now() < deadline,
                "no room event: status {:?}; sync requests {}",
                core.session().account_status(),
                server.requests_to("/_matrix/client/v3/sync")
            );
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(
            call(
                &core,
                Call::Subscribe {
                    room_id: "!other:synthetic.test".into()
                }
            ),
            Outcome::Error(ErrorCode::NotFound)
        );

        // A Matrix client ran: locking closes everything and needs a restart.
        let state: StoreState = value(call(&core, Call::LockSession {}));
        assert_eq!(state, StoreState::RestartRequired);
        let state: StoreState = value(call(&core, Call::UnlockSession {}));
        assert_eq!(state, StoreState::RestartRequired);
        assert_eq!(
            call(&core, Call::RoomList {}),
            Outcome::Error(ErrorCode::Locked)
        );
    }

    // The session was saved encrypted: neither the token nor the password is in
    // any profile file.
    assert!(files_contain(dir.path(), TOKEN.as_bytes()).is_empty());
    assert!(files_contain(dir.path(), PASSWORD.as_bytes()).is_empty());

    // A restart restores the account without asking for a password.
    let never = Fixed::new(Err(PromptError::Failed));
    let core = make_core(dir.path(), never.clone());
    wait_for("restore", || {
        core.session().account_status().state == AccountState::SignedIn
    });
    assert_eq!(never.asked.load(Ordering::SeqCst), 0);
    assert_eq!(
        server.requests_to("/_matrix/client/v3/login"),
        1,
        "no new login"
    );
    let state: StoreState = value(call(&core, Call::LockSession {}));
    assert_eq!(state, StoreState::RestartRequired);
}

#[test]
fn given_a_refused_password_or_a_cancelled_prompt_then_the_status_says_so() {
    let server = Homeserver::start(
        (
            403,
            json!({"errcode":"M_FORBIDDEN","error":"Invalid password"}),
        ),
        false,
        true,
    );
    let dir = TempDir::new().unwrap();
    let core = make_core(dir.path(), Fixed::new(Ok(())));
    sign_in(&core, &server.uri());
    wait_for("refusal", || {
        core.session().account_status().state == AccountState::SignInFailed
    });
    assert_eq!(
        core.session().account_status().error,
        Some(SignInError::InvalidCredentials)
    );

    let cancelled = TempDir::new().unwrap();
    let source = Fixed::new(Err(PromptError::Cancelled));
    let core = make_core(cancelled.path(), source.clone());
    sign_in(&core, &server.uri());
    wait_for("cancel", || {
        core.session().account_status().error == Some(SignInError::Cancelled)
    });
    assert_eq!(
        server.requests_to("/_matrix/client/v3/login"),
        1,
        "cancel sends nothing"
    );
    // No client ran, so a plain lock (not a restart) follows.
    let state: StoreState = value(call(&core, Call::LockSession {}));
    assert_eq!(state, StoreState::Locked);
}

#[test]
fn given_bad_homeserver_urls_or_no_profile_then_sign_in_is_refused_before_any_prompt() {
    let dir = TempDir::new().unwrap();
    let source = Fixed::new(Ok(()));
    let core = make_core(dir.path(), source.clone());
    for bad in [
        "matrix.example.org",
        "http://192.168.1.10:8008",
        "http://localhost:8008",
        "https://user:pw@matrix.example.org",
    ] {
        assert_eq!(
            call(
                &core,
                Call::SignIn {
                    homeserver: bad.into()
                }
            ),
            Outcome::Error(ErrorCode::InvalidArgument),
            "{bad}"
        );
    }
    assert_eq!(
        call(
            &core,
            Call::SignIn {
                homeserver: "h".repeat(3000)
            }
        ),
        Outcome::Error(ErrorCode::InvalidArgument)
    );
    assert_eq!(source.asked.load(Ordering::SeqCst), 0);

    let without_profile = Core::default().with_credentials(source.clone());
    assert_eq!(
        call(
            &without_profile,
            Call::SignIn {
                homeserver: "https://matrix.example.org".into()
            }
        ),
        Outcome::Error(ErrorCode::Unavailable)
    );
    assert_eq!(source.asked.load(Ordering::SeqCst), 0);
}

#[test]
fn given_native_sliding_sync_then_it_is_used_and_rooms_arrive() {
    let server = Homeserver::start(
        (
            200,
            json!({"user_id":USER,"access_token":TOKEN,"device_id":"PERSEPHONE1"}),
        ),
        true,
        true,
    );
    let dir = TempDir::new().unwrap();
    let core = make_core(dir.path(), Fixed::new(Ok(())));
    sign_in(&core, &server.uri());
    wait_for("sliding rooms", || {
        !value::<RoomList>(call(&core, Call::RoomList {}))
            .rooms
            .is_empty()
    });
    assert!(server.requests_to("/_matrix/client/unstable/org.matrix.simplified_msc3575/sync") > 0);
    assert_eq!(
        server.requests_to("/_matrix/client/v3/sync"),
        0,
        "no classic fallback"
    );
    let state: StoreState = value(call(&core, Call::LockSession {}));
    assert_eq!(state, StoreState::RestartRequired);
}

impl Homeserver {
    /// Answers presence changes with 200 from now on.
    fn accept_presence(&self) {
        self.runtime.block_on(
            Mock::given(method("PUT"))
                .and(path_regex(r"^/_matrix/client/v3/presence/[^/]+/status$"))
                .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
                .mount(&self.server),
        );
    }

    /// The `set_presence` value of each classic sync request, in order;
    /// `online` where the request leaves it out, as the spec defaults it.
    fn sync_presence(&self) -> Vec<String> {
        self.presence_sent_to("/_matrix/client/v3/sync")
    }

    /// As [`Self::sync_presence`], for the requests to `endpoint`.
    fn presence_sent_to(&self, endpoint: &str) -> Vec<String> {
        self.requests_matching(endpoint)
            .into_iter()
            .map(|(url, _)| {
                url.split(['?', '&'])
                    .find_map(|pair| pair.strip_prefix("set_presence="))
                    .unwrap_or("online")
                    .to_owned()
            })
            .collect()
    }
}

/// The bodies of the presence changes sent, in order: `PUT` requests only,
/// not the lookups (`GET`) of contacts' presence.
fn presence_puts(server: &Homeserver) -> Vec<Value> {
    server
        .runtime
        .block_on(server.server.received_requests())
        .unwrap_or_default()
        .iter()
        .filter(|request| {
            request.method.as_str() == "PUT"
                && request
                    .url
                    .path()
                    .starts_with("/_matrix/client/v3/presence/")
        })
        .map(|request| serde_json::from_slice(&request.body).unwrap_or(Value::Null))
        .collect()
}

/// GIVEN a homeserver whose sync answers at once, as when another client of
/// the account keeps changing its presence WHEN Persephone syncs THEN only
/// its first request changes the presence, and every later one sends
/// `offline`, which leaves it as it is (ADR-0057).
#[test]
fn given_sync_rounds_that_return_at_once_then_presence_is_not_set_again_and_again() {
    let server = Homeserver::signed_in();
    server.accept_presence();
    let dir = TempDir::new().unwrap();
    let _core = signed_in_core(&server, dir.path());
    wait_for("three sync rounds", || server.sync_presence().len() >= 3);
    std::thread::sleep(Duration::from_secs(2));
    let sent = server.sync_presence();
    assert_eq!(sent[0], "online", "{sent:?}");
    assert!(sent[1..].iter().all(|value| value == "offline"), "{sent:?}");
    assert!(presence_puts(&server).is_empty());
}

/// GIVEN native Sliding Sync, whose rounds here return at once WHEN it syncs
/// and the presence changes THEN its requests carry the writer's value as
/// classic ones do: only the first changes the presence, setting the value
/// makes no request, and the change is one `PUT` (ADR-0057).
#[test]
fn given_sliding_sync_then_its_requests_carry_the_writers_presence() {
    use persephone_contracts::{AccountSettings, PresenceStatus};
    const SLIDING: &str = "/_matrix/client/unstable/org.matrix.simplified_msc3575/sync";
    let server = Homeserver::start(
        (
            200,
            json!({"user_id":USER,"access_token":TOKEN,"device_id":"PERSEPHONE1"}),
        ),
        true,
        true,
    );
    server.accept_presence();
    let dir = TempDir::new().unwrap();
    let core = signed_in_core(&server, dir.path());
    wait_for("three sliding rounds", || {
        server.presence_sent_to(SLIDING).len() >= 3
    });
    let sent = server.presence_sent_to(SLIDING);
    assert_eq!(sent[0], "online", "{sent:?}");
    assert!(sent[1..].iter().all(|value| value == "offline"), "{sent:?}");
    assert!(
        presence_puts(&server).is_empty(),
        "no request sets the value"
    );
    assert!(server.sync_presence().is_empty(), "no classic fallback");
    let saved = call(
        &core,
        Call::SetAccountSettings {
            settings: AccountSettings {
                presence: PresenceStatus::Unavailable,
                ..AccountSettings::default()
            },
        },
    );
    assert!(matches!(saved, Outcome::Ok(_)), "{saved:?}");
    wait_for("the change", || !presence_puts(&server).is_empty());
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(
        presence_puts(&server),
        vec![json!({"presence": "unavailable"})]
    );
}

/// GIVEN changes of the shared presence every 300 ms for 3 seconds WHEN they
/// are sent THEN the `PUT`s that arrive are at least a second apart, the
/// newest choice arrives last, and once sharing is off nothing changes it
/// any more (ADR-0057). Sync rounds come every 500 ms, so without the limit
/// the `PUT`s would come that often.
#[test]
fn given_quick_presence_changes_then_at_most_one_is_sent_each_second() {
    use persephone_contracts::{AccountSettings, PresenceStatus};
    let server = Homeserver::signed_in();
    let arrived = Arc::new(std::sync::Mutex::new(Vec::new()));
    server.runtime.block_on(
        Mock::given(method("PUT"))
            .and(path_regex(r"^/_matrix/client/v3/presence/[^/]+/status$"))
            .respond_with(Stamped(arrived.clone()))
            .mount(&server.server),
    );
    let dir = TempDir::new().unwrap();
    let core = signed_in_core(&server, dir.path());
    wait_for("the first sync", || !server.sync_presence().is_empty());
    // The first sync carried the presence; the next carry would come
    // `SYNC_CARRY_GAP` (15 s) later while sharing is on.
    let first_carry = Instant::now();
    let set = |share_presence, presence| {
        let saved = call(
            &core,
            Call::SetAccountSettings {
                settings: AccountSettings {
                    share_presence,
                    presence,
                    ..AccountSettings::default()
                },
            },
        );
        assert!(matches!(saved, Outcome::Ok(_)), "{saved:?}");
    };
    for step in 0..10 {
        let presence = if step % 2 == 0 {
            PresenceStatus::Unavailable
        } else {
            PresenceStatus::Online
        };
        set(true, presence);
        std::thread::sleep(Duration::from_millis(300));
    }
    set(true, PresenceStatus::Offline);
    wait_for("the newest change", || {
        presence_puts(&server).last() == Some(&json!({"presence": "offline"}))
    });
    let arrived = arrived.lock().unwrap().clone();
    assert!(arrived.len() >= 2, "{} changes sent", arrived.len());
    for pair in arrived.windows(2) {
        // The limit holds where the core sends; arrival adds a little jitter.
        let gap = pair[1].duration_since(pair[0]);
        assert!(
            gap >= Duration::from_millis(900),
            "two changes {gap:?} apart"
        );
    }
    // Sharing off: wait for two more sync requests, so the round that may
    // have begun before the change has ended, then past the time of the
    // next carry. Nothing may change the presence meanwhile.
    set(false, PresenceStatus::Online);
    let changed = server.sync_presence().len();
    wait_for("a round after the change", || {
        server.sync_presence().len() >= changed + 2
    });
    let before = (presence_puts(&server).len(), server.sync_presence().len());
    let carry_due = first_carry + Duration::from_secs(16);
    wait_for("the time of the next carry", || {
        Instant::now() >= carry_due && server.sync_presence().len() > before.1
    });
    assert_eq!(presence_puts(&server).len(), before.0, "no change sent");
    let later = server.sync_presence();
    assert!(
        later[before.1..].iter().all(|value| value == "offline"),
        "{later:?}"
    );
}

/// GIVEN a homeserver that refuses presence changes, as one with presence
/// turned off answers 403 WHEN the presence changes THEN it is sent once and
/// not again on later rounds, by `PUT` or by sync (ADR-0057).
#[test]
fn given_a_refused_presence_change_then_it_is_not_sent_again() {
    use persephone_contracts::{AccountSettings, PresenceStatus};
    let server = Homeserver::signed_in();
    server.runtime.block_on(
        Mock::given(method("PUT"))
            .and(path_regex(r"^/_matrix/client/v3/presence/[^/]+/status$"))
            .respond_with(
                ResponseTemplate::new(403).set_body_json(
                    json!({"errcode": "M_FORBIDDEN", "error": "Presence is disabled"}),
                ),
            )
            .mount(&server.server),
    );
    let dir = TempDir::new().unwrap();
    let core = signed_in_core(&server, dir.path());
    wait_for("the first sync", || !server.sync_presence().is_empty());
    let saved = call(
        &core,
        Call::SetAccountSettings {
            settings: AccountSettings {
                presence: PresenceStatus::Unavailable,
                ..AccountSettings::default()
            },
        },
    );
    assert!(matches!(saved, Outcome::Ok(_)), "{saved:?}");
    wait_for("the refused change", || !presence_puts(&server).is_empty());
    let rounds = server.sync_presence().len();
    wait_for("six more rounds", || {
        server.sync_presence().len() >= rounds + 6
    });
    assert_eq!(presence_puts(&server).len(), 1);
    assert!(
        server.sync_presence()[rounds..]
            .iter()
            .all(|sent| sent == "offline"),
        "{:?}",
        server.sync_presence()
    );
    // The page learns of the refusal from `app_status`, as a flag (issue 86).
    let status: persephone_contracts::AppStatus = value(call(&core, Call::AppStatus {}));
    assert!(status.account.presence_refused);
    // Turning sharing off ends it, and sends nothing.
    let saved = call(
        &core,
        Call::SetAccountSettings {
            settings: AccountSettings {
                share_presence: false,
                presence: PresenceStatus::Unavailable,
                ..AccountSettings::default()
            },
        },
    );
    assert!(matches!(saved, Outcome::Ok(_)), "{saved:?}");
    assert!(!core.session().account_status().presence_refused);
    assert_eq!(presence_puts(&server).len(), 1);
}

/// GIVEN a homeserver that accepts presence changes WHEN the presence changes
/// THEN `app_status` reports no refusal (issue 86).
#[test]
fn given_an_accepted_presence_change_then_no_refusal_is_reported() {
    use persephone_contracts::{AccountSettings, AppStatus, PresenceStatus};
    let server = Homeserver::signed_in();
    server.runtime.block_on(
        Mock::given(method("PUT"))
            .and(path_regex(r"^/_matrix/client/v3/presence/[^/]+/status$"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
            .mount(&server.server),
    );
    let dir = TempDir::new().unwrap();
    let core = signed_in_core(&server, dir.path());
    let saved = call(
        &core,
        Call::SetAccountSettings {
            settings: AccountSettings {
                presence: PresenceStatus::Unavailable,
                ..AccountSettings::default()
            },
        },
    );
    assert!(matches!(saved, Outcome::Ok(_)), "{saved:?}");
    wait_for("the change", || !presence_puts(&server).is_empty());
    let rounds = server.sync_presence().len();
    wait_for("two more rounds", || {
        server.sync_presence().len() >= rounds + 2
    });
    let status: AppStatus = value(call(&core, Call::AppStatus {}));
    assert_eq!(status.account.state, AccountState::SignedIn);
    assert!(!status.account.presence_refused);
}

/// GIVEN a direct-message contact whose classic sync reports them away WHEN
/// the page lists rooms THEN the contact's room carries their presence, and
/// a room without a contact carries none (ADR-0057).
#[test]
fn given_a_contacts_presence_then_their_room_in_the_list_carries_it() {
    use persephone_contracts::PresenceStatus;
    let server = Homeserver::signed_in();
    server.direct_endpoints();
    let dir = TempDir::new().unwrap();
    let core = signed_in_core(&server, dir.path());
    let mut list = RoomList {
        rooms: Vec::new(),
        truncated: false,
    };
    wait_for("the contact's presence in the room list", || {
        list = value(call(&core, Call::RoomList {}));
        list.rooms
            .iter()
            .any(|room| room.room_id == DM && room.contact_presence.is_some())
    });
    assert!(list.rooms.iter().any(|room| room.room_id == GROUP));
    for room in &list.rooms {
        let expected = (room.room_id == DM).then_some(PresenceStatus::Unavailable);
        assert_eq!(room.contact_presence, expected, "{}", room.room_id);
    }
}

/// GIVEN classic sync, which reported the contact away before anyone listed
/// the room's members WHEN the page lists them THEN the next listing carries
/// that presence from the SDK's store, with no lookup (ADR-0057).
#[test]
fn given_classic_sync_then_the_listed_members_presence_is_read_from_the_store() {
    use persephone_contracts::{PresenceStatus, RoomReaders};
    let server = Homeserver::signed_in();
    server.direct_endpoints();
    let dir = TempDir::new().unwrap();
    let core = signed_in_core(&server, dir.path());
    let contact = || match call(&core, Call::RoomReaders { room_id: DM.into() }) {
        Outcome::Ok(value) => serde_json::from_value::<RoomReaders>(value)
            .unwrap()
            .readers
            .into_iter()
            .find(|reader| reader.user_id == CONTACT)
            .and_then(|reader| reader.presence),
        _ => None,
    };
    wait_for("the contact's presence in the member listing", || {
        contact().is_some()
    });
    assert_eq!(contact(), Some(PresenceStatus::Unavailable));
    let lookups = server
        .runtime
        .block_on(server.server.received_requests())
        .unwrap_or_default();
    assert!(
        !lookups
            .iter()
            .any(|request| request.method.as_str() == "GET"
                && request
                    .url
                    .path()
                    .starts_with("/_matrix/client/v3/presence/")),
        "classic sync asks no presence"
    );
}

/// Answers a presence lookup: `CONTACT` is away, anyone else online.
struct PresenceByUser(Arc<std::sync::Mutex<Vec<String>>>);

impl Respond for PresenceByUser {
    fn respond(&self, request: &wiremock::Request) -> ResponseTemplate {
        let user = request.url.path().replace("%40", "@").replace("%3A", ":");
        self.0.lock().unwrap().push(user.clone());
        let presence = if user.contains(CONTACT) {
            "unavailable"
        } else {
            "online"
        };
        ResponseTemplate::new(200).set_body_json(json!({"presence": presence}))
    }
}

/// GIVEN Sliding Sync, which carries no presence, WHEN the page lists a
/// room's members THEN the core asks for each listed member's presence once
/// in the next rounds, and the next listing carries it (ADR-0057).
#[test]
fn given_sliding_sync_then_the_listed_members_presence_is_looked_up_once() {
    use persephone_contracts::{PresenceStatus, RoomReaders};
    const SLIDING: &str = "/_matrix/client/unstable/org.matrix.simplified_msc3575/sync";
    let server = Homeserver::start(
        (
            200,
            json!({"user_id":USER,"access_token":TOKEN,"device_id":"PERSEPHONE1"}),
        ),
        true,
        true,
    );
    let asked = Arc::new(std::sync::Mutex::new(Vec::new()));
    server.runtime.block_on(async {
        Mock::given(method("POST"))
            .and(path(SLIDING))
            .respond_with(SlidingDirect)
            .with_priority(1)
            .mount(&server.server)
            .await;
        Mock::given(method("GET"))
            .and(path_regex(r"^/_matrix/client/v3/presence/[^/]+/status$"))
            .respond_with(PresenceByUser(asked.clone()))
            .mount(&server.server)
            .await;
        Mock::given(method("GET"))
            .and(path_regex(
                r"^/_matrix/client/v3/rooms/[^/]*dm[^/]*/members$",
            ))
            .respond_with(Members(
                dm_state().as_array().unwrap()[1..3].to_vec().into(),
            ))
            .with_priority(1)
            .mount(&server.server)
            .await;
    });
    let dir = TempDir::new().unwrap();
    let core = signed_in_core(&server, dir.path());
    let readers = || match call(&core, Call::RoomReaders { room_id: DM.into() }) {
        Outcome::Ok(value) => Some(serde_json::from_value::<RoomReaders>(value).unwrap()),
        _ => None,
    };
    let mut listed = None;
    wait_for("the members' presence in the listing", || {
        listed = readers();
        listed.as_ref().is_some_and(|listed| {
            listed.readers.len() == 2
                && listed
                    .readers
                    .iter()
                    .all(|reader| reader.presence.is_some())
        })
    });
    for reader in listed.unwrap().readers {
        let expected = if reader.own {
            PresenceStatus::Online
        } else {
            PresenceStatus::Unavailable
        };
        assert_eq!(reader.presence, Some(expected), "{}", reader.user_id);
    }
    let rounds = server.presence_sent_to(SLIDING).len();
    wait_for("three more sliding rounds", || {
        server.presence_sent_to(SLIDING).len() >= rounds + 3
    });
    let asked = asked.lock().unwrap().clone();
    let members = asked.iter().filter(|user| user.contains(USER)).count();
    assert_eq!(members, 1, "this account is asked once: {asked:?}");
    // The contact is asked once as a contact and once as a member.
    assert!(
        asked.iter().filter(|user| user.contains(CONTACT)).count() <= 2,
        "{asked:?}"
    );
}

/// GIVEN Sliding Sync, which carries no presence, and a direct-message
/// contact WHEN the core syncs THEN it asks the homeserver for the contact's
/// presence once, and their room in the list carries it; opening the room
/// right after does not ask again, as the presence is recent (ADR-0057).
#[test]
fn given_sliding_sync_then_a_contacts_presence_is_looked_up_once_and_listed() {
    use persephone_contracts::PresenceStatus;
    const SLIDING: &str = "/_matrix/client/unstable/org.matrix.simplified_msc3575/sync";
    let server = Homeserver::start(
        (
            200,
            json!({"user_id":USER,"access_token":TOKEN,"device_id":"PERSEPHONE1"}),
        ),
        true,
        true,
    );
    let lookups = Arc::new(AtomicUsize::new(0));
    server.runtime.block_on(async {
        Mock::given(method("POST"))
            .and(path(SLIDING))
            .respond_with(SlidingDirect)
            .with_priority(1)
            .mount(&server.server)
            .await;
        Mock::given(method("GET"))
            .and(path_regex(r"^/_matrix/client/v3/presence/[^/]+/status$"))
            .respond_with(Counted(
                ResponseTemplate::new(200).set_body_json(json!({"presence":"unavailable"})),
                lookups.clone(),
            ))
            .mount(&server.server)
            .await;
    });
    let dir = TempDir::new().unwrap();
    let core = signed_in_core(&server, dir.path());
    let mut list = RoomList {
        rooms: Vec::new(),
        truncated: false,
    };
    wait_for("the contact's presence in the room list", || {
        list = value(call(&core, Call::RoomList {}));
        list.rooms
            .iter()
            .any(|room| room.room_id == DM && room.contact_presence.is_some())
    });
    let dm = list.rooms.iter().find(|room| room.room_id == DM).unwrap();
    assert_eq!(dm.contact.as_deref(), Some(CONTACT));
    assert_eq!(dm.contact_presence, Some(PresenceStatus::Unavailable));
    assert!(server.sync_presence().is_empty(), "no classic fallback");
    assert_eq!(lookups.load(Ordering::SeqCst), 1);
    let _ = call(&core, Call::ContactStatus { room_id: DM.into() });
    let rounds = server.presence_sent_to(SLIDING).len();
    wait_for("three more sliding rounds", || {
        server.presence_sent_to(SLIDING).len() >= rounds + 3
    });
    assert_eq!(
        lookups.load(Ordering::SeqCst),
        1,
        "a recent presence is not asked again"
    );
}

/// GIVEN Sliding Sync and a contact whose presence was looked up longer than
/// `WANTED_AGE` ago, but not yet `LOOKUP_AGE` ago WHEN the page opens their
/// room (`ContactStatus`) THEN the next rounds ask the homeserver for it once
/// more; without the room being opened, they do not (ADR-0057, issue 85).
///
/// The book measures age with `Instant`, so the test records the earlier
/// lookup at a past instant instead of waiting a minute.
#[test]
fn given_an_older_presence_when_the_contacts_room_is_opened_then_it_is_asked_again() {
    use matrix_sdk::ruma::UserId;
    use persephone_contracts::PresenceStatus;
    use persephone_core::presence::{LOOKUP_AGE, WANTED_AGE};
    const SLIDING: &str = "/_matrix/client/unstable/org.matrix.simplified_msc3575/sync";
    let server = Homeserver::start(
        (
            200,
            json!({"user_id":USER,"access_token":TOKEN,"device_id":"PERSEPHONE1"}),
        ),
        true,
        true,
    );
    let lookups = Arc::new(AtomicUsize::new(0));
    server.runtime.block_on(async {
        Mock::given(method("POST"))
            .and(path(SLIDING))
            .respond_with(SlidingDirect)
            .with_priority(1)
            .mount(&server.server)
            .await;
        Mock::given(method("GET"))
            .and(path_regex(r"^/_matrix/client/v3/presence/[^/]+/status$"))
            .respond_with(Counted(
                ResponseTemplate::new(200).set_body_json(json!({"presence":"unavailable"})),
                lookups.clone(),
            ))
            .mount(&server.server)
            .await;
    });
    let dir = TempDir::new().unwrap();
    let core = signed_in_core(&server, dir.path());
    wait_for("the contact's presence in the room list", || {
        let list: RoomList = value(call(&core, Call::RoomList {}));
        list.rooms
            .iter()
            .any(|room| room.room_id == DM && room.contact_presence.is_some())
    });
    assert_eq!(lookups.load(Ordering::SeqCst), 1);
    // The answer above was recorded twice `WANTED_AGE` ago: old enough to be
    // asked again when the room opens, too young to be asked by age alone.
    let earlier = WANTED_AGE * 2;
    assert!(earlier < LOOKUP_AGE);
    // `Instant` counts from boot: just after one, it cannot go back that far
    // yet. Wait until it can, at most `earlier`, so the checks always run.
    let at = loop {
        if let Some(at) = Instant::now().checked_sub(earlier) {
            break at;
        }
        std::thread::sleep(Duration::from_secs(1));
    };
    let contact = UserId::parse(CONTACT).unwrap();
    core.session()
        .contacts_presence()
        .note(&contact, Some(PresenceStatus::Unavailable), at);
    let rounds = || server.presence_sent_to(SLIDING).len();
    let before = rounds();
    wait_for("three more sliding rounds", || rounds() >= before + 3);
    assert_eq!(
        lookups.load(Ordering::SeqCst),
        1,
        "an unopened room's presence waits for LOOKUP_AGE"
    );

    // Only the lookup matters here, not how the status reads.
    let _ = call(&core, Call::ContactStatus { room_id: DM.into() });
    wait_for("the contact's presence to be asked again", || {
        lookups.load(Ordering::SeqCst) >= 2
    });
    let before = rounds();
    wait_for("three more sliding rounds", || rounds() >= before + 3);
    assert_eq!(lookups.load(Ordering::SeqCst), 2, "asked again once");
}

/// GIVEN a core that a test left signed in and syncing, never locked WHEN that
/// test's homeserver is dropped THEN its address refuses connections and the
/// core's next round fails: what the core sends reaches no later test's
/// homeserver. With a pooled mock server, the next test that took it received
/// the rounds, and the Sliding Sync test counted them as classic fallback.
#[test]
fn given_a_core_left_syncing_when_its_homeserver_is_dropped_then_its_rounds_reach_nothing() {
    let homeserver = Homeserver::signed_in();
    let dir = TempDir::new().unwrap();
    let left = signed_in_core(&homeserver, dir.path());
    // Stopped only when this test ends, as a test that never locks leaves it.
    let _locked = LockOnDrop(&left);
    wait_for("a classic sync", || {
        homeserver.requests_to("/_matrix/client/v3/sync") > 0
    });
    let address = homeserver.address();
    drop(homeserver);
    wait_for("the address to refuse connections", || {
        TcpStream::connect_timeout(&address, Duration::from_secs(5))
            .is_err_and(|error| error.kind() == std::io::ErrorKind::ConnectionRefused)
    });
    wait_for("a failed round", || {
        left.session().account_status().error == Some(SignInError::SyncFailed)
    });
}

/// GIVEN `ROOM`'s state from Sliding Sync (`sliding`) or classic sync WHEN
/// its settings and members are read THEN they show the room's own levels,
/// join rule, history setting and topic, not the defaults a client assumes
/// without them.
fn settings_come_from_the_room_state(sliding: bool) {
    let server = Homeserver::start(
        (
            200,
            json!({"user_id":USER,"access_token":TOKEN,"device_id":"PERSEPHONE1"}),
        ),
        sliding,
        true,
    );
    server.settings_endpoints();
    let dir = TempDir::new().unwrap();
    let core = make_core(dir.path(), Fixed::new(Ok(())));
    let _locked = LockOnDrop(&core);
    sign_in_to_room(&core, &server);

    let settings: RoomSettings = value(call(
        &core,
        Call::RoomSettings {
            room_id: ROOM.into(),
        },
    ));
    assert_eq!(settings.join_rule, JoinRule::Public);
    assert_eq!(settings.history_visibility, HistoryVisibility::Joined);
    assert_eq!(settings.topic.as_deref(), Some("Synthetic topic"));
    assert_eq!(settings.own_level.map(PowerLevel::get), Some(100));
    let level = |key| {
        settings
            .levels
            .iter()
            .find(|entry| entry.key == key)
            .map(|entry| entry.level.get())
    };
    assert_eq!(level(LevelKey::PowerLevels), Some(100));
    assert_eq!(level(LevelKey::Name), Some(50));
    // No entry of its own: the state default.
    assert_eq!(level(LevelKey::Topic), Some(50));
    assert!(settings.may.power_levels);
    assert_eq!(settings.published, Some(false));
    assert_eq!(settings.local_aliases, Some(vec![ALIAS.to_owned()]));
    // No guest access event: the homeserver answers `M_NOT_FOUND`.
    assert!(!settings.guest_access);

    let members: RoomMembers = value(call(
        &core,
        Call::RoomMembers {
            room_id: ROOM.into(),
            filter: String::new(),
        },
    ));
    let listed: Vec<_> = members
        .members
        .iter()
        .map(|member| (member.user_id.as_str(), member.membership))
        .collect();
    assert_eq!(
        listed,
        [(USER, Membership::Join), (CONTACT, Membership::Invite)]
    );
    assert_eq!(
        server.state_requests("m.room.power_levels"),
        0,
        "synced levels are not asked again"
    );
}

#[test]
fn given_native_sliding_sync_then_room_settings_come_from_the_room_state() {
    settings_come_from_the_room_state(true);
}

/// GIVEN a homeserver that lazy-loads members WHEN a page of history is
/// read THEN the core asks for the page's members, and the page lists the
/// display name of each person it shows, as inert text, and no one else's.
/// A person whose member event has no name is listed without one; a person
/// with no member event in the answer or the store is not listed, so their
/// name stays unknown rather than removed.
#[test]
fn given_lazy_loaded_members_then_a_page_lists_the_display_names_it_shows() {
    let server = Homeserver::start(
        (
            200,
            json!({"user_id":USER,"access_token":TOKEN,"device_id":"PERSEPHONE1"}),
        ),
        false,
        true,
    );
    server.runtime.block_on(
        Mock::given(method("GET"))
            .and(path_regex(r"^/_matrix/client/v3/rooms/[^/]+/messages$"))
            .respond_with(LazyHistory)
            .with_priority(1)
            .mount(&server.server),
    );
    let dir = TempDir::new().unwrap();
    let core = make_core(dir.path(), Fixed::new(Ok(())));
    let _locked = LockOnDrop(&core);
    sign_in_to_room(&core, &server);
    let page: TimelinePage = value(call(
        &core,
        Call::TimelinePage {
            room_id: ROOM.into(),
            cursor: None,
        },
    ));
    assert_eq!(
        page.names,
        [
            SenderName {
                user_id: USER.into(),
                display_name: Some("Alice <b>admin</b>".into()),
            },
            SenderName {
                user_id: "@nameless:synthetic.test".into(),
                display_name: None,
            },
        ]
    );
}

/// GIVEN a room whose history is mostly call connection details WHEN they
/// are switched off THEN the core leaves them out and fetches older chunks
/// until history starts, so the page holds the messages; with the switch
/// on, the first chunk fills the page with them.
#[test]
fn given_call_details_switched_off_then_a_page_skips_them_and_reaches_older_messages() {
    let server = Homeserver::start(
        (
            200,
            json!({"user_id":USER,"access_token":TOKEN,"device_id":"PERSEPHONE1"}),
        ),
        false,
        true,
    );
    let dir = TempDir::new().unwrap();
    let (core, requests) = core_with_call_burst(&server, dir.path(), Some(3), Duration::ZERO);
    let _locked = LockOnDrop(&core);
    let page = |core: &Core| -> TimelinePage {
        value(call(
            core,
            Call::TimelinePage {
                room_id: ROOM.into(),
                cursor: None,
            },
        ))
    };
    let shown = page(&core);
    assert_eq!(shown.items.len(), 100, "the switch is on: one full chunk");
    assert!(shown.next_cursor.is_some());
    let saved = call(
        &core,
        Call::SetAccountSettings {
            settings: AccountSettings {
                timeline_events: TimelineEvents {
                    call_signalling: false,
                    ..TimelineEvents::default()
                },
                ..AccountSettings::default()
            },
        },
    );
    assert!(matches!(saved, Outcome::Ok(_)), "{saved:?}");
    requests.store(0, Ordering::SeqCst);
    let hidden = page(&core);
    assert_eq!(page_ids(&hidden), ["$said2", "$said1", "$said0"]);
    assert_eq!(
        hidden.next_cursor, None,
        "history starts after three chunks"
    );
    assert_eq!(requests.load(Ordering::SeqCst), 4);
}

/// A page of a call history with no end, whose `/messages` answers after
/// `delay`, with call connection details switched off: the page, how many
/// requests it sent and how long it took.
fn endless_hidden_page(delay: Duration) -> (TimelinePage, usize, Duration) {
    let server = Homeserver::start(
        (
            200,
            json!({"user_id":USER,"access_token":TOKEN,"device_id":"PERSEPHONE1"}),
        ),
        false,
        true,
    );
    let dir = TempDir::new().unwrap();
    let (core, requests) = core_with_call_burst(&server, dir.path(), None, delay);
    let _locked = LockOnDrop(&core);
    let saved = call(
        &core,
        Call::SetAccountSettings {
            settings: AccountSettings {
                timeline_events: TimelineEvents {
                    call_signalling: false,
                    ..TimelineEvents::default()
                },
                ..AccountSettings::default()
            },
        },
    );
    assert!(matches!(saved, Outcome::Ok(_)), "{saved:?}");
    requests.store(0, Ordering::SeqCst);
    let started = Instant::now();
    let page: TimelinePage = value(call(
        &core,
        Call::TimelinePage {
            room_id: ROOM.into(),
            cursor: None,
        },
    ));
    (page, requests.load(Ordering::SeqCst), started.elapsed())
}

/// GIVEN a history of call connection details with no end WHEN they are
/// switched off THEN one page sends at most `MAX_PAGE_REQUESTS` requests and
/// keeps a cursor for the rest.
#[test]
fn given_endless_hidden_events_then_a_page_stops_after_its_request_limit() {
    use persephone_core::matrix_views::MAX_PAGE_REQUESTS;
    let (page, requests, _) = endless_hidden_page(Duration::ZERO);
    assert_eq!(requests, MAX_PAGE_REQUESTS);
    assert_eq!(page.items.len(), MAX_PAGE_REQUESTS, "one message a chunk");
    assert!(page.next_cursor.is_some(), "the rest stays reachable");
}

/// GIVEN a slow homeserver and a history of call connection details with no
/// end WHEN they are switched off THEN the page starts no later chunk after
/// `PAGE_TIME_BUDGET`: it returns the messages it has, with a cursor, instead
/// of holding the core for every allowed request.
#[test]
fn given_a_slow_homeserver_then_a_page_stops_fetching_after_its_time_budget() {
    use persephone_core::matrix_views::PAGE_TIME_BUDGET;
    // Two answers fit in the budget; a third request would start after it.
    let delay = PAGE_TIME_BUDGET * 3 / 5;
    let (page, requests, took) = endless_hidden_page(delay);
    assert_eq!(requests, 2, "took {took:?}");
    assert_eq!(page_ids(&page), ["$said1", "$said0"]);
    assert!(page.next_cursor.is_some(), "the rest stays reachable");
    assert!(took < delay * 3, "took {took:?}");
}

/// `/messages` for `ROOM`: the newest chunk is a message and call
/// candidates, the next (from `t1`) is `edits` edits of messages the page has
/// not seen, then history starts.
struct EditsLater {
    edits: usize,
}

impl wiremock::Respond for EditsLater {
    fn respond(&self, request: &wiremock::Request) -> ResponseTemplate {
        let from = request
            .url
            .query_pairs()
            .find(|(key, _)| key == "from")
            .map(|(_, value)| value.into_owned());
        let (chunk, end) = match from.as_deref() {
            None => {
                let mut chunk = vec![text("$said0", "message 0")];
                chunk.extend((1..20).map(|n| {
                    json!({"type":"m.call.candidates","sender":USER,
                    "event_id":format!("$candidate{n}"),"origin_server_ts":10,
                    "content":{"call_id":"c","party_id":"p","version":"1","candidates":[]}})
                }));
                (chunk, Some("t1"))
            }
            Some("t1") => (
                (0..self.edits)
                    .map(|n| edit_of(&format!("$edit{n}"), USER, &format!("$old{n}"), "new"))
                    .collect(),
                Some("t2"),
            ),
            _ => (Vec::new(), None),
        };
        ResponseTemplate::new(200).set_body_json(json!({
            "start":from.unwrap_or_default(),"end":end,
            "chunk":in_room(ROOM, Value::Array(chunk)),"state":[]
        }))
    }
}

/// `GET /rooms/{roomId}/event/{eventId}`: a text message by `USER` with the
/// asked ID, after `delay`. It counts the requests.
struct SlowEvent {
    delay: Duration,
    requests: Arc<AtomicUsize>,
}

impl wiremock::Respond for SlowEvent {
    fn respond(&self, request: &wiremock::Request) -> ResponseTemplate {
        self.requests.fetch_add(1, Ordering::SeqCst);
        let id = request
            .url
            .path_segments()
            .and_then(|mut segments| segments.next_back())
            .unwrap_or_default()
            .replace("%24", "$");
        let mut event = text(&id, "old");
        event["room_id"] = json!(ROOM);
        ResponseTemplate::new(200)
            .set_body_json(event)
            .set_delay(self.delay)
    }
}

/// A core signed in to `ROOM` with call connection details switched off,
/// whose `/messages` answers with `EditsLater` and whose edited messages
/// each take `delay` to read: the server, profile, core and the read count.
fn core_with_edits_later(
    edits: usize,
    delay: Duration,
) -> (Homeserver, TempDir, Core, Arc<AtomicUsize>) {
    let server = Homeserver::start(
        (
            200,
            json!({"user_id":USER,"access_token":TOKEN,"device_id":"PERSEPHONE1"}),
        ),
        false,
        true,
    );
    let reads = Arc::new(AtomicUsize::new(0));
    server.runtime.block_on(async {
        Mock::given(method("GET"))
            .and(path_regex(r"^/_matrix/client/v3/rooms/[^/]+/messages$"))
            .respond_with(EditsLater { edits })
            .with_priority(1)
            .mount(&server.server)
            .await;
        Mock::given(method("GET"))
            .and(path_regex(r"^/_matrix/client/v3/rooms/[^/]+/event/[^/]+$"))
            .respond_with(SlowEvent {
                delay,
                requests: Arc::clone(&reads),
            })
            .with_priority(1)
            .mount(&server.server)
            .await;
    });
    let dir = TempDir::new().unwrap();
    let core = make_core(dir.path(), Fixed::new(Ok(())));
    sign_in_to_room(&core, &server);
    let saved = call(
        &core,
        Call::SetAccountSettings {
            settings: AccountSettings {
                timeline_events: TimelineEvents {
                    call_signalling: false,
                    ..TimelineEvents::default()
                },
                ..AccountSettings::default()
            },
        },
    );
    assert!(matches!(saved, Outcome::Ok(_)), "{saved:?}");
    (server, dir, core, reads)
}

/// One timeline page of `ROOM`, older than `cursor`.
fn room_page(core: &Core, cursor: Option<String>) -> TimelinePage {
    value(call(
        core,
        Call::TimelinePage {
            room_id: ROOM.into(),
            cursor,
        },
    ))
}

/// How many edits a page holds.
fn edit_count(page: &TimelinePage) -> usize {
    page.items
        .iter()
        .filter(|item| matches!(item, TimelineItem::Edit { .. }))
        .count()
}

/// GIVEN a later chunk whose edits each need a slow read of the edited
/// message WHEN call connection details are switched off THEN no read starts
/// after `PAGE_TIME_BUDGET`: the page drops that chunk and ends before it,
/// and the next page loads it whole, so no edit is lost.
#[test]
fn given_slow_edit_reads_in_a_later_chunk_then_the_page_ends_before_it_and_the_next_has_it() {
    use persephone_core::matrix_views::PAGE_TIME_BUDGET;
    let delay = PAGE_TIME_BUDGET * 3 / 5;
    let (_server, _dir, core, reads) = core_with_edits_later(3, delay);
    let _locked = LockOnDrop(&core);
    let page = |cursor| room_page(&core, cursor);
    let edits = edit_count;
    let started = Instant::now();
    let first = page(None);
    let took = started.elapsed();
    // Two reads fit in the budget; the third would start after it.
    assert_eq!(reads.load(Ordering::SeqCst), 2, "took {took:?}");
    assert_eq!(page_ids(&first), ["$said0"]);
    assert_eq!(edits(&first), 0, "the late chunk is left whole");
    assert!(took < delay * 3, "took {took:?}");
    let second = page(first.next_cursor.clone());
    assert_eq!(edits(&second), 3, "the next page has every edit");
    assert_eq!(
        reads.load(Ordering::SeqCst),
        3,
        "the senders read before are remembered"
    );
    assert_eq!(second.next_cursor, None);
}

/// GIVEN a later chunk with more edits of unseen messages than a page may
/// read (`MAX_EDIT_LOOKUPS`) WHEN call connection details are switched off
/// THEN the page ends before that chunk instead of leaving edits out, and
/// the next page loads it first and shows every edit.
#[test]
fn given_more_edit_reads_than_are_left_in_a_later_chunk_then_no_edit_is_lost() {
    use persephone_core::matrix_views::MAX_EDIT_LOOKUPS;
    let edits = MAX_EDIT_LOOKUPS + 2;
    let (_server, _dir, core, reads) = core_with_edits_later(edits, Duration::ZERO);
    let _locked = LockOnDrop(&core);
    let first = room_page(&core, None);
    assert_eq!(page_ids(&first), ["$said0"]);
    assert_eq!(edit_count(&first), 0, "the chunk waits for the next page");
    assert_eq!(reads.load(Ordering::SeqCst), MAX_EDIT_LOOKUPS);
    let second = room_page(&core, first.next_cursor.clone());
    assert_eq!(edit_count(&second), edits, "no edit is left out");
    assert_eq!(
        reads.load(Ordering::SeqCst),
        edits,
        "the senders read before are remembered"
    );
}

/// GIVEN Sliding Sync, which sends other people's member events only in
/// the timeline, and a member list that shows `CONTACT` as invited WHEN
/// `CONTACT` accepts the invitation THEN the member list shows them as
/// joined, not still invited.
#[test]
fn given_sliding_sync_when_an_invited_member_joins_then_the_list_shows_them_joined() {
    invited_member_joins(true);
}

/// GIVEN Sliding Sync and a member list that shows `CONTACT` as invited WHEN
/// `CONTACT` joins but their member event never reaches the timeline, as
/// when the app was closed, and only the homeserver's member counts change
/// THEN the member list shows them as joined, not still invited.
#[test]
fn given_sliding_sync_when_a_join_is_missed_then_the_counts_refresh_the_list() {
    invited_member_joins(false);
}

/// GIVEN Sliding Sync counts that still show `CONTACT` as invited while
/// `/members` lists them as joined WHEN the members and readers are listed
/// again and again THEN the list shows them joined and is not asked for
/// again while the counts stay the same.
///
/// The first round's member events mark the list missing (`session.rs`), and
/// the SDK can run that handler after the room is listed. It asks for the
/// next round only once the last is handled, so the count starts after a
/// second round has been asked for.
#[test]
fn given_counts_that_trail_the_member_list_then_it_is_not_asked_for_again() {
    let server = Homeserver::start(
        (
            200,
            json!({"user_id":USER,"access_token":TOKEN,"device_id":"PERSEPHONE1"}),
        ),
        true,
        true,
    );
    server.settings_endpoints();
    server.counts_trail_members();
    let dir = TempDir::new().unwrap();
    let core = make_core(dir.path(), Fixed::new(Ok(())));
    let _locked = LockOnDrop(&core);
    sign_in_to_room(&core, &server);
    wait_for("a second sliding round", || {
        server.requests_to("/_matrix/client/unstable/org.matrix.simplified_msc3575/sync") >= 2
    });
    let contact = || {
        value::<RoomMembers>(call(
            &core,
            Call::RoomMembers {
                room_id: ROOM.into(),
                filter: String::new(),
            },
        ))
        .members
        .into_iter()
        .find(|member| member.user_id == CONTACT)
        .map(|member| member.membership)
    };
    assert_eq!(contact(), Some(Membership::Join));
    let asked = server.members_requests();
    for _ in 0..3 {
        assert_eq!(contact(), Some(Membership::Join));
        let _ = call(
            &core,
            Call::RoomReaders {
                room_id: ROOM.into(),
            },
        );
    }
    assert_eq!(server.members_requests(), asked);
}

/// `CONTACT` is listed as invited, joins (`in_timeline` as in
/// [`SlidingJoin`]), and is then listed as joined.
fn invited_member_joins(in_timeline: bool) {
    let server = Homeserver::start(
        (
            200,
            json!({"user_id":USER,"access_token":TOKEN,"device_id":"PERSEPHONE1"}),
        ),
        true,
        true,
    );
    server.settings_endpoints();
    let joined = server.invited_contact_joins(in_timeline);
    let dir = TempDir::new().unwrap();
    let core = make_core(dir.path(), Fixed::new(Ok(())));
    let _locked = LockOnDrop(&core);
    sign_in_to_room(&core, &server);
    let contact = || {
        value::<RoomMembers>(call(
            &core,
            Call::RoomMembers {
                room_id: ROOM.into(),
                filter: String::new(),
            },
        ))
        .members
        .into_iter()
        .find(|member| member.user_id == CONTACT)
        .map(|member| member.membership)
    };
    assert_eq!(contact(), Some(Membership::Invite));

    joined.store(true, Ordering::SeqCst);
    wait_for("the contact to show as joined", || {
        contact() == Some(Membership::Join)
    });
}

/// GIVEN Sliding Sync that sent `ROOM` without the power levels, join rule,
/// history setting and topic, as a server does that first sent the room
/// before the list asked for them WHEN its settings and members are read
/// THEN the core asks the homeserver for those events and shows the room's
/// own values, not "could not be reached" or the defaults; a member's level
/// change starts from them. Guest access, which is off without an event, is
/// on as the homeserver answers.
#[test]
fn given_sliding_sync_without_the_later_state_then_the_homeserver_is_asked() {
    let server = Homeserver::start(
        (
            200,
            json!({"user_id":USER,"access_token":TOKEN,"device_id":"PERSEPHONE1"}),
        ),
        true,
        true,
    );
    server.withhold_later_state();
    server.settings_endpoints();
    let dir = TempDir::new().unwrap();
    let core = make_core(dir.path(), Fixed::new(Ok(())));
    let _locked = LockOnDrop(&core);
    sign_in_to_room(&core, &server);
    server.state_answers(
        "m.room.guest_access",
        200,
        json!({"guest_access": "can_join"}),
    );

    let settings: RoomSettings = value(call(
        &core,
        Call::RoomSettings {
            room_id: ROOM.into(),
        },
    ));
    assert_eq!(settings.join_rule, JoinRule::Public);
    assert_eq!(settings.history_visibility, HistoryVisibility::Joined);
    assert_eq!(settings.topic.as_deref(), Some("Synthetic topic"));
    assert!(settings.guest_access);
    assert_eq!(settings.own_level.map(PowerLevel::get), Some(100));
    assert!(settings.may.power_levels);
    assert!(server.state_requests("m.room.power_levels") > 0);
    assert!(server.state_requests("m.room.guest_access") > 0);

    let members: RoomMembers = value(call(
        &core,
        Call::RoomMembers {
            room_id: ROOM.into(),
            filter: String::new(),
        },
    ));
    let own = members.members.iter().find(|member| member.own).unwrap();
    assert_eq!(own.level.map(PowerLevel::get), Some(100));
    let invited = members
        .members
        .iter()
        .find(|member| member.user_id == CONTACT)
        .unwrap();
    assert!(invited.can_change_level);

    server.state_events_accepted();
    assert_eq!(
        call(
            &core,
            Call::ChangeRoom {
                room_id: ROOM.into(),
                change: RoomChange::MemberLevel {
                    user_id: CONTACT.into(),
                    level: PowerLevel::new(50).unwrap(),
                },
            },
        ),
        Outcome::Ok(Value::Null)
    );
    let sent = server.sent_power_levels();
    assert_eq!(sent["users"][USER], 100, "the existing entries are kept");
    assert_eq!(sent["users"][CONTACT], 50);
    assert_eq!(sent["events"]["m.room.power_levels"], 100);
    assert_eq!(sent["events"]["m.room.name"], 50);
}

/// GIVEN Sliding Sync without `ROOM`'s power levels WHEN the homeserver
/// refuses them (`M_FORBIDDEN`) or answers content that is not power levels
/// THEN the settings and members are `rejected` or `unavailable`, never
/// the defaults a room without power levels has.
#[test]
fn given_unsynced_levels_that_cannot_be_read_then_settings_fail_closed() {
    let server = Homeserver::start(
        (
            200,
            json!({"user_id":USER,"access_token":TOKEN,"device_id":"PERSEPHONE1"}),
        ),
        true,
        true,
    );
    server.withhold_later_state();
    server.settings_endpoints();
    let dir = TempDir::new().unwrap();
    let core = make_core(dir.path(), Fixed::new(Ok(())));
    let _locked = LockOnDrop(&core);
    sign_in_to_room(&core, &server);
    let settings = || {
        call(
            &core,
            Call::RoomSettings {
                room_id: ROOM.into(),
            },
        )
    };
    let members = || {
        call(
            &core,
            Call::RoomMembers {
                room_id: ROOM.into(),
                filter: String::new(),
            },
        )
    };

    server.state_answers(
        "m.room.power_levels",
        403,
        json!({"errcode": "M_FORBIDDEN", "error": "not allowed"}),
    );
    assert_eq!(settings(), Outcome::Error(ErrorCode::Rejected));
    assert_eq!(members(), Outcome::Error(ErrorCode::Rejected));

    server.state_answers("m.room.power_levels", 200, json!({"users": "not a map"}));
    assert_eq!(settings(), Outcome::Error(ErrorCode::Unavailable));
    assert_eq!(members(), Outcome::Error(ErrorCode::Unavailable));
}

#[test]
fn given_classic_sync_then_room_settings_come_from_the_room_state() {
    settings_come_from_the_room_state(false);
}

/// GIVEN an account without a display name, which a Matrix v1.19
/// homeserver answers with 404 `M_NOT_FOUND` WHEN the name is read THEN
/// there is none, not a refusal. Setting one sends it, a blank one deletes
/// the field, and a refusal is `rejected`. A 404 that is not `M_NOT_FOUND`,
/// from a server without the endpoint, is a refusal: the name is not known.
#[test]
fn given_no_display_name_then_none_is_read_and_one_can_be_set() {
    let server = Homeserver::signed_in();
    let dir = TempDir::new().unwrap();
    let core = core_with_room(&server, dir.path());
    let _locked = LockOnDrop(&core);

    server.display_name_answers(
        "GET",
        404,
        json!({"errcode": "M_NOT_FOUND", "error": "Profile field not found"}),
    );
    let read: DisplayName = value(call(&core, Call::DisplayName {}));
    assert_eq!(read.display_name, None);

    server.display_name_answers("PUT", 200, json!({}));
    let set: DisplayName = value(call(
        &core,
        Call::SetDisplayName {
            name: "  Alice  ".into(),
        },
    ));
    assert_eq!(set.display_name.as_deref(), Some("Alice"));
    assert_eq!(
        server.display_name_requests("PUT"),
        [json!({"displayname": "Alice"})]
    );

    server.display_name_answers("GET", 200, json!({"displayname": "Alice"}));
    let read: DisplayName = value(call(&core, Call::DisplayName {}));
    assert_eq!(read.display_name.as_deref(), Some("Alice"));

    // Matrix v1.16 and later remove a profile field with DELETE.
    server.display_name_answers("DELETE", 200, json!({}));
    let removed: DisplayName = value(call(&core, Call::SetDisplayName { name: " ".into() }));
    assert_eq!(removed.display_name, None);
    assert_eq!(server.display_name_requests("DELETE").len(), 1);

    server.display_name_answers(
        "PUT",
        403,
        json!({"errcode": "M_FORBIDDEN", "error": "Display names are managed elsewhere"}),
    );
    assert_eq!(
        call(&core, Call::SetDisplayName { name: "Bob".into() }),
        Outcome::Error(ErrorCode::Rejected)
    );

    server.display_name_answers(
        "GET",
        404,
        json!({"errcode": "M_UNRECOGNIZED", "error": "Unrecognized request"}),
    );
    assert_eq!(
        call(&core, Call::DisplayName {}),
        Outcome::Error(ErrorCode::Rejected)
    );
}

/// Discovery that fails is an error, not an absence. The SDK discovers the
/// server's versions before logging in (and caches them for sync), so a
/// failure stops sign-in: no login, and neither sync mode is tried.
#[test]
fn given_capability_discovery_fails_then_sign_in_fails_without_any_sync() {
    let server = Homeserver::start(
        (
            200,
            json!({"user_id":USER,"access_token":TOKEN,"device_id":"PERSEPHONE1"}),
        ),
        true,
        false,
    );
    let dir = TempDir::new().unwrap();
    let core = make_core(dir.path(), Fixed::new(Ok(())));
    sign_in(&core, &server.uri());
    wait_for("sign-in failure", || {
        core.session().account_status().state == AccountState::SignInFailed
    });
    assert!(server.requests_to("/_matrix/client/versions") > 0);
    assert_eq!(server.requests_to("/_matrix/client/v3/login"), 0);
    assert_eq!(
        server.requests_to("/_matrix/client/v3/sync"),
        0,
        "no classic fallback"
    );
    assert_eq!(
        server.requests_to("/_matrix/client/unstable/org.matrix.simplified_msc3575/sync"),
        0
    );
    // A client was built, so the lock is conservative.
    let state: StoreState = value(call(&core, Call::LockSession {}));
    assert_eq!(state, StoreState::RestartRequired);
}

/// Holds the prompt open until released, like a user still typing.
struct Held {
    released: std::sync::Mutex<bool>,
    wake: std::sync::Condvar,
    asked: AtomicUsize,
}

impl CredentialSource for Held {
    fn ask(&self, _host: &str) -> Result<Credentials, PromptError> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        let mut released = self.released.lock().unwrap();
        while !*released {
            released = self.wake.wait(released).unwrap();
        }
        Ok(Credentials {
            username: Zeroizing::new("alice".into()),
            password: Zeroizing::new(PASSWORD.into()),
        })
    }
}

/// A lock while the prompt is open abandons that sign-in: the status returns
/// to signed out, no login is sent, and after unlocking a new sign-in prompts
/// again instead of reporting the old attempt as still running.
#[test]
fn given_a_lock_while_the_prompt_is_open_then_the_attempt_is_abandoned_cleanly() {
    let server = Homeserver::signed_in();
    let dir = TempDir::new().unwrap();
    let held = Arc::new(Held {
        released: std::sync::Mutex::new(false),
        wake: std::sync::Condvar::new(),
        asked: AtomicUsize::new(0),
    });
    let core = make_core(dir.path(), held.clone());
    assert_eq!(sign_in(&core, &server.uri()).state, AccountState::SigningIn);
    wait_for("the prompt", || held.asked.load(Ordering::SeqCst) == 1);

    let state: StoreState = value(call(&core, Call::LockSession {}));
    assert_eq!(state, StoreState::Locked, "no client ran yet");
    *held.released.lock().unwrap() = true;
    held.wake.notify_all();
    wait_for("the attempt to end", || {
        core.session().account_status().state == AccountState::SignedOut
    });
    assert_eq!(server.requests_to("/_matrix/client/v3/login"), 0);

    let state: StoreState = value(call(&core, Call::UnlockSession {}));
    assert_eq!(state, StoreState::Unlocking);
    wait_for("the unlock", || {
        core.session().state() == StoreState::Protected
    });
    assert_eq!(sign_in(&core, &server.uri()).state, AccountState::SigningIn);
    wait_for("a new prompt", || held.asked.load(Ordering::SeqCst) == 2);
    wait_for("sign-in", || {
        core.session().account_status().state == AccountState::SignedIn
    });
    let state: StoreState = value(call(&core, Call::LockSession {}));
    assert_eq!(state, StoreState::RestartRequired);
}

/// A lock and unlock while the prompt is open still abandon that attempt:
/// credentials typed into a prompt opened before the lock are never used.
#[test]
fn given_a_lock_and_unlock_while_the_prompt_is_open_then_the_old_attempt_never_signs_in() {
    let server = Homeserver::signed_in();
    let dir = TempDir::new().unwrap();
    let held = Arc::new(Held {
        released: std::sync::Mutex::new(false),
        wake: std::sync::Condvar::new(),
        asked: AtomicUsize::new(0),
    });
    let core = make_core(dir.path(), held.clone());
    assert_eq!(sign_in(&core, &server.uri()).state, AccountState::SigningIn);
    wait_for("the prompt", || held.asked.load(Ordering::SeqCst) == 1);

    let state: StoreState = value(call(&core, Call::LockSession {}));
    assert_eq!(state, StoreState::Locked);
    let state: StoreState = value(call(&core, Call::UnlockSession {}));
    assert_eq!(state, StoreState::Unlocking);
    wait_for("the unlock", || {
        core.session().state() == StoreState::Protected
    });
    *held.released.lock().unwrap() = true;
    held.wake.notify_all();
    wait_for("the attempt to end", || {
        core.session().account_status().state == AccountState::SignedOut
    });
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(
        server.requests_to("/_matrix/client/v3/login"),
        0,
        "old attempt never logs in"
    );
    assert_eq!(
        core.session().account_status().state,
        AccountState::SignedOut
    );
    let state: StoreState = value(call(&core, Call::LockSession {}));
    assert_eq!(state, StoreState::Locked, "no client ever ran");
}

fn signed_in_core(server: &Homeserver, dir: &Path) -> Core {
    let core = make_core(dir, Fixed::new(Ok(())));
    sign_in(&core, &server.uri());
    wait_for("sign-in", || {
        core.session().account_status().state == AccountState::SignedIn
    });
    core
}

/// Sign-out revokes the session and deletes the key at once; the store files
/// stay, unreadable, until the next start wipes them before anything opens,
/// and that start is a fresh, signed-out profile with nothing of the old
/// account left.
#[test]
fn given_sign_out_then_the_session_is_revoked_and_the_profile_is_wiped() {
    let server = Homeserver::signed_in();
    let dir = TempDir::new().unwrap();
    {
        let core = signed_in_core(&server, dir.path());
        let state: StoreState = value(call(&core, Call::SignOut { discard_keys: true }));
        assert_eq!(state, StoreState::RestartRequired);
        assert_eq!(server.requests_to("/_matrix/client/v3/logout"), 1);
        let status = core.session().account_status();
        assert_eq!(
            (status.state, status.error),
            (AccountState::SignedOut, None)
        );
        assert!(!dir.path().join("store-key.v1").exists(), "key deleted");
        assert!(
            dir.path().join("signed-out").exists() && dir.path().join("store").exists(),
            "store files are left for the next start"
        );
        assert_eq!(
            call(&core, Call::RoomList {}),
            Outcome::Error(ErrorCode::Locked)
        );
        let state: StoreState = value(call(&core, Call::UnlockSession {}));
        assert_eq!(state, StoreState::RestartRequired);
    }
    assert!(files_contain(dir.path(), TOKEN.as_bytes()).is_empty());
    // Stands in for any old store file; the next start must remove it.
    fs::write(dir.path().join("store").join("left-behind"), b"x").unwrap();

    let never = Fixed::new(Err(PromptError::Failed));
    let core = make_core(dir.path(), never.clone());
    assert_eq!(
        core.session().state(),
        StoreState::Protected,
        "fresh profile"
    );
    assert_eq!(
        core.session().account_status().state,
        AccountState::SignedOut
    );
    assert!(!dir.path().join("signed-out").exists(), "wipe finished");
    assert!(
        !dir.path().join("store").join("left-behind").exists(),
        "the old store directory was wiped"
    );
    assert_eq!(never.asked.load(Ordering::SeqCst), 0);
    let state: StoreState = value(call(&core, Call::LockSession {}));
    assert_eq!(
        state,
        StoreState::Locked,
        "no account restored, no client ran"
    );
}

/// GIVEN a signed-in device with no key backup WHEN signing out without
/// choosing to lose its room keys THEN the call is refused with
/// `keys_not_backed_up` and nothing changes: no logout request, no sign-out
/// marker, the key is kept and the account stays signed in and usable. The
/// same sign-out with the choice made then completes.
#[test]
fn given_keys_not_in_a_backup_then_sign_out_is_refused_until_the_user_accepts_the_loss() {
    let server = Homeserver::signed_in();
    let dir = TempDir::new().unwrap();
    let core = signed_in_core(&server, dir.path());
    assert_eq!(
        call(
            &core,
            Call::SignOut {
                discard_keys: false
            }
        ),
        Outcome::Error(ErrorCode::KeysNotBackedUp)
    );
    assert_eq!(server.requests_to("/_matrix/client/v3/logout"), 0);
    assert!(
        !dir.path().join("signed-out").exists(),
        "no sign-out recorded"
    );
    assert!(dir.path().join("store-key.v1").exists(), "key kept");
    assert_eq!(
        core.session().account_status().state,
        AccountState::SignedIn
    );
    assert!(matches!(call(&core, Call::RoomList {}), Outcome::Ok(_)));

    let state: StoreState = value(call(&core, Call::SignOut { discard_keys: true }));
    assert_eq!(state, StoreState::RestartRequired);
    assert_eq!(server.requests_to("/_matrix/client/v3/logout"), 1);
    assert!(!dir.path().join("store-key.v1").exists());
}

/// GIVEN other work still running (a held lease) WHEN signing out without
/// discarding keys THEN new work is held back while the sign-out waits for
/// the running work, so no sync round or send can add a key after the backup
/// check, while a running call's operations still pass; once that work ends,
/// the check runs, refuses, and new work is admitted again with the account
/// still signed in.
#[test]
fn given_running_work_then_the_backup_check_waits_for_it_and_holds_new_work_back() {
    let server = Homeserver::signed_in();
    let dir = TempDir::new().unwrap();
    let core = signed_in_core(&server, dir.path());
    let running = core.session().admit().unwrap();
    std::thread::scope(|scope| {
        let signing_out = scope.spawn(|| {
            core.session()
                .sign_out(Duration::from_secs(10), false, || {})
        });
        // A lease taken before the hold starts is let go at once.
        wait_for("the hold on new work", || {
            matches!(core.session().admit(), Err(AdmissionError::Saturated))
        });
        assert!(!signing_out.is_finished(), "waits for the running work");
        // A running call's operation still passes: a refused sign-out must
        // not end the call.
        let (lease, client) = (core.session().admission())().expect("a call is admitted");
        {
            let _runtime = lease.stores().runtime().enter();
            drop(client);
        }
        drop(lease);
        drop(running);
        assert_eq!(
            signing_out.join().unwrap(),
            Err(SignOutRefused::KeysNotBackedUp)
        );
    });
    assert!(core.session().admit().is_ok(), "new work admitted again");
    assert_eq!(server.requests_to("/_matrix/client/v3/logout"), 0);
    assert!(dir.path().join("store-key.v1").exists(), "key kept");
    assert_eq!(
        core.session().account_status().state,
        AccountState::SignedIn
    );
}

/// GIVEN work that does not end before the timeout WHEN signing out without
/// discarding keys THEN the sign-out reports that it did not start
/// (`Saturated`), changes nothing, and admits new work again.
#[test]
fn given_running_work_that_does_not_end_then_sign_out_does_not_start() {
    let server = Homeserver::signed_in();
    let dir = TempDir::new().unwrap();
    let core = signed_in_core(&server, dir.path());
    let running = core.session().admit().unwrap();
    assert_eq!(
        core.session()
            .sign_out(Duration::from_millis(300), false, || {}),
        Err(SignOutRefused::Saturated)
    );
    assert!(core.session().admit().is_ok(), "new work admitted again");
    drop(running);
    assert_eq!(server.requests_to("/_matrix/client/v3/logout"), 0);
    assert!(dir.path().join("store-key.v1").exists(), "key kept");
}

/// When the server cannot revoke, sign-out still completes locally and says
/// the server session may remain.
#[test]
fn given_the_server_cannot_revoke_then_sign_out_still_wipes_and_warns() {
    let server = Homeserver::signed_in();
    let dir = TempDir::new().unwrap();
    let core = signed_in_core(&server, dir.path());
    server.fail_logout();
    let state: StoreState = value(call(&core, Call::SignOut { discard_keys: true }));
    assert_eq!(state, StoreState::RestartRequired);
    assert_eq!(
        core.session().account_status().error,
        Some(SignInError::SessionNotRevoked)
    );
    assert!(
        !dir.path().join("store-key.v1").exists(),
        "key deleted anyway"
    );
}

/// A UI connection that sends nothing until its sender drops, then closes.
struct QuietUi(std::sync::mpsc::Receiver<()>);

impl std::io::Read for QuietUi {
    fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
        let _ = self.0.recv();
        Ok(0)
    }
}

/// Locks the session when dropped, also when the test fails first. Locking
/// stops the sync loop, which would otherwise go on polling the mock server
/// after wiremock hands it to another test.
struct LockOnDrop<'a>(&'a Core);

impl Drop for LockOnDrop<'_> {
    fn drop(&mut self) {
        self.0.session().lock(LOCK_TIMEOUT, || {});
    }
}

/// GIVEN a signed-in account and a connected UI WHEN the homeserver ends the
/// session (it refuses the token without soft logout, and again when asked
/// once more) THEN the core deletes the key at once, without waiting for the
/// next idle check and without asking the homeserver to log out, and ends
/// `restart_required` saying why; and the next start wipes the profile and
/// opens a new, empty one with no warning.
#[test]
fn given_the_homeserver_ends_the_session_then_the_profile_is_deleted_and_the_next_start_is_fresh() {
    let server = Homeserver::signed_in();
    let dir = TempDir::new().unwrap();
    {
        let core = signed_in_core(&server, dir.path());
        let _locked = LockOnDrop(&core);
        wait_for("the first sync", || {
            server.requests_to("/_matrix/client/v3/sync") > 0
        });
        std::thread::scope(|scope| {
            // Inside the scope, so a failing assertion drops the sender and
            // the UI closes before the scope waits for it.
            let (close, quiet) = std::sync::mpsc::channel::<()>();
            let serving = scope.spawn(|| serve(&core, QuietUi(quiet), std::io::sink()));
            let refused = Instant::now();
            server.refuse_token(false, true);
            wait_for("the session to end", || {
                core.session().account_status().error == Some(SignInError::SessionEnded)
            });
            assert!(refused.elapsed() < IDLE_CHECK / 2, "woken, not polled");
            drop(close);
            assert_eq!(serving.join().unwrap(), ServeEnd::UiClosed);
        });
        let status = core.session().account_status();
        assert_eq!(
            (status.state, status.user_id, status.error),
            (
                AccountState::SignedOut,
                None,
                Some(SignInError::SessionEnded)
            )
        );
        assert_eq!(core.session().state(), StoreState::RestartRequired);
        assert!(!core.session().has_ended(), "finished once");
        assert!(!dir.path().join("store-key.v1").exists(), "key deleted");
        assert!(dir.path().join("signed-out").exists());
        assert_eq!(
            server.requests_to("/_matrix/client/v3/logout"),
            0,
            "nothing is left on the homeserver to revoke"
        );
        assert!(
            server.requests_to("/_matrix/client/v3/account/whoami") >= 2,
            "confirmed in two rounds"
        );
        assert_eq!(
            call(&core, Call::RoomList {}),
            Outcome::Error(ErrorCode::Locked)
        );
    }

    let never = Fixed::new(Err(PromptError::Failed));
    let core = make_core(dir.path(), never.clone());
    assert_eq!(
        core.session().state(),
        StoreState::Protected,
        "fresh profile"
    );
    let status = core.session().account_status();
    assert_eq!(
        (status.state, status.error),
        (AccountState::SignedOut, None),
        "the homeserver ended the session: nothing may stay active there"
    );
    assert!(!dir.path().join("signed-out").exists(), "wipe finished");
    assert_eq!(never.asked.load(Ordering::SeqCst), 0);
    let state: StoreState = value(call(&core, Call::LockSession {}));
    assert_eq!(state, StoreState::Locked, "no account restored");
}

/// GIVEN a signed-in account WHEN the homeserver asks for a soft logout (the
/// account and device still exist) THEN nothing is deleted: sync fails and
/// says so.
#[test]
fn given_a_soft_logout_then_the_profile_is_kept() {
    let server = Homeserver::signed_in();
    let dir = TempDir::new().unwrap();
    let core = signed_in_core(&server, dir.path());
    let _locked = LockOnDrop(&core);
    server.refuse_token(true, true);
    wait_for("a refused round", || {
        core.session().account_status().error == Some(SignInError::SyncFailed)
    });
    let rounds = server.requests_to("/_matrix/client/v3/sync");
    wait_for("another refused round", || {
        server.requests_to("/_matrix/client/v3/sync") > rounds
    });
    assert!(!core.session().has_ended());
    assert!(!core.finish_ended_session());
    assert!(dir.path().join("store-key.v1").exists());
    assert_eq!(core.session().state(), StoreState::Protected);
    assert_eq!(
        core.session().account_status().state,
        AccountState::SignedIn
    );
}

/// GIVEN a sync round refused as if the session ended WHEN a second request
/// is still accepted THEN nothing is deleted: one stray answer is not enough.
#[test]
fn given_a_refusal_that_a_second_request_does_not_confirm_then_the_profile_is_kept() {
    let server = Homeserver::signed_in();
    let dir = TempDir::new().unwrap();
    let core = signed_in_core(&server, dir.path());
    let _locked = LockOnDrop(&core);
    server.refuse_token(false, false);
    wait_for("the second request", || {
        server.requests_to("/_matrix/client/v3/account/whoami") > 0
    });
    let rounds = server.requests_to("/_matrix/client/v3/sync");
    wait_for("another refused round", || {
        server.requests_to("/_matrix/client/v3/sync") > rounds
    });
    assert!(!core.session().has_ended());
    assert!(!core.finish_ended_session());
    assert!(dir.path().join("store-key.v1").exists());
    assert_eq!(core.session().state(), StoreState::Protected);
    assert_eq!(
        core.session().account_status().error,
        Some(SignInError::SyncFailed)
    );
}

/// GIVEN two sync rounds in which the homeserver ends the session, each
/// confirmed by `whoami`, WHEN a good round comes between them THEN nothing
/// is deleted: the end must hold for two rounds in a row.
#[test]
fn given_a_good_round_between_two_that_end_the_session_then_the_profile_is_kept() {
    let server = Homeserver::signed_in();
    let dir = TempDir::new().unwrap();
    let core = signed_in_core(&server, dir.path());
    let _locked = LockOnDrop(&core);
    let synced = || {
        let status = core.session().account_status();
        status.state == AccountState::SignedIn && status.error.is_none()
    };
    // Each status below is set only after its round, `whoami` included, has
    // been handled.
    let refused = || core.session().account_status().error == Some(SignInError::SyncFailed);
    wait_for("the first sync", || {
        server.requests_to("/_matrix/client/v3/sync") > 0
    });
    let first = server.refuse_token_once();
    wait_for("the first refused round", refused);
    wait_for("a good round", synced);
    let second = server.refuse_token_once();
    // A good round that kept the count would end the session here instead.
    wait_for("the second refused round", || {
        refused() || core.session().has_ended()
    });
    // One `whoami` refusal and one sync refusal each, so `whoami` confirmed
    // both rounds.
    for (round, counts) in [("first", first), ("second", second)] {
        let refused = counts.map(|count| count.load(Ordering::SeqCst));
        assert_eq!(refused, [1, 1], "the {round} round's refusals");
    }
    assert!(!core.session().has_ended());
    assert!(!core.finish_ended_session());
    assert!(dir.path().join("store-key.v1").exists());
}

/// GIVEN a password session that holds a refresh token WHEN the homeserver
/// refuses the access token and then the refresh token THEN the session has
/// ended, as for a session without one.
#[test]
fn given_a_refused_refresh_token_then_the_session_ends() {
    let server = Homeserver::start(
        (
            200,
            json!({"user_id":USER,"access_token":TOKEN,"refresh_token":"synthetic_refresh_token","device_id":"PERSEPHONE1"}),
        ),
        false,
        true,
    );
    let dir = TempDir::new().unwrap();
    let core = signed_in_core(&server, dir.path());
    let _locked = LockOnDrop(&core);
    server.refuse_refresh();
    server.refuse_token(false, true);
    wait_for("the session to end", || core.session().has_ended());
    assert!(server.requests_to("/_matrix/client/v3/refresh") > 0);
}

#[test]
fn given_no_account_then_sign_out_changes_nothing() {
    let dir = TempDir::new().unwrap();
    let core = make_core(dir.path(), Fixed::new(Ok(())));
    let state: StoreState = value(call(
        &core,
        Call::SignOut {
            discard_keys: false,
        },
    ));
    assert_eq!(state, StoreState::Protected);
    assert!(dir.path().join("store-key.v1").exists());
}

/// GIVEN every lease in use WHEN signing out THEN the sign-out waits for one;
/// if none frees in time nothing is signed out and the call says so, and once
/// a lease frees the sign-out completes. (The first call waits not at all:
/// the sync loop frees and retakes its own lease between rounds.)
#[test]
fn given_a_saturated_session_then_sign_out_waits_or_reports_that_it_did_not_start() {
    let server = Homeserver::signed_in();
    let dir = TempDir::new().unwrap();
    let core = signed_in_core(&server, dir.path());
    let mut leases = Vec::new();
    while let Ok(lease) = core.session().admit() {
        leases.push(lease);
    }
    assert_eq!(
        core.session().sign_out(Duration::ZERO, true, || {}),
        Err(SignOutRefused::Saturated)
    );
    assert_eq!(server.requests_to("/_matrix/client/v3/logout"), 0);
    assert!(dir.path().join("store-key.v1").exists(), "nothing deleted");
    assert_eq!(
        core.session().account_status().state,
        AccountState::SignedIn
    );

    std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(Duration::from_millis(200));
            leases.clear();
        });
        assert_eq!(
            core.session()
                .sign_out(Duration::from_secs(10), true, || {}),
            Ok(StoreState::RestartRequired)
        );
    });
    assert_eq!(server.requests_to("/_matrix/client/v3/logout"), 1);
    assert!(!dir.path().join("store-key.v1").exists());
}

/// GIVEN a signed-in profile whose sign-out stopped after recording its
/// intent (as if the process ended during the logout request) WHEN
/// Persephone starts again THEN the account is not restored: the profile is
/// wiped, nothing asks for credentials, and the page is told the homeserver
/// may still hold the session.
#[test]
fn given_a_sign_out_interrupted_during_logout_then_the_next_start_wipes_and_warns() {
    let server = Homeserver::signed_in();
    let dir = TempDir::new().unwrap();
    {
        let core = signed_in_core(&server, dir.path());
        persephone_core::store::begin_sign_out(dir.path()).unwrap();
        let state: StoreState = value(call(&core, Call::LockSession {}));
        assert_eq!(state, StoreState::RestartRequired);
    }
    let never = Fixed::new(Err(PromptError::Failed));
    let core = make_core(dir.path(), never.clone());
    assert_eq!(
        core.session().state(),
        StoreState::Protected,
        "fresh profile"
    );
    let status = core.session().account_status();
    assert_eq!(
        (status.state, status.error),
        (
            AccountState::SignedOut,
            Some(SignInError::SessionNotRevoked)
        )
    );
    assert_eq!(never.asked.load(Ordering::SeqCst), 0);
    assert_eq!(server.requests_to("/_matrix/client/v3/logout"), 0);
    let state: StoreState = value(call(&core, Call::LockSession {}));
    assert_eq!(
        state,
        StoreState::Locked,
        "no account restored, no client ran"
    );
}

/// GIVEN a homeserver that is slow to answer logout WHEN signing out THEN,
/// while the request is still in flight, the sign-out intent is on disk (with
/// the key not yet deleted), so ending the process then cannot restore the
/// account; and the lock has already started: the page was told to clear
/// once, and new work is refused (docs/architecture/sdk-lifecycle.md).
#[test]
fn given_a_slow_logout_then_the_sign_out_intent_is_recorded_before_the_request_ends() {
    let server = Homeserver::signed_in();
    let dir = TempDir::new().unwrap();
    let core = signed_in_core(&server, dir.path());
    server.slow_logout(Duration::from_secs(2));
    let announced = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        let signing_out = scope.spawn(|| {
            core.session().sign_out(Duration::from_secs(10), true, || {
                announced.fetch_add(1, Ordering::SeqCst);
            })
        });
        wait_for("the logout request", || {
            server.requests_to("/_matrix/client/v3/logout") == 1
        });
        assert!(
            dir.path().join("signed-out").exists(),
            "intent recorded before the answer"
        );
        assert!(
            dir.path().join("store-key.v1").exists(),
            "key deleted only after the answer"
        );
        assert_eq!(announced.load(Ordering::SeqCst), 1, "page cleared first");
        assert_eq!(core.session().state(), StoreState::Locking);
        assert_eq!(
            call(&core, Call::RoomList {}),
            Outcome::Error(ErrorCode::Locked),
            "nothing new admitted during the request"
        );
        assert_eq!(signing_out.join().unwrap(), Ok(StoreState::RestartRequired));
    });
    assert_eq!(announced.load(Ordering::SeqCst), 1, "announced once");
    assert!(!dir.path().join("store-key.v1").exists());
}

/// GIVEN a signed-in core whose UI connection ended (a failed window) WHEN
/// the core is reopened and a new UI connects THEN the new page sees the same
/// signed-in account and its rooms, with no second sign-in and no prompt.
#[test]
fn given_a_replaced_ui_then_the_signed_in_session_carries_on_for_the_new_page() {
    use persephone_contracts::AppStatus;
    use persephone_core::ServeEnd;
    use persephone_core_protocol::{CoreMessage, Reply, receive, send};
    use persephone_media_protocol::ResourceBudgets;
    use std::io::Cursor;

    let server = Homeserver::signed_in();
    let dir = TempDir::new().unwrap();
    let source = Fixed::new(Ok(()));
    let core = make_core(dir.path(), source.clone());
    sign_in(&core, &server.uri());
    wait_for("sign-in", || {
        core.session().account_status().state == AccountState::SignedIn
    });
    wait_for("the first sync", || {
        value::<RoomList>(call(&core, Call::RoomList {}))
            .rooms
            .first()
            .is_some_and(|room| room.display_name.is_some())
    });
    // One UI connection: its requests, then its replies once it closes.
    let connect = |calls: Vec<Call>| -> Vec<Reply> {
        let mut wire = Vec::new();
        for (n, call) in calls.into_iter().enumerate() {
            send(
                &mut wire,
                &Request {
                    id: n as u32 + 1,
                    call,
                },
            )
            .unwrap();
        }
        let mut output = Vec::new();
        assert_eq!(
            persephone_core::serve(&core, Cursor::new(wire), &mut output),
            ServeEnd::UiClosed
        );
        let budgets = ResourceBudgets::default();
        let mut reader = Cursor::new(output);
        std::iter::from_fn(|| receive::<_, CoreMessage>(&mut reader, &budgets).ok())
            .filter_map(|message| match message {
                CoreMessage::Reply(reply) => Some(reply),
                CoreMessage::Event(_) => None,
            })
            .collect()
    };

    assert!(
        !connect(vec![Call::AppStatus {}]).is_empty(),
        "the first UI"
    );
    core.reopen();
    let mut replies = connect(vec![Call::AppStatus {}, Call::RoomList {}]).into_iter();
    let status: AppStatus = value(replies.next().expect("status reply").outcome);
    assert_eq!(status.store, StoreState::Protected);
    assert_eq!(status.account.state, AccountState::SignedIn);
    assert_eq!(status.account.user_id.as_deref(), Some(USER));
    let rooms: RoomList = value(replies.next().expect("room list reply").outcome);
    assert_eq!(rooms.rooms[0].room_id, ROOM, "the account's rooms");
    assert_eq!(
        server.requests_to("/_matrix/client/v3/login"),
        1,
        "no second sign-in"
    );
    assert_eq!(source.asked.load(Ordering::SeqCst), 1, "no second prompt");
    // Stop the sync loop: wiremock reuses this server's address for later
    // tests, which must not see this client's requests.
    let state: StoreState = value(call(&core, Call::LockSession {}));
    assert_eq!(state, StoreState::RestartRequired);
}

fn security(core: &Core) -> SecurityStatus {
    value(call(core, Call::SecurityStatus {}))
}

/// GIVEN a signed-in account the homeserver says has no identity WHEN the
/// page asks to set up encryption THEN the core asks for the password once in
/// its own prompt, answers the homeserver's authentication round with it,
/// sets up recovery and shows the recovery key only through the prompt
/// source: never in a reply.
#[test]
fn given_no_identity_when_setting_up_encryption_then_the_password_is_asked_once_and_the_key_stays_in_the_core()
 {
    let server = Homeserver::signed_in();
    server.encryption_endpoints();
    let dir = TempDir::new().unwrap();
    let source = Fixed::new(Ok(()));
    let core = make_core(dir.path(), source.clone());
    sign_in(&core, &server.uri());
    wait_for("the account to have no identity", || {
        security(&core).identity == IdentityState::None
    });

    let reply: SecurityStatus = value(call(&core, Call::SetUpEncryption {}));
    assert_ne!(
        reply.operation,
        SecurityOperation::Idle,
        "started at once: {reply:?}"
    );
    wait_for("set-up to finish", || {
        let status = security(&core);
        status.operation == SecurityOperation::Idle && status.identity != IdentityState::None
    });
    let status = security(&core);
    assert_eq!(status.error, None, "{status:?}");
    assert_ne!(status.identity, IdentityState::None);
    assert_eq!(source.secrets_asked.load(Ordering::SeqCst), 1, "asked once");

    let uploads = server.bodies_to("/_matrix/client/v3/keys/device_signing/upload");
    assert!(
        uploads.len() >= 2,
        "an authentication round: {}",
        uploads.len()
    );
    assert!(
        uploads[0].get("auth").is_none(),
        "first upload asks how to authenticate"
    );
    assert_eq!(uploads.last().unwrap()["auth"]["session"], "uia-session-1");

    // The key window has its own thread, which may still be starting.
    wait_for("the recovery key to be shown", || {
        source.shown.lock().unwrap().is_some()
    });
    let key = source.shown.lock().unwrap().clone().unwrap();
    assert!(key.len() >= 40, "a recovery key, not an empty string");
    let replies = serde_json::to_string(&(
        call(&core, Call::AppStatus {}),
        call(&core, Call::SecurityStatus {}),
    ))
    .unwrap();
    assert!(
        !replies.contains(&key),
        "the recovery key never crosses to the UI"
    );
    // Set-up is not offered again once an identity exists.
    let again: SecurityStatus = value(call(&core, Call::SetUpEncryption {}));
    assert_eq!(again.operation, SecurityOperation::Idle);
    assert_eq!(source.secrets_asked.load(Ordering::SeqCst), 1);
    let state: StoreState = value(call(&core, Call::LockSession {}));
    assert_eq!(
        state,
        StoreState::RestartRequired,
        "the security thread is joined"
    );
    assert_eq!(
        security(&core),
        SecurityStatus::unknown(),
        "nothing kept after the lock"
    );
    // With the stores closed, no profile file holds the key in plain text.
    assert!(files_contain(dir.path(), key.as_bytes()).is_empty());
}

/// GIVEN a recovery-key window that fails at once WHEN set-up succeeds THEN
/// the status keeps saying the key was not shown: set-up's own result, which
/// is written first, does not replace it.
#[test]
fn given_a_failing_key_window_then_set_up_reports_the_key_was_not_shown() {
    let server = Homeserver::signed_in();
    server.encryption_endpoints();
    let dir = TempDir::new().unwrap();
    let source = Fixed::failing_window();
    let core = make_core(dir.path(), source.clone());
    sign_in(&core, &server.uri());
    wait_for("the account to have no identity", || {
        security(&core).identity == IdentityState::None
    });
    let _: SecurityStatus = value(call(&core, Call::SetUpEncryption {}));
    wait_for("the failure to be reported", || {
        security(&core).error == Some(SecurityError::RecoveryKeyNotShown)
    });
    // Later refreshes keep it.
    std::thread::sleep(Duration::from_secs(3));
    let status = security(&core);
    assert_eq!(status.error, Some(SecurityError::RecoveryKeyNotShown));
    assert_eq!(status.operation, SecurityOperation::Idle);
    assert!(source.shown.lock().unwrap().is_none());
    // Joins the sync and security threads: a core left running keeps polling
    // this mock server's port, which wiremock hands to a later test.
    let state: StoreState = value(call(&core, Call::LockSession {}));
    assert_eq!(state, StoreState::RestartRequired);
}

/// GIVEN set-up that has reached the backup request WHEN the session is
/// locked before set-up ends THEN the lock waits for the step, and the new
/// recovery key, which recovery is already enabled with, is still shown.
#[test]
fn given_a_lock_during_set_up_then_the_new_recovery_key_is_still_shown() {
    let server = Homeserver::signed_in();
    server.runtime.block_on(
        Mock::given(method("POST"))
            .and(path("/_matrix/client/v3/room_keys/version"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({"version": "1"}))
                    .set_delay(Duration::from_secs(2)),
            )
            .with_priority(1)
            .mount(&server.server),
    );
    server.encryption_endpoints();
    let dir = TempDir::new().unwrap();
    let source = Fixed::new(Ok(()));
    let core = make_core(dir.path(), source.clone());
    sign_in(&core, &server.uri());
    wait_for("the account to have no identity", || {
        security(&core).identity == IdentityState::None
    });
    let _: SecurityStatus = value(call(&core, Call::SetUpEncryption {}));
    wait_for("the backup request", || {
        server
            .bodies_to("/_matrix/client/v3/room_keys/version")
            .iter()
            .any(Value::is_object)
    });
    let state: StoreState = value(call(&core, Call::LockSession {}));
    assert_eq!(state, StoreState::RestartRequired);
    wait_for("the recovery key to be shown", || {
        source.shown.lock().unwrap().is_some()
    });
    assert_eq!(
        security(&core),
        SecurityStatus::unknown(),
        "nothing kept after the lock"
    );
}

/// GIVEN a prompt the user cancels, or a password the homeserver refuses
/// WHEN setting up encryption THEN nothing is uploaded with a password (for
/// a cancel) and the status says why, with the account still unset.
#[test]
fn given_a_cancelled_prompt_or_a_wrong_password_then_set_up_reports_it() {
    for (secret, expected, authenticated) in [
        (Err(PromptError::Cancelled), SecurityError::Cancelled, false),
        (
            Ok("wrong-password".to_owned()),
            SecurityError::InvalidPassword,
            true,
        ),
    ] {
        let server = Homeserver::signed_in();
        server.encryption_endpoints();
        let dir = TempDir::new().unwrap();
        let source = Fixed::with_secret(Ok(()), secret);
        let core = make_core(dir.path(), source.clone());
        sign_in(&core, &server.uri());
        wait_for("no identity", || {
            security(&core).identity == IdentityState::None
        });
        call(&core, Call::SetUpEncryption {});
        wait_for("the failure", || security(&core).error.is_some());
        let status = security(&core);
        assert_eq!(status.error, Some(expected));
        assert_eq!(status.operation, SecurityOperation::Idle);
        assert!(
            source.shown.lock().unwrap().is_none(),
            "no key for a failed set-up"
        );
        let with_auth = server
            .bodies_to("/_matrix/client/v3/keys/device_signing/upload")
            .into_iter()
            .filter(|body| body.get("auth").is_some())
            .count();
        assert_eq!(with_auth > 0, authenticated, "{expected:?}");
        assert_eq!(
            status.identity,
            IdentityState::None,
            "nothing reached the homeserver, so set-up can be retried"
        );
        let state: StoreState = value(call(&core, Call::LockSession {}));
        assert_eq!(state, StoreState::RestartRequired);
    }
}

/// GIVEN a set-up refused for a wrong password WHEN the user tries again with
/// the right one THEN set-up runs again, uploads the identity and shows a key.
#[test]
fn given_a_wrong_password_then_set_up_can_be_retried_and_succeeds() {
    let server = Homeserver::signed_in();
    server.encryption_endpoints();
    let dir = TempDir::new().unwrap();
    let source = Fixed::with_secret(Ok(()), Ok("wrong-password".to_owned()));
    source.secrets.lock().unwrap().push(Ok(PASSWORD.to_owned()));
    let core = make_core(dir.path(), source.clone());
    sign_in(&core, &server.uri());
    wait_for("no identity", || {
        security(&core).identity == IdentityState::None
    });
    call(&core, Call::SetUpEncryption {});
    wait_for("the refusal", || security(&core).error.is_some());
    assert_eq!(security(&core).error, Some(SecurityError::InvalidPassword));
    assert_eq!(security(&core).identity, IdentityState::None);

    let again: SecurityStatus = value(call(&core, Call::SetUpEncryption {}));
    assert_ne!(again.operation, SecurityOperation::Idle, "offered again");
    wait_for("set-up to finish", || {
        let status = security(&core);
        status.operation == SecurityOperation::Idle && status.identity != IdentityState::None
    });
    assert_eq!(security(&core).error, None);
    wait_for("the recovery key", || {
        source.shown.lock().unwrap().is_some()
    });
    assert_eq!(source.secrets_asked.load(Ordering::SeqCst), 2);
    let state: StoreState = value(call(&core, Call::LockSession {}));
    assert_eq!(state, StoreState::RestartRequired);
}

/// GIVEN a homeserver that fails the key backup once WHEN encryption is set
/// up THEN the identity exists but recovery does not, and setting up recovery
/// alone (no password) then succeeds and shows a key.
#[test]
fn given_recovery_fails_after_cross_signing_then_recovery_alone_can_be_set_up() {
    let server = Homeserver::signed_in();
    server.encryption_endpoints();
    server.runtime.block_on(
        Mock::given(method("POST"))
            .and(path("/_matrix/client/v3/room_keys/version"))
            .respond_with(
                ResponseTemplate::new(500)
                    .set_body_json(json!({"errcode": "M_UNKNOWN", "error": "down"})),
            )
            .up_to_n_times(1)
            .with_priority(1)
            .mount(&server.server),
    );
    let dir = TempDir::new().unwrap();
    let source = Fixed::new(Ok(()));
    let core = make_core(dir.path(), source.clone());
    sign_in(&core, &server.uri());
    wait_for("no identity", || {
        security(&core).identity == IdentityState::None
    });
    call(&core, Call::SetUpEncryption {});
    wait_for("the recovery failure", || security(&core).error.is_some());
    wait_for("the identity", || {
        security(&core).identity != IdentityState::None
    });
    let status = security(&core);
    assert_eq!(
        status.recovery,
        persephone_contracts::RecoveryState::Disabled,
        "{status:?}"
    );
    assert!(source.shown.lock().unwrap().is_none(), "no key yet");
    // Set-up as a whole is not offered again over the identity.
    let refused: SecurityStatus = value(call(&core, Call::SetUpEncryption {}));
    assert_eq!(refused.operation, SecurityOperation::Idle);

    let started: SecurityStatus = value(call(&core, Call::SetUpRecovery {}));
    assert_eq!(started.operation, SecurityOperation::Working);
    wait_for("the recovery set-up to end", || {
        security(&core).operation == SecurityOperation::Idle
    });
    // The mock never syncs account data back, so the SDK cannot report
    // recovery as enabled here (the live runs do); the second backup request
    // and the shown key show that recovery was set up.
    assert_eq!(
        server
            .bodies_to("/_matrix/client/v3/room_keys/version")
            .iter()
            .filter(|body| body.is_object())
            .count(),
        2,
        "the failed backup, then the retry"
    );
    wait_for("the recovery key", || {
        source.shown.lock().unwrap().is_some()
    });
    assert_eq!(security(&core).error, None);
    assert_eq!(
        source.secrets_asked.load(Ordering::SeqCst),
        1,
        "no second password"
    );
    let state: StoreState = value(call(&core, Call::LockSession {}));
    assert_eq!(state, StoreState::RestartRequired);
}

/// Signs in at once and holds the secret prompt open until released, like a
/// user still typing the password.
struct HeldSecret {
    released: std::sync::Mutex<bool>,
    wake: std::sync::Condvar,
    asked: AtomicUsize,
}

impl CredentialSource for HeldSecret {
    fn ask(&self, _host: &str) -> Result<Credentials, PromptError> {
        Ok(Credentials {
            username: Zeroizing::new("alice".into()),
            password: Zeroizing::new(PASSWORD.into()),
        })
    }

    fn ask_secret(&self, _prompt: SecretPrompt<'_>) -> Result<Zeroizing<String>, PromptError> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        let mut released = self.released.lock().unwrap();
        while !*released {
            released = self.wake.wait(released).unwrap();
        }
        Ok(Zeroizing::new(PASSWORD.into()))
    }
}

/// GIVEN a password prompt left open WHEN the session locks
/// THEN the answer is dropped: nothing is set up with it.
#[test]
fn given_a_lock_while_the_password_prompt_is_open_then_the_answer_is_dropped() {
    let server = Homeserver::signed_in();
    server.encryption_endpoints();
    let dir = TempDir::new().unwrap();
    let held = Arc::new(HeldSecret {
        released: std::sync::Mutex::new(false),
        wake: std::sync::Condvar::new(),
        asked: AtomicUsize::new(0),
    });
    let core = Core::default()
        .with_credentials(held.clone())
        .with_session(common::open_session(dir.path()));
    sign_in(&core, &server.uri());
    wait_for("sign-in", || {
        core.session().account_status().state == AccountState::SignedIn
    });
    wait_for("no identity", || {
        security(&core).identity == IdentityState::None
    });
    call(&core, Call::SetUpEncryption {});
    wait_for("the prompt", || held.asked.load(Ordering::SeqCst) == 1);
    let state: StoreState = value(call(&core, Call::LockSession {}));
    assert_eq!(state, StoreState::RestartRequired);
    *held.released.lock().unwrap() = true;
    held.wake.notify_all();
    std::thread::sleep(Duration::from_millis(500));
    assert!(
        server
            .bodies_to("/_matrix/client/v3/keys/device_signing/upload")
            .iter()
            .all(|body| body.get("auth").is_none()),
        "the late password is never sent"
    );
    assert_eq!(security(&core), SecurityStatus::unknown());
}

fn pending(core: &Core, room_id: &str) -> Vec<PendingMessage> {
    value(call(
        core,
        Call::PendingMessages {
            room_id: room_id.into(),
        },
    ))
}

fn send(core: &Core, room_id: &str, body: &str) -> Outcome {
    call(
        core,
        Call::SendMessage {
            room_id: room_id.into(),
            body: body.into(),
            reply_to: None,
        },
    )
}

/// GIVEN a device that is not verified WHEN sending in an encrypted room THEN
/// the message fails as `device_not_verified` and no request to send anything,
/// encrypted or plain, reaches the homeserver.
#[test]
fn given_an_unverified_device_then_an_encrypted_room_send_fails_without_any_send_request() {
    let server = Homeserver::signed_in();
    server.sending_endpoints(200);
    let dir = TempDir::new().unwrap();
    let core = signed_in_core(&server, dir.path());
    // Before the first sync the room is unknown and the send fails as
    // `not_joined`; this test is about the joined, encrypted room.
    wait_for("the encrypted room", || {
        value::<RoomList>(call(&core, Call::RoomList {}))
            .rooms
            .iter()
            .any(|room| room.room_id == ROOM)
    });
    let queued: PendingMessage = value(send(&core, ROOM, "secret text"));
    assert_eq!(queued.state, PendingState::Queued);
    wait_for("the send to end", || {
        pending(&core, ROOM)[0].state == PendingState::Failed
    });
    assert_eq!(
        pending(&core, ROOM)[0].failure,
        Some(SendFailure::DeviceNotVerified)
    );
    assert!(
        server.sends().is_empty(),
        "nothing sent: {:?}",
        server.sends()
    );
    let state: StoreState = value(call(&core, Call::LockSession {}));
    assert_eq!(
        state,
        StoreState::RestartRequired,
        "the sending thread is joined"
    );
    assert!(
        pending(&core, ROOM).is_empty(),
        "unsent messages are dropped"
    );
}

/// GIVEN a room that is not encrypted WHEN sending without consent THEN
/// nothing is sent and the message asks for confirmation; after consent a
/// retry sends it as plain text with the same transaction ID, and consent is
/// remembered for the next message.
#[test]
fn given_an_unencrypted_room_then_sending_needs_consent_once_and_keeps_the_transaction_id() {
    let server = Homeserver::signed_in();
    server.sending_endpoints(200);
    let dir = TempDir::new().unwrap();
    let core = signed_in_core(&server, dir.path());
    wait_for("the plain room", || {
        value::<RoomList>(call(&core, Call::RoomList {}))
            .rooms
            .iter()
            .any(|room| room.room_id == PLAIN)
    });
    let first: PendingMessage = value(send(&core, PLAIN, "plain hello"));
    wait_for("the confirmation request", || {
        pending(&core, PLAIN)[0].state == PendingState::Failed
    });
    // The send checked the room, so the list now labels it.
    assert!(
        value::<RoomList>(call(&core, Call::RoomList {}))
            .rooms
            .iter()
            .any(|room| room.room_id == PLAIN && room.encryption == RoomEncryption::NotEncrypted)
    );
    assert_eq!(
        pending(&core, PLAIN)[0].failure,
        Some(SendFailure::ConfirmationRequired)
    );
    assert!(server.sends().is_empty(), "nothing sent before consent");

    assert_eq!(
        call(
            &core,
            Call::AllowUnencrypted {
                room_id: PLAIN.into()
            }
        ),
        Outcome::Ok(Value::Null)
    );
    assert_eq!(
        call(
            &core,
            Call::RetryMessage {
                local_id: first.local_id
            }
        ),
        Outcome::Ok(Value::Null)
    );
    wait_for("the send", || {
        pending(&core, PLAIN)[0].state == PendingState::Sent
    });
    let sent = &pending(&core, PLAIN)[0];
    assert_eq!(sent.event_id.as_deref(), Some("$sent"));
    let paths = server.sends();
    assert_eq!(paths.len(), 1);
    assert!(
        paths[0].contains("/send/m.room.message/"),
        "plain text: {}",
        paths[0]
    );

    value::<PendingMessage>(send(&core, PLAIN, "second"));
    wait_for("the second send", || {
        pending(&core, PLAIN)
            .iter()
            .filter(|m| m.state == PendingState::Sent)
            .count()
            == 2
    });
    assert_eq!(server.sends().len(), 2, "consent was remembered");
    let state: StoreState = value(call(&core, Call::LockSession {}));
    assert_eq!(state, StoreState::RestartRequired);
}

/// GIVEN a homeserver that refuses a send WHEN the user retries THEN the same
/// transaction ID is sent again, so the homeserver can recognise it; a later
/// message in the room waits until the earlier one is resolved.
#[test]
fn given_a_refused_send_then_a_retry_reuses_its_transaction_id_and_later_messages_wait() {
    let server = Homeserver::signed_in();
    server.sending_endpoints(500);
    let dir = TempDir::new().unwrap();
    let core = signed_in_core(&server, dir.path());
    assert_eq!(
        call(
            &core,
            Call::AllowUnencrypted {
                room_id: PLAIN.into()
            }
        ),
        Outcome::Ok(Value::Null)
    );
    wait_for("the plain room", || {
        value::<RoomList>(call(&core, Call::RoomList {}))
            .rooms
            .iter()
            .any(|room| room.room_id == PLAIN)
    });
    let first: PendingMessage = value(send(&core, PLAIN, "one"));
    let second: PendingMessage = value(send(&core, PLAIN, "two"));
    wait_for("the refusal", || {
        pending(&core, PLAIN)[0].state == PendingState::Failed
    });
    assert_eq!(
        pending(&core, PLAIN)[0].failure,
        Some(SendFailure::Rejected)
    );
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(
        pending(&core, PLAIN)[1].state,
        PendingState::Queued,
        "waits behind it"
    );
    assert_eq!(server.sends().len(), 1);

    server.accept_sends();
    call(
        &core,
        Call::RetryMessage {
            local_id: first.local_id,
        },
    );
    wait_for("both sent", || {
        pending(&core, PLAIN)
            .iter()
            .all(|m| m.state == PendingState::Sent)
    });
    let paths = server.sends();
    assert_eq!(paths.len(), 3);
    assert_eq!(paths[0], paths[1], "the retry repeats the transaction ID");
    assert_ne!(paths[1], paths[2], "the next message has its own");
    assert_eq!(
        call(
            &core,
            Call::DiscardMessage {
                local_id: second.local_id
            }
        ),
        Outcome::Ok(Value::Null)
    );
    assert_eq!(pending(&core, PLAIN).len(), 1);
    let state: StoreState = value(call(&core, Call::LockSession {}));
    assert_eq!(state, StoreState::RestartRequired);
}

/// GIVEN bad input or no account WHEN sending THEN the core refuses before
/// queueing anything.
#[test]
fn given_bad_input_or_no_account_then_nothing_is_queued() {
    let dir = TempDir::new().unwrap();
    let core = make_core(dir.path(), Fixed::new(Ok(())));
    assert_eq!(
        send(&core, ROOM, "x"),
        Outcome::Error(ErrorCode::Unavailable)
    );
    for (room, body) in [
        ("#alias:s", "x"),
        (ROOM, ""),
        (ROOM, "  "),
        (ROOM, "a\u{7}b"),
    ] {
        assert_eq!(
            send(&core, room, body),
            Outcome::Error(ErrorCode::InvalidArgument),
            "{room} {body:?}"
        );
    }
    assert_eq!(
        call(&core, Call::RetryMessage { local_id: 1 }),
        Outcome::Error(ErrorCode::NotFound)
    );
}

/// GIVEN an account without an identity and no verification WHEN the page
/// asks to verify, or acts on a flow THEN nothing starts and the flow ID is
/// checked: an empty or oversized one is refused, an unknown one ignored.
#[test]
fn given_no_flow_then_verification_actions_change_nothing() {
    let server = Homeserver::signed_in();
    server.encryption_endpoints();
    let dir = TempDir::new().unwrap();
    let core = signed_in_core(&server, dir.path());
    wait_for("no identity", || {
        security(&core).identity == IdentityState::None
    });
    let started: SecurityStatus = value(call(&core, Call::VerifyThisDevice {}));
    assert_eq!(started.verification, None, "nothing to verify against");
    for call_for in [
        |flow_id| Call::AcceptVerification { flow_id },
        |flow_id| Call::ConfirmVerification { flow_id },
        |flow_id| Call::CancelVerification { flow_id },
    ] {
        let status: SecurityStatus = value(call(&core, call_for("someone-else".into())));
        assert_eq!(status.verification, None);
        assert_eq!(status.error, None);
        for bad in [String::new(), "f".repeat(129)] {
            assert_eq!(
                call(&core, call_for(bad)),
                Outcome::Error(ErrorCode::InvalidArgument)
            );
        }
    }
    let state: StoreState = value(call(&core, Call::LockSession {}));
    assert_eq!(state, StoreState::RestartRequired);
}

/// GIVEN a direct-message room with a contact who has no identity, and a
/// room still marked direct with them that a third person joined WHEN the
/// page lists rooms and asks about the contact THEN only the two-person room
/// names the contact, and their trust is `no_identity`; any other room has no
/// contact, and a bad room ID is refused.
#[test]
fn given_a_direct_room_then_its_contact_and_their_trust_are_shown() {
    let server = Homeserver::signed_in();
    server.direct_endpoints();
    let dir = TempDir::new().unwrap();
    let core = signed_in_core(&server, dir.path());
    let mut list = RoomList {
        rooms: Vec::new(),
        truncated: false,
    };
    wait_for("the direct room and its contact", || {
        list = value(call(&core, Call::RoomList {}));
        list.rooms
            .iter()
            .any(|room| room.room_id == DM && room.contact.is_some())
    });
    assert!(
        list.rooms.iter().any(|room| room.room_id == GROUP),
        "the group room is listed"
    );
    for room in &list.rooms {
        let expected = (room.room_id == DM).then(|| CONTACT.to_owned());
        assert_eq!(room.contact, expected, "{}", room.room_id);
    }
    let dm = list.rooms.iter().find(|room| room.room_id == DM).unwrap();
    assert_eq!(
        dm.display_name.as_deref(),
        Some(CONTACT),
        "an unnamed direct room is named after its contact"
    );
    let status: ContactStatus = value(call(&core, Call::ContactStatus { room_id: DM.into() }));
    assert_eq!(status.room_id, DM);
    assert_eq!(status.user_id, CONTACT);
    assert_eq!(status.trust, ContactTrust::NoIdentity);
    for other in [ROOM, GROUP] {
        assert_eq!(
            call(
                &core,
                Call::ContactStatus {
                    room_id: other.into()
                }
            ),
            Outcome::Error(ErrorCode::NotFound),
            "{other}"
        );
    }
    for bad in [String::new(), "dm".into(), format!("!{}", "x".repeat(255))] {
        assert_eq!(
            call(
                &core,
                Call::ContactStatus {
                    room_id: bad.clone()
                }
            ),
            Outcome::Error(ErrorCode::InvalidArgument),
            "{bad}"
        );
    }
    // Stops the sync loop: the mock server goes back to a shared pool.
    let state: StoreState = value(call(&core, Call::LockSession {}));
    assert_eq!(state, StoreState::RestartRequired);
}

/// GIVEN a device that is not verified WHEN the page asks to verify the
/// contact of a direct-message room THEN nothing is queued and nothing is
/// sent to the room; a bad room ID is refused.
#[test]
fn given_an_unverified_device_then_verifying_a_contact_sends_nothing() {
    let server = Homeserver::signed_in();
    server.encryption_endpoints();
    server.direct_endpoints();
    let dir = TempDir::new().unwrap();
    let core = signed_in_core(&server, dir.path());
    wait_for("no identity", || {
        security(&core).identity == IdentityState::None
    });
    let status: SecurityStatus = value(call(&core, Call::VerifyContact { room_id: DM.into() }));
    assert_eq!(status.operation, SecurityOperation::Idle, "not queued");
    assert_eq!(status.verification, None);
    assert_eq!(status.error, None);
    assert_eq!(
        call(
            &core,
            Call::VerifyContact {
                room_id: "#alias:synthetic.test".into()
            }
        ),
        Outcome::Error(ErrorCode::InvalidArgument)
    );
    std::thread::sleep(Duration::from_millis(600));
    assert!(server.sends().is_empty(), "no request reached the room");
    assert_eq!(security(&core).verification, None);
    // Stops the sync loop: the mock server goes back to a shared pool.
    let state: StoreState = value(call(&core, Call::LockSession {}));
    assert_eq!(state, StoreState::RestartRequired);
}

/// GIVEN a device that is not verified WHEN the page asks to verify a member
/// of a room THEN nothing is queued and nothing is sent; a bad room or user
/// ID is refused before anything is queued.
#[test]
fn given_an_unverified_device_then_verifying_a_member_sends_nothing() {
    let server = Homeserver::signed_in();
    server.encryption_endpoints();
    server.direct_endpoints();
    let dir = TempDir::new().unwrap();
    let core = signed_in_core(&server, dir.path());
    wait_for("no identity", || {
        security(&core).identity == IdentityState::None
    });
    let status: SecurityStatus = value(call(
        &core,
        Call::VerifyMember {
            room_id: GROUP.into(),
            user_id: "@bob:synthetic.test".into(),
        },
    ));
    assert_eq!(status.operation, SecurityOperation::Idle, "not queued");
    assert_eq!(status.verification, None);
    assert_eq!(status.error, None);
    for (room_id, user_id) in [
        ("#alias:synthetic.test", "@bob:synthetic.test"),
        (GROUP, "bob"),
        (GROUP, ""),
        (GROUP, &*format!("@{}:s", "b".repeat(255))),
    ] {
        assert_eq!(
            call(
                &core,
                Call::VerifyMember {
                    room_id: room_id.into(),
                    user_id: user_id.into(),
                }
            ),
            Outcome::Error(ErrorCode::InvalidArgument),
            "{room_id} {user_id}"
        );
    }
    std::thread::sleep(Duration::from_millis(600));
    assert!(server.sends().is_empty(), "no request reached a room");
    assert_eq!(security(&core).verification, None);
    // Stops the sync loop: the mock server goes back to a shared pool.
    let state: StoreState = value(call(&core, Call::LockSession {}));
    assert_eq!(state, StoreState::RestartRequired);
}

/// GIVEN a direct-message room whose contact's identity did not change WHEN
/// the page asks for the room's changed identities, or asks to accept one
/// THEN none is listed, accepting is `not_found` and asks nothing, and bad
/// room or user IDs are refused (ADR-0007).
#[test]
fn given_no_changed_identity_then_nothing_is_listed_or_accepted() {
    let server = Homeserver::signed_in();
    server.direct_endpoints();
    let dir = TempDir::new().unwrap();
    let core = signed_in_core(&server, dir.path());
    wait_for("the direct room", || {
        let list: RoomList = value(call(&core, Call::RoomList {}));
        list.rooms.iter().any(|room| room.room_id == DM)
    });
    let changes: RoomIdentityChanges =
        value(call(&core, Call::IdentityChanges { room_id: DM.into() }));
    assert_eq!(changes.room_id, DM);
    assert!(changes.changes.is_empty());
    assert!(!changes.truncated);
    assert_eq!(
        call(
            &core,
            Call::IdentityChanges {
                room_id: "!unknown:synthetic.test".into()
            }
        ),
        Outcome::Error(ErrorCode::NotFound)
    );
    assert_eq!(
        call(
            &core,
            Call::AcceptIdentity {
                room_id: DM.into(),
                user_id: CONTACT.into()
            }
        ),
        Outcome::Error(ErrorCode::NotFound),
        "nothing to accept"
    );
    assert_eq!(security(&core).operation, SecurityOperation::Idle);
    for (room_id, user_id) in [
        ("dm", CONTACT.to_owned()),
        (DM, "bob".to_owned()),
        (DM, format!("@{}:synthetic.test", "b".repeat(250))),
    ] {
        assert_eq!(
            call(
                &core,
                Call::AcceptIdentity {
                    room_id: room_id.into(),
                    user_id
                }
            ),
            Outcome::Error(ErrorCode::InvalidArgument),
            "{room_id}"
        );
    }
    // Stops the sync loop: the mock server goes back to a shared pool.
    let state: StoreState = value(call(&core, Call::LockSession {}));
    assert_eq!(state, StoreState::RestartRequired);
}

/// The synthetic 16 x 8 JPEG of the sandbox fixtures.
const JPEG: &[u8] = include_bytes!("../../media-sandbox/tests/fixtures/solid-16x8-baseline.jpg");

/// An `m.room.message` in the room, with `content`.
fn message_event(id: &str, content: Value) -> Value {
    json!({"type":"m.room.message","room_id":ROOM,"sender":USER,"event_id":id,"origin_server_ts":9,"content":content})
}

/// A core with the real contained worker in a temporary profile; the
/// worker binary is built by `tools/dev.py rust` before the tests.
#[cfg(windows)]
fn core_with_worker(dir: &Path) -> Core {
    use persephone_core::media::contained::ContainedWorker;
    let worker = worker::worker_exe();
    // One profile per core: a temporary profile is deleted when dropped, and
    // tests run at once in this process.
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let profile = persephone_media_broker::AppContainerProfile::temporary(&format!(
        "Persephone.MediaWorker.AccountTest.{}.{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ))
    .unwrap();
    make_core(dir, Fixed::new(Ok(())))
        .with_image_worker(Arc::new(ContainedWorker::with_profile(worker, profile)))
}

/// GIVEN a signed-in account and `m.image` events (plain, encrypted with the
/// SDK's attachment encryptor, tampered, declared too large) WHEN the page
/// loads them THEN the plain and encrypted files are fetched through the
/// authenticated media API with the access token, decrypted, decoded in the
/// contained worker and kept under a handle; the tampered file fails its
/// hash check; the oversized one is refused without any download; and after
/// a lock every handle is gone.
#[cfg(windows)]
#[test]
fn given_image_events_then_load_image_fetches_decrypts_and_decodes_them() {
    use persephone_contracts::ImageView;

    let server = Homeserver::signed_in();
    let (encrypted, file) = encrypted_attachment(JPEG, "secret");
    let mut tampered = encrypted.clone();
    tampered[40] ^= 1;
    let mut tampered_file = file.clone();
    tampered_file["url"] = json!("mxc://synthetic.test/tampered");
    serve_events(
        &server,
        vec![
            (
                "plain",
                message_event(
                    "$plain",
                    json!({"msgtype":"m.image","body":"cat.jpg","url":"mxc://synthetic.test/cat"}),
                ),
            ),
            (
                "secret",
                message_event(
                    "$secret",
                    json!({"msgtype":"m.image","body":"x","file":file}),
                ),
            ),
            (
                "tampered",
                message_event(
                    "$tampered",
                    json!({"msgtype":"m.image","body":"x","file":tampered_file}),
                ),
            ),
            (
                "huge",
                message_event(
                    "$huge",
                    json!({"msgtype":"m.image","body":"x","url":"mxc://synthetic.test/huge","info":{"size":21 * 1024 * 1024}}),
                ),
            ),
        ],
    );
    serve_media(
        &server,
        "download",
        vec![
            ("cat", JPEG.to_vec(), "image/jpeg", "inline"),
            (
                "secret",
                encrypted,
                "application/octet-stream",
                "attachment",
            ),
            (
                "tampered",
                tampered,
                "application/octet-stream",
                "attachment",
            ),
            ("huge", JPEG.to_vec(), "image/jpeg", "inline"),
        ],
    );
    let dir = TempDir::new().unwrap();
    let core = core_with_worker(dir.path());
    sign_in_and_open_room(&core, &server);
    let load = |event: &str| {
        call(
            &core,
            Call::LoadImage {
                room_id: ROOM.into(),
                event_id: event.into(),
            },
        )
    };
    let plain: ImageView = value(load("$plain"));
    assert_eq!((plain.width, plain.height, plain.bands), (16, 8, 1));
    let secret: ImageView = value(load("$secret"));
    assert_eq!((secret.width, secret.height), (16, 8));
    assert_ne!(plain.handle, secret.handle);
    assert_eq!(load("$tampered"), Outcome::Error(ErrorCode::Rejected));
    assert_eq!(load("$huge"), Outcome::Error(ErrorCode::Rejected));
    assert_eq!(
        server.requests_to("/_matrix/client/v1/media/download/synthetic.test/huge"),
        0,
        "a declared size over the cap is refused before downloading"
    );
    assert_eq!(load("$missing"), Outcome::Error(ErrorCode::NotFound));
    let requests = server
        .runtime
        .block_on(server.server.received_requests())
        .unwrap_or_default();
    let download = requests
        .iter()
        .find(|request| {
            request
                .url
                .path()
                .ends_with("/media/download/synthetic.test/cat")
        })
        .expect("the plain image was downloaded");
    assert_eq!(
        download
            .headers
            .get("authorization")
            .and_then(|value| value.to_str().ok()),
        Some(format!("Bearer {TOKEN}").as_str())
    );

    assert_eq!(
        call(
            &core,
            Call::ReleaseImage {
                handle: plain.handle.clone()
            }
        ),
        Outcome::Ok(Value::Null)
    );
    let state: StoreState = value(call(&core, Call::LockSession {}));
    assert_eq!(state, StoreState::RestartRequired);
    assert_eq!(
        call(
            &core,
            Call::ReleaseImage {
                handle: secret.handle
            }
        ),
        Outcome::Error(ErrorCode::NotFound),
        "a lock drops every handle"
    );
    assert_eq!(load("$plain"), Outcome::Error(ErrorCode::Locked));
}

/// A stand-in for the contained worker, for the tests of the core's own part
/// of a media call on every platform: it keeps each input it is given and
/// answers with a grey picture of the fixture's size, 16 x 8. The Windows
/// tests run the real worker.
struct RecordingWorker(std::sync::Mutex<Vec<Vec<u8>>>);

impl RecordingWorker {
    fn new() -> Arc<Self> {
        Arc::new(Self(std::sync::Mutex::new(Vec::new())))
    }

    /// Every input so far, in order.
    fn inputs(&self) -> Vec<Vec<u8>> {
        self.0.lock().unwrap().clone()
    }
}

impl persephone_core::media::ImageWorker for RecordingWorker {
    fn decode(
        &self,
        encoded: &[u8],
        budgets: &persephone_media_protocol::ResourceBudgets,
    ) -> Result<persephone_core::media::DecodedPixels, ErrorCode> {
        use persephone_media_protocol::{FrameHeader, FrameKind, read_frame};

        self.0.lock().unwrap().push(encoded.to_vec());
        let body = vec![128; 16 * 8 * 4];
        let mut wire = FrameHeader {
            kind: FrameKind::RgbaPixels,
            length: u64::try_from(body.len()).unwrap(),
            width: 16,
            height: 8,
        }
        .encode()
        .to_vec();
        wire.extend_from_slice(&body);
        let frame = read_frame(&mut std::io::Cursor::new(wire), budgets)
            .map_err(|_| ErrorCode::Rejected)?;
        Ok(persephone_core::media::DecodedPixels {
            frame,
            orientation: 1,
        })
    }

    fn strip(
        &self,
        _: &[u8],
        _: &persephone_media_protocol::ResourceBudgets,
    ) -> Result<persephone_media_protocol::ReceivedFrame, ErrorCode> {
        Err(ErrorCode::Unavailable)
    }
}

/// Serves each `(name, event)` at the room's event endpoint for `$name`.
fn serve_events(server: &Homeserver, events: Vec<(&str, Value)>) {
    server.runtime.block_on(async {
        for (name, event) in events {
            Mock::given(method("GET"))
                .and(path_regex(format!(
                    r"^/_matrix/client/v3/rooms/[^/]+/event/(%24|\$){name}$"
                )))
                .respond_with(ResponseTemplate::new(200).set_body_json(event))
                .mount(&server.server)
                .await;
        }
    });
}

/// Serves each `(media, body, content type, disposition)` at the
/// authenticated media endpoint `endpoint` (`download` or `thumbnail`).
/// Matrix v1.19 requires the content type and, since v1.12, the
/// disposition: `inline` only for a type safe to show.
fn serve_media(server: &Homeserver, endpoint: &str, files: Vec<(&str, Vec<u8>, &str, &str)>) {
    server.runtime.block_on(async {
        for (media, body, kind, disposition) in files {
            Mock::given(method("GET"))
                .and(path(format!(
                    "/_matrix/client/v1/media/{endpoint}/synthetic.test/{media}"
                )))
                .respond_with(
                    ResponseTemplate::new(200)
                        .set_body_raw(body, kind)
                        .insert_header(
                            "Content-Disposition",
                            format!("{disposition}; filename=\"{media}\""),
                        ),
                )
                .mount(&server.server)
                .await;
        }
    });
}

/// The `Authorization` header of each request to `endpoint`, in order.
fn authorizations(server: &Homeserver, endpoint: &str) -> Vec<Option<String>> {
    server
        .runtime
        .block_on(server.server.received_requests())
        .unwrap_or_default()
        .iter()
        .filter(|request| request.url.path() == endpoint)
        .map(|request| {
            request
                .headers
                .get("authorization")
                .and_then(|value| value.to_str().ok())
                .map(str::to_owned)
        })
        .collect()
}

/// Signs `core` in to `server` and waits until the room can be read.
fn sign_in_and_open_room(core: &Core, server: &Homeserver) {
    sign_in(core, &server.uri());
    wait_for("sign-in", || {
        core.session().account_status().state == AccountState::SignedIn
    });
    wait_for("the room", || {
        matches!(
            call(
                core,
                Call::Subscribe {
                    room_id: ROOM.into()
                }
            ),
            Outcome::Ok(_)
        )
    });
}

/// `plain` encrypted with the SDK's attachment encryptor: the ciphertext and
/// the `file` object of an event, at `mxc://synthetic.test/{media}`.
fn encrypted_attachment(plain: &[u8], media: &str) -> (Vec<u8>, Value) {
    use matrix_sdk_crypto::AttachmentEncryptor;
    use std::io::Read;

    let mut cursor = std::io::Cursor::new(plain.to_vec());
    let mut encryptor = AttachmentEncryptor::new(&mut cursor);
    let mut encrypted = Vec::new();
    encryptor.read_to_end(&mut encrypted).unwrap();
    let mut file = serde_json::to_value(encryptor.finish()).unwrap();
    file["url"] = json!(format!("mxc://synthetic.test/{media}"));
    (encrypted, file)
}

/// GIVEN a signed-in account, a plain `m.image` and one encrypted with the
/// SDK's attachment encryptor WHEN the page loads them, on every platform,
/// THEN each file is downloaded once, through the authenticated media API
/// with the access token; the core decrypts the encrypted one; the worker is
/// given the plain JPEG both times; and each picture is kept under its own
/// handle.
#[test]
fn given_image_events_then_load_image_downloads_them_with_the_access_token() {
    use persephone_contracts::ImageView;

    let server = Homeserver::signed_in();
    let (encrypted, file) = encrypted_attachment(JPEG, "secret");
    serve_events(
        &server,
        vec![
            (
                "plain",
                message_event(
                    "$plain",
                    json!({"msgtype":"m.image","body":"cat.jpg","url":"mxc://synthetic.test/cat"}),
                ),
            ),
            (
                "secret",
                message_event(
                    "$secret",
                    json!({"msgtype":"m.image","body":"x","file":file}),
                ),
            ),
        ],
    );
    serve_media(
        &server,
        "download",
        vec![
            ("cat", JPEG.to_vec(), "image/jpeg", "inline"),
            (
                "secret",
                encrypted,
                "application/octet-stream",
                "attachment",
            ),
        ],
    );
    let dir = TempDir::new().unwrap();
    let worker = RecordingWorker::new();
    let core = make_core(dir.path(), Fixed::new(Ok(()))).with_image_worker(worker.clone());
    sign_in_and_open_room(&core, &server);

    let load = |event: &str| {
        call(
            &core,
            Call::LoadImage {
                room_id: ROOM.into(),
                event_id: event.into(),
            },
        )
    };
    let plain: ImageView = value(load("$plain"));
    let secret: ImageView = value(load("$secret"));
    assert_eq!((plain.width, plain.height), (16, 8));
    assert_eq!((secret.width, secret.height), (16, 8));
    assert_ne!(plain.handle, secret.handle);
    assert_eq!(
        worker.inputs(),
        vec![JPEG.to_vec(), JPEG.to_vec()],
        "the worker gets the plain file, decrypted by the core"
    );
    for media in ["cat", "secret"] {
        assert_eq!(
            authorizations(
                &server,
                &format!("/_matrix/client/v1/media/download/synthetic.test/{media}")
            ),
            vec![Some(format!("Bearer {TOKEN}"))],
            "{media}"
        );
    }
}

/// GIVEN a joined room with a picture WHEN the page loads it, on every
/// platform, THEN its thumbnail is downloaded once, through the
/// authenticated media API with the access token, and given to the worker,
/// and the answer carries the picture ID that the room list shows.
#[test]
fn given_a_room_picture_then_load_room_picture_downloads_it_with_the_access_token() {
    use persephone_contracts::RoomPicture;

    let server = Homeserver::signed_in();
    server.runtime.block_on(async {
        Mock::given(method("GET"))
            .and(path("/_matrix/client/v3/sync"))
            .respond_with(PictureRooms)
            .with_priority(1)
            .mount(&server.server)
            .await;
    });
    serve_media(
        &server,
        "thumbnail",
        vec![("avatar", JPEG.to_vec(), "image/jpeg", "inline")],
    );
    let dir = TempDir::new().unwrap();
    let worker = RecordingWorker::new();
    let core = make_core(dir.path(), Fixed::new(Ok(()))).with_image_worker(worker.clone());
    sign_in(&core, &server.uri());
    let shown = || {
        let list: RoomList = value(call(&core, Call::RoomList {}));
        list.rooms
            .into_iter()
            .find(|summary| summary.room_id == "!pic:synthetic.test")
            .and_then(|summary| summary.picture_id)
    };
    wait_for("the room's picture", || shown().is_some());
    let shown = shown().unwrap();

    let picture: RoomPicture = value(call(
        &core,
        Call::LoadRoomPicture {
            room_id: "!pic:synthetic.test".into(),
        },
    ));
    assert_eq!(picture.picture_id, shown);
    assert_eq!((picture.image.width, picture.image.height), (16, 8));
    assert_eq!(worker.inputs(), vec![JPEG.to_vec()]);
    assert_eq!(
        authorizations(
            &server,
            "/_matrix/client/v1/media/thumbnail/synthetic.test/avatar"
        ),
        vec![Some(format!("Bearer {TOKEN}"))]
    );
}

/// Answers the Save dialog in order, with a path or `None` for a cancel, and
/// keeps each name it is offered.
struct SaveTo {
    answers: std::sync::Mutex<std::collections::VecDeque<Option<std::path::PathBuf>>>,
    offered: std::sync::Mutex<Vec<String>>,
}

impl persephone_core::pick::ImagePicker for SaveTo {
    fn pick(&self) -> Result<Option<std::path::PathBuf>, ErrorCode> {
        Ok(None)
    }

    fn save_file(&self, suggested: &str) -> Result<Option<std::path::PathBuf>, ErrorCode> {
        self.offered.lock().unwrap().push(suggested.to_owned());
        Ok(self.answers.lock().unwrap().pop_front().flatten())
    }
}

/// GIVEN a received `m.file`, plain and encrypted WHEN the user saves each
/// THEN the file is downloaded through the authenticated media API with the
/// access token, the core decrypts the encrypted one, the Save dialog is
/// offered the file's name, and the chosen path holds the plain bytes; WHEN
/// the user cancels the dialog THEN nothing is written and the answer is
/// false.
#[test]
fn given_received_files_then_save_file_downloads_decrypts_and_writes_them() {
    const NOTES: &[u8] = b"synthetic notes\n";
    const SEALED: &[u8] = b"synthetic sealed notes\n";

    let server = Homeserver::signed_in();
    let (encrypted, file) = encrypted_attachment(SEALED, "sealed");
    serve_events(
        &server,
        vec![
            (
                "notes",
                message_event(
                    "$notes",
                    json!({"msgtype":"m.file","body":"notes.txt","url":"mxc://synthetic.test/notes"}),
                ),
            ),
            (
                "sealed",
                message_event(
                    "$sealed",
                    json!({"msgtype":"m.file","body":"x","filename":"sealed.txt","file":file}),
                ),
            ),
        ],
    );
    serve_media(
        &server,
        "download",
        vec![
            ("notes", NOTES.to_vec(), "text/plain", "attachment"),
            (
                "sealed",
                encrypted,
                "application/octet-stream",
                "attachment",
            ),
        ],
    );
    let dir = TempDir::new().unwrap();
    let saved = TempDir::new().unwrap();
    let picker = Arc::new(SaveTo {
        answers: std::sync::Mutex::new(
            [
                Some(saved.path().join("notes.txt")),
                Some(saved.path().join("sealed.txt")),
                None,
            ]
            .into(),
        ),
        offered: std::sync::Mutex::new(Vec::new()),
    });
    let core = make_core(dir.path(), Fixed::new(Ok(()))).with_picker(picker.clone());
    sign_in_and_open_room(&core, &server);

    let save = |event: &str| {
        call(
            &core,
            Call::SaveFile {
                room_id: ROOM.into(),
                event_id: event.into(),
            },
        )
    };
    assert_eq!(save("$notes"), Outcome::Ok(Value::Bool(true)));
    assert_eq!(fs::read(saved.path().join("notes.txt")).unwrap(), NOTES);
    assert_eq!(save("$sealed"), Outcome::Ok(Value::Bool(true)));
    assert_eq!(fs::read(saved.path().join("sealed.txt")).unwrap(), SEALED);
    assert_eq!(
        save("$notes"),
        Outcome::Ok(Value::Bool(false)),
        "a cancelled dialog"
    );
    assert_eq!(
        *picker.offered.lock().unwrap(),
        ["notes.txt", "sealed.txt", "notes.txt"]
    );
    assert_eq!(
        fs::read_dir(saved.path()).unwrap().count(),
        2,
        "the cancel wrote nothing"
    );
    let bearer = Some(format!("Bearer {TOKEN}"));
    assert_eq!(
        authorizations(
            &server,
            "/_matrix/client/v1/media/download/synthetic.test/notes"
        ),
        vec![bearer.clone(), bearer.clone()],
        "the download comes before the dialog"
    );
    assert_eq!(
        authorizations(
            &server,
            "/_matrix/client/v1/media/download/synthetic.test/sealed"
        ),
        vec![bearer]
    );
}

/// Classic sync with one joined room per room-picture case: `!pic` has a
/// picture with a thumbnail, `!nothumb` one without, `!huge` one larger than
/// the cap, `!garbage` one that is not an image, and `!none` no picture.
struct PictureRooms;

const PICTURE_ROOMS: [(&str, Option<&str>); 5] = [
    ("!pic:synthetic.test", Some("mxc://synthetic.test/avatar")),
    (
        "!nothumb:synthetic.test",
        Some("mxc://synthetic.test/nothumb"),
    ),
    ("!huge:synthetic.test", Some("mxc://synthetic.test/huge")),
    (
        "!garbage:synthetic.test",
        Some("mxc://synthetic.test/garbage"),
    ),
    ("!none:synthetic.test", None),
];

impl wiremock::Respond for PictureRooms {
    fn respond(&self, _: &wiremock::Request) -> ResponseTemplate {
        let mut rooms = json!({});
        for (index, (room, picture)) in PICTURE_ROOMS.iter().enumerate() {
            let mut state = vec![
                json!({"type":"m.room.create","state_key":"","sender":USER,"event_id":format!("$c{index}"),"origin_server_ts":1,"content":{"room_version":"11"}}),
                json!({"type":"m.room.member","state_key":USER,"sender":USER,"event_id":format!("$m{index}"),"origin_server_ts":2,"content":{"membership":"join"}}),
            ];
            if let Some(url) = picture {
                state.push(json!({"type":"m.room.avatar","state_key":"","sender":USER,"event_id":format!("$a{index}"),"origin_server_ts":3,"content":{"url":url}}));
            }
            rooms[*room] = json!({"state":{"events":state},"timeline":{"events":[],"limited":false},"ephemeral":{"events":[]},"account_data":{"events":[]}});
        }
        ResponseTemplate::new(200).set_body_json(json!({
            "next_batch":"pictures",
            "account_data":{"events":[]},
            "rooms":{"join":rooms},
            "to_device":{"events":[]},"device_lists":{"changed":[],"left":[]},"device_one_time_keys_count":{"signed_curve25519":50}
        }))
    }
}

/// GIVEN joined rooms with and without pictures WHEN the room list is read
/// and the page loads each picture THEN the list names each picture by an
/// opaque ID and never by URL; a picture loads from the authenticated
/// thumbnail endpoint (96 square, cropped, not animated) with the access
/// token, or from the file when the server has no thumbnail, and is decoded
/// in the contained worker; a picture over the cap, one that is not an image,
/// a room without a picture and a room that is not joined are refused; and a
/// lock refuses the call.
#[cfg(windows)]
#[test]
fn given_room_pictures_then_load_room_picture_fetches_thumbnails_and_refuses_the_rest() {
    use persephone_contracts::RoomPicture;

    let server = Homeserver::signed_in();
    let oversize = vec![0u8; 20 * 1024 * 1024 + 1];
    server.runtime.block_on(async {
        Mock::given(method("GET"))
            .and(path("/_matrix/client/v3/sync"))
            .respond_with(PictureRooms)
            .with_priority(1)
            .mount(&server.server)
            .await;
        for (endpoint, status, body) in [
            ("thumbnail/synthetic.test/avatar", 200, JPEG.to_vec()),
            ("thumbnail/synthetic.test/nothumb", 404, Vec::new()),
            ("download/synthetic.test/nothumb", 200, JPEG.to_vec()),
            ("thumbnail/synthetic.test/huge", 200, oversize.clone()),
            ("download/synthetic.test/huge", 200, oversize),
            (
                "thumbnail/synthetic.test/garbage",
                200,
                b"not an image".to_vec(),
            ),
        ] {
            let response = if status == 200 {
                ResponseTemplate::new(200)
                    .set_body_raw(body, "image/jpeg")
                    .insert_header("Content-Disposition", "inline; filename=\"picture\"")
            } else {
                ResponseTemplate::new(status)
                    .set_body_json(json!({"errcode":"M_NOT_FOUND","error":"no thumbnail"}))
            };
            Mock::given(method("GET"))
                .and(path(format!("/_matrix/client/v1/media/{endpoint}")))
                .respond_with(response)
                .mount(&server.server)
                .await;
        }
    });
    let dir = TempDir::new().unwrap();
    let core = core_with_worker(dir.path());
    sign_in(&core, &server.uri());
    // The SDK can list a room before it applies the state that came with
    // it, so wait for every room's picture, not only for the rooms.
    wait_for("the picture rooms and their pictures", || {
        let list: RoomList = value(call(&core, Call::RoomList {}));
        PICTURE_ROOMS.iter().all(|(room, picture)| {
            list.rooms.iter().any(|summary| {
                summary.room_id == *room && summary.picture_id.is_some() == picture.is_some()
            })
        })
    });
    let list: RoomList = value(call(&core, Call::RoomList {}));
    let picture_of = |room: &str| {
        list.rooms
            .iter()
            .find(|summary| summary.room_id == room)
            .unwrap()
            .picture_id
            .clone()
    };
    let shown = picture_of("!pic:synthetic.test")
        .unwrap_or_else(|| panic!("the room has a picture: {list:?}"));
    assert!(
        shown.len() == persephone_contracts::PICTURE_ID_BYTES
            && shown
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
        "{shown}"
    );
    assert_ne!(Some(shown.clone()), picture_of("!nothumb:synthetic.test"));
    assert_eq!(picture_of("!none:synthetic.test"), None);
    let listed = serde_json::to_string(&list).unwrap();
    assert!(
        !listed.contains("mxc:") && !listed.contains("avatar"),
        "{listed}"
    );

    let load = |room: &str| {
        call(
            &core,
            Call::LoadRoomPicture {
                room_id: room.into(),
            },
        )
    };
    let picture: RoomPicture = value(load("!pic:synthetic.test"));
    assert_eq!(picture.picture_id, shown);
    assert_eq!((picture.image.width, picture.image.height), (16, 8));
    let requests = server
        .runtime
        .block_on(server.server.received_requests())
        .unwrap_or_default();
    let thumbnail = requests
        .iter()
        .find(|request| {
            request
                .url
                .path()
                .ends_with("/thumbnail/synthetic.test/avatar")
        })
        .expect("the thumbnail was fetched");
    let query: std::collections::HashMap<_, _> = thumbnail.url.query_pairs().collect();
    for (name, wanted) in [
        ("width", "96"),
        ("height", "96"),
        ("method", "crop"),
        ("animated", "false"),
    ] {
        assert_eq!(query.get(name).map(AsRef::as_ref), Some(wanted), "{name}");
    }
    assert_eq!(
        thumbnail
            .headers
            .get("authorization")
            .and_then(|value| value.to_str().ok()),
        Some(format!("Bearer {TOKEN}").as_str())
    );
    assert_eq!(
        server.requests_to("/_matrix/client/v1/media/download/synthetic.test/avatar"),
        0,
        "a thumbnail is enough"
    );

    let fallback: RoomPicture = value(load("!nothumb:synthetic.test"));
    assert_eq!((fallback.image.width, fallback.image.height), (16, 8));
    assert_ne!(fallback.picture_id, shown);
    assert_ne!(fallback.image.handle, picture.image.handle);

    assert_eq!(
        load("!huge:synthetic.test"),
        Outcome::Error(ErrorCode::Rejected)
    );
    assert_eq!(
        load("!garbage:synthetic.test"),
        Outcome::Error(ErrorCode::Rejected)
    );
    assert_eq!(
        load("!none:synthetic.test"),
        Outcome::Error(ErrorCode::NotFound)
    );
    assert_eq!(
        load("!absent:synthetic.test"),
        Outcome::Error(ErrorCode::NotFound)
    );
    assert_eq!(
        load("#alias:synthetic.test"),
        Outcome::Error(ErrorCode::InvalidArgument)
    );

    let state: StoreState = value(call(&core, Call::LockSession {}));
    assert_eq!(state, StoreState::RestartRequired);
    assert_eq!(
        call(
            &core,
            Call::ReleaseImage {
                handle: picture.image.handle
            }
        ),
        Outcome::Error(ErrorCode::NotFound),
        "a lock drops every picture"
    );
    assert_eq!(
        load("!pic:synthetic.test"),
        Outcome::Error(ErrorCode::Locked)
    );
}

/// Picks one fixed file instead of showing the dialog.
#[cfg(windows)]
struct PickFile(std::path::PathBuf);

#[cfg(windows)]
impl persephone_core::pick::ImagePicker for PickFile {
    fn pick(&self) -> Result<Option<std::path::PathBuf>, ErrorCode> {
        Ok(Some(self.0.clone()))
    }
}

/// The fixture JPEG with a comment that must not be sent, and orientation 6.
#[cfg(windows)]
fn jpeg_with_comment() -> Vec<u8> {
    let mut exif = b"Exif\0\0II\x2a\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0".to_vec();
    exif.extend_from_slice(&6u16.to_le_bytes());
    exif.extend_from_slice(&[0; 6]);
    let mut out = JPEG[..2].to_vec();
    out.extend_from_slice(&[0xff, 0xe1]);
    out.extend_from_slice(&((exif.len() + 2) as u16).to_be_bytes());
    out.extend_from_slice(&exif);
    out.extend_from_slice(&[0xff, 0xfe, 0, 8]);
    out.extend_from_slice(b"secret");
    out.extend_from_slice(&JPEG[2..]);
    out
}

#[cfg(windows)]
impl Homeserver {
    /// The upload endpoint, and the media configuration the SDK reads
    /// before an upload (it refuses a file over the server's limit).
    fn upload_endpoint(&self) {
        self.runtime.block_on(async {
            Mock::given(method("GET"))
                .and(path("/_matrix/client/v1/media/config"))
                .respond_with(
                    ResponseTemplate::new(200).set_body_json(json!({"m.upload.size": 52428800})),
                )
                .mount(&self.server)
                .await;
            Mock::given(method("POST"))
                .and(path("/_matrix/media/v3/upload"))
                .respond_with(
                    ResponseTemplate::new(200)
                        .set_body_json(json!({"content_uri": "mxc://synthetic.test/uploaded"})),
                )
                .mount(&self.server)
                .await;
        });
    }

    fn upload_bodies(&self) -> Vec<Vec<u8>> {
        self.runtime
            .block_on(self.server.received_requests())
            .unwrap_or_default()
            .iter()
            .filter(|request| {
                request.method.as_str() == "POST"
                    && request.url.path().contains("media")
                    && request.url.path().ends_with("/upload")
            })
            .map(|request| request.body.clone())
            .collect()
    }
}

#[cfg(windows)]
fn image_core(server: &Homeserver, dir: &Path, picked: &Path) -> Core {
    let core = core_with_worker(dir).with_picker(Arc::new(PickFile(picked.to_path_buf())));
    sign_in(&core, &server.uri());
    wait_for("sign-in", || {
        core.session().account_status().state == AccountState::SignedIn
    });
    core
}

#[cfg(windows)]
fn pick_draft(core: &Core, room_id: &str) -> persephone_contracts::ImageView {
    match value(call(
        core,
        Call::PickImage {
            room_id: room_id.into(),
        },
    )) {
        persephone_contracts::ImagePick::Draft { preview, .. } => preview,
        other => panic!("{other:?}"),
    }
}

/// GIVEN a picked JPEG with a comment, in a room that is not encrypted WHEN
/// it is sent THEN nothing is uploaded before consent; after consent and a
/// retry the stripped copy is uploaded (no comment) and the event carries
/// the shown size, the MIME type and the generic name only; a second image
/// waits while the first is unsent; the picked file is unchanged.
#[cfg(windows)]
#[test]
fn given_a_picked_image_then_send_image_uploads_only_the_stripped_copy() {
    let server = Homeserver::signed_in();
    server.sending_endpoints(200);
    server.upload_endpoint();
    let dir = TempDir::new().unwrap();
    let files = TempDir::new().unwrap();
    let picked = files.path().join("holiday photo.jpg");
    let original = jpeg_with_comment();
    fs::write(&picked, &original).unwrap();
    let core = image_core(&server, dir.path(), &picked);
    wait_for("the plain room", || {
        value::<RoomList>(call(&core, Call::RoomList {}))
            .rooms
            .iter()
            .any(|room| room.room_id == PLAIN)
    });
    let preview = pick_draft(&core, PLAIN);
    assert_eq!((preview.width, preview.height), (8, 16), "rotated");
    assert_eq!(
        call(
            &core,
            Call::SendImage {
                room_id: ROOM.into(),
                handle: preview.handle.clone()
            }
        ),
        Outcome::Error(ErrorCode::NotFound),
        "a draft is sent only in the room it was picked for"
    );
    let queued: PendingMessage = value(call(
        &core,
        Call::SendImage {
            room_id: PLAIN.into(),
            handle: preview.handle.clone(),
        },
    ));
    assert_eq!(queued.kind, persephone_contracts::PendingKind::Image);
    wait_for("the confirmation request", || {
        pending(&core, PLAIN)[0].state == PendingState::Failed
    });
    assert_eq!(
        pending(&core, PLAIN)[0].failure,
        Some(SendFailure::ConfirmationRequired)
    );
    assert!(
        server.upload_bodies().is_empty(),
        "nothing uploaded before consent"
    );

    // A second image waits while the first is unsent; its draft stays.
    let second = pick_draft(&core, PLAIN);
    assert_eq!(
        call(
            &core,
            Call::SendImage {
                room_id: PLAIN.into(),
                handle: second.handle.clone()
            }
        ),
        Outcome::Error(ErrorCode::LimitExceeded)
    );
    assert_eq!(
        call(
            &core,
            Call::DiscardImage {
                handle: second.handle
            }
        ),
        Outcome::Ok(Value::Null)
    );

    assert_eq!(
        call(
            &core,
            Call::AllowUnencrypted {
                room_id: PLAIN.into()
            }
        ),
        Outcome::Ok(Value::Null)
    );
    assert_eq!(
        call(
            &core,
            Call::RetryMessage {
                local_id: queued.local_id
            }
        ),
        Outcome::Ok(Value::Null)
    );
    wait_for("the send", || {
        pending(&core, PLAIN)[0].state == PendingState::Sent
    });
    let uploads = server.upload_bodies();
    assert_eq!(uploads.len(), 1);
    assert!(uploads[0].starts_with(&[0xff, 0xd8]), "a JPEG");
    assert!(uploads[0].len() < original.len());
    assert!(!uploads[0].windows(6).any(|w| w == b"secret"), "stripped");
    let sends = server.sends();
    assert_eq!(sends.len(), 1);
    assert!(sends[0].contains("/send/m.room.message/"), "{}", sends[0]);
    let event = server.bodies_to(&sends[0]).remove(0);
    assert_eq!(event["msgtype"], "m.image");
    assert_eq!(event["body"], "image.jpg");
    assert_eq!(event["url"], "mxc://synthetic.test/uploaded");
    assert_eq!(event["info"]["w"], 8);
    assert_eq!(event["info"]["h"], 16);
    assert_eq!(event["info"]["size"], uploads[0].len());
    assert_eq!(event["info"]["mimetype"], "image/jpeg");
    assert!(!event.to_string().contains("holiday"), "{event}");
    assert!(event.get("thumbnail_url").is_none());
    assert!(event["info"].get("thumbnail_info").is_none());
    assert_eq!(
        fs::read(&picked).unwrap(),
        original,
        "the file is unchanged"
    );
    let state: StoreState = value(call(&core, Call::LockSession {}));
    assert_eq!(state, StoreState::RestartRequired);
}

/// Pastes `bytes` into `room_id` over one UI connection, as the UI process
/// sends it (ADR-0042), and returns the core's reply.
#[cfg(windows)]
fn paste(core: &Core, room_id: &str, bytes: &[u8]) -> Outcome {
    use persephone_core_protocol::{CoreMessage, receive, send_pasted_image};
    use std::io::Cursor;
    let mut wire = Vec::new();
    let request = Request {
        id: 1,
        call: Call::PasteImage {
            room_id: room_id.into(),
            length: bytes.len() as u32,
        },
    };
    send_pasted_image(&mut wire, &request, bytes).unwrap();
    let mut output = Vec::new();
    assert_eq!(
        persephone_core::serve(core, Cursor::new(wire), &mut output),
        persephone_core::ServeEnd::UiClosed
    );
    let budgets = persephone_media_protocol::ResourceBudgets::default();
    let mut reader = Cursor::new(output);
    std::iter::from_fn(|| receive::<_, CoreMessage>(&mut reader, &budgets).ok())
        .find_map(|message| match message {
            CoreMessage::Reply(reply) if reply.id == 1 => Some(reply.outcome),
            _ => None,
        })
        .expect("a reply to the paste")
}

/// GIVEN a pasted JPEG with a comment and a rotation WHEN it is attached and
/// sent THEN the draft is the stripped, rotated copy, exactly as for a picked
/// file, and only that copy is uploaded; bytes that are not an image are
/// refused and leave no draft behind.
#[cfg(windows)]
#[test]
fn given_a_pasted_image_then_only_its_stripped_copy_is_sent() {
    let server = Homeserver::signed_in();
    server.sending_endpoints(200);
    server.upload_endpoint();
    let dir = TempDir::new().unwrap();
    let core = image_core(&server, dir.path(), &dir.path().join("never-picked.jpg"));
    // Stop the sync loop when the test ends, so it cannot reach the next
    // test's homeserver.
    let _locked = LockOnDrop(&core);
    wait_for("the plain room", || {
        value::<RoomList>(call(&core, Call::RoomList {}))
            .rooms
            .iter()
            .any(|room| room.room_id == PLAIN)
    });
    assert!(
        matches!(
            paste(&core, PLAIN, b"not an image at all"),
            Outcome::Error(_)
        ),
        "bytes that are not an image are refused"
    );
    let original = jpeg_with_comment();
    let persephone_contracts::ImagePick::Draft {
        preview,
        size,
        mime,
    } = value(paste(&core, PLAIN, &original))
    else {
        panic!("a draft");
    };
    assert_eq!((preview.width, preview.height), (8, 16), "rotated");
    assert_eq!(mime, persephone_contracts::ImageMime::Jpeg);
    assert!((size as usize) < original.len(), "stripped");
    let queued: PendingMessage = value(call(
        &core,
        Call::SendImage {
            room_id: PLAIN.into(),
            handle: preview.handle,
        },
    ));
    wait_for("the confirmation request", || {
        pending(&core, PLAIN)[0].state == PendingState::Failed
    });
    assert!(
        server.upload_bodies().is_empty(),
        "nothing uploaded before consent"
    );
    assert_eq!(
        call(
            &core,
            Call::AllowUnencrypted {
                room_id: PLAIN.into()
            }
        ),
        Outcome::Ok(Value::Null)
    );
    assert_eq!(
        call(
            &core,
            Call::RetryMessage {
                local_id: queued.local_id
            }
        ),
        Outcome::Ok(Value::Null)
    );
    wait_for("the send", || {
        pending(&core, PLAIN)[0].state == PendingState::Sent
    });
    let uploads = server.upload_bodies();
    assert_eq!(uploads.len(), 1);
    assert_eq!(uploads[0].len(), size as usize);
    assert!(!uploads[0].windows(6).any(|w| w == b"secret"), "stripped");
}

/// GIVEN an encrypted room and a device that is not verified WHEN an image
/// is sent THEN it fails as `device_not_verified` with no event sent, and
/// anything the SDK uploaded first is ciphertext, never the image itself.
#[cfg(windows)]
#[test]
fn given_an_encrypted_room_then_an_image_is_never_uploaded_in_plain() {
    let server = Homeserver::signed_in();
    server.sending_endpoints(200);
    server.upload_endpoint();
    let dir = TempDir::new().unwrap();
    let files = TempDir::new().unwrap();
    let picked = files.path().join("photo.jpg");
    fs::write(&picked, jpeg_with_comment()).unwrap();
    let core = image_core(&server, dir.path(), &picked);
    wait_for("the encrypted room", || {
        value::<RoomList>(call(&core, Call::RoomList {}))
            .rooms
            .iter()
            .any(|room| room.room_id == ROOM)
    });
    let preview = pick_draft(&core, ROOM);
    let queued: PendingMessage = value(call(
        &core,
        Call::SendImage {
            room_id: ROOM.into(),
            handle: preview.handle,
        },
    ));
    assert_eq!(queued.kind, persephone_contracts::PendingKind::Image);
    wait_for("the send to end", || {
        pending(&core, ROOM)[0].state == PendingState::Failed
    });
    assert_eq!(
        pending(&core, ROOM)[0].failure,
        Some(SendFailure::DeviceNotVerified)
    );
    assert!(server.sends().is_empty(), "no event: {:?}", server.sends());
    for upload in server.upload_bodies() {
        assert!(
            !upload.starts_with(&[0xff, 0xd8]),
            "the upload is not a JPEG"
        );
        assert!(
            !upload.windows(8).any(|w| w == &JPEG[2..10]),
            "no plain JPEG bytes"
        );
    }
    let state: StoreState = value(call(&core, Call::LockSession {}));
    assert_eq!(state, StoreState::RestartRequired);
    assert!(
        pending(&core, ROOM).is_empty(),
        "the queued image is dropped"
    );
}

/// GIVEN a signed-in account WHEN another server's public room directory is
/// listed THEN the homeserver is asked for it with the filter, and only a
/// room listed as open to anyone can be joined, through the server that
/// listed it. A room asking to knock or never listed is `not_found` and no
/// join is sent. The homeserver answers a join at once, but the reply waits
/// until sync lists the joined room; meanwhile a second join is
/// `limit_exceeded`. For a listing or a join, a rate limit or a server error
/// is `unavailable`, and a refusal `rejected`.
#[test]
fn given_a_listed_directory_then_only_its_open_rooms_can_be_joined() {
    const DIRECTORY: &str = "/_matrix/client/v3/publicRooms";
    const JOIN: &str = "/_matrix/client/v3/join/";
    let server = Homeserver::signed_in();
    let dir = TempDir::new().unwrap();
    let core = core_with_room(&server, dir.path());
    let _locked = LockOnDrop(&core);
    let list = |since: Option<&str>| {
        call(
            &core,
            Call::PublicRooms {
                server: Some("remote.test".into()),
                filter: Some("rust".into()),
                since: since.map(Into::into),
            },
        )
    };

    server.answer_once(
        "POST",
        "^/_matrix/client/v3/publicRooms$",
        200,
        json!({
            "chunk": [
                {"room_id": "!open:remote.test", "name": "Rust", "num_joined_members": 5,
                 "world_readable": true, "guest_can_join": false, "join_rule": "public"},
                {"room_id": "!knock:remote.test", "num_joined_members": 2,
                 "world_readable": false, "guest_can_join": false, "join_rule": "knock"}
            ],
            "next_batch": "p1",
            "total_room_count_estimate": 2
        }),
    );
    let page: Value = value(list(None));
    assert_eq!(page["rooms"][0]["roomId"], "!open:remote.test");
    assert_eq!(page["rooms"][0]["joinable"], true);
    assert_eq!(page["rooms"][1]["joinable"], false);
    assert_eq!(page["next"], "p1");
    let asked = server.requests_matching(DIRECTORY);
    assert_eq!(asked.len(), 1);
    assert!(asked[0].0.contains("server=remote.test"), "{}", asked[0].0);
    assert_eq!(asked[0].1["filter"]["generic_search_term"], "rust");
    assert_eq!(asked[0].1["limit"], 30);

    for room_id in ["!knock:remote.test", "!never:remote.test"] {
        assert_eq!(
            call(
                &core,
                Call::JoinPublicRoom {
                    room_id: room_id.into()
                }
            ),
            Outcome::Error(ErrorCode::NotFound),
            "{room_id}"
        );
    }
    assert!(
        server.requests_matching(JOIN).is_empty(),
        "no join was sent"
    );

    let joined = Arc::new(AtomicBool::new(false));
    server.runtime.block_on(async {
        Mock::given(method("GET"))
            .and(path("/_matrix/client/v3/sync"))
            .respond_with(JoinedLater {
                live: LiveRoom::default(),
                room: "!open:remote.test",
                joined: joined.clone(),
            })
            .with_priority(1)
            .mount(&server.server)
            .await;
        Mock::given(method("POST"))
            .and(path_regex("^/_matrix/client/v3/join/.+$"))
            .respond_with(JoinReply {
                room: "!open:remote.test",
                lists: None,
            })
            .up_to_n_times(1)
            .with_priority(1)
            .mount(&server.server)
            .await;
    });
    let join = || {
        call(
            &core,
            Call::JoinPublicRoom {
                room_id: "!open:remote.test".into(),
            },
        )
    };
    std::thread::scope(|scope| {
        let first = scope.spawn(join);
        wait_for("the join request", || {
            server.requests_matching(JOIN).len() == 1
        });
        assert_eq!(join(), Outcome::Error(ErrorCode::LimitExceeded));
        // Answered at once; sync does not list the room yet.
        std::thread::sleep(Duration::from_millis(500));
        assert!(
            !first.is_finished(),
            "the reply waits for sync to list the room"
        );
        joined.store(true, Ordering::SeqCst);
        let reply: Value = value(first.join().unwrap());
        assert_eq!(reply, json!({"roomId": "!open:remote.test"}));
    });
    assert!(
        value::<RoomList>(call(&core, Call::RoomList {}))
            .rooms
            .iter()
            .any(|room| room.room_id == "!open:remote.test"),
        "the joined room is listed when the reply comes"
    );
    let joins = server.requests_matching(JOIN);
    assert_eq!(joins.len(), 1, "the second join sent nothing");
    assert!(
        joins[0].0.contains("via=remote.test") || joins[0].0.contains("server_name=remote.test"),
        "joined through the listing server: {}",
        joins[0].0
    );
    server.answer_once(
        "POST",
        "^/_matrix/client/v3/join/.+$",
        429,
        json!({"errcode": "M_UNKNOWN", "error": "a membership change for this room is in progress"}),
    );
    assert_eq!(join(), Outcome::Error(ErrorCode::Unavailable));
    server.answer_once(
        "POST",
        "^/_matrix/client/v3/join/.+$",
        403,
        json!({"errcode": "M_FORBIDDEN", "error": "You are banned from this room"}),
    );
    assert_eq!(join(), Outcome::Error(ErrorCode::Rejected));

    server.answer_once(
        "POST",
        "^/_matrix/client/v3/publicRooms$",
        429,
        json!({"errcode": "M_LIMIT_EXCEEDED", "error": "Too many requests"}),
    );
    assert_eq!(list(Some("p1")), Outcome::Error(ErrorCode::Unavailable));
    server.answer_once(
        "POST",
        "^/_matrix/client/v3/publicRooms$",
        403,
        json!({"errcode": "M_FORBIDDEN", "error": "Federation directory is disabled"}),
    );
    assert_eq!(list(None), Outcome::Error(ErrorCode::Rejected));
    server.answer_once(
        "POST",
        "^/_matrix/client/v3/publicRooms$",
        502,
        json!({"errcode": "M_UNKNOWN", "error": "Bad gateway"}),
    );
    assert_eq!(list(None), Outcome::Error(ErrorCode::Unavailable));
}

/// GIVEN three invitations over federation: one whose invite state shows
/// encryption, a direct one that shows encryption, and a direct one that
/// shows none. WHEN the first is accepted THEN the SDK joins it
/// (`/rooms/{id}/join`), so that it can import the history its inviter
/// shared. WHEN an invite holds the conversation slot THEN accepting the
/// second is `limit_exceeded`, because the SDK's direct mark takes no lock
/// against conversation starts, and nothing is sent for it. WHEN the third
/// is accepted meanwhile THEN the long join (`/join/{id}`) runs without
/// waiting for the invite; another answer is `limit_exceeded`; the
/// homeserver answers at once, but the accept waits until sync lists the
/// room. Once done, the room is listed and marked direct for its inviter
/// on the homeserver's current `m.direct` map, which keeps its other rooms.
#[test]
fn given_invitations_then_only_one_showing_no_encryption_takes_the_long_join() {
    const SECRET: &str = "!secret:remote.test";
    const SECRET_DM: &str = "!secretdm:remote.test";
    const BIG: &str = "!big:remote.test";
    const LONG_JOIN: &str = "/_matrix/client/v3/join/";
    const INVITE: &str = "/_matrix/client/v3/rooms/";
    let encrypted = || json!([{"type":"m.room.encryption","state_key":"","sender":INVITER,"content":{"algorithm":"m.megolm.v1.aes-sha2"}}]);
    let server = Homeserver::signed_in();
    let dir = TempDir::new().unwrap();
    let secret_joined = Arc::new(AtomicBool::new(false));
    let big_joined = Arc::new(AtomicBool::new(false));
    server.runtime.block_on(async {
        Mock::given(method("GET"))
            .and(path("/_matrix/client/v3/sync"))
            .respond_with(Invitations {
                live: LiveRoom {
                    plain: true,
                    ..LiveRoom::default()
                },
                invitations: vec![
                    Invitation {
                        room: SECRET,
                        state: encrypted(),
                        direct: false,
                        joined: secret_joined.clone(),
                    },
                    Invitation {
                        room: SECRET_DM,
                        state: encrypted(),
                        direct: true,
                        joined: Arc::new(AtomicBool::new(false)),
                    },
                    Invitation {
                        room: BIG,
                        state: json!([]),
                        direct: true,
                        joined: big_joined.clone(),
                    },
                ],
            })
            .with_priority(1)
            .mount(&server.server)
            .await;
        Mock::given(method("POST"))
            .and(path_regex(r"^/_matrix/client/v3/rooms/[^/]+/join$"))
            .respond_with(JoinReply {
                room: SECRET,
                lists: Some(secret_joined.clone()),
            })
            .up_to_n_times(1)
            .with_priority(1)
            .mount(&server.server)
            .await;
        Mock::given(method("POST"))
            .and(path_regex(r"^/_matrix/client/v3/join/.+$"))
            .respond_with(JoinReply {
                room: BIG,
                lists: None,
            })
            .up_to_n_times(1)
            .with_priority(1)
            .mount(&server.server)
            .await;
        // `PLAIN` has no encryption event, as the SDK asks before an invite.
        Mock::given(method("GET"))
            .and(path_regex(
                r"^/_matrix/client/v3/rooms/[^/]+/state/m\.room\.encryption/?$",
            ))
            .respond_with(
                ResponseTemplate::new(404)
                    .set_body_json(json!({"errcode": "M_NOT_FOUND", "error": "not found"})),
            )
            .mount(&server.server)
            .await;
        Mock::given(method("POST"))
            .and(path_regex(r"^/_matrix/client/v3/rooms/[^/]+/invite$"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({}))
                    .set_delay(Duration::from_secs(3)),
            )
            .mount(&server.server)
            .await;
        Mock::given(method("GET"))
            .and(path_regex(
                r"^/_matrix/client/v3/user/[^/]+/account_data/m\.direct$",
            ))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({"@dave:remote.test": ["!old:remote.test"]})),
            )
            .mount(&server.server)
            .await;
        Mock::given(method("PUT"))
            .and(path_regex(
                r"^/_matrix/client/v3/user/[^/]+/account_data/m\.direct$",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
            .mount(&server.server)
            .await;
    });
    let core = core_with_room(&server, dir.path());
    let _locked = LockOnDrop(&core);
    wait_for("the invitations", || {
        value::<Value>(call(&core, Call::InviteList {}))["invites"]
            .as_array()
            .is_some_and(|invites| invites.len() == 3)
    });
    // `requests_matching` gives `path?query`; compare the path only.
    let ending = |prefix: &str, end: &str| {
        server
            .requests_matching(prefix)
            .into_iter()
            .filter(|(path, _)| {
                path.split('?')
                    .next()
                    .is_some_and(|path| path.ends_with(end))
            })
            .count()
    };
    let answer = |room: &str, accept: bool| {
        let room_id = room.to_owned();
        call(
            &core,
            if accept {
                Call::AcceptInvite { room_id }
            } else {
                Call::DeclineInvite { room_id }
            },
        )
    };

    assert_eq!(answer(SECRET, true), Outcome::Ok(Value::Null));
    assert_eq!(ending(INVITE, "/join"), 1, "the SDK joined");
    assert!(
        server.requests_matching(LONG_JOIN).is_empty(),
        "no long join for a room that shows encryption"
    );

    std::thread::scope(|scope| {
        let invite = scope.spawn(|| {
            call(
                &core,
                Call::InviteUser {
                    room_id: PLAIN.into(),
                    user_id: "@dave:remote.test".into(),
                },
            )
        });
        wait_for("the invite request", || {
            ending(INVITE, "/invite") == 1 || invite.is_finished()
        });
        if invite.is_finished() {
            panic!("the invite ended: {:?}", invite.join().unwrap());
        }
        assert_eq!(
            answer(SECRET_DM, true),
            Outcome::Error(ErrorCode::LimitExceeded),
            "the SDK's direct mark waits for conversation starts"
        );
        assert_eq!(ending(INVITE, "/join"), 1, "nothing was sent for it");

        let big = scope.spawn(|| answer(BIG, true));
        wait_for("the long join", || {
            server.requests_matching(LONG_JOIN).len() == 1
        });
        assert!(
            !invite.is_finished(),
            "the long join did not wait for the invite"
        );
        assert_eq!(answer(BIG, false), Outcome::Error(ErrorCode::LimitExceeded));
        // Answered at once; sync does not list the room yet.
        std::thread::sleep(Duration::from_millis(500));
        assert!(
            !big.is_finished(),
            "the accept waits for sync to list the room"
        );
        big_joined.store(true, Ordering::SeqCst);
        assert_eq!(big.join().unwrap(), Outcome::Ok(Value::Null));
        assert_eq!(
            invite.join().unwrap(),
            Outcome::Ok(json!({"kind": "invited"}))
        );
    });
    assert!(
        value::<RoomList>(call(&core, Call::RoomList {}))
            .rooms
            .iter()
            .any(|room| room.room_id == BIG),
        "the joined room is listed when the reply comes"
    );
    assert_eq!(
        server.direct_writes(),
        [json!({"@dave:remote.test": ["!old:remote.test"], INVITER: [BIG]})],
        "marked direct once, on the homeserver's map"
    );
}

/// GIVEN a signed-in account with its room open and three events the
/// homeserver serves by ID (a text message, an event encrypted with a key
/// nobody has, and one whose answer is another event) WHEN the page asks to
/// read loaded events again before any room key arrived THEN it gets no items
/// and no event is fetched. WHEN keys may have arrived (a change of the
/// ignore list marks every open room so, as arriving room keys do) THEN the
/// events are read once, in the order asked, decrypted where possible: the
/// message is a message and the encrypted event stays undecryptable. The
/// mark is used up, so the next call fetches nothing. WHEN the homeserver
/// answers with another event THEN the call is rejected and the mark is put
/// back, so a later call reads again. WHEN an event read fails with a server
/// error THEN that event is left out and the mark is kept; WHEN it fails
/// with not found THEN the event is left out and the mark is used up. WHEN
/// the room is not open THEN it is never marked.
#[test]
fn given_keys_arrived_then_timeline_events_reads_the_asked_events_once() {
    let server = Homeserver::signed_in();
    let encrypted = json!({"type":"m.room.encrypted","room_id":ROOM,"sender":USER,"event_id":"$locked","origin_server_ts":5,"content":{"algorithm":"m.megolm.v1.aes-sha2","ciphertext":"AwgAEgAAAA","sender_key":"c2VuZGVyLWtleQ","device_id":"OTHER","session_id":"no-such-session"}});
    let mut readable = text("$readable", "now readable");
    readable["room_id"] = json!(ROOM);
    let mut other = text("$other", "not the one asked for");
    other["room_id"] = json!(ROOM);
    server.runtime.block_on(async {
        for (name, event) in [
            ("locked", encrypted),
            ("readable", readable),
            ("swapped", other),
        ] {
            Mock::given(method("GET"))
                .and(path_regex(format!(
                    r"^/_matrix/client/v3/rooms/[^/]+/event/(%24|\$){name}$"
                )))
                .respond_with(ResponseTemplate::new(200).set_body_json(event))
                .mount(&server.server)
                .await;
        }
        for (name, status, errcode) in [("busy", 503, "M_UNKNOWN"), ("gone", 404, "M_NOT_FOUND")] {
            Mock::given(method("GET"))
                .and(path_regex(format!(
                    r"^/_matrix/client/v3/rooms/[^/]+/event/(%24|\$){name}$"
                )))
                .respond_with(
                    ResponseTemplate::new(status)
                        .set_body_json(json!({"errcode": errcode, "error": name})),
                )
                .mount(&server.server)
                .await;
        }
        Mock::given(method("PUT"))
            .and(path_regex(
                r"^/_matrix/client/v3/user/[^/]+/account_data/m\.ignored_user_list$",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
            .mount(&server.server)
            .await;
    });
    let fetched = |name: &str| {
        let plain = format!("/event/${name}");
        let encoded = format!("/event/%24{name}");
        server
            .runtime
            .block_on(server.server.received_requests())
            .unwrap_or_default()
            .iter()
            .filter(|request| {
                let path = request.url.path();
                path.ends_with(&plain) || path.ends_with(&encoded)
            })
            .count()
    };
    let dir = TempDir::new().unwrap();
    let core = make_core(dir.path(), Fixed::new(Ok(())));
    sign_in(&core, &server.uri());
    wait_for("sign-in", || {
        core.session().account_status().state == AccountState::SignedIn
    });
    wait_for("the room", || {
        matches!(
            call(
                &core,
                Call::Subscribe {
                    room_id: ROOM.into()
                }
            ),
            Outcome::Ok(_)
        )
    });
    let read = |ids: &[&str]| {
        call(
            &core,
            Call::TimelineEvents {
                room_id: ROOM.into(),
                event_ids: ids.iter().map(|id| (*id).to_owned()).collect(),
            },
        )
    };
    let mark = || {
        assert_eq!(
            call(
                &core,
                Call::SetIgnoredUser {
                    user_id: "@mallory:synthetic.test".into(),
                    ignored: true,
                }
            ),
            Outcome::Ok(Value::Null)
        );
    };

    let page: TimelinePage = value(read(&["$locked", "$readable"]));
    assert_eq!(page.room_id, ROOM);
    assert!(page.items.is_empty(), "no keys arrived: {page:?}");
    assert_eq!(page.next_cursor, None);
    assert_eq!(
        fetched("locked") + fetched("readable"),
        0,
        "nothing fetched"
    );

    mark();
    let page: TimelinePage = value(read(&["$locked", "$readable"]));
    assert_eq!(page.next_cursor, None);
    match page.items.as_slice() {
        [
            TimelineItem::Notice {
                event_id: locked,
                notice: NoticeKind::Undecryptable,
                ..
            },
            TimelineItem::Message {
                event_id: message,
                body,
                ..
            },
        ] => {
            assert_eq!(locked, "$locked");
            assert_eq!(message, "$readable");
            assert_eq!(body, "now readable");
        }
        other => panic!("{other:?}"),
    }
    assert_eq!((fetched("locked"), fetched("readable")), (1, 1));

    let page: TimelinePage = value(read(&["$locked", "$readable"]));
    assert!(page.items.is_empty(), "the mark was used up");
    assert_eq!((fetched("locked"), fetched("readable")), (1, 1));

    mark();
    assert_eq!(read(&["$swapped"]), Outcome::Error(ErrorCode::Rejected));
    let page: TimelinePage = value(read(&["$readable"]));
    assert_eq!(page.items.len(), 1, "the failed read put the mark back");
    assert_eq!(fetched("readable"), 2);

    mark();
    let page: TimelinePage = value(read(&["$busy", "$readable"]));
    assert_eq!(page.items.len(), 1, "the busy event is left out: {page:?}");
    let page: TimelinePage = value(read(&["$busy", "$readable"]));
    assert_eq!(page.items.len(), 1, "a server error kept the mark");
    assert_eq!((fetched("busy"), fetched("readable")), (2, 4));

    mark();
    let page: TimelinePage = value(read(&["$gone", "$readable"]));
    assert_eq!(
        page.items.len(),
        1,
        "the missing event is left out: {page:?}"
    );
    let page: TimelinePage = value(read(&["$gone", "$readable"]));
    assert!(page.items.is_empty(), "not found used up the mark");
    assert_eq!((fetched("gone"), fetched("readable")), (1, 5));

    assert_eq!(
        call(
            &core,
            Call::Unsubscribe {
                room_id: ROOM.into()
            }
        ),
        Outcome::Ok(Value::Null)
    );
    mark();
    let page: TimelinePage = value(read(&["$readable"]));
    assert!(page.items.is_empty(), "a room not open is never marked");
    assert_eq!(fetched("readable"), 5);
}

/// GIVEN an open room marked after keys arrived WHEN a reread event is an
/// edit whose original message the homeserver answers only after the
/// projection's time limit THEN the read is `unavailable` and the mark is
/// kept, so the next call reads again.
#[test]
fn given_a_slow_edit_original_then_the_reread_is_unavailable_and_the_mark_is_kept() {
    let server = Homeserver::signed_in();
    let mut edit = edit_of("$edit", USER, "$slow", "changed");
    edit["room_id"] = json!(ROOM);
    let mut readable = text("$readable", "now readable");
    readable["room_id"] = json!(ROOM);
    let mut slow = text("$slow", "original");
    slow["room_id"] = json!(ROOM);
    server.runtime.block_on(async {
        for (name, event, delay) in [
            ("edit", edit, Duration::ZERO),
            ("readable", readable, Duration::ZERO),
            // Past the 10 s projection limit, within the 30 s request timeout.
            ("slow", slow, Duration::from_secs(15)),
        ] {
            Mock::given(method("GET"))
                .and(path_regex(format!(
                    r"^/_matrix/client/v3/rooms/[^/]+/event/(%24|\$){name}$"
                )))
                .respond_with(
                    ResponseTemplate::new(200)
                        .set_body_json(event)
                        .set_delay(delay),
                )
                .mount(&server.server)
                .await;
        }
        Mock::given(method("PUT"))
            .and(path_regex(
                r"^/_matrix/client/v3/user/[^/]+/account_data/m\.ignored_user_list$",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
            .mount(&server.server)
            .await;
    });
    let dir = TempDir::new().unwrap();
    let core = make_core(dir.path(), Fixed::new(Ok(())));
    sign_in(&core, &server.uri());
    wait_for("sign-in", || {
        core.session().account_status().state == AccountState::SignedIn
    });
    wait_for("the room", || {
        matches!(
            call(
                &core,
                Call::Subscribe {
                    room_id: ROOM.into()
                }
            ),
            Outcome::Ok(_)
        )
    });
    let read = |ids: &[&str]| {
        call(
            &core,
            Call::TimelineEvents {
                room_id: ROOM.into(),
                event_ids: ids.iter().map(|id| (*id).to_owned()).collect(),
            },
        )
    };
    assert_eq!(
        call(
            &core,
            Call::SetIgnoredUser {
                user_id: "@mallory:synthetic.test".into(),
                ignored: true,
            }
        ),
        Outcome::Ok(Value::Null)
    );

    let started = Instant::now();
    assert_eq!(read(&["$edit"]), Outcome::Error(ErrorCode::Unavailable));
    assert!(
        started.elapsed() < Duration::from_secs(14),
        "the limit ended the read, not the answer: {:?}",
        started.elapsed()
    );
    let page: TimelinePage = value(read(&["$readable"]));
    assert_eq!(page.items.len(), 1, "the mark was kept: {page:?}");
}

/// GIVEN a signed-in account WHEN the page asks to read events again with
/// no IDs, too many, a repeated or malformed ID, or a malformed room ID THEN
/// the core refuses it before any request.
#[test]
fn given_bad_arguments_then_timeline_events_is_refused() {
    let server = Homeserver::signed_in();
    let dir = TempDir::new().unwrap();
    let core = make_core(dir.path(), Fixed::new(Ok(())));
    sign_in(&core, &server.uri());
    wait_for("sign-in", || {
        core.session().account_status().state == AccountState::SignedIn
    });
    let many: Vec<String> = (0..=persephone_core_protocol::MAX_TIMELINE_EVENTS)
        .map(|n| format!("$e{n}"))
        .collect();
    for (room_id, event_ids) in [
        (ROOM, Vec::new()),
        (ROOM, many),
        (ROOM, vec!["$a".to_owned(), "$a".to_owned()]),
        (ROOM, vec!["not-an-event-id".to_owned()]),
        ("room", vec!["$a".to_owned()]),
    ] {
        assert_eq!(
            call(
                &core,
                Call::TimelineEvents {
                    room_id: room_id.into(),
                    event_ids: event_ids.clone(),
                }
            ),
            Outcome::Error(ErrorCode::InvalidArgument),
            "{room_id} {event_ids:?}"
        );
    }
}

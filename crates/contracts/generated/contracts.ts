export type StoreState = "not_configured" | "protected" | "locked" | "locking" | "unlocking" | "lock_failed" | "restart_required" | "key_missing" | "key_unreadable" | "secret_rejected" | "key_rejected" | "profile_in_use" | "store_unavailable" | "unsupported" | "no_session_bus" | "no_secret_service" | "no_default_keyring" | "no_display" | "keyring_busy";

export type AccountState = "signed_out" | "signing_in" | "signed_in" | "sign_in_failed";

export type SignInError = "cancelled" | "oidc_unavailable" | "invalid_credentials" | "unreachable" | "homeserver_refused" | "unsupported" | "sync_failed" | "session_not_revoked" | "session_ended" | "username_taken" | "invalid_username" | "username_reserved" | "registration_disabled" | "token_rejected" | "weak_password" | "unsupported_registration" | "rate_limited" | "failed";

export type AccountStatus = { state: AccountState, 
/**
 * The signed-in Matrix user ID, at most 255 bytes.
 */
userId: string | null, error: SignInError | null, 
/**
 * The homeserver refused this account's presence choice with a lasting
 * client error, such as 403 where presence is turned off, so it is not
 * shared until the setting changes (ADR-0057). False when not signed
 * in. A rate limit is not a refusal. No server text is carried.
 */
presenceRefused: boolean, };

export type AppStatus = { 
/**
 * The application version, from the desktop crate's manifest.
 */
version: string, 
/**
 * The commit the core was built from: its first 12 hex digits, or
 * "unknown". It does not show uncommitted changes.
 */
revision: string, 
/**
 * The current development milestone, e.g. "P1".
 */
milestone: string, store: StoreState, account: AccountStatus, };

export type IdentityState = "unknown" | "none" | "unverified" | "verified";

export type RecoveryState = "unknown" | "disabled" | "incomplete" | "enabled";

export type SecurityOperation = "idle" | "waiting_for_password" | "waiting_for_recovery_key" | "waiting_for_passphrase" | "waiting_for_confirmation" | "working";

export type SecurityError = "cancelled" | "unsupported" | "invalid_password" | "identity_exists" | "wrong_recovery_key" | "backup_exists_on_server" | "backup_key_unavailable" | "recovery_key_not_shown" | "unreachable" | "contact_has_no_identity" | "cannot_sign_contacts" | "not_direct_room" | "cannot_sign_devices" | "device_not_found" | "recovery_key_not_saved" | "passphrase_rejected" | "profile_unavailable" | "failed";

export type VerificationPhase = "incoming" | "waiting" | "compare" | "confirmed" | "done" | "cancelled";

export type SasEmoji = { symbol: string, description: string, };

export type VerificationView = { flowId: string, phase: VerificationPhase, 
/**
 * Seven emoji once they can be compared, otherwise empty.
 */
emoji: Array<SasEmoji>, 
/**
 * The other device's name as it reported it (untrusted, projected).
 */
otherDevice: string | null, 
/**
 * The contact's user ID when this verifies another person (untrusted,
 * projected); none when it verifies this device.
 */
contact: string | null, };

export type SecurityStatus = { identity: IdentityState, recovery: RecoveryState, operation: SecurityOperation, error: SecurityError | null, verification: VerificationView | null, 
/**
 * This device can set up recovery alone (it holds the private keys of a
 * published identity whose recovery is not set up).
 */
canSetUpRecovery: boolean, 
/**
 * This verified device holds the account's private keys, but cannot use
 * a key backup: the homeserver's backup has a key it lacks, or recovery
 * is incomplete. It may delete that backup and start a new one, after a
 * confirmation in the core's own window (ADR-0040).
 */
canStartNewBackup: boolean, 
/**
 * The local profile asks for a passphrase before it opens (ADR-0050).
 * Off by default.
 */
profilePassphrase: boolean, };

export type CallUnavailable = "unsupported_platform" | "not_joined" | "not_encrypted" | "not_permitted" | "no_call_server" | "call_server_unsupported" | "server_unreachable";

export type CallReadiness = { available: boolean, 
/**
 * Why not, when `available` is false.
 */
reason: CallUnavailable | null, 
/**
 * Other devices in this room's call, at most [`CALL_PARTICIPANTS_MAX`].
 * Reported also when the call is unavailable.
 */
activeMembers: number, };

export type CallPhase = "idle" | "joining" | "active" | "ended";

export type CallParticipant = { userId: string, deviceId: string, speaking: boolean, 
/**
 * The call is connected to the call server it publishes to: the own
 * one, or another one the user agreed to connect to (ADR-0054).
 * Otherwise it cannot be heard or seen.
 */
reachable: boolean, 
/**
 * This device holds a key for it. Without one it cannot be heard.
 */
keyed: boolean, 
/**
 * It shares its screen (ADR-0053). The sender's label is only a
 * display hint; shown as text.
 */
sharing: boolean, 
/**
 * Its microphone is muted, or it sends no sound (ADR-0059). Its own
 * claim: shown as a hint only.
 */
muted: boolean, 
/**
 * It said it is deafened: it hears nobody (ADR-0071). Its own claim:
 * shown as a hint only.
 */
deafened: boolean, };

export type CallParticipantLevel = { userId: string, deviceId: string, level: number, };

export type CallStatsLimit = "none" | "cpu" | "bandwidth" | "other";

export type CallStatsAudioSent = { 
/**
 * 0 to [`CALL_SOUND_LEVEL_MAX`].
 */
level: number, 
/**
 * Kbit/s, at most [`CALL_STATS_KBPS_MAX`].
 */
bitrateKbps: number | null, packetsSent: number, 
/**
 * Packets the far end reports lost.
 */
packetsLost: number | null, 
/**
 * Milliseconds, at most [`CALL_STATS_MS_MAX`].
 */
jitterMs: number | null, rttMs: number | null, };

export type CallStatsVideoSent = { 
/**
 * At most [`CALL_STATS_FPS_MAX`].
 */
fps: number, 
/**
 * At most [`CALL_STATS_SIDE_MAX`] each.
 */
width: number, height: number, bitrateKbps: number | null, limit: CallStatsLimit, packetsLost: number | null, };

export type CallStatsAudioReceived = { 
/**
 * 0 to [`CALL_SOUND_LEVEL_MAX`].
 */
level: number, bitrateKbps: number | null, packetsReceived: number, packetsLost: number, jitterMs: number, 
/**
 * The share of the last second's samples that WebRTC made up, 0 to 100.
 */
concealedPercent: number | null, };

export type CallStatsVideoReceived = { fps: number, width: number, height: number, bitrateKbps: number | null, 
/**
 * Frames dropped each second, at most [`CALL_STATS_FPS_MAX`].
 */
droppedFps: number | null, packetsLost: number, };

export type CallStatsParticipant = { userId: string, deviceId: string, audio: CallStatsAudioReceived | null, video: CallStatsVideoReceived | null, };

export type CallStatsConnection = { connection: number, 
/**
 * The bandwidth that WebRTC estimates for sending, kbit/s.
 */
outgoingKbps: number | null, 
/**
 * Everything sent and received on the connection, kbit/s.
 */
sendKbps: number | null, receiveKbps: number | null, rttMs: number | null, };

export type CallStats = { microphone: CallStatsAudioSent | null, camera: CallStatsVideoSent | null, screen: CallStatsVideoSent | null, 
/**
 * At most [`CALL_PARTICIPANTS_MAX`], each device once.
 */
participants: Array<CallStatsParticipant>, 
/**
 * At most [`CALL_STATS_CONNECTIONS_MAX`], each connection once.
 */
connections: Array<CallStatsConnection>, };

export type CallDeviceTestKind = "microphone" | "speaker" | "camera";

export type CallDeviceTestState = "idle" | "starting" | "running" | "done" | "not_found" | "denied" | "unsupported" | "unavailable" | "in_call" | "failed";

export type CallDeviceTestStatus = { 
/**
 * Numbers the tests, so the page can stop the one it started
 * (`call_device_test_stop`). 0 for no test and for a refusal.
 */
id: number, test: CallDeviceTestKind | null, state: CallDeviceTestState, stream: number, 
/**
 * The worker refused the camera test's video effect (ADR-0068), so the
 * test shows the camera without it. The worker answers after the
 * command that set the effect, so this comes later than its reply.
 * False for other tests and once the test has ended.
 */
effectRefused: boolean, };

export type CallEnd = "left" | "connection_failed" | "audio_device" | "containment" | "worker_stopped" | "worker_crashed" | "membership_lost" | "keys_unavailable" | "session_ended" | "internal" | "device_not_found" | "alone";

export type CallJoinError = "already_in_call" | "not_joined" | "not_encrypted" | "no_call_server" | "call_server_unsupported" | "declined" | "unsupported_platform" | "containment" | "no_worker" | "no_delayed_events" | "membership" | "not_permitted" | "call_server" | "keys" | "proxy_unreadable" | "device_setting_unreadable";

export type CallCamera = "off" | "starting" | "on" | "not_found" | "unavailable" | "effect_unavailable";

export type CallScreen = "off" | "starting" | "on" | "not_found" | "unavailable" | "refused";

export type CallParticipantRef = { userId: string, deviceId: string, };

export type CallVideoTile = { 
/**
 * 0 to 5.
 */
tile: number, participant: CallParticipantRef | null, own: boolean, 
/**
 * The tile's stream number. It changes when the tile starts showing a
 * new stream; `call_video_frame` gives pictures of this stream only.
 * At most 2^53 - 1, so the page holds it exactly.
 */
stream: number, };

export type CallDeviceChange = "not_found" | "unsupported" | "kept" | "failed";

export type CallStatus = { phase: CallPhase, roomId: string | null, 
/**
 * The microphone is muted. Always true while `deafened`.
 */
muted: boolean, 
/**
 * All remote call audio is off and the microphone is muted (ADR-0055).
 */
deafened: boolean, 
/**
 * The playout volume of the call, 0 to [`CALL_VOLUME_MAX`] percent. 100
 * when there is no call.
 */
volume: number, 
/**
 * At most [`CALL_PARTICIPANTS_MAX`], other devices only.
 */
participants: Array<CallParticipant>, 
/**
 * Set while `phase` is `ended`.
 */
ended: CallEnd | null, 
/**
 * Set when this reply refuses a join.
 */
joinError: CallJoinError | null, camera: CallCamera, 
/**
 * The own screen share (ADR-0053).
 */
screen: CallScreen, 
/**
 * The active video tiles, at most [`CALL_VIDEO_TILES_MAX`].
 */
video: Array<CallVideoTile>, 
/**
 * The other member of a direct chat declined this call's ring
 * (ADR-0052). The call goes on until the user leaves.
 */
ringDeclined: boolean, 
/**
 * The last change of the microphone or speaker during this call failed
 * (ADR-0059). After `not_found`, `unsupported` and `kept` the call keeps
 * the devices it had. After `failed` the microphone may be the new one and
 * the sound may have stopped. Null after a change that worked, and
 * before any.
 */
deviceChange: CallDeviceChange | null, 
/**
 * The last video effect change during this call could not run here
 * (ADR-0068); the call keeps the effect it had. False after a change
 * that applied, and before any.
 */
effectRefused: boolean, 
/**
 * The page mirrors the own preview (ADR-0068): the saved choice of the
 * call device record. True when idle, and in a status from before the
 * choice existed.
 */
mirror: boolean, 
/**
 * The automatic microphone level of the call (ADR-0062): the saved
 * choice at the join, then each change. True when idle, and in a status
 * from before the call window set the gain.
 */
autoLevel: boolean, 
/**
 * The manual microphone gain of the call in percent, 0 to
 * [`CALL_MIC_GAIN_MAX`] in steps of [`CALL_MIC_GAIN_STEP`]
 * (ADR-0062): the saved choice at the join, then each change. 100 when
 * idle, and in a status from before the call window set the gain.
 */
micGain: number, 
/**
 * Strong noise suppression in the call (ADR-0074): the saved choice at
 * the join, then each change. True when idle, and in a status from
 * before the choice existed.
 */
strongNoise: boolean, };

export type CallIntent = "audio" | "video";

export type CallRingKind = "direct" | "room";

export type CallRing = { 
/**
 * A number the core gives each ring, so a new ring with the same room
 * and caller can be told apart. It names nothing in Matrix.
 */
ringId: number, roomId: string, caller: string, kind: CallRingKind, intent: CallIntent, secondsLeft: number, };

export type CallRings = { rings: Array<CallRing>, };

export type CallDevice = { id: string, name: string, };

export type CallBackground = "none" | "blur" | "dusk" | "sea" | "forest" | "studio";

export type CallColourFilter = "none" | "greyscale" | "warm" | "cool" | "brighten";

export type CallVideoEffect = { background: CallBackground, blur: number, filter: CallColourFilter, };

export type CallVideoQuality = "auto" | "480p" | "720p" | "1080p" | "1440p";

export type CallDevices = { supported: boolean, recording: Array<CallDevice>, playout: Array<CallDevice>, cameras: Array<CallDevice>, selectedRecording: string | null, selectedPlayout: string | null, selectedCamera: string | null, volume: number, autoLevel: boolean, micGain: number, strongNoise: boolean, 
/**
 * The saved video effect of the own camera (ADR-0068). No effect when
 * nothing is saved.
 */
effect: CallVideoEffect, 
/**
 * The own camera's preview is shown mirrored (ADR-0068). On when
 * nothing is saved, as before the choice existed. Others always see
 * the picture as it is.
 */
mirror: boolean, 
/**
 * The saved send resolution of the own camera (ADR-0070). Auto when
 * nothing is saved.
 */
videoQuality: CallVideoQuality, 
/**
 * Whether this build can run the background effects that need the
 * person mask: blur and pictures (ADR-0068). The page offers them only
 * when it is true.
 */
backgroundEffects: boolean, unreadable: boolean, };

export type ContactTrust = "unknown" | "no_identity" | "unverified" | "verified" | "changed" | "verified_changed";

export type ContactStatus = { roomId: string, 
/**
 * Untrusted, projected like a name.
 */
userId: string, trust: ContactTrust, };

export type IdentityChange = { 
/**
 * A valid Matrix user ID (printable ASCII, at most 255 bytes), so the
 * page can name it back to the core; untrusted text all the same.
 */
userId: string, 
/**
 * This account had verified the old identity.
 */
wasVerified: boolean, };

export type RoomIdentityChanges = { roomId: string, changes: Array<IdentityChange>, 
/**
 * More members changed than are listed.
 */
truncated: boolean, };

export type RoomEncryption = "encrypted" | "not_encrypted" | "unknown";

export type RoomSummary = { roomId: string, displayName: string | null, 
/**
 * u32 caps this count below JavaScript's exact-integer limit.
 */
unreadCount: number, encryption: RoomEncryption, 
/**
 * In a direct-message room with one other person, that person's user ID
 * (untrusted, projected like a name). Otherwise none.
 */
contact: string | null, 
/**
 * Names the room's current picture (`m.room.avatar`) without saying
 * where it is: [`PICTURE_ID_BYTES`] lowercase hex characters that change
 * when the picture changes. None when the room has no picture. The page
 * loads the picture only through `load_room_picture` (ADR-0041).
 */
pictureId: string | null, 
/**
 * Another device is in this room's call now (ADR-0052). A flag only:
 * no names.
 */
hasCall: boolean, 
/**
 * The contact's presence, as their homeserver last reported it
 * (ADR-0057). None when there is no contact, or it is not known.
 */
contactPresence: PresenceStatus | null, };

export type PendingState = "queued" | "sending" | "sent" | "failed" | "unknown";

export type SendFailure = "confirmation_required" | "device_not_verified" | "identity_changed" | "not_joined" | "rejected" | "failed";

export type PendingKind = "text" | "image" | "edit" | "file";

export type PendingMessage = { localId: number, roomId: string, kind: PendingKind, body: string, state: PendingState, eventId: string | null, failure: SendFailure | null, 
/**
 * When it was queued on this device, by this computer's clock.
 */
queuedAt: number, };

export type RoomList = { rooms: Array<RoomSummary>, truncated: boolean, };

export type RoomDraft = { body: string, replyTo: string | null, };

export type RoomPreference = { roomId: string, favourite: boolean, section: string | null, };

export type RoomPreferences = { rooms: Array<RoomPreference>, };

export type LocalSearchHit = { roomId: string, eventId: string, sender: string, body: string, };

export type LocalSearchResults = { results: Array<LocalSearchHit>, truncated: boolean, scanned: number, };

export type LocalSearchFilters = { sender: string | null, fromMs: number | null, beforeMs: number | null, };

export type FocusedTimeline = { page: TimelinePage, eventId: string, };

export type PinnedMessages = { roomId: string, eventIds: Array<string>, items: Array<TimelineItem>, canManage: boolean, truncated: boolean, };

export type AttachmentKind = "all" | "images" | "files";

export type AttachmentPage = { roomId: string, items: Array<TimelineItem>, nextCursor: string | null, scanned: number, partial: boolean, };

export type SyncMode = "unknown" | "sliding" | "classic";

export type ConnectionHealth = { accountState: AccountState, storeState: StoreState, syncMode: SyncMode, lastAttemptAt: number | null, lastSuccessAt: number | null, consecutiveFailures: number, retryDelayMs: number, lastError: SignInError | null, };

export type IgnoredUsers = { users: Array<string>, truncated: boolean, };

export type InviteSummary = { roomId: string, 
/**
 * The room's name, from the invitation's room state, if it has one.
 */
roomName: string | null, 
/**
 * Whether the inviter marked it as a direct-message invitation.
 */
direct: boolean, 
/**
 * The user ID of whoever sent the invitation, when the invitation says.
 */
inviter: string | null, 
/**
 * The inviter's display name in that room, if they set one.
 */
inviterName: string | null, };

export type InviteList = { invites: Array<InviteSummary>, truncated: boolean, };

export type ConversationStart = { "kind": "existing", roomId: string, } | { "kind": "created", roomId: string, } | { "kind": "no_identity", } | { "kind": "refused", };

export type RoomCreation = { "kind": "created", roomId: string, } | { "kind": "no_identity", userId: string, } | { "kind": "refused", };

export type RoomInvite = { "kind": "invited", } | { "kind": "no_identity", } | { "kind": "refused", };

export type JoinRule = "invite" | "knock" | "public" | "restricted" | "knock_restricted" | "private" | "other";

export type HistoryVisibility = "invited" | "joined" | "shared" | "world_readable" | "other";

export type RoomNotifications = "default" | "all" | "mentions" | "mute";

export type LevelKey = "users_default" | "events_default" | "state_default" | "invite" | "kick" | "ban" | "redact" | "notify_room" | "name" | "topic" | "avatar" | "canonical_alias" | "join_rules" | "history_visibility" | "guest_access" | "encryption" | "power_levels" | "server_acl" | "tombstone" | "pinned_events" | "join_calls";

export type RoomLevel = { key: LevelKey, level: number, };

export type RoomPermissions = { name: boolean, topic: boolean, 
/**
 * The main and published addresses.
 */
canonicalAlias: boolean, joinRules: boolean, historyVisibility: boolean, guestAccess: boolean, encryption: boolean, powerLevels: boolean, invite: boolean, kick: boolean, ban: boolean, };

export type RoomSettings = { roomId: string, name: string | null, 
/**
 * Line breaks kept, like a message body.
 */
topic: string | null, 
/**
 * The main address (`m.room.canonical_alias`).
 */
canonicalAlias: string | null, 
/**
 * The other published addresses.
 */
altAliases: Array<string>, 
/**
 * Addresses on this account's homeserver that lead to the room; none
 * when the homeserver did not say.
 */
localAliases: Array<string> | null, joinRule: JoinRule, historyVisibility: HistoryVisibility, 
/**
 * Guests (accounts without a password) may join.
 */
guestAccess: boolean, encryption: RoomEncryption, 
/**
 * Listed in this homeserver's public room directory; none when the
 * homeserver did not say.
 */
published: boolean | null, 
/**
 * Untrusted, projected like a name.
 */
roomVersion: string | null, 
/**
 * Marked as a direct-message room.
 */
direct: boolean, notifications: RoomNotifications, 
/**
 * Every [`LevelKey`], in [`LevelKey::ALL`] order, with the level now in
 * effect.
 */
levels: Array<RoomLevel>, 
/**
 * This account's level; none for a creator of a room whose version
 * gives creators every permission.
 */
ownLevel: number | null, may: RoomPermissions, };

export type Membership = "join" | "invite" | "knock" | "ban";

export type RoomMember = { 
/**
 * The member's ID unchanged when it is valid, visible ASCII; otherwise
 * projected, and every `can` field is false.
 */
userId: string, displayName: string | null, membership: Membership, 
/**
 * None for a creator with every permission.
 */
level: number | null, 
/**
 * This account.
 */
own: boolean, 
/**
 * Hints for the page, by the room's power levels.
 */
canKick: boolean, canBan: boolean, canUnban: boolean, canChangeLevel: boolean, };

export type RoomMembers = { roomId: string, members: Array<RoomMember>, 
/**
 * More members matched than are listed.
 */
truncated: boolean, };

export type RoomChange = { "kind": "name", name: string, } | { "kind": "topic", topic: string, } | { "kind": "join_rule", rule: JoinRule, } | { "kind": "history_visibility", visibility: HistoryVisibility, } | { "kind": "guest_access", allowed: boolean, } | { "kind": "encryption", } | { "kind": "published", published: boolean, } | { "kind": "add_alias", alias: string, } | { "kind": "remove_alias", alias: string, } | { "kind": "canonical_alias", alias: string | null, altAliases: Array<string>, } | { "kind": "level", key: LevelKey, level: number, } | { "kind": "member_level", userId: string, level: number, } | { "kind": "kick", userId: string, } | { "kind": "ban", userId: string, } | { "kind": "unban", userId: string, } | { "kind": "notifications", mode: RoomNotifications, } | { "kind": "leave", };

export type DisplayName = { displayName: string | null, };

export type DeviceSummary = { deviceId: string, displayName: string | null, 
/**
 * When the homeserver last saw the device, by the homeserver's clock.
 */
lastSeen: number | null, 
/**
 * This device.
 */
current: boolean, 
/**
 * Whether this account's cross-signing identity signed the device, as
 * this device's store knows it.
 */
verified: boolean, };

export type DeviceList = { devices: Array<DeviceSummary>, truncated: boolean, };

export type ProxySetting = { proxy: string | null, };

export type DiagnosticsStatus = { on: boolean, full: boolean, 
/**
 * Writing to the file failed (a full disk, a lost drive) since the log
 * was last turned on: the file may end early, and nothing more is
 * written until the log is turned off and on again.
 */
failed: boolean, available: boolean, path: string | null, };

export type AppMenuState = "unavailable" | "provided" | "absent" | "added" | "outdated";

export type AppMenuStatus = { state: AppMenuState, };

export type HomeserverFound = { homeserver: string, fromWellKnown: boolean, };

export type NewSession = { deviceId: string, displayName: string | null, };

export type NewSessions = { sessions: Array<NewSession>, truncated: boolean, };

export type ModuleSignature = "valid" | "unsigned" | "invalid" | "not_checked";

export type ModuleReason = "signer" | "preloaded" | "user_writable" | "outside_system" | "no_file";

export type DisplaySession = "wayland" | "x11" | "unknown";

export type ModuleProcess = "core" | "ui" | "web_view";

export type ModuleScanState = "pending" | "ready" | "unsupported";

export type ThirdPartyModule = { 
/**
 * Opaque acknowledgement key, at most `MAX_MODULE_ID_BYTES`.
 */
id: string, fileName: string, 
/**
 * The full path, at most `MAX_MODULE_PATH_BYTES`, cut with "…".
 */
path: string, 
/**
 * The verified signer's simple name. Only for `Valid`; otherwise null.
 */
signer: string | null, signature: ModuleSignature, reason: ModuleReason, 
/**
 * The processes it is loaded in: sorted, unique, one to three.
 */
processes: Array<ModuleProcess>, 
/**
 * When this core process first saw it.
 */
firstSeen: number, 
/**
 * The user marked it as reviewed.
 */
acknowledged: boolean, };

export type ThirdPartyModules = { state: ModuleScanState, 
/**
 * Null until the first scan finishes.
 */
scannedAt: number | null, modules: Array<ThirdPartyModule>, truncated: boolean, incomplete: boolean, };

export type TimelineEvents = { joins: boolean, leaves: boolean, 
/**
 * Invitations, declined invitations and withdrawn invitations.
 */
invitations: boolean, 
/**
 * Members removed, banned or unbanned by someone else.
 */
removals: boolean, 
/**
 * Requests to join, withdrawn requests and refused requests.
 */
joinRequests: boolean, displayNames: boolean, profilePictures: boolean, roomName: boolean, topic: boolean, roomPicture: boolean, encryption: boolean, joinRule: boolean, historyVisibility: boolean, 
/**
 * Who may do what (power levels).
 */
permissions: boolean, addresses: boolean, pinnedMessages: boolean, guestAccess: boolean, 
/**
 * Which homeservers may take part (server ACL).
 */
serverAccess: boolean, creation: boolean, upgrades: boolean, 
/**
 * Verification requests and their steps.
 */
verification: boolean, 
/**
 * Calls started, answered, declined and ended, and members joining or
 * leaving a call.
 */
calls: boolean, 
/**
 * Call connection details and call membership updates
 * ([`OtherEvent::CallSignalling`], [`OtherEvent::CallUpdated`]).
 */
callSignalling: boolean, 
/**
 * Polls started and ended, and votes.
 */
polls: boolean, stickers: boolean, locations: boolean, 
/**
 * The rooms of a space, and the spaces of a room.
 */
spaces: boolean, widgets: boolean, 
/**
 * Events of a type this build has no text for. A message of such a
 * type always shows.
 */
otherEvents: boolean, 
/**
 * Deleted messages and events, shown as "Message deleted.", "Poll
 * deleted." and so on.
 */
deletedMessages: boolean, };

export type Theme = "knob_dark" | "knob_light" | "paper_dark" | "paper_light" | "two_tone_dark" | "two_tone_light";

export type PresenceStatus = "online" | "unavailable" | "offline";

export type AccountSettings = { 
/**
 * Enter sends a message; otherwise it starts a new line. On by default.
 */
enterSends: boolean, 
/**
 * The size of message text, in percent of the normal size, from
 * [`TEXT_PERCENT_MIN`] to [`CHAT_TEXT_PERCENT_MAX`]. 100 by default.
 */
chatTextPercent: number, 
/**
 * The size of the rest of the interface, in percent of the normal size,
 * from [`TEXT_PERCENT_MIN`] to [`INTERFACE_TEXT_PERCENT_MAX`]. 100 by
 * default.
 */
interfaceTextPercent: number, 
/**
 * Show a desktop notification (a toast) for a message that notifies
 * under the account's push rules, with the sender and room only, never
 * the text. Off by default.
 */
desktopNotifications: boolean, 
/**
 * Tell the people in a room while this account is typing there
 * (typing notices). Off by default (ADR-0023).
 */
sendTyping: boolean, 
/**
 * Show the people in a room how far this account has read (public
 * read receipts). Off by default; the fully-read marker and a private
 * receipt, which only this account sees, are sent either way
 * (ADR-0023).
 */
sendReadReceipts: boolean, 
/**
 * Lock the profile after this many minutes without keyboard or mouse
 * input on this computer, from 1 to [`IDLE_LOCK_MINUTES_MAX`]; 0 never
 * does. Off (0) by default (ADR-0025).
 */
idleLockMinutes: number, 
/**
 * Desktop notifications name the sender and room; otherwise they say
 * only that a message arrived, and no name leaves the core. On by
 * default (ADR-0022).
 */
notificationNames: boolean, 
/**
 * Load room pictures as soon as rooms are listed; otherwise each is
 * loaded only when the user asks. Loading tells the homeserver, and the
 * server that holds the picture, that this account looked at it. Off by
 * default (ADR-0041).
 */
loadRoomPictures: boolean, 
/**
 * Hide the main window from screenshots, screen recording and screen
 * sharing that use the Windows capture APIs. On by default. Windows only;
 * before Windows 10 version 2004 a capture shows it black (ADR-0045).
 */
captureProtection: boolean, 
/**
 * Which kinds of room changes the timeline shows. All on by default.
 */
timelineEvents: TimelineEvents, 
/**
 * The colours and layout of the interface. Knob, dark by default.
 */
theme: Theme, 
/**
 * Tell the homeserver this account's presence. On by default. When
 * off, no request of this account changes its presence (ADR-0057).
 */
sharePresence: boolean, 
/**
 * The presence this account shares while `share_presence` is on.
 * Online by default.
 */
presence: PresenceStatus, 
/**
 * Ask for attention while the main window does not have the focus: the
 * taskbar button flashes on Windows, the Dock icon bounces on macOS,
 * and the window is marked urgent on Linux. Once for a message that
 * notifies under the push rules, and until the window gets the focus
 * for an incoming call. Nothing leaves the computer. On by default
 * (ADR-0073).
 */
flashTaskbar: boolean, 
/**
 * Play a ringtone in the main window while a direct call rings. On by
 * default (ADR-0073). A room ring follows `room_call_ring` instead.
 */
ringSound: boolean, 
/**
 * Play a short tone when another device joins or leaves the call. On
 * by default (ADR-0073).
 */
callTones: boolean, 
/**
 * Ask in the core's own window before a link in a message opens in the
 * browser. Off by default: the core still accepts only checked `http`
 * and `https` links (ADR-0024 amendment of 2026-12-03).
 */
confirmLinks: boolean, 
/**
 * Show a desktop notification (a toast) when another member starts a
 * call in a room: a call `notification`, not a direct `ring`. On by
 * default (ADR-0052 amendment of 2026-12-03).
 */
roomCallToast: boolean, 
/**
 * Ring in the main window when another member starts a call in a room:
 * the ring prompt and the ringtone. On by default (ADR-0052 amendment
 * of 2026-12-03).
 */
roomCallRing: boolean, };

export type RoomActivity = { typing: Array<string>, readBy: Array<string>, truncated: boolean, };

export type RoomServer = { name: string, members: number, own: boolean, };

export type RoomServers = { servers: Array<RoomServer>, truncated: boolean, };

export type RoomReader = { userId: string, trust: ContactTrust, receiving: number, refused: number, 
/**
 * This account: its other devices read the room too.
 */
own: boolean, 
/**
 * The member's presence, as their homeserver last reported it
 * (ADR-0057). None when it is not known yet.
 */
presence: PresenceStatus | null, };

export type RoomReaders = { readers: Array<RoomReader>, truncated: boolean, };

export type NotificationLevel = "all" | "one_to_one" | "mentions" | "none" | "custom";

export type NotificationSettings = { level: NotificationLevel, };

export type ThreePidMedium = "email" | "msisdn";

export type ThreePid = { medium: ThreePidMedium, address: string, };

export type ThreePidList = { threePids: Array<ThreePid>, truncated: boolean, 
/**
 * The homeserver lets this account add and remove them (its
 * `m.3pid_changes` capability, on unless it says otherwise).
 */
canChange: boolean, 
/**
 * An address is waiting to be confirmed: `add_three_pid` adds it.
 */
pending: ThreePid | null, };

export type AccountChange = "done" | "token_sent" | "cancelled" | "unsupported" | "invalid_password" | "weak_password" | "not_confirmed" | "in_use" | "denied" | "medium_not_supported" | "changes_disabled" | "unsupported_auth" | "nothing_pending" | "rate_limited" | "unreachable" | "failed";

export type ProfileSlot = { slot: number, 
/**
 * The profile open now.
 */
active: boolean, };

export type ProfileList = { profiles: Array<ProfileSlot>, 
/**
 * Whether a free slot is left for `add_profile`.
 */
canAdd: boolean, };

export type UserMatch = { userId: string, 
/**
 * The display name the directory gave, projected like any name.
 */
displayName: string | null, };

export type UserSearch = { users: Array<UserMatch>, truncated: boolean, };

export type PublicRoom = { roomId: string, name: string | null, 
/**
 * The room's main address, such as `#rust:example.org`.
 */
alias: string | null, 
/**
 * Cut short by the core to at most 500 characters.
 */
topic: string | null, 
/**
 * The directory's count of joined members.
 */
members: number, 
/**
 * Anyone, joined or not, may read the room's history.
 */
worldReadable: boolean, 
/**
 * Guest accounts may join.
 */
guestsCanJoin: boolean, 
/**
 * The room lets anyone join, so `join_public_room` may join it. A room
 * that asks to knock, or only lets in members of another room, is not.
 */
joinable: boolean, 
/**
 * This account has already joined the room.
 */
joined: boolean, };

export type PublicRoomPage = { rooms: Array<PublicRoom>, 
/**
 * The token for the next page, or none on the last page.
 */
next: string | null, 
/**
 * The directory's estimate of how many rooms it lists, if it gave one.
 */
total: number | null, };

export type JoinedRoom = { roomId: string, };

export type NoticeKind = "undecryptable" | "withheld" | "untrusted_sender" | "deleted";

export type MembershipChange = "joined" | "left" | "invited" | "invite_rejected" | "invite_withdrawn" | "kicked" | "banned" | "unbanned" | "knocked" | "knock_withdrawn" | "knock_denied";

export type StateChange = { "type": "member", target: string, membership: MembershipChange, } | { "type": "display_name", target: string, name: string | null, } | { "type": "profile_picture", target: string, } | { "type": "name", name: string | null, } | { "type": "topic", topic: string | null, } | { "type": "avatar", } | { "type": "encryption", } | { "type": "join_rule", rule: JoinRule, } | { "type": "history_visibility", visibility: HistoryVisibility, } | { "type": "power_levels", } | { "type": "addresses", } | { "type": "created", } | { "type": "server_acl", } | { "type": "upgraded", } | { "type": "pinned_messages", } | { "type": "guest_access", allowed: boolean, };

export type OtherEvent = "verification_request" | "verification_ready" | "verification_start" | "verification_step" | "verification_cancelled" | "verification_done" | "call_started" | "call_answered" | "call_declined" | "call_ended" | "call_signalling" | "call_joined" | "call_left" | "call_updated" | "poll_started" | "poll_vote" | "poll_ended" | "sticker" | "location" | "location_stopped" | "space_child" | "space_parent" | "widget" | "third_party_invite" | "message" | "event" | "state";

export type TextMark = "strong" | "emphasis" | "strike" | "code";

export type TextSpan = { "kind": "text", text: string, 
/**
 * Each mark at most once.
 */
marks: Array<TextMark>, 
/**
 * The sender's link target, only when `links::checked` in the core
 * accepts it. The page asks the core to open it (ADR-0024).
 */
link: string | null, } | { "kind": "break", };

export type TextListItem = { blocks: Array<TextBlock>, };

export type TextBlock = { "kind": "paragraph", spans: Array<TextSpan>, } | { "kind": "heading", level: number, spans: Array<TextSpan>, } | { "kind": "code", text: string, } | { "kind": "quote", blocks: Array<TextBlock>, } | { "kind": "list", start: number | null, items: Array<TextListItem>, } | { "kind": "rule", };

export type TimelineItem = { "kind": "message", event_id: string, sender: string, 
/**
 * The text, without a reply's quoted fallback.
 */
body: string, 
/**
 * `body` parsed as Markdown (ADR-0075), when the sender marked the
 * message as formatted and it fits the core's limits. Otherwise
 * none, and the page shows `body` as plain text.
 */
formatted: Array<TextBlock> | null, 
/**
 * When the sender's homeserver says it received the event
 * (`origin_server_ts`). That server sets it and nothing checks it,
 * so it can be wrong. `None` when the event has no usable time.
 */
origin_server_ts: number | null, 
/**
 * The event this message replies to, as the sender claims. The
 * page shows it only from history it has loaded itself; the
 * sender's quoted copy of it is never shown.
 */
reply_to: string | null, } | { "kind": "gap", next_cursor: string | null, } | { "kind": "notice", event_id: string, sender: string, notice: NoticeKind, 
/**
 * As for messages.
 */
origin_server_ts: number | null, } | { "kind": "image", event_id: string, sender: string, 
/**
 * As for messages.
 */
origin_server_ts: number | null, name: string, 
/**
 * Declared file size in bytes.
 */
size: number | null, 
/**
 * Declared width and height, both set or both none.
 */
width: number | null, height: number | null, 
/**
 * The file is end-to-end encrypted.
 */
encrypted: boolean, } | { "kind": "file", event_id: string, sender: string, 
/**
 * As for messages.
 */
origin_server_ts: number | null, name: string, size: number | null, encrypted: boolean, } | { "kind": "edit", event_id: string, sender: string, 
/**
 * As for messages.
 */
origin_server_ts: number | null, replaces: string, body: string, 
/**
 * As for messages, from the edit's new content.
 */
formatted: Array<TextBlock> | null, } | { "kind": "reaction", event_id: string, sender: string, 
/**
 * As for messages.
 */
origin_server_ts: number | null, reacts_to: string, key: string, } | { "kind": "redaction", event_id: string, sender: string, 
/**
 * As for messages.
 */
origin_server_ts: number | null, redacts: string, } | { "kind": "state", event_id: string, sender: string, 
/**
 * As for messages.
 */
origin_server_ts: number | null, change: StateChange, } | { "kind": "other", event_id: string, sender: string, 
/**
 * As for messages.
 */
origin_server_ts: number | null, event: OtherEvent, event_type: string, 
/**
 * Whether it is a state event. A deletion of a state event does not
 * undo the change, so the page keeps its line.
 */
state: boolean, 
/**
 * Whether this message-like event was deleted. The page shows it as
 * deleted, and only while both its kind's switch and the deleted
 * messages switch are on. Always false for a state event.
 */
deleted: boolean, };

export type SenderName = { userId: string, 
/**
 * `None` when the user's member event shows no display name. An unknown
 * name is a user ID not listed at all, never an entry.
 */
displayName: string | null, };

export type TimelinePage = { roomId: string, items: Array<TimelineItem>, nextCursor: string | null, 
/**
 * The display names of the senders and member-change targets of
 * `items` whose member event the core found, at most one entry per
 * user ID. A user ID not listed has an unknown display name, which is
 * not the same as an entry without one.
 */
names: Array<SenderName>, };

export type ImageMime = "image/png" | "image/jpeg";

export type ImageView = { handle: string, 
/**
 * The shown size, at most 2048 x 2048, after the EXIF orientation.
 */
width: number, height: number, bands: number, bandRows: number, };

export type RoomPicture = { pictureId: string, image: ImageView, };

export type ImagePick = { "kind": "draft", preview: ImageView, 
/**
 * The stripped copy's size in bytes.
 */
size: number, mime: ImageMime, } | { "kind": "cancelled", };

export const roomSummaryFixture = {
  "roomId": "!example:server.invalid",
  "displayName": null,
  "unreadCount": 4294967295,
  "encryption": "encrypted",
  "contact": "@alice:server.invalid",
  "pictureId": "0123456789abcdef",
  "hasCall": true,
  "contactPresence": "unavailable"
} as const satisfies RoomSummary;

export const timelinePageFixture = {
  "roomId": "!example:server.invalid",
  "items": [
    {
      "kind": "message",
      "event_id": "$event",
      "sender": "@alice:server.invalid",
      "body": "**hostile** <img src=x onerror=alert(1)>",
      "formatted": [
        {
          "kind": "paragraph",
          "spans": [
            {
              "kind": "text",
              "text": "hostile",
              "marks": [
                "strong"
              ],
              "link": null
            },
            {
              "kind": "text",
              "text": " <img src=x onerror=alert(1)>",
              "marks": [],
              "link": null
            }
          ]
        }
      ],
      "origin_server_ts": 1767258000000,
      "reply_to": null
    },
    {
      "kind": "notice",
      "event_id": "$encrypted",
      "sender": "@bob:server.invalid",
      "notice": "undecryptable",
      "origin_server_ts": null
    },
    {
      "kind": "image",
      "event_id": "$image",
      "sender": "@alice:server.invalid",
      "origin_server_ts": 1767258060000,
      "name": "cat <script>.png",
      "size": 48213,
      "width": 640,
      "height": 480,
      "encrypted": true
    },
    {
      "kind": "state",
      "event_id": "$joined",
      "sender": "@bob:server.invalid",
      "origin_server_ts": 1767258090000,
      "change": {
        "type": "member",
        "target": "@bob:server.invalid",
        "membership": "joined"
      }
    },
    {
      "kind": "other",
      "event_id": "$custom",
      "sender": "@bob:server.invalid",
      "origin_server_ts": 1767258120000,
      "event": "event",
      "event_type": "org.example <b>custom</b>",
      "state": false,
      "deleted": false
    },
    {
      "kind": "gap",
      "next_cursor": null
    }
  ],
  "nextCursor": "cursor-2",
  "names": [
    {
      "userId": "@alice:server.invalid",
      "displayName": "Alice <b>admin</b>"
    },
    {
      "userId": "@bob:server.invalid",
      "displayName": null
    }
  ]
} as const satisfies TimelinePage;

/** Most other devices a call shows. */
export const CALL_PARTICIPANTS_MAX = 32;

/** Longest user ID in a call, in UTF-8 bytes. */
export const CALL_USER_ID_BYTES_MAX = 255;

/** Longest device ID in a call, in UTF-8 bytes. */
export const CALL_DEVICE_ID_BYTES_MAX = 255;

/** The top of a call sound level meter. */
export const CALL_SOUND_LEVEL_MAX = 100;

/** Most quotes and lists nested in formatted message text (ADR-0075). */
export const TEXT_DEPTH_MAX = 8;

/** The highest call statistic bitrate, in kbit/s. */
export const CALL_STATS_KBPS_MAX = 1000000;

/** The longest call statistic time, in milliseconds. */
export const CALL_STATS_MS_MAX = 60000;

/** The highest call statistic frame rate. */
export const CALL_STATS_FPS_MAX = 120;

/** The longest call statistic picture side, in pixels. */
export const CALL_STATS_SIDE_MAX = 16384;

/** The most connections in one call statistics reading. */
export const CALL_STATS_CONNECTIONS_MAX = 4;

/** The weakest background blur of the call video, in percent. */
export const CALL_BLUR_MIN = 10;

/** The strongest background blur of the call video, in percent. */
export const CALL_BLUR_MAX = 100;

/** The blur strength moves in steps of this many percent. */
export const CALL_BLUR_STEP = 10;

/** The blur strength the page offers first. */
export const CALL_BLUR_DEFAULT = 50;

// The only module that talks to the Rust host. Components call these typed
// functions; nothing else may import @tauri-apps/api (enforced by a test).
// Types come from the generated public contracts. They describe the reply but
// do not validate it; the Rust side checks reply shapes and owns authorization.
import { Channel, invoke as hostInvoke } from '@tauri-apps/api/core';
import type { InvokeArgs, InvokeOptions } from '@tauri-apps/api/core';
import { installPageDiagnostics, noteCall, outcomeCode, setPageDiagnostics } from './diagnostics.ts';
import type {
  AppMenuState,
  AppMenuStatus,
  DiagnosticsStatus,
  AccountChange,
  AccountSettings,
  AccountStatus,
  AppStatus,
  CallBackground,
  CallCamera,
  CallColourFilter,
  CallDevices,
  CallDeviceTestKind,
  CallDeviceTestStatus,
  CallEnd,
  CallJoinError,
  CallParticipant,
  CallParticipantLevel,
  CallPhase,
  CallReadiness,
  CallRing,
  CallRings,
  CallStats,
  CallStatus,
  CallUnavailable,
  CallVideoQuality,
  CallVideoTile,
  ContactStatus,
  ConversationStart,
  DeviceList,
  DeviceSummary,
  DisplayName,
  ImageMime,
  ImagePick,
  HistoryVisibility,
  ImageView,
  InviteList,
  InviteSummary,
  JoinRule,
  LevelKey,
  Membership,
  HomeserverFound,
  ProxySetting,
  NewSessions,
  ThirdPartyModules,
  ModuleProcess,
  ModuleSignature,
  ModuleScanState,
  ModuleReason,
  ThirdPartyModule,
  DisplaySession,
  NotificationLevel,
  NotificationSettings,
  PendingMessage,
  ProfileList,
  ProfileSlot,
  RoomChange,
  RoomCreation,
  RoomDraft,
  RoomPreference,
  RoomPreferences,
  LocalSearchHit,
  LocalSearchResults,
  LocalSearchFilters,
  FocusedTimeline,
  PinnedMessages,
  AttachmentKind,
  AttachmentPage,
  ConnectionHealth,
  SyncMode,
  IgnoredUsers,
  RoomIdentityChanges,
  RoomInvite,
  RoomLevel,
  RoomMember,
  RoomMembers,
  RoomActivity,
  RoomReaders,
  RoomServers,
  RoomNotifications,
  RoomPermissions,
  RoomSettings,
  SignInError,
  RoomList,
  RoomPicture,
  SecurityStatus,
  StoreState,
  ThreePid,
  ThreePidList,
  ThreePidMedium,
  TimelineEvents,
  TimelineItem,
  TimelinePage,
  UserMatch,
  UserSearch,
  PublicRoom,
  PublicRoomPage,
  JoinedRoom
} from '../../../crates/contracts/generated/contracts';
import { parseLevels, parseSoundLevel, type VideoEffectChange } from '../calls.ts';
import { parseCallStats } from '../callStats.ts';
import { MAX_PASTED_IMAGE_BYTES, parseBand, type Band } from '../image.ts';
import { parseVideoPicture, type VideoPicture } from '../video.ts';

/**
 * Every host call goes through here. While the diagnostic log is on, it notes
 * the command's name, its outcome code and its time, never its arguments or
 * reply (ADR-0058).
 */
async function invoke<T>(command: string, args?: InvokeArgs, options?: InvokeOptions): Promise<T> {
  const started = performance.now();
  try {
    const reply = await hostInvoke<T>(command, args, options);
    noteCall(command, 'ok', started);
    return reply;
  } catch (reason) {
    noteCall(command, outcomeCode(reason), started);
    throw reason;
  }
}

export type { VideoPicture };

export type {
  AccountChange,
  AccountSettings,
  AccountStatus,
  AppMenuState,
  AppMenuStatus,
  AppStatus,
  CallBackground,
  CallCamera,
  CallColourFilter,
  CallEnd,
  CallJoinError,
  CallParticipant,
  CallPhase,
  CallReadiness,
  CallRing,
  CallRings,
  CallStatus,
  CallUnavailable,
  CallVideoTile,
  ContactStatus,
  ConversationStart,
  DeviceList,
  DeviceSummary,
  DisplayName,
  ImageMime,
  ImagePick,
  HistoryVisibility,
  ImageView,
  InviteList,
  InviteSummary,
  JoinRule,
  LevelKey,
  Membership,
  HomeserverFound,
  ProxySetting,
  NewSessions,
  ThirdPartyModules,
  ModuleProcess,
  ModuleSignature,
  ModuleScanState,
  ModuleReason,
  ThirdPartyModule,
  DisplaySession,
  NotificationLevel,
  NotificationSettings,
  ProfileList,
  ProfileSlot,
  RoomChange,
  RoomCreation,
  RoomDraft,
  RoomPreference,
  RoomPreferences,
  LocalSearchHit,
  LocalSearchResults,
  LocalSearchFilters,
  FocusedTimeline,
  PinnedMessages,
  AttachmentKind,
  AttachmentPage,
  ConnectionHealth,
  SyncMode,
  IgnoredUsers,
  RoomIdentityChanges,
  RoomInvite,
  RoomLevel,
  RoomMember,
  RoomMembers,
  RoomActivity,
  RoomReaders,
  RoomServers,
  RoomNotifications,
  RoomPermissions,
  RoomSettings,
  PendingMessage,
  RoomList,
  RoomPicture,
  SecurityStatus,
  SignInError,
  StoreState,
  ThreePid,
  ThreePidList,
  ThreePidMedium,
  TimelineItem,
  TimelinePage,
  UserMatch,
  UserSearch,
  PublicRoom,
  PublicRoomPage,
  JoinedRoom
};

export function appStatus(): Promise<AppStatus> {
  return invoke<AppStatus>('app_status');
}

export function roomList(): Promise<RoomList> {
  return invoke<RoomList>('room_list');
}

/** Load the encrypted profile's saved draft for one room. */
export function roomDraft(roomId: string): Promise<RoomDraft> {
  return invoke<RoomDraft>('room_draft', { roomId });
}

/** List room IDs with stored drafts; this does not join or inspect those rooms. */
export function roomDrafts(): Promise<string[]> {
  return invoke<string[]>('room_drafts');
}

/** Persist a room draft through the core's bounded, encrypted storage path. */
export function saveRoomDraft(roomId: string, draft: RoomDraft): Promise<void> {
  return invoke<void>('save_room_draft', { roomId, draft });
}

/** Load profile-local favourites and section assignments. */
export function roomPreferences(): Promise<RoomPreferences> {
  return invoke<RoomPreferences>('room_preferences');
}

/** Store one validated profile-local room preference. */
export function setRoomPreference(preference: RoomPreference): Promise<void> {
  return invoke<void>('set_room_preference', { preference });
}

const EMPTY_LOCAL_SEARCH_FILTERS: Readonly<LocalSearchFilters> = Object.freeze({ sender: null, fromMs: null, beforeMs: null });

/** Search existing local cache entries; this call does not fetch server history. */
export function searchMessages(term: string, roomId: string | null, filters: LocalSearchFilters = EMPTY_LOCAL_SEARCH_FILTERS): Promise<LocalSearchResults> {
  return invoke<LocalSearchResults>('search_messages', { term, roomId, filters });
}

/** Locate history near an explicit date; only the core talks to the homeserver. */
export function jumpToDate(roomId: string, timestampMs: number): Promise<FocusedTimeline> {
  return invoke<FocusedTimeline>('jump_to_date', { roomId, timestampMs });
}

/** Load bounded event context through the core's Matrix client. */
export function eventContext(roomId: string, eventId: string): Promise<FocusedTimeline> {
  return invoke<FocusedTimeline>('event_context', { roomId, eventId });
}

/**
 * Read loaded undecryptable events of an open room again (1 to
 * `MAX_REFETCHED_EVENTS` different IDs). The core reads them only when room
 * keys arrived for the room since the last such call; otherwise the page has
 * no items.
 */
export function readEventsAgain(roomId: string, eventIds: string[]): Promise<TimelinePage> {
  return invoke<TimelinePage>('timeline_events', { roomId, eventIds });
}

/** Read shared room pins and the core's current management permission. */
export function pinnedMessages(roomId: string): Promise<PinnedMessages> {
  return invoke<PinnedMessages>('pinned_messages', { roomId });
}

/** Change shared pin references after the core checks membership and permission. */
export function setPinned(roomId: string, eventId: string, pinned: boolean): Promise<void> {
  return invoke<void>('set_pinned', { roomId, eventId, pinned });
}

/** Browse bounded attachment metadata. Loading or saving bytes remains explicit. */
export function attachments(roomId: string, cursor: string | null, kind: AttachmentKind, filters: LocalSearchFilters): Promise<AttachmentPage> {
  return invoke<AttachmentPage>('attachments', { roomId, cursor, kind, filters });
}

/** Read observations from existing sync work, without a new network probe. */
export function connectionHealth(): Promise<ConnectionHealth> {
  return invoke<ConnectionHealth>('connection_health');
}

/** Read the ignored Matrix user IDs for the active profile. */
export function ignoredUsers(): Promise<IgnoredUsers> {
  return invoke<IgnoredUsers>('ignored_users');
}

/** Change the profile's ignore list; timeline filtering is applied by the core. */
export function setIgnoredUser(userId: string, ignored: boolean): Promise<void> {
  return invoke<void>('set_ignored_user', { userId, ignored });
}

/** Submit a report to the account's homeserver; the operator receives its reason. */
export function reportAbuse(roomId: string, eventId: string, reason: string): Promise<void> {
  return invoke<void>('report_abuse', { roomId, eventId, reason });
}

/** One page older than `cursor`, or the newest page when it is null. */
export function timelinePage(roomId: string, cursor: string | null): Promise<TimelinePage> {
  return invoke<TimelinePage>('timeline_page', { roomId, cursor });
}

/**
 * Calls `onChange` whenever the room changes. Messages carry no content; fetch
 * the newest page to see what changed. Resolves to a function that ends the
 * subscription.
 */
export async function subscribeRoom(
  roomId: string,
  onChange: () => void
): Promise<() => Promise<void>> {
  const channel = new Channel<null>(() => onChange());
  await invoke<null>('subscribe_room', { roomId, onChange: channel });
  return () => invoke<void>('unsubscribe_room', { roomId });
}

/**
 * Calls `onSession` whenever the core's session locks, unlocks or changes
 * state: everything shown from the session must be dropped then, and the host
 * has already ended every room subscription. Calls `onRooms` when rooms were
 * added or changed, so the room list should be fetched again, and
 * `onSecurity` when the account's encryption state changed (it clears
 * nothing), `onModules` when the report of loaded code changed (it clears
 * nothing either), and `onCalls` when the call changed state or participants
 * (ask `callStatus`; it clears nothing), and `onCallVideo` when a new video
 * picture is waiting (ask `callVideoFrame` for each active tile; it clears
 * nothing), and `onRings` when an incoming call ring started, ended or
 * changed (ask `callRings`; it clears nothing), and `onAccount` when the
 * account's status changed within its session, such as the homeserver
 * refusing its presence (ask `appStatus`; it clears nothing). Anything else
 * counts as a session change, which clears the page. `onSoundLevel` gets the
 * own microphone's level meter value on its own channel (ADR-0055,
 * ADR-0059): a whole number from 0 to 100; anything else is dropped.
 * `onLevels` gets the other devices' levels on a third channel: every device
 * that is not silent now; a bad list is dropped. `onDeviceTest` runs when a
 * device test changed (ask `callDeviceTestStatus`; it clears nothing).
 * `onCallWindowClosed` runs in the main window when the call window has
 * closed, so the main window shows the call again (ADR-0060 amendment of
 * 6 December 2026; it clears nothing). The host also gives the page its
 * count, which each statistics request carries (ADR-0066).
 */
export async function watchSession(
  onSession: () => void,
  onRooms: () => void,
  onSecurity: () => void,
  onModules: () => void,
  onCalls: () => void,
  onCallVideo: () => void,
  onRings: () => void,
  onAccount: () => void,
  onSoundLevel: (level: number) => void = () => {},
  onLevels: (levels: CallParticipantLevel[]) => void = () => {},
  onDeviceTest: () => void = () => {},
  onCallWindowClosed: () => void = () => {}
): Promise<void> {
  const channel = new Channel<string>((message) =>
    message === 'rooms'
      ? onRooms()
      : message === 'security'
        ? onSecurity()
        : message === 'modules'
          ? onModules()
          : message === 'calls'
            ? onCalls()
            : message === 'callVideo'
              ? onCallVideo()
              : message === 'rings'
                ? onRings()
                : message === 'account'
                  ? onAccount()
                  : message === 'diagnostics'
                    ? void followDiagnostics()
                    : message === 'deviceTest'
                      ? onDeviceTest()
                      : message === 'callWindow'
                        ? onCallWindowClosed()
                        : onSession()
  );
  if (typeof window !== 'undefined' && typeof window.addEventListener === 'function') {
    installPageDiagnostics(window);
  }
  const soundLevel = new Channel<unknown>((value) => {
    const level = parseSoundLevel(value);
    if (level !== null) onSoundLevel(level);
  });
  const levels = new Channel<unknown>((value) => {
    const parsed = parseLevels(value);
    if (parsed !== null) onLevels(parsed);
  });
  const page = await invoke<unknown>('watch_session', { onChange: channel, onSoundLevel: soundLevel, onLevels: levels });
  // The host counts pages from 1, so 0 is no count.
  statsPage = typeof page === 'number' && Number.isSafeInteger(page) && page >= 1 ? page : null;
  // The log may already be on (a reloaded page): follow it from now.
  await followDiagnostics();
}

let diagnosticsLookup = 0;

/**
 * Sets the page's records to follow the core's diagnostic log switch. Host
 * calls run at the same time, so an older lookup can end after a newer one:
 * only the answer of the latest lookup is used.
 */
async function followDiagnostics(): Promise<void> {
  diagnosticsLookup += 1;
  const lookup = diagnosticsLookup;
  try {
    const on = (await diagnosticsStatus()).on;
    if (lookup === diagnosticsLookup) setPageDiagnostics(on);
  } catch {
    // Left as it is: an unreadable state is not "off", and "off" would
    // drop the waiting records uncounted. The core ignores records while
    // its log is off, and the next change event reads the state again.
  }
}

/**
 * Quits Persephone: the window closes and the core ends after it, as when
 * the window is closed. A running call ends with it.
 */
export function exitApp(): Promise<void> {
  return invoke<void>('exit_app');
}

/**
 * Hides Persephone's windows and shows its tray icon; a click on the icon
 * brings them back. A call keeps running. Rejects with `unavailable`, and
 * keeps the windows shown, where the system has no tray.
 */
export function minimiseToTray(): Promise<void> {
  return invoke<void>('minimise_to_tray');
}

/**
 * Opens the call window (ADR-0060), or brings it to the front, and resolves
 * when its page says it is ready. It shows the call's video grid,
 * participants and controls, popped out of the main window. When this
 * fails, the main window keeps the call (ADR-0060 amendment of 6 December
 * 2026).
 */
export function openCallWindow(): Promise<void> {
  return invoke<void>('open_call_window');
}

/**
 * Puts the call window in full screen or out of it. The host does it on
 * Windows only; the web view does it elsewhere (ADR-0060).
 */
export function setCallFullscreen(on: boolean): Promise<void> {
  return invoke<void>('set_call_fullscreen', { on });
}

/**
 * Puts the main window in full screen or out of it, for the image viewer.
 * The host does it on Windows only; the web view does it elsewhere
 * (ADR-0060 amendment of 3 December 2026).
 */
export function setMainFullscreen(on: boolean): Promise<void> {
  return invoke<void>('set_main_fullscreen', { on });
}

/**
 * Closes the call window, if it is open. The call goes on, and the main
 * window shows it again.
 */
export function closeCallWindow(): Promise<void> {
  return invoke<void>('close_call_window');
}

/**
 * The call page says that it reaches the core and shows the call
 * (ADR-0060). Until it does, the main window's open waits, then fails.
 */
export function callWindowReady(): Promise<void> {
  return invoke<void>('call_window_ready');
}

/** Locks the session; `locking` means work is still finishing (call again). */
export function lockSession(): Promise<StoreState> {
  return invoke<StoreState>('lock_session');
}

/**
 * Asks the core to unlock. The core asks for the profile passphrase in its own
 * window; the reply is `unlocking` and the outcome arrives as a session change.
 */
export function unlockSession(): Promise<StoreState> {
  return invoke<StoreState>('unlock_session');
}

/**
 * Asks the core to reset a profile whose passphrase was forgotten. The core
 * shows its own warning and deletes nothing without a yes there; the reply is
 * `unlocking` and the outcome arrives as a session change.
 */
export function resetProfile(): Promise<StoreState> {
  return invoke<StoreState>('reset_profile');
}

/**
 * Starts signing in to `homeserver`. Only the URL is sent: the core asks for
 * the username and password itself, in a Persephone sign-in window. The outcome
 * arrives as a session change.
 */
export function signIn(homeserver: string): Promise<AccountStatus> {
  return invoke<AccountStatus>('sign_in', { homeserver });
}

/**
 * Starts signing in through the homeserver's OAuth 2.0 provider (ADR-0030).
 * The core asks before the provider's page opens in the browser, where the
 * password is entered; this page never sees it. Resolves with the status at
 * once; the outcome arrives as a session change.
 */
export function signInWithOidc(homeserver: string): Promise<AccountStatus> {
  return invoke<AccountStatus>('sign_in_with_oidc', { homeserver });
}

/**
 * Starts registering a new account named `username` (a localpart) on
 * `homeserver`. Only these two are sent: the core checks the name is free,
 * then asks for the password and any registration token in its own windows.
 * The outcome, or why it failed (such as `username_taken`), arrives as a
 * session change.
 */
export function register(homeserver: string, username: string): Promise<AccountStatus> {
  return invoke<AccountStatus>('register', { homeserver, username });
}

/**
 * Signs out: the core revokes the session if the homeserver can be reached
 * and deletes this device's local profile, keys first. The outcome arrives as
 * a session change; Persephone must then be restarted to sign in again.
 * Without `discardKeys` the core refuses with `keys_not_backed_up` while this
 * device's room keys are not all in a key backup; `true` is the user's choice
 * to lose them.
 */
export function signOut(discardKeys: boolean): Promise<StoreState> {
  return invoke<StoreState>('sign_out', { discardKeys });
}

/** The account's encryption state. Codes only. */
export function securityStatus(): Promise<SecurityStatus> {
  return invoke<SecurityStatus>('security_status');
}

/**
 * Whether an audio call can start in this room, and how many other devices
 * are in its call. A code and a count only. The count is also given when the
 * call is unavailable.
 */
export function callReadiness(roomId: string): Promise<CallReadiness> {
  return invoke<CallReadiness>('call_readiness', { roomId });
}

/**
 * Joins the call in this room, with the camera on when `video` is true. With a profile proxy the core first
 * asks, in its own window, whether the call may connect around the proxy: the
 * call joins only after that window confirms it, and never otherwise. The
 * reply carries codes only, never a key, token or URL. A refused join is a
 * status with `joinError` set, not a rejection. Progress arrives as call
 * changes (`watchSession`'s `onCalls`).
 */
export function callJoin(roomId: string, video: boolean): Promise<CallStatus> {
  return invoke<CallStatus>('call_join', { roomId, video });
}

/**
 * Turns the camera on or off during a call. The reply is the call as it is
 * now, with the camera `starting` when turned on; the worker's answer arrives
 * as a call change. Codes only.
 */
export function callCamera(on: boolean): Promise<CallStatus> {
  return invoke<CallStatus>('call_camera', { on });
}

/**
 * Turns the call's technical details on (ADR-0066): the host asks the core
 * to read the numbers, and each reading reaches `onStats` about once a
 * second. The main window and the call window may each call it (ADR-0066
 * amendment of 6 December 2026), after {@link watchSession}: the request
 * carries the page's count, and with none it fails with `core_unavailable`
 * and asks nothing. The host keeps each window's channel and count apart, so
 * one window's start, stop or `call_stats_read` never touches the other's,
 * and the core reads while either has a channel. A reading that does not
 * match the contract is dropped whole. The host sends one reading at a time
 * per window: after each one, handled or dropped, the bridge tells the host
 * with `call_stats_read`, and only then comes the next. Turn them off with
 * {@link stopCallStats}.
 */
export async function startCallStats(onStats: (stats: CallStats) => void): Promise<void> {
  await inStatsTurn(() => {
    // Read when the turn comes, once: the host keeps the channel under the
    // count of the start, so each reading is acknowledged with that count,
    // also when a reload changed it while the start waited.
    const page = statsPage;
    if (page === null) {
      // The bridge fails with the host's code strings, as `invoke` does, and
      // the page maps each code to its text, so this failure is a code too.
      return Promise.reject('core_unavailable'); // NOSONAR: a host code string, not an Error
    }
    const channel = new Channel<unknown>((value) => {
      try {
        const stats = parseCallStats(value);
        if (stats !== null) onStats(stats);
      } finally {
        statsHandled(page);
      }
    });
    return invoke<null>('call_stats', { on: true, page, onStats: channel });
  });
}

/**
 * Turns the call's technical details off (ADR-0066). Safe to call when they
 * are off. With no count from {@link watchSession} nothing can have started,
 * so it asks nothing.
 */
export async function stopCallStats(): Promise<void> {
  await inStatsTurn(() =>
    statsPage === null
      ? Promise.resolve(null)
      : invoke<null>('call_stats', { on: false, page: statsPage, onStats: new Channel<unknown>(() => {}) })
  );
}

// Tells the host that the page handled a statistics reading, so it sends the
// next. Nothing waits for the answer: a reload makes the count stale, and the
// host refuses it, which is expected. `invoke` is async, so every failure,
// also a bridge that is gone with the page, is a rejection that the catch
// takes.
function statsHandled(page: number): void {
  invoke<null>('call_stats_read', { page }).catch(() => undefined);
}

// The page's count from `watch_session` (ADR-0066). The host takes a
// statistics request only with the count of the page its window shows now,
// so a request that reaches it after a reload or close changes nothing.
let statsPage: number | null = null;

// The host keeps one statistics channel per window, and the last start or
// stop it gets wins. So starts and stops go one at a time, in the order the
// page asked: the late stop of a closed panel can never turn off the panel
// opened after it. A failed one does not hold up the next.
let statsTurn: Promise<unknown> = Promise.resolve();

function inStatsTurn<T>(task: () => Promise<T>): Promise<T> {
  const turn = statsTurn.then(task, task);
  statsTurn = turn.catch(() => undefined);
  return turn;
}

/**
 * Starts or stops sharing the screen during a call (ADR-0053). The page names
 * no screen and no window: the core shows its own warning or chooser and the
 * desktop's picker, and a cancel leaves the share off. The reply is the call as
 * it is now, with the screen `starting` when started; the answer arrives as a
 * call change. Codes only.
 */
export function callScreen(on: boolean): Promise<CallStatus> {
  return invoke<CallStatus>('call_screen', { on });
}

/**
 * The newest picture on video tile `tile` (0 to 5; 0 is the own camera, 5 is
 * the remote screen share) if
 * its number is above `after` and it belongs to the tile's stream `stream`
 * (from the call status), else null. The host answers with raw bytes: an
 * empty body for no newer picture, otherwise the picture number as a
 * little-endian u64, then rotation, width and height as little-endian u32,
 * then the RGBA pixels. Rejects with `bad_video` when the answer is anything
 * else.
 */
export async function callVideoFrame(tile: number, after: number, stream: number): Promise<VideoPicture | null> {
  return parseVideoPicture(await invoke<unknown>('call_video_frame', { tile, after, stream }), tile);
}

/**
 * The incoming call rings now running (ADR-0052), newest first, at most four.
 * Caller IDs are untrusted text. Answering is `callJoin`; nothing here starts
 * a call. A change arrives as `watchSession`'s `onRings`.
 */
export function callRings(): Promise<CallRings> {
  return invoke<CallRings>('call_rings');
}

/**
 * Declines the ring in this room (ADR-0052). The core sends the decline once
 * and ends the ring either way. The reply is the rings now running.
 */
export function callDeclineRing(roomId: string): Promise<CallRings> {
  return invoke<CallRings>('call_decline_ring', { roomId });
}

/** Leaves the call, or cancels a join in progress. Codes only. */
export function callLeave(): Promise<CallStatus> {
  return invoke<CallStatus>('call_leave');
}

/**
 * Mutes or unmutes the microphone. The reply is the call as it is now; the
 * worker's answer arrives as a call change. Codes only.
 */
export function callMute(muted: boolean): Promise<CallStatus> {
  return invoke<CallStatus>('call_mute', { muted });
}

/**
 * Deafens or undeafens the call (ADR-0055): all call sound and the
 * microphone go off, or come back with the microphone as it was before.
 * Unmuting also undeafens. The worker's answer arrives as a call change.
 */
export function callDeafen(deafened: boolean): Promise<CallStatus> {
  return invoke<CallStatus>('call_deafen', { deafened });
}

/**
 * Sets the call volume, a whole number from 0 to 100 percent (ADR-0055). It
 * applies at once to a running call and is saved for later calls.
 */
export function callVolume(percent: number): Promise<CallStatus> {
  return invoke<CallStatus>('call_volume', { percent });
}

/**
 * Sets the automatic microphone level and the manual microphone gain, a whole
 * number from 0 to 400 percent in steps of 5 (ADR-0062), and strong noise
 * suppression (ADR-0074). All three apply at once to a running call and are
 * saved for later calls.
 */
export function callMicrophone(autoLevel: boolean, gain: number, strongNoise: boolean): Promise<CallStatus> {
  return invoke<CallStatus>('call_microphone', { autoLevel, gain, strongNoise });
}

/**
 * Sets the own camera's background, blur strength, colour filter, whether
 * the own preview is mirrored, or any of them (ADR-0068). Only the fields in
 * `change` cross: the core keeps a field that is not sent as saved. The
 * effect applies at once to a camera test and a running call; all are saved
 * for later calls. The status says when the worker refused the effect
 * (`effectRefused`): the camera then keeps the effect it had.
 */
export function callVideoEffect(change: VideoEffectChange): Promise<CallStatus> {
  const args: {
    background?: CallBackground;
    blur?: number;
    filter?: CallColourFilter;
    mirror?: boolean;
  } = {};
  if (typeof change.background === 'string') args.background = change.background;
  if (typeof change.blur === 'number') args.blur = change.blur;
  if (typeof change.filter === 'string') args.filter = change.filter;
  if (typeof change.mirror === 'boolean') args.mirror = change.mirror;
  return invoke<CallStatus>('call_video_effect', args);
}

/**
 * Sets the own camera's send resolution (ADR-0070): `auto`, `480p`, `720p`,
 * `1080p` or `1440p`. It is saved for later calls. A camera that is on in
 * a running call restarts, so the new size applies at once. The status says
 * nothing about the camera's real size; the camera and the computer limit
 * the highest one.
 */
export function callVideoQuality(quality: CallVideoQuality): Promise<CallStatus> {
  return invoke<CallStatus>('call_video_quality', { quality });
}

/**
 * The call microphones and speakers now connected, and the saved choice
 * (ADR-0043). The core lists them through a contained worker, so it can take
 * a few seconds. Names are untrusted text: render them as plain text only.
 */
export function callDevices(): Promise<CallDevices> {
  return invoke<CallDevices>('call_devices');
}

/**
 * Saves the call microphone, speaker and camera as device IDs from `callDevices`;
 * `null` is the system default. A device need not be connected now. It
 * applies to calls joined afterwards, and the microphone and speaker also to
 * a call that runs (ADR-0059); a failed change shows as the call status's
 * `deviceChange`.
 */
export function setCallDevices(
  recording: string | null,
  playout: string | null,
  camera: string | null
): Promise<void> {
  return invoke<void>('set_call_devices', { recording, playout, camera });
}

/**
 * Tests one call device in a contained worker (ADR-0059): listens on the
 * microphone (its level arrives as `watchSession`'s `onSoundLevel`), plays a
 * tone on the speaker, or shows the camera on video tile 0 with the status's
 * stream. `device` is an ID from `callDevices`, or `null` for the system
 * default. A test that runs is stopped first; while a call runs the test is
 * refused with the state `in_call`. Changes arrive as `onDeviceTest`.
 */
export function callDeviceTest(test: CallDeviceTestKind, device: string | null): Promise<CallDeviceTestStatus> {
  return invoke<CallDeviceTestStatus>('call_device_test', { test, device });
}

/** Stops the device test that runs, if any; with `id`, only that test. */
export function callDeviceTestStop(id: number | null = null): Promise<void> {
  return invoke<void>('call_device_test_stop', { id });
}

/** The newest device test. */
export function callDeviceTestStatus(): Promise<CallDeviceTestStatus> {
  return invoke<CallDeviceTestStatus>('call_device_test_status');
}

/** The call as the core shows it: codes, flags and bounded IDs only. */
export function callStatus(): Promise<CallStatus> {
  return invoke<CallStatus>('call_status');
}

/**
 * Starts setting up encryption. The core asks for the password and shows the
 * recovery key in its own Persephone windows; neither reaches this page.
 * Progress arrives as security changes.
 */
export function setUpEncryption(): Promise<SecurityStatus> {
  return invoke<SecurityStatus>('set_up_encryption');
}

/** Starts verifying this device with the recovery key, asked by the core. */
export function recoverWithKey(): Promise<SecurityStatus> {
  return invoke<SecurityStatus>('recover_with_key');
}

/**
 * Queues a text message. The core decides when it is sent: in an encrypted
 * room only from a verified device, in a room that is not encrypted only after
 * `allowUnencrypted`. Progress arrives as a change of the room.
 */
export function sendMessage(
  roomId: string,
  body: string,
  replyTo: string | null = null
): Promise<PendingMessage> {
  return invoke<PendingMessage>('send_message', { roomId, body, replyTo });
}

/** The room's messages sent from this device in this session. */
export function pendingMessages(roomId: string): Promise<PendingMessage[]> {
  return invoke<PendingMessage[]>('pending_messages', { roomId });
}

/** Sends a failed or unknown message again; it cannot arrive twice. */
export function retryMessage(localId: number): Promise<void> {
  return invoke<void>('retry_message', { localId });
}

export function discardMessage(localId: number): Promise<void> {
  return invoke<void>('discard_message', { localId });
}

/** Records consent to send unencrypted messages in a room; ask the user first. */
export function allowUnencrypted(roomId: string): Promise<void> {
  return invoke<void>('allow_unencrypted', { roomId });
}

/** Sets up recovery alone when an earlier attempt failed; no password needed. */
export function setUpRecovery(): Promise<SecurityStatus> {
  return invoke<SecurityStatus>('set_up_recovery');
}

/** Asks the account's other devices to verify this one by comparing emoji. */
export function verifyThisDevice(): Promise<SecurityStatus> {
  return invoke<SecurityStatus>('verify_this_device');
}

/** Accepts the verification another of the account's devices asked for. */
export function acceptVerification(flowId: string): Promise<SecurityStatus> {
  return invoke<SecurityStatus>('accept_verification', { flowId });
}

/** Confirms that the emoji match those on the other device. */
export function confirmVerification(flowId: string): Promise<SecurityStatus> {
  return invoke<SecurityStatus>('confirm_verification', { flowId });
}

/** Cancels the verification; while comparing, says the emoji differ. */
export function cancelVerification(flowId: string): Promise<SecurityStatus> {
  return invoke<SecurityStatus>('cancel_verification', { flowId });
}

/** The other person in a direct-message room and how far the account trusts them. */
export function contactStatus(roomId: string): Promise<ContactStatus> {
  return invoke<ContactStatus>('contact_status', { roomId });
}

/**
 * Asks the other person in this direct-message room to verify each other by
 * comparing emoji. The core finds the person; progress arrives as security
 * changes.
 */
export function verifyContact(roomId: string): Promise<SecurityStatus> {
  return invoke<SecurityStatus>('verify_contact', { roomId });
}

/**
 * Asks a member of this joined room to verify each other by comparing emoji.
 * The core checks the membership and sends the request to an existing
 * direct-message room with just them; with none, the security status reports
 * `not_direct_room`. Progress arrives as security changes.
 */
export function verifyMember(roomId: string, userId: string): Promise<SecurityStatus> {
  return invoke<SecurityStatus>('verify_member', { roomId, userId });
}

/** The members of a room whose encryption identity changed (ADR-0007). */
export function identityChanges(roomId: string): Promise<RoomIdentityChanges> {
  return invoke<RoomIdentityChanges>('identity_changes', { roomId });
}

/**
 * Asks the core to accept a member's new identity. The core confirms in its
 * own window; the outcome arrives as a security change.
 */
export function acceptIdentity(roomId: string, userId: string): Promise<SecurityStatus> {
  return invoke<SecurityStatus>('accept_identity', { roomId, userId });
}

/**
 * Downloads, decrypts and decodes the image of an `m.image` event in the
 * core's contained worker. Call it only when the user asks (ADR-0009). The
 * reply names the pixels by an opaque handle; release it when done.
 */
export function loadImage(roomId: string, eventId: string): Promise<ImageView> {
  return invoke<ImageView>('load_image', { roomId, eventId });
}

/**
 * Downloads and decodes a joined room's current picture in the core's
 * contained worker (ADR-0041). The page names the room only; it never learns
 * where the picture is. Call it when the user asks, or when they turned on
 * loading room pictures automatically. Release the reply's handle when done.
 */
export function loadRoomPicture(roomId: string): Promise<RoomPicture> {
  return invoke<RoomPicture>('load_room_picture', { roomId });
}

/**
 * One band of rows of a loaded or picked image. The host answers with raw
 * bytes, never JSON: width and rows as little-endian u32, then the RGBA
 * pixels. Rejects with `bad_image` when the answer is not exactly that.
 */
export async function imageBand(handle: string, band: number): Promise<Band> {
  return parseBand(await invoke<unknown>('image_band', { handle, band }));
}

/** Drops a loaded image's pixels in the core. */
export function releaseImage(handle: string): Promise<void> {
  return invoke<void>('release_image', { handle });
}

/**
 * Asks the user for a PNG or JPEG file in the core's own file dialog; no path
 * reaches this page. The reply is a draft (a copy without metadata, and its
 * preview) or `cancelled`. It arrives when the dialog closes.
 */
export function pickImage(roomId: string): Promise<ImagePick> {
  return invoke<ImagePick>('pick_image', { roomId });
}

/**
 * Attaches a pasted PNG or JPEG image (ADR-0042). Its bytes go to the core as
 * the raw request body, and the room in a header; the core strips and
 * decodes them in its contained worker, as for a picked file. The reply is a
 * draft. Another type, or an empty or oversized image, is `rejected` before
 * the file is read.
 */
export async function pasteImage(roomId: string, image: Blob): Promise<ImagePick> {
  if (
    (image.type !== 'image/png' && image.type !== 'image/jpeg') ||
    image.size === 0 ||
    image.size > MAX_PASTED_IMAGE_BYTES
  ) {
    throw 'rejected';
  }
  const bytes = new Uint8Array(await image.arrayBuffer());
  return invoke<ImagePick>('paste_image', bytes, { headers: { 'persephone-room-id': roomId } });
}

/**
 * Queues a new version of one of this account's text messages, like
 * `sendMessage`. The core sends it only if the message is this account's
 * own text message, and fails it as `rejected` otherwise.
 */
export function editMessage(roomId: string, eventId: string, body: string): Promise<PendingMessage> {
  return invoke<PendingMessage>('edit_message', { roomId, eventId, body });
}

/**
 * Who can read a room's new messages: each member, how far this account
 * trusts them, and how many of their devices receive room keys or are
 * refused them (ADR-0005). At most 100 members.
 */
export function roomReaders(roomId: string): Promise<RoomReaders> {
  return invoke<RoomReaders>('room_readers', { roomId });
}

/**
 * The homeservers with members in a room: each receives the room's messages
 * and metadata. The most members first, at most 50.
 */
export function roomServers(roomId: string): Promise<RoomServers> {
  return invoke<RoomServers>('room_servers', { roomId });
}

/**
 * Asks the core to open a link from a message. The core checks it and asks
 * the user in its own window first (ADR-0024). Resolves `true` when it
 * opened and `false` when the user said no.
 */
export function openLink(url: string): Promise<boolean> {
  return invoke<boolean>('open_link', { url });
}

/**
 * Who else is typing in a room and, for an event, who else has read up to
 * it. At most ten names each; `truncated` says more exist.
 */
export function roomActivity(roomId: string, eventId: string | null): Promise<RoomActivity> {
  return invoke<RoomActivity>('room_activity', { roomId, eventId });
}

/**
 * Tells a room this account started or stopped typing. Rejected with
 * `rejected` while the account's setting is off; call it only when on.
 */
export function setTyping(roomId: string, typing: boolean): Promise<void> {
  return invoke<void>('set_typing', { roomId, typing });
}

/**
 * Marks a room read up to an event, privately: its fully-read marker and a
 * private read receipt, which other people do not see.
 */
export function markRead(roomId: string, eventId: string): Promise<void> {
  return invoke<void>('mark_read', { roomId, eventId });
}

/**
 * Reacts to an event with a short key, usually an emoji. Sent like a message:
 * in a room that is not encrypted only after `allowUnencrypted`. A reaction
 * is taken back with `deleteMessage` on its own event.
 */
export function react(roomId: string, eventId: string, key: string): Promise<void> {
  return invoke<void>('react', { roomId, eventId, key });
}

/**
 * Deletes (redacts) a message in a joined room, for everyone. The homeserver
 * decides whether this account may (`rejected` otherwise).
 */
export function deleteMessage(roomId: string, eventId: string): Promise<void> {
  return invoke<void>('delete_message', { roomId, eventId });
}

/**
 * Asks the user for a file to send, in the core's own dialog, and queues it
 * at once (ADR-0029). Resolves with the queued message, or null when the
 * user cancelled.
 */
export function pickFile(roomId: string): Promise<PendingMessage | null> {
  return invoke<PendingMessage | null>('pick_file', { roomId });
}

/**
 * Saves a received file: the core downloads and decrypts it, then asks where
 * in its own Save dialog. Resolves `true` when saved, `false` when cancelled.
 */
export function saveFile(roomId: string, eventId: string): Promise<boolean> {
  return invoke<boolean>('save_file', { roomId, eventId });
}

/** Queues a picked image, by its draft handle, like `sendMessage`. */
export function sendImage(roomId: string, handle: string): Promise<PendingMessage> {
  return invoke<PendingMessage>('send_image', { roomId, handle });
}

/** Drops a picked image that was not sent. */
export function discardImage(handle: string): Promise<void> {
  return invoke<void>('discard_image', { handle });
}

/** Room invitations the account has not answered, direct-message or not. */
export function inviteList(): Promise<InviteList> {
  return invoke<InviteList>('invite_list');
}

/** Joins the room of an invitation. */
export function acceptInvite(roomId: string): Promise<void> {
  return invoke<void>('accept_invite', { roomId });
}

/** Refuses an invitation. */
export function declineInvite(roomId: string): Promise<void> {
  return invoke<void>('decline_invite', { roomId });
}

/**
 * Opens a conversation with a user: an existing direct-message room with just
 * them, or a new encrypted one they are invited to. The core refuses a user
 * without a cross-signing identity.
 */
export function startConversation(userId: string): Promise<ConversationStart> {
  return invoke<ConversationStart>('start_conversation', { userId });
}

/**
 * Searches the homeserver's user directory. The homeserver sees every term:
 * call this only while the user has turned directory search on.
 */
export function searchUsers(term: string): Promise<UserSearch> {
  return invoke<UserSearch>('search_users', { term });
}

/**
 * One page of a public room directory: this account's homeserver's when
 * `server` is null, otherwise that server's, asked through the homeserver.
 * Both servers see `filter`. `since` is the `next` token of the page before.
 */
export function publicRooms(
  server: string | null,
  filter: string | null,
  since: string | null
): Promise<PublicRoomPage> {
  return invoke<PublicRoomPage>('public_rooms', { server, filter, since });
}

/**
 * Joins a room that a directory page of this session listed as open to
 * anyone. Rejects with `not_found` for any other room.
 */
export function joinPublicRoom(roomId: string): Promise<JoinedRoom> {
  return invoke<JoinedRoom>('join_public_room', { roomId });
}

/**
 * Creates an encrypted, invite-only room with this name and invites these
 * people. The core refuses, creating nothing, when one of them has no
 * cross-signing identity.
 */
export function createRoom(name: string, invite: string[]): Promise<RoomCreation> {
  return invoke<RoomCreation>('create_room', { name, invite });
}

/** Invites one person to a joined room. */
export function inviteUser(roomId: string, userId: string): Promise<RoomInvite> {
  return invoke<RoomInvite>('invite_user', { roomId, userId });
}

/**
 * A joined room's settings: name, topic, addresses, access, encryption,
 * notifications and power levels, with what this account may change. The
 * permissions are hints; the homeserver decides.
 */
export function roomSettings(roomId: string): Promise<RoomSettings> {
  return invoke<RoomSettings>('room_settings', { roomId });
}

/**
 * A joined room's members (joined, invited, asking to join or banned) whose
 * ID or display name contains `filter`; an empty filter lists everyone, up to
 * the core's limit.
 */
export function roomMembers(roomId: string, filter: string): Promise<RoomMembers> {
  return invoke<RoomMembers>('room_members', { roomId, filter });
}

/**
 * Changes one setting of a joined room, or acts on one member. Rejects with
 * `rejected` when the homeserver refuses, for example for lack of permission.
 */
export function changeRoom(roomId: string, change: RoomChange): Promise<void> {
  return invoke<void>('change_room', { roomId, change });
}

/** This account's display name, as the homeserver has it. */
export function displayName(): Promise<DisplayName> {
  return invoke<DisplayName>('display_name');
}

/** Sets this account's display name; an empty name removes it. */
export function setDisplayName(name: string): Promise<DisplayName> {
  return invoke<DisplayName>('set_display_name', { name });
}

/** This account's settings, kept in its encrypted profile. */
export function accountSettings(): Promise<AccountSettings> {
  return invoke<AccountSettings>('account_settings');
}

/**
 * Replaces this account's settings; every setting is sent, and nothing else.
 * Rejects with `invalid_argument` when a text size is out of its bounds.
 */
export function setAccountSettings(settings: AccountSettings): Promise<void> {
  return invoke<void>('set_account_settings', {
    settings: {
      enterSends: settings.enterSends,
      chatTextPercent: settings.chatTextPercent,
      interfaceTextPercent: settings.interfaceTextPercent,
      desktopNotifications: settings.desktopNotifications,
      sendTyping: settings.sendTyping,
      sendReadReceipts: settings.sendReadReceipts,
      idleLockMinutes: settings.idleLockMinutes,
      notificationNames: settings.notificationNames,
      loadRoomPictures: settings.loadRoomPictures,
      captureProtection: settings.captureProtection,
      timelineEvents: timelineEvents(settings.timelineEvents),
      theme: settings.theme,
      sharePresence: settings.sharePresence,
      presence: settings.presence,
      flashTaskbar: settings.flashTaskbar,
      ringSound: settings.ringSound,
      callTones: settings.callTones,
      confirmLinks: settings.confirmLinks,
      roomCallToast: settings.roomCallToast,
      roomCallRing: settings.roomCallRing
    }
  });
}

/**
 * Exactly the timeline switches the contract names, each as given. A switch
 * left out stays out, and the host refuses the call, as for any other setting.
 */
function timelineEvents(given: TimelineEvents | undefined): Partial<TimelineEvents> {
  const events: Partial<TimelineEvents> = given ?? {};
  return {
    joins: events.joins,
    leaves: events.leaves,
    invitations: events.invitations,
    removals: events.removals,
    joinRequests: events.joinRequests,
    displayNames: events.displayNames,
    profilePictures: events.profilePictures,
    roomName: events.roomName,
    topic: events.topic,
    roomPicture: events.roomPicture,
    encryption: events.encryption,
    joinRule: events.joinRule,
    historyVisibility: events.historyVisibility,
    permissions: events.permissions,
    addresses: events.addresses,
    pinnedMessages: events.pinnedMessages,
    guestAccess: events.guestAccess,
    serverAccess: events.serverAccess,
    creation: events.creation,
    upgrades: events.upgrades,
    verification: events.verification,
    calls: events.calls,
    callSignalling: events.callSignalling,
    polls: events.polls,
    stickers: events.stickers,
    locations: events.locations,
    spaces: events.spaces,
    widgets: events.widgets,
    otherEvents: events.otherEvents,
    deletedMessages: events.deletedMessages
  };
}

/** The profile's SOCKS5 proxy as `host:port`, or none (ADR-0028). */
export function proxySetting(): Promise<ProxySetting> {
  return invoke<ProxySetting>('proxy_setting');
}

/**
 * Sets the profile's SOCKS5 proxy (`host:port`), or removes it with `null`.
 * It applies to connections Persephone makes from its next start.
 */
export function setProxySetting(proxy: string | null): Promise<void> {
  return invoke<void>('set_proxy_setting', { proxy });
}

/**
 * Whether the diagnostic log is on, whether this start can have one, and its
 * file (ADR-0058). It is always off when Persephone starts.
 */
export function diagnosticsStatus(): Promise<DiagnosticsStatus> {
  return invoke<DiagnosticsStatus>('diagnostics_status');
}

/**
 * Turns the diagnostic log on or off; resolves to whether it is on. On shows
 * the core's own warning first, and the user can refuse there (`false`).
 * Rejects with `limit_exceeded` while that warning is already open.
 */
export function setDiagnostics(on: boolean): Promise<boolean> {
  return invoke<boolean>('set_diagnostics', { on });
}

export { diagnosticsOn, onDiagnosticsChange } from './diagnostics.ts';

/**
 * Whether this run can add Persephone to the desktop's app menu, and what is
 * there now (ADR-0072). Only a Linux AppImage can; elsewhere the state is
 * `unavailable`.
 */
export function appMenuStatus(): Promise<AppMenuStatus> {
  return invoke<AppMenuStatus>('app_menu_status');
}

/**
 * Adds Persephone's app menu entry for the running AppImage, or removes it;
 * resolves to the new state. Adding shows the core's own question first, and
 * the user can refuse there (the state stays). Rejects with `limit_exceeded`
 * while a change is already under way.
 */
export function setAppMenu(on: boolean): Promise<AppMenuStatus> {
  return invoke<AppMenuStatus>('set_app_menu', { on });
}

/**
 * Finds the homeserver of a server name such as `example.org`, through its
 * `.well-known` file, and confirms it speaks Matrix (ADR-0027). Rejects with
 * `not_found` when no Matrix server is there.
 */
export function discoverHomeserver(serverName: string): Promise<HomeserverFound> {
  return invoke<HomeserverFound>('discover_homeserver', { serverName });
}

/**
 * The sessions of this account the user has not been shown yet. The first
 * time, the current ones are recorded and none is new (ADR-0026).
 */
export function newSessions(): Promise<NewSessions> {
  return invoke<NewSessions>('new_sessions');
}

/** Records that the user has seen these sessions (at most ten device IDs). */
export function acknowledgeSessions(deviceIds: string[]): Promise<void> {
  return invoke<void>('acknowledge_sessions', { deviceIds });
}

/**
 * The code loaded into Persephone that the system and Persephone did not ship
 * (at most 128 entries). The core lists it; the page only shows it.
 */
export function thirdPartyModules(): Promise<ThirdPartyModules> {
  return invoke<ThirdPartyModules>('third_party_modules');
}

/**
 * The display server that draws the window: Wayland or X11 on Linux, and
 * "unknown" elsewhere. The desktop host answers; the core is not asked.
 */
export function displaySession(): Promise<DisplaySession> {
  return invoke<DisplaySession>('display_session');
}

/**
 * Marks these modules as reviewed (1 to 128 IDs from the report, each at most
 * 512 bytes). Replies with the updated report.
 */
export function acknowledgeModules(ids: string[]): Promise<ThirdPartyModules> {
  return invoke<ThirdPartyModules>('acknowledge_modules', { ids });
}

/**
 * Signs out another session of this account. The core asks for the
 * password in its own window; no password crosses. Resolves with how it
 * ended; this device's own ID is `invalid_argument`.
 */
export function removeDevice(deviceId: string): Promise<AccountChange> {
  return invoke<AccountChange>('remove_device', { deviceId });
}

/**
 * Changes this account's password. The core asks for the current password
 * and the new one (twice) in its own windows; no password crosses. Resolves
 * with how it ended. `signOutOthers` signs out every other device.
 */
export function changePassword(signOutOthers: boolean): Promise<AccountChange> {
  return invoke<AccountChange>('change_password', { signOutOthers });
}

/** This account's email addresses and phone numbers, and any one waiting. */
export function threePids(): Promise<ThreePidList> {
  return invoke<ThreePidList>('three_pids');
}

/** Asks the homeserver to send a confirmation link to this email address. */
export function requestEmailToken(email: string): Promise<AccountChange> {
  return invoke<AccountChange>('request_email_token', { email });
}

/**
 * Asks the homeserver to send a code to this phone number: a two-letter
 * country code and the number's digits as dialled in that country.
 */
export function requestPhoneToken(country: string, phoneNumber: string): Promise<AccountChange> {
  return invoke<AccountChange>('request_phone_token', { country, phoneNumber });
}

/**
 * Adds the address waiting to be added. The core asks for a phone's code and
 * the account password in its own windows.
 */
export function addThreePid(): Promise<AccountChange> {
  return invoke<AccountChange>('add_three_pid');
}

/** Removes an email address or phone number from this account. */
export function removeThreePid(medium: ThreePidMedium, address: string): Promise<AccountChange> {
  return invoke<AccountChange>('remove_three_pid', { medium, address });
}

/**
 * Asks another of this account's devices, by its ID, to verify each other by
 * comparing emoji. Progress arrives as security changes.
 */
export function verifyDevice(deviceId: string): Promise<SecurityStatus> {
  return invoke<SecurityStatus>('verify_device', { deviceId });
}

/**
 * Replaces the recovery key. The core warns, shows the new key and offers to
 * save it in its own windows; the key never reaches this page.
 */
export function changeRecoveryKey(): Promise<SecurityStatus> {
  return invoke<SecurityStatus>('change_recovery_key');
}

/**
 * Turns the local profile passphrase on or off. Only the choice crosses: the
 * core asks for the passphrase in its own window, and the result arrives as a
 * security change (ADR-0050).
 */
export function setProfilePassphrase(on: boolean): Promise<SecurityStatus> {
  return invoke<SecurityStatus>('set_profile_passphrase', { on });
}

/**
 * Deletes the homeserver's key backup, which this device cannot use, and
 * starts a new one. The core asks first, then shows the new key and offers to
 * save it in its own windows; the key never reaches this page.
 */
export function startNewBackup(): Promise<SecurityStatus> {
  return invoke<SecurityStatus>('start_new_backup');
}

/** This account's notification level, from its push rules. */
export function notificationLevel(): Promise<NotificationSettings> {
  return invoke<NotificationSettings>('notification_level');
}

/** Sets this account's notification level in its push rules. */
export function setNotificationLevel(level: Exclude<NotificationLevel, 'custom'>): Promise<void> {
  return invoke<void>('set_notification_level', { level });
}

/** The devices (sessions) signed in to this account. */
export function deviceList(): Promise<DeviceList> {
  return invoke<DeviceList>('device_list');
}

/** The local profiles (accounts) on this computer, by slot number only. */
export function profileList(): Promise<ProfileList> {
  return invoke<ProfileList>('profile_list');
}

/**
 * Makes a new profile and switches to it. The core then closes this window,
 * locks the stores and starts again with the new profile.
 */
export function addProfile(): Promise<void> {
  return invoke<void>('add_profile');
}

/** Switches to the profile in this slot, as `addProfile` does. */
export function switchProfile(slot: number): Promise<void> {
  return invoke<void>('switch_profile', { slot });
}

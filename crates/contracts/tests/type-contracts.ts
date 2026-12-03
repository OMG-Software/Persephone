import type {
  AccountStatus,
  AppStatus,
  CallCamera,
  CallScreen,
  CallDevices,
  CallIntent,
  CallRings,
  CallEnd,
  CallJoinError,
  CallReadiness,
  CallStatus,
  CallParticipantLevel,
  CallStats,
  CallDeviceTestKind,
  CallDeviceTestState,
  CallDeviceTestStatus,
  CallUnavailable,
  CallVideoTile,
  LocalSearchFilters,
  ConnectionHealth,
  AppMenuState,
  AppMenuStatus,
  DiagnosticsStatus,
  AttachmentKind,
  SyncMode,
  ImagePick,
  ImageView,
  ModuleProcess,
  ModuleReason,
  DisplaySession,
  ModuleScanState,
  ModuleSignature,
  PendingMessage,
  RoomChange,
  RoomPicture,
  RoomSettings,
  RoomSummary,
  ThirdPartyModule,
  ThirdPartyModules,
  TextBlock,
  TextSpan,
  TimelineItem,
} from "../generated/contracts.js";

// ADR-0075: formatted text is a closed tree. No block or span holds HTML,
// an image or a style.
const htmlBlock: TextBlock = {
  // @ts-expect-error formatted text has no HTML block
  kind: "html",
  text: "<b>x</b>",
};

const imageSpan: TextSpan = {
  // @ts-expect-error formatted text has no image span
  kind: "image",
  src: "https://example.invalid/a.png",
};

const blinkMark: TextSpan = {
  kind: "text",
  text: "x",
  // @ts-expect-error only the four marks are valid
  marks: ["blink"],
  link: null,
};

const formattedMessage: TimelineItem = {
  kind: "message",
  event_id: "$e",
  sender: "@a:s",
  body: "**x**",
  formatted: [{ kind: "paragraph", spans: [{ kind: "text", text: "x", marks: ["strong"], link: null }] }],
  origin_server_ts: null,
  reply_to: null,
};

const account = { state: "signed_out", userId: null, error: null, presenceRefused: false } as const;

const invalidTag: TimelineItem = {
  // @ts-expect-error only serialized snake-case enum tags are valid
  kind: "future_variant",
  event_id: "$e",
  sender: "@a:s",
  body: "text",
  origin_server_ts: null,
};

const invalidName: RoomSummary = {
  // @ts-expect-error the Serde camelCase property is roomId
  room_id: "!r:s",
  displayName: null,
  unreadCount: 0,
  encryption: "encrypted",
  contact: null,
  pictureId: null,
  hasCall: false,
};

const pictureWithUrl: RoomPicture = {
  pictureId: "0123456789abcdef",
  image: { handle: "h", width: 1, height: 1, bands: 1, bandRows: 1 },
  // @ts-expect-error a room picture is named by its ID, never by URL
  url: "mxc://s/m",
};

const unknownStore: AppStatus = {
  version: "0",
  revision: "unknown",
  milestone: "P1",
  // @ts-expect-error only the core's store codes are valid
  store: "plaintext",
  account,
};

const unknownAccountState: AppStatus = {
  version: "0",
  revision: "unknown",
  milestone: "P1",
  store: "protected",
  // @ts-expect-error only the core's account states are valid
  account: { state: "logged_in", userId: null, error: null, presenceRefused: false },
};

const unknownNotice: TimelineItem = {
  kind: "notice",
  event_id: "$e",
  sender: "@a:s",
  // @ts-expect-error only the core's notice kinds are valid
  notice: "redacted",
  origin_server_ts: null,
};

const removedNotice: TimelineItem = {
  kind: "notice",
  event_id: "$e",
  sender: "@a:s",
  // @ts-expect-error the core no longer sends an unsupported notice
  notice: "unsupported",
  origin_server_ts: null,
};

const unknownOtherEvent: TimelineItem = {
  kind: "other",
  event_id: "$e",
  sender: "@a:s",
  origin_server_ts: null,
  // @ts-expect-error only the core's other-event kinds are valid
  event: "teleport",
  event_type: "x",
  state: false,
  deleted: false,
};

const bigTime: TimelineItem = {
  kind: "message",
  event_id: "$e",
  sender: "@a:s",
  body: "text",
  // @ts-expect-error times are JavaScript numbers, not bigint
  origin_server_ts: 1n,
};

const bigImageSize: TimelineItem = {
  kind: "image",
  event_id: "$e",
  sender: "@a:s",
  origin_server_ts: null,
  name: "n",
  // @ts-expect-error sizes are JavaScript numbers, not bigint
  size: 1n,
  width: null,
  height: null,
  encrypted: true,
};

const unknownMime: ImagePick = {
  kind: "draft",
  preview: { handle: "h", width: 1, height: 1, bands: 1, bandRows: 1 },
  size: 1,
  // @ts-expect-error only PNG and JPEG are sent
  mime: "image/gif",
};

// @ts-expect-error the band height is required to place each band
const missingBandRows: ImageView = { handle: "h", width: 1, height: 1, bands: 1 };

const missingKind: PendingMessage = {
  localId: 1,
  roomId: "!r:s",
  // @ts-expect-error a pending message is text, an image, an edit or a file
  kind: "video",
  body: "",
  state: "queued",
  eventId: null,
  failure: null,
  queuedAt: 0,
};

const unknownChange: RoomChange = {
  // @ts-expect-error only the closed set of room changes is valid
  kind: "state",
  type: "m.room.server_acl",
};

const wrongChangeField: RoomChange = {
  kind: "kick",
  // @ts-expect-error the Serde camelCase property is userId
  user_id: "@b:s",
};

// @ts-expect-error the main address is required, though it may be null
const missingMainAddress: RoomChange = { kind: "canonical_alias", altAliases: [] };

// @ts-expect-error only the known join rules are valid
const unknownJoinRule: RoomSettings["joinRule"] = "open";

// @ts-expect-error the store state is required
const missingStore: AppStatus = { version: "0", revision: "unknown", milestone: "P1", account };

// @ts-expect-error the revision is required
const missingRevision: AppStatus = { version: "0", milestone: "P1", store: "protected", account };

// @ts-expect-error a presence refusal is a flag, never the server's text
const refusalText: AccountStatus["presenceRefused"] = "Presence is disabled";

const missingRefusal: AppStatus = {
  version: "0",
  revision: "unknown",
  milestone: "P1",
  store: "protected",
  // @ts-expect-error whether presence is refused is always stated
  account: { state: "signed_out", userId: null, error: null },
};

void invalidTag;
void invalidName;
void unknownStore;
void missingStore;
void refusalText;
void missingRefusal;
void missingRevision;
void unknownAccountState;
void unknownNotice;
void removedNotice;
void unknownOtherEvent;
void bigTime;
void bigImageSize;
void unknownMime;
void missingBandRows;
void pictureWithUrl;
void missingKind;
void unknownChange;
void wrongChangeField;
void missingMainAddress;
void unknownJoinRule;

// @ts-expect-error nullable filter fields must be present
const missingFilter: LocalSearchFilters = { sender: null, fromMs: null };
const validFilters: LocalSearchFilters = { sender: null, fromMs: 0, beforeMs: null };
// @ts-expect-error filter timestamps use JavaScript numbers
const bigintFilter: LocalSearchFilters = { sender: null, fromMs: 1n, beforeMs: null };
// @ts-expect-error only the defined attachment kinds are accepted
const unknownAttachment: AttachmentKind = "videos";
// @ts-expect-error only the defined sync modes are accepted
const unknownSync: SyncMode = "polling";
// @ts-expect-error missing health observations must be explicit null
const missingHealth: ConnectionHealth = { accountState: "signed_out", storeState: "protected", syncMode: "unknown", consecutiveFailures: 0, retryDelayMs: 0, lastError: null };
const logOn: DiagnosticsStatus = { on: true, full: false, failed: false, available: true, path: "/p/diagnostics/persephone.jsonl" };
const logNever: DiagnosticsStatus = { on: false, full: false, failed: false, available: false, path: null };
// @ts-expect-error a log with no file names it as explicit null
const logMissingPath: DiagnosticsStatus = { on: false, full: false, failed: false, available: true };
// @ts-expect-error the write-failure flag is required
const logMissingFailed: DiagnosticsStatus = { on: true, full: false, available: true, path: null };
// @ts-expect-error the state names a file only, never its content
const logWithText: DiagnosticsStatus = { ...logOn, lines: ["x"] };
const menuAbsent: AppMenuStatus = { state: "absent" };
const menuStates: AppMenuState[] = ["unavailable", "provided", "absent", "added", "outdated"];
// @ts-expect-error only the defined app menu states are accepted
const menuInstalled: AppMenuStatus = { state: "installed" };
// @ts-expect-error the app menu state names no path
const menuWithPath: AppMenuStatus = { ...menuAbsent, path: "/home/example/Persephone.AppImage" };
// @ts-expect-error only the defined module scan states are accepted
const unknownScan: ModuleScanState = "done";
// @ts-expect-error only the defined module signatures are accepted
const unknownSignature: ModuleSignature = "signed";
// @ts-expect-error only the defined module reasons are accepted
const unknownModuleReason: ModuleReason = "writable";
// @ts-expect-error only Wayland, X11 and unknown are display sessions
const unknownDisplaySession: DisplaySession = "xwayland";
const knownDisplaySessions: DisplaySession[] = ["wayland", "x11", "unknown"];
// @ts-expect-error a module row needs its reason
const missingReason: ThirdPartyModule = { id: "a", fileName: "a.so", path: "/a.so", signer: null, signature: "not_checked", processes: ["core"], firstSeen: 1, acknowledged: false };
// @ts-expect-error only the defined module processes are accepted
const unknownProcess: ModuleProcess = "webview";
// @ts-expect-error a missing signer must be explicit null
const missingSigner: ThirdPartyModule = { id: "a", fileName: "a.dll", path: "C:\a.dll", signature: "unsigned", reason: "signer", processes: ["core"], firstSeen: 1, acknowledged: false };
// @ts-expect-error a missing scan time must be explicit null
const missingScan: ThirdPartyModules = { state: "pending", modules: [], truncated: false, incomplete: false };
const validModules: ThirdPartyModules = { state: "ready", scannedAt: null, modules: [{ id: "a", fileName: "a.dll", path: "C:\a.dll", signer: null, signature: "not_checked", reason: "no_file", processes: ["core", "web_view"], firstSeen: 1, acknowledged: false }], truncated: false, incomplete: false };
// @ts-expect-error the incomplete flag is required
const missingIncomplete: ThirdPartyModules = { state: "pending", scannedAt: null, modules: [], truncated: false };
void unknownScan;
void unknownSignature;
void unknownModuleReason;
void unknownDisplaySession;
void knownDisplaySessions;
void missingReason;
void unknownProcess;
void missingSigner;
void missingScan;
void missingIncomplete;
void validModules;
void missingFilter;
void validFilters;
void bigintFilter;
void unknownAttachment;
void unknownSync;
void missingHealth;
const idleCall: CallStatus = { phase: "idle", roomId: null, muted: false, deafened: false, volume: 100, participants: [], ended: null, joinError: null, camera: "off", screen: "off", video: [], ringDeclined: false, deviceChange: null, effectRefused: false, mirror: true, autoLevel: true, micGain: 100, strongNoise: true };
const readyCall: CallReadiness = { available: false, reason: "no_call_server", activeMembers: 0 };
// @ts-expect-error a status carries codes, never a token or URL
const callWithToken: CallStatus = { ...idleCall, token: "secret" };
// @ts-expect-error only the defined unavailable reasons are accepted
const unknownReason: CallUnavailable = "no_microphone";
// @ts-expect-error only the defined end codes are accepted
const unknownEnd: CallEnd = "crashed";
// @ts-expect-error only the defined join errors are accepted
const unknownJoin: CallJoinError = "busy";
const noDevices: CallDevices = { supported: true, recording: [{ id: "a", name: "Microphone" }], playout: [], cameras: [{ id: "c", name: "Camera" }], selectedRecording: null, selectedPlayout: null, selectedCamera: null, volume: 100, autoLevel: true, micGain: 100, strongNoise: true, effect: { background: "none", blur: 50, filter: "none" }, mirror: true, videoQuality: "auto", backgroundEffects: false, unreadable: false };
// @ts-expect-error only the defined backgrounds are accepted, never a picture path
const backgroundPath: CallDevices = { ...noDevices, effect: { background: "C:/me.jpg", blur: 50, filter: "none" } };
// @ts-expect-error only the defined colour filters are accepted
const unknownFilter: CallDevices = { ...noDevices, effect: { background: "none", blur: 50, filter: "sepia" } };
// @ts-expect-error an effect carries its three fields, nothing else
const effectWithUrl: CallDevices = { ...noDevices, effect: { background: "none", blur: 50, filter: "none", url: "https://x" } };
// @ts-expect-error only the closed set of send resolutions is accepted
const unknownQuality: CallDevices = { ...noDevices, videoQuality: "2160p" };
// @ts-expect-error the device list says whether blur and pictures can run
const missingBackgroundEffects: CallDevices = { ...noDevices, backgroundEffects: undefined };
// @ts-expect-error a device list carries IDs and names, nothing else
const deviceWithPath: CallDevices = { ...noDevices, recording: [{ id: "a", name: "b", path: "c" }] };
// @ts-expect-error the saved choice must be explicit null, not missing
const missingChoice: CallDevices = { supported: true, recording: [], playout: [], cameras: [], selectedRecording: null, selectedPlayout: null, volume: 100, unreadable: false };
const ringList: CallRings = { rings: [{ ringId: 1, roomId: "!r:s", caller: "@a:s", kind: "room", intent: "video", secondsLeft: 5 }] };
// @ts-expect-error a ring carries no name or text, only IDs, the intent and the time left
const ringWithName: CallRings = { rings: [{ ...ringList.rings[0], name: "x" }] };
// @ts-expect-error only audio and video are intents
const unknownIntent: CallIntent = "hologram";
// @ts-expect-error only the defined device change failures are accepted
const unknownDeviceChange: CallStatus = { ...idleCall, deviceChange: "unplugged" };
const levelList: CallParticipantLevel[] = [{ userId: "@a:s", deviceId: "D", level: 40 }];
// @ts-expect-error a level carries the device and a number, nothing else
const levelWithName: CallParticipantLevel = { ...levelList[0], name: "x" };
const detailsTable: CallStats = {
  microphone: { level: 40, bitrateKbps: null, packetsSent: 3, packetsLost: null, jitterMs: null, rttMs: null },
  camera: null,
  screen: null,
  participants: [{ userId: "@a:s", deviceId: "D", audio: null, video: null }],
  connections: [{ connection: 0, outgoingKbps: null, sendKbps: 40, receiveKbps: null, rttMs: 20 }],
};
// @ts-expect-error statistics carry numbers and IDs, never an address or a codec name
const detailsWithAddress: CallStats = { ...detailsTable, connections: [{ ...detailsTable.connections[0], address: "10.0.0.1" }] };
// @ts-expect-error an unknown value is null, not missing
const detailsMissingValue: CallStats = { ...detailsTable, microphone: { level: 1, packetsSent: 3, packetsLost: null, jitterMs: null, rttMs: null } };
const testStatus: CallDeviceTestStatus = { id: 4, test: "camera", state: "running", stream: 2, effectRefused: true };
// @ts-expect-error the test ID is required
const noTestId: CallDeviceTestStatus = { test: "camera", state: "running", stream: 2, effectRefused: false };
// @ts-expect-error the effect refusal is a flag, not a reason
const refusalWithReason: CallDeviceTestStatus = { ...testStatus, effectRefused: "no mask" };
// @ts-expect-error only the defined device tests are accepted
const unknownTest: CallDeviceTestKind = "kettle";
// @ts-expect-error only the defined test states are accepted
const unknownTestState: CallDeviceTestState = "exploded";
// @ts-expect-error the declined flag is required
const missingDeclined: CallStatus = { ...idleCall, ringDeclined: undefined };
// @ts-expect-error the deafen flag is required
const missingDeafened: CallStatus = { ...idleCall, deafened: undefined };
// @ts-expect-error the volume is a number
const textVolume: CallStatus = { ...idleCall, volume: "100" };
// @ts-expect-error only the defined camera states are accepted
const unknownCamera: CallCamera = "notFound";
// @ts-expect-error only the defined screen states are accepted
const unknownScreen: CallScreen = "notFound";
// @ts-expect-error the screen state is required
const missingScreen: CallStatus = { phase: "idle", roomId: null, muted: false, participants: [], ended: null, joinError: null, camera: "off", video: [] };
const sharingScreen: CallScreen = "starting";
void sharingScreen;
// @ts-expect-error the camera state is required
const missingCamera: CallStatus = { phase: "idle", roomId: null, muted: false, deafened: false, volume: 100, participants: [], ended: null, joinError: null, screen: "off", video: [] };
// @ts-expect-error a tile names its participant explicitly, or null
const tileWithoutParticipant: CallVideoTile = { tile: 0, own: true, stream: 0 };
// @ts-expect-error a tile carries no picture data or URL
const tileWithUrl: CallVideoTile = { tile: 0, participant: null, own: true, stream: 0, url: "x" };
// @ts-expect-error a tile names its stream number
const tileWithoutStream: CallVideoTile = { tile: 0, participant: null, own: true };
const remoteTile: CallVideoTile = { tile: 1, participant: { userId: "@a:s", deviceId: "D" }, own: false, stream: 1 };
void unknownCamera;
void missingCamera;
void unknownScreen;
void missingScreen;
void missingDeafened;
void textVolume;
void tileWithoutParticipant;
void tileWithoutStream;
void tileWithUrl;
void remoteTile;
void noDevices;
void backgroundPath;
void unknownFilter;
void effectWithUrl;
void missingBackgroundEffects;
void deviceWithPath;
void missingChoice;
void idleCall;
void readyCall;
void callWithToken;
void unknownReason;
void unknownEnd;
void unknownJoin;
void ringList;
void ringWithName;
void unknownIntent;
void missingDeclined;
void logOn;
void logNever;
void logMissingPath;
void logMissingFailed;
void logWithText;
void menuAbsent;
void menuStates;
void menuInstalled;
void menuWithPath;
void unknownDeviceChange;
void levelWithName;
void testStatus;
void noTestId;
void refusalWithReason;
void unknownTest;
void unknownTestState;

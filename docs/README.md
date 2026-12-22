# Documentation

## Plans

- [Project plan](planning/project-plan.md): approved scope, open decisions, and milestones.
- [Feasibility workbench](planning/feasibility.md): current status, recorded results, and P0 acceptance blockers.
- [Live call test plan](planning/live-call-test.md): the interop run that gates any claim that calls work; run on Synapse, Merovingian and TLS still open.
- [Architecture and development plan](architecture/development-plan.md): current component layout, planned application structure, and implementation sequence.
- [SDK lifecycle completion contract](architecture/sdk-lifecycle.md): required stop-and-join ownership before lock, logout or store handoff can be approved.
- [Image messaging design](architecture/image-messaging.md): P5 design for sending and receiving images, pixel transport and limits; built on Windows.
- [Security design](architecture/security-design.md): proposed threat boundaries, controls, and release gates, and why the web view is the more secure design.
- [Security baseline](security/baseline.md): the DASA requirements, the selected CASA requirements and our own web view controls that every change must keep, with status, evidence, open gaps and rules.
- [Development guide](development.md): workspace commands, toolchain requirements, and local data layout.
- [Release guide](release.md): signing secrets, cutting a draft release, and verifying downloads.
- [Room tools](room-tools.md): drafts, partial local message search, ignore/report disclosures, room organisation, date navigation, pins, attachment browsing, search filters and connection health; implemented, with automated checks recorded and native UI/live-server acceptance open.
- [Room navigation and inspection](adr/0036-bound-room-navigation-and-inspection-in-the-core.md) (proposed): authority, disclosure and resource bounds for five room tools.

## Decisions

- [ADR index](adr/index.md): accepted and proposed architectural decisions.
- [ADR-0000](adr/0000-use-tauri-for-the-desktop-client.md): Tauri as the desktop framework.
- [ADR-0001](adr/0001-prefer-sliding-sync-with-classic-sync-fallback.md): Sliding Sync preference and classic fallback.
- [ADR-0002](adr/0002-use-sdk-owned-matrix-cryptography-and-explicit-features.md): SDK-owned cryptography and explicit features.
- [ADR-0003](adr/0003-run-untrusted-media-decoding-in-a-webassembly-sandbox.md): WebAssembly decoder with no networking capability, inside OS containment.
- [ADR-0004](adr/0004-separate-the-key-holding-core-from-the-web-view-process.md): the key-holding core runs in its own process; the Tauri process is a keyless UI relay.
- [ADR-0005](adr/0005-share-room-keys-only-with-cross-signed-devices.md): room keys only for cross-signed devices, messages shown only from cross-signed devices, confirmed sends in unencrypted rooms, secrets in the core's windows.
- [ADR-0006](adr/0006-require-an-unlock-secret-for-the-local-profile.md): a profile passphrase (Argon2id, inside DPAPI) to open the local profile, upgrade of DPAPI-only profiles, and a reset confirmed in the core's window.
- [ADR-0007](adr/0007-block-sending-to-a-changed-contact-identity-until-approved.md): sending pauses while a contact's identity changed, until the user approves in the core's window or verifies again.
- [ADR-0008](adr/0008-restart-the-core-process-to-finish-a-lock-after-the-client-ran.md) (proposed): after a client ran, a lock or sign-out finishes by closing the stores and restarting the core process.
- [ADR-0009](adr/0009-strip-sent-image-metadata-and-load-received-images-on-request.md): sent images lose their metadata in the guest; received images load only when the user asks.
- [ADR-0010](adr/0010-linux-platform-layer.md): Linux keeps the store key in Secret Service, shows prompts with GTK in the core, caps the UI with a systemd scope, and confines the worker with seccomp.
- [ADR-0011](adr/0011-macos-platform-layer.md): macOS keeps the store key in Keychain, shows prompts with AppKit on the main thread, and confines the worker with Seatbelt; the UI's memory is not capped (accepted risk).
- [ADR-0012](adr/0012-sign-and-publish-releases-as-drafts.md): release artifacts are signed (PFX for Windows, Developer ID for macOS, cosign and GPG checksums) and published as drafts.
- [ADR-0013](adr/0013-open-a-default-profile-when-none-is-given.md) (proposed; already implemented, owner decision pending): with no `--profile`, the core opens a fixed per-user local profile folder; synthetic rooms only with `--demo`.
- [ADR-0014](adr/0014-start-encrypted-direct-conversations-by-matrix-id.md): start an encrypted direct conversation by exact Matrix ID, with user-directory search behind a switch that is off by default; accept or decline direct-message invitations; refuse people without a cross-signing identity.
- [ADR-0032](adr/0032-keep-bounded-room-drafts-in-the-encrypted-profile.md) (proposed): bounded text and reply drafts in the encrypted profile.
- [ADR-0033](adr/0033-search-only-the-existing-encrypted-event-cache.md) (proposed): bounded local cache search with no HTTP or new index and explicit partial coverage.
- [ADR-0034](adr/0034-ignore-users-and-report-events-through-the-homeserver.md) (proposed): standard Matrix ignore account data and explicit reports to the account's homeserver.
- [ADR-0035](adr/0035-keep-favourites-and-room-sections-local-to-the-profile.md) (proposed): local encrypted favourites and named sections, without Matrix room tags.
- [ADR-0037](adr/0037-browse-public-room-directories-and-join-only-listed-rooms.md) (proposed): browse a public room directory through the homeserver, and join only rooms a listed page offered as open to anyone.
- [ADR-0043](adr/0043-make-audio-calls-through-matrixrtc-in-a-contained-call-worker.md) (proposed): audio calls through MatrixRTC and a LiveKit SFU, with WebRTC in a contained call worker that gets only the SFU token, TURN credentials and frame keys; direct connection with a proxy only after confirmation.
- [ADR-0050](adr/0050-make-the-profile-passphrase-optional-and-off-by-default.md): the profile passphrase is optional and off by default; the OS vault alone wraps the store key until the user turns the passphrase on, and Lock shows only while it is on.

## Evidence

Run records and supporting artifacts are grouped under [evidence](evidence). The [verification ledger](evidence/verification.json) records the checks, statuses, and source hashes. Historical evidence preserves original command lines and paths as provenance; use the Development guide for current commands and locations.

- [Checks of the published programs](evidence/binary-checks.md): exploit mitigations, signatures and a secret scan of the unsigned `latest` files on 22 December 2026; static inspection only, nothing was run.
- [Room tools](evidence/room-tools.md): coordinated checks passed on 1 November 2026; source hashes, behavior coverage, and remaining live/native acceptance work.
- [Room navigation and media health](evidence/room-navigation-media-health.md): automated checks and remaining native UI/live-server acceptance.
- [Room navigation review fixes](evidence/room-navigation-review-fixes.md): pin edits and time limits, visible date targets, UI corrections and reproducible documentation checks for PR 47.
- [Room navigation review refinements](evidence/room-navigation-review-refinements.md): historical source-path and Markdown-link checker refinements, plus pin-preview isolation. Full check passed on 2 November 2026; two Windows symlink cases were skipped.
- [Checker CI root fix](evidence/room-navigation-ci-root-fix.md): canonical temporary roots and a portable alias regression; Python tools suite passed with two Windows symlink skips.
- [CodeRabbit merge follow-up](evidence/room-navigation-coderabbit-merge-fixes.md): function documentation and a regression for unreadable ignore state in invalid pin-relation projection.
- [CodeRabbit inline fixes](evidence/room-navigation-coderabbit-inline-fixes.md): rejected pin previews skip edit-parent reads; Markdown comment backticks cannot hide real links. Core and Python regression suites passed.
- [Room navigation monitor fixes](evidence/room-navigation-monitor-fixes.md): later PR 47 findings, bounded replacement responses, Git option validation, deterministic edits and sender/label corrections.
- [SonarQube follow-up](evidence/room-navigation-sonar-follow-up.md): HTTPS parser prefix, frontend recheck and evidence for the Git revision false positive that needs remote triage.
- [Room tools review fixes](evidence/room-tools-review-fixes.md): strict nullable contracts, search-context retention, ignored-list recovery and the Windows HTTP test correction; local verification on 1 November 2026.

- [Independent recipients with SAS-verified devices](evidence/verified-recipients.md): two-user verification and bidirectional encrypted messaging on both disposable homeservers.
- [Encrypted native Sliding Sync and classic transition](evidence/encrypted-sliding-sync.md): sync-handler delivery, key/device continuity, and continued encrypted messaging across a completed-operation switch.

- [Encrypted-store restart](evidence/encrypted-restart.md): separate-process session, device-trust and room-key recovery, offline decryption and resumed native encrypted delivery.

- [Capability-selected sync and classic fallback](evidence/capability-fallback.md): real classic-only Synapse, controlled capability origins for both servers, and failure controls with independent request counters.
- [Bounded room and timeline views](evidence/mock-views.md): synthetic data through the core; hostile names and bodies, byte-bounded paging, real-app walkthrough.
- [Native sign-in and real rooms](evidence/matrix-sign-in.md): core-owned Windows prompt, encrypted session, Sliding/classic sync, Matrix views; live runs on Merovingian, Synapse and classic-only Synapse.
- [Failed window retry](evidence/window-retry.md): on Windows, the core offers Retry when the web view's processes exit while the UI runs, or the page sends no request within 30 s; a UI that exits on its own is not retried. This host's crash dumps all fail inside a third-party overlay hook (not tested with it removed).
- [Injected DLL hardening](evidence/injected-dll-hardening.md): on Windows, the core and UI refuse global-hook and other extension-point DLLs and images not signed through Microsoft, and later also images from network shares or labelled low integrity; the demo app runs with the first two policies; WebView2 processes are not covered.
- [Third-party module report](evidence/third-party-module-report.md): on Windows, the core lists other code loaded into the core, UI and WebView2 processes, checks signatures offline, and shows it in Settings > Security with a notice until reviewed; automated checks pass, the panel was not seen live.
- [Capture protection](evidence/capture-protection.md): on Windows, the UI excludes its main window from screen capture by default, with a Settings > Security switch per account; checks and a live display-affinity read are recorded.
- [Device tests on Linux and macOS](evidence/device-tests-linux-macos.md): on Linux the microphone and speaker tests run in the contained worker against `pipewire-pulse`, and a missing sink is `DeviceNotFound`; a later synthetic session test (27 November 2026, no call loop and no SFU) moves a child process's own streams on a disposable PipeWire server, and a change during a running call is still unrun; the macOS backend is compiled for an Apple target only, not run.
- [Camera in the call worker (Windows)](evidence/camera-windows.md): with only the named `webcam` capability the camera opens with access denied inside the call worker's AppContainer; the `webcam` device capability SID makes it open (ADR-0048 amendment).
- [Screen capture in the call worker (Windows)](evidence/screen-share-windows.md): Windows.Graphics.Capture and DXGI Desktop Duplication fail with access denied inside the call worker's AppContainer; GDI `BitBlt` copied a real picture there with the worker's own capabilities and mitigations (ADR-0053). The worker no longer captures the screen on Windows: ADR-0067 (proposed) captures it with Windows.Graphics.Capture in a helper process outside the container, which writes frames to the worker over a pipe. The GDI measurement stays in the containment gate, and the evidence file also records the helper measurements of 25 and 26 November 2026.
- [Sign-out](evidence/sign-out.md): remote revocation, key deleted first, crash-safe wipe of the local profile; live runs on Merovingian and Synapse.
- [Encryption setup](evidence/encryption-setup.md): identity-based key sharing, cross-signing and recovery set up from the page with secrets only in the core's windows, recovery-key verification; live runs on Merovingian and Synapse.
- [Encrypted sending](evidence/encrypted-sending.md): outbox with per-room order and same-transaction retries, consent before unencrypted sends; live two-account runs on Merovingian and Synapse with an unsigned-device control.
- [Own-device verification](evidence/own-device-verification.md): emoji comparison with another device of the same account, in both directions and with a mismatch; live runs on Merovingian and Synapse, and why a request from an unknown device is lost.
- [Encrypted text exit runs](evidence/encrypted-text-exit-runs.md): unclear delivery retried once, a new device without keys until signed, withheld keys, and recovery on a clean profile; live runs on Merovingian and Synapse.
- [Identity changes](evidence/identity-changes.md): sending pauses while a room member's identity changed (ADR-0007) until the user accepts it in the core's window or verifies it; live runs on Merovingian and Synapse.
- [Image messaging](evidence/image-messaging.md): images sent to and received from Element Web on both servers; click to load, metadata removed, hostile files, classic sync and timing. Element's own display of a sent image was not observed (its service worker did not load), and the truncated-JPEG step failed at `9fbf074`; its fix is covered by automated tests only, not rerun live.
- [Element Web interoperability](evidence/element-web-interop.md): emoji verification and encrypted text in both directions with Element Web v1.12.32, and a withheld key for an unsigned new Element session; live runs on Merovingian and Synapse.
- [Native window hand checks](evidence/native-windows-hand-checks.md): the P4 checklist for the core's native windows; not run yet.
- [Account settings](evidence/account-settings.md): password change, email and phone, verifying another session, the recovery-key change and file, the notification level and content-free desktop notifications through the core; live run on Merovingian only, native windows not exercised.
- [Contact verification](evidence/contact-verification.md): emoji comparison with another person in an existing direct-message room, in both directions and with a mismatch; live runs on Merovingian and Synapse, lazy members, `m.direct` refresh and Synapse's message rate limit.
- [Audio calls with Element Call](evidence/live-calls.md): two-way encrypted audio with Element Call 0.28.2, mute, key rotation on rejoin, leave, lock, close, a killed worker, the proxy warning and the missing loopback exemption; three product faults found and fixed; Windows and Synapse only, plain loopback without TLS, debug builds.
- [Call audio level](evidence/call-audio-level.md): on the owner's Windows PC the call's audio module did not lower other programs, and the device choice was lost when the voice engine started (fixed in `webrtc-sys`, which now keeps the chosen device by its ID); on a Linux test VM, quiet speech (-40 dBFS RMS) arrived 8.4 dB louder with the patched build than with the base build; ignored tests outside the AppContainer, no full call.
- [Session owner](evidence/session-owner.md): lock and unlock while running; leases, generation fencing, retained ownership on timeout; real-app walkthrough.
- [Unlock secret](evidence/unlock-secret.md): profile passphrase with Argon2id inside DPAPI, upgrade of DPAPI-only profiles, wrong-entry limit, native-confirmed reset, Lock help text.
- [Protected local store](evidence/protected-store.md): DPAPI-wrapped store key, core-owned SDK SQLite stores, fail-closed key states, real-app walkthrough.
- [Live room updates](evidence/live-updates.md): content-free, coalescing core events for subscribed rooms; reply routing; real-app walkthrough including page reloads.
- [Web view to host IPC size](evidence/ipc-transport.md): measured 9× host allocation for page payloads up to 256 MiB, which led to the core/UI split ([ADR-0004](adr/0004-separate-the-key-holding-core-from-the-web-view-process.md)); after the split, floods leave the core's memory unchanged.
- [Tauri shell and IPC permissions](evidence/tauri-shell.md) (20 October 2026, before Matrix, storage and media were wired in): one allowlisted command, strict CSP, navigation and window policy; mock-runtime and real web view checks.
- [Contained media worker](evidence/media-worker.md): self-checking worker under AppContainer, Job and mitigations; memory and deadline results.
- [WebAssembly decoder sandbox](evidence/wasm-decoder.md): import allowlist, memory/fuel limits, hostile-module tests and 16-megapixel benchmark.
- [SDK task ownership and cooperative stop](evidence/sdk-lifecycle.md): retained Rust task ownership, controlled SDK barriers and the unresolved full SDK shutdown contract.
- [AppImage icon and compression](evidence/appimage-icon.md): gzip against zstd for the 0.3.0 AppImage (12.8 MB more, twice the unpack time), and Ubuntu's libappimage reading the zstd image's icon; no KDE desktop run.
- [Rust dependencies and advisories](evidence/dependencies.md): OSV audits of the root lockfile (latest entry 23 October 2026), the maintenance disposition, compiled-graph reviews, and a historical per-package inventory.

Earlier P0 probes (19 and 20 October 2026; historical run records with pre-restructure paths):

- [Windows platform sandbox](evidence/windows-sandbox.md): AppContainer worker containment and the network-denial differential that leaves the native sandbox gate failing.
- [Storage and credentials](evidence/storage.md): encrypted SDK store coverage, wrong-key failure without a silent reset, and a no-key open that still permits plaintext writes.
- [Matrix SDK and synchronization](evidence/matrix-sync.md): Matrix Rust SDK 0.19.1 sync behavior against disposable Merovingian and Synapse.
- [Encrypted-message smoke](evidence/encrypted-messaging.md): first encrypted send and decrypt, superseded by the independent-recipient test.
- [Cooperative sync drain](evidence/sync-lifecycle.md): first stop-and-drain probe of SDK sync work.
- [Tauri IPC source review](evidence/tauri-ipc.md): Tauri 2.12.4 parsing and allocation order, and payload tracing.
- [Frontend feasibility](evidence/frontend.md): Svelte escaping, static build and dependency checks.
- [Contract generation](evidence/contracts.md): Rust DTOs exported to TypeScript with `ts-rs`, with drift checks.
- [Resource admission and worker IPC](evidence/media-protocol.md): byte budgets and the framed worker protocol.

## Research

- [Slint and iced security research](research/slint-iced-security-research.md): dependency and feature investigation retained after the Tauri decision.
- [GTK and Tauri security-model comparison](research/gtk-tauri-security-model.md): rendering and containment considerations.
- [MatrixRTC call standards](research/matrixrtc-call-standards.md): status on 16 November 2026 of the MatrixRTC, LiveKit transport, sticky events and delayed events proposals; server requirements; pinned SDK support. Desk research only; calls are out of scope.

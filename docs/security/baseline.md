# Security baseline (DASA and selected CASA)

Status: in force. Last updated: 22 December 2026.

This document sets the security minimum for all work on Persephone. It has
three parts:

- all 41 requirements of the App Defense Alliance's Desktop Application
  Security Assessment (DASA);
- the 15 requirements of its Cloud Application Security Assessment (CASA)
  that apply to something Persephone does; and
- 9 `LOCAL-*` controls of our own, for the web view and the core.

It replaces the CASA-only minimum of 21 December 2026. The owner approved that
on 22 December 2026: DASA, with CASA items where they apply.

The baseline is a minimum, not a certification and not a security approval.
The project's feasibility and production security gates stay open, and
Persephone is not ready for high-risk use
([feasibility workbench](../planning/feasibility.md)). The project's own rules
in [AGENTS.md](../../AGENTS.md) and the accepted [ADRs](../adr/index.md) are
stricter in many places. They stay in force.

The summaries below are our own words. See [Sources and credit](#sources-and-credit).

## Pinned source

| Item | Value |
| --- | --- |
| Repository | <https://github.com/appdefensealliance/ASA-WG> |
| Tag and commit | `v2.2.0`, `63be51be0977512225c0bedf69c5dd69b98eab90` |
| DASA | Specification and Test Guide 2.2.0 (11 June 2026): 41 requirements |
| CASA | Specification and Test Guide 2.1.1 (3 June 2026): 48 requirements. The `CASA/` folder is the same in tags `v2.1.1` and `v2.2.0`. |

Judge a requirement by the Test Guide at this commit, not by the summary here
and not from memory. A change of the pin is a change of its own, with every
status checked again.

## Rules for every change

These rules apply to every agent and contributor and to every kind of change:
features, fixes, refactors, dependency updates, build and CI changes, and
documentation. The steps are in [AGENTS.md](../../AGENTS.md#security-baseline-gate).

1. **No regression.** A change is blocked if a PASS becomes FAIL or UNKNOWN,
   if a FAIL gets worse, or if new functionality does not meet a requirement
   that applies to it. Severity does not matter.
2. **The author of a pull request is responsible for it.** This includes an
   agent that prepares a pull request for its human. Before opening the pull
   request, the author does the gate and puts its report in the pull request.
   A reviewer's check is a second line of defence. A pull request without the
   report is sent back.
3. **No erosion.** A change must not:
   - lower a status, or remove or weaken the code or test named as evidence;
   - widen an "N/A" or "not selected" reason, or add a surface that makes the
     reason untrue;
   - add a switch, build feature or environment variable that turns a control
     off or loosens it ([Switches that loosen a control](#switches-that-loosen-a-control));
   - loosen a project rule that goes beyond this baseline
     ([Project rules beyond the baseline](#project-rules-beyond-the-baseline)); or
   - weaken a CI check, or its comparison with this document.

   If the work cannot be done without one of these, stop and ask the owner
   before you raise the pull request. Only the owner can approve an exception
   ([Exceptions](#exceptions)).
4. **Feature work waits for G1 to G4.** While one of these is open, feature
   work (a change that adds or extends what the app does) waits. The owner
   decided this on 21 December 2026 and kept it on 22 December 2026 for these
   four gaps only. The other gaps do not hold feature work, but they must not
   get worse. A change that closes a gap, and any other change that is not
   feature work and erodes nothing, can go ahead.

When a change affects a requirement, update its row here in the same pull
request. Keep the name of removed or renamed evidence until its replacement is
named. `python tools/check_baseline.py` checks the IDs, the statuses, and that
the files and tests named as evidence exist.

## Statuses

| Status | Meaning |
| --- | --- |
| PASS | The evidence meets the Test Guide's criteria. For a `LOCAL-*` row, it shows the control. |
| FAIL | The evidence shows that a criterion is not met. |
| UNKNOWN | Not verified. The row says what is missing. |
| N/A | The requirement concerns something Persephone does not have. The row gives the reason. The status is wrong as soon as the reason stops being true. |

Code that looks correct is not proof of runtime, deployment, binary or signing
behaviour. A PASS needs a test, a command with its result, or an inspected
artifact where the criterion is about one of these.

## Scope

Persephone is a desktop client. The project runs no web application, API or
backend: "The app contacts no server that the project operates"
([PRIVACY.md](../../PRIVACY.md)). The user's Matrix homeserver is another
party's service. The server's side of a CASA requirement is therefore never
credited here.

| Component | Where | Standard | Notes |
| --- | --- | --- | --- |
| Core | `persephone`, `crates/core` | DASA; CASA for the selected rows | Entry process. Holds the session, keys, tokens and stores. |
| Core's OAuth listener | `crates/core/src/oauth_login.rs` | BOTH | Part of a desktop program, but also a small HTTP endpoint on `127.0.0.1` that takes one redirect. CASA covers forged and polluted requests to it. |
| UI | `persephone-ui`, `src-tauri`, `frontend` | DASA, `LOCAL-WEB-*`; CASA-6.6.1 | Keyless Tauri host and web view. Untrusted by the core (ADR-0004). |
| Media worker | `persephone-media-worker`, `crates/media-*` | DASA | Decodes untrusted images in a WebAssembly guest, contained. |
| Call worker | `persephone-call-worker`, `crates/call-*`, `third_party` | DASA; CASA-2.1.1 | LiveKit and libwebrtc, contained. |
| Screen helper | `persephone-screen-helper`, `crates/screen-helper` | DASA | Windows only (ADR-0067). |
| Installers and release files | `.github/workflows/release.yml`, `tools/release.py` | DASA | See below. |
| Updater | none | DASA | The app does not check for updates. Users install a new version by hand. |
| Project page | `site/` | CASA-6.4.1 | Static GitHub Pages: no sign-in, form, API or user data. |
| Project accounts | GitHub, signing, SonarQube Cloud | CASA-3.3.1 | They decide what users install. |

- **Shipped systems.** Windows x64 (NSIS per-user, MSI), Linux x64 and arm64
  (AppImage, `.deb`, `.rpm`; `.pkg.tar.zst` for x64), macOS universal (`.dmg`,
  `.app.zip`). All three DASA annexes apply.
- **Distribution.** GitHub Releases, over HTTPS. The only published files are
  the unsigned `latest` pre-release, made on each push to `main`. No signed
  release exists ([release guide](../release.md)).
- **Entry points for untrusted input.** Homeserver and SFU answers, decrypted
  events, received images and files, picked files, pasted images, text the user
  types, the UI's frames, worker replies, the OAuth redirect, and command-line
  options.
- **Sensitive data.** Account password, access and refresh tokens, Matrix
  device and cross-signing keys, recovery key, profile passphrase, store key,
  call keys and SFU tokens, message content, room and user identifiers.
- **IPC.** Inherited standard pipes from the core to the UI and to each worker;
  on Linux a socket pair that passes camera and screen descriptors; on Windows
  a pipe pair for the screen helper; the session bus for Secret Service and the
  portals; the OAuth listener. There is no named endpoint made for other
  programs.
- **Trust boundaries.** Homeserver to core, core to UI, core to each worker,
  one OS user to another, and download to installation.

## DASA requirements

"Affected by" names the main paths and kinds of change. It is a starting point:
think of indirect effects too. Test names are functions or test titles in the
file named before them. "Artifact check" means
`python tools/check_binaries.py --platform <linux|macos|windows> <folder>`, with
`--package <deb|rpm|appimage>` on Linux. It
ran on 22 December 2026 over the `latest` pre-release of commit `4f74c07`; the
results are in [binary checks](../evidence/binary-checks.md).

### 1 Common requirements

| ID | Component | Requirement | Status | Evidence | How to verify | Affected by |
| --- | --- | --- | --- | --- | --- | --- |
| DASA-1.1.1 | Core, call worker | TLS on all external connections. | FAIL | Homeserver, SFU request and LiveKit signalling accept only `https` and `wss`: `crates/core/src/homeserver.rs` `given_other_urls_then_they_are_refused`, `given_plain_http_then_only_development_builds_accept_loopback_literals`; `crates/core/src/calls/sfu.rs` `given_unsafe_sfu_url_then_refused`. Not met for calls: the core passes on plain `turn:` addresses (`crates/core/src/calls/readiness.rs`, `filter_turn`), so the path to a TURN server can have no TLS. See [G1](#gaps). | Capture traffic during sign-in, sync and a call through TURN. | `crates/core/src/homeserver.rs`, `discovery.rs`, `calls/`, `crates/call-worker/`, `third_party/`, network dependencies |
| DASA-1.1.2 | Core, call worker | Refuse invalid, self-signed, expired or untrusted certificates. | UNKNOWN | The core checks against the OS trust store (`rustls-platform-verifier`, `crates/core/src/homeserver.rs`). No setting, option or variable turns checks off. Missing: a test that the core refuses each kind of bad certificate ([E2](#evidence-to-strengthen)), and the same for `turns:` in libwebrtc ([G1](#gaps)). | Connect the core and the call worker to a server with a self-signed, an expired and an unknown-CA certificate. | Same as DASA-1.1.1; `rustls` features |
| DASA-1.1.3 | Core, call worker | TLS 1.2 or later and strong cipher suites. | UNKNOWN | The core offers only TLS 1.3, which is stricter than DASA: `tests/matrix/tests/tls_policy.rs` `given_policy_client_when_connecting_then_client_hello_offers_only_tls_1_3`, `given_policy_client_when_server_selects_tls_1_2_then_client_aborts_with_protocol_version`. Missing: the versions and suites that libwebrtc offers for DTLS-SRTP and `turns:` ([G1](#gaps)). | Inspect the ClientHello of each connection of a call. | Same as DASA-1.1.1 |
| DASA-1.2.1 | Core | No plaintext secrets or personal data in configuration or logs. | FAIL | Settings are in the encrypted store. The opt-in diagnostic log can hold account names, user IDs and IP addresses in plain text (ADR-0058 says so and warns the user), and its secret filter is best-effort for library text ([G4](#gaps)). It is off at every start and erased at the next one: `crates/core/src/diagnostics.rs` `given_new_log_then_it_is_off`, `given_secrets_when_recorded_then_file_has_none`; `crates/core/src/diagnostics/redact.rs` `given_credentials_in_text_then_replaced`. | Turn the log on, sign in, sync and call; search the profile folder for tokens and identifiers. | `crates/core/src/diagnostics.rs`, `crates/core/src/diagnostics/`, `settings.rs`, any new log line or file |
| DASA-1.2.2 | Core | Sensitive local data is encrypted with the platform's secure storage. | PASS | The SDK stores are encrypted; DPAPI, Keychain or Secret Service wraps their key. `crates/core/tests/store.rs` `given_dpapi_then_no_profile_file_holds_the_raw_key_or_the_marker`; `tests/storage/tests/encrypted_stores.rs` `encrypted_olm_account_pickle_is_absent_from_database_and_sidecars`; `crates/core/src/platform/macos/vault.rs` `given_a_temporary_keychain_then_the_secret_is_stored_once_and_locks_fail_closed`; `crates/core/src/platform/linux/vault.rs` `given_a_disposable_keyring_then_the_secret_is_stored_once` (run by `sonar.yml` with a real keyring). With no vault the profile stays locked (LOCAL-CORE-2). | Run these tests on each OS. Search a used profile for a known message, token and key. | `crates/core/src/store.rs`, `vault.rs`, `platform/*/vault.rs`, `platform/unix.rs`, SDK store features |
| DASA-1.2.3 | Core | Sensitive data in memory is cleared after use. | UNKNOWN | Persephone's own copies of passwords, passphrases, keys and the recovery key are in `Zeroizing` memory (`crates/core/src/credentials.rs`, `crates/core/src/passphrase.rs`). Missing: a memory dump of the core after sign-in and after unlock, searched for the password and the passphrase. The SDK's and the toolkit's copies are not controlled (`crates/core/src/platform/linux/credentials.rs` says so). | Dump the core after sign-in with a known test password; search the dump. | `crates/core/src/credentials.rs`, `passphrase.rs`, `platform/*/credentials.rs`, any code that takes a secret |
| DASA-1.2.4 | All programs, release files | No hardcoded secrets in shipped files. | PASS | On 22 December 2026, `gitleaks` 8.30.1 on the readable text of every file in all eleven release files found only the private keys of GnuTLS's self-tests, in the two AppImages ([binary checks](../evidence/binary-checks.md#secret-scan)). They are not Persephone's; for two of the ten, that they are test keys is an inference. Text compressed inside a program is not visible to this scan; its source is in the history scan; four findings in the history of `main`, merge changes included, all synthetic test values, listed in `.gitleaksignore`. The `Secret scan` job of `.github/workflows/security.yml` repeats the history scan on each change. GitHub secret scanning and push protection are on. Signing secrets are in the `release` environment only: `tests/tools/test_workflows.py` `test_a_secret_next_to_dependency_code`. | Run `gitleaks git` on the repository and, on every release file, `gitleaks dir` on the text that the [extraction script](../evidence/binary-checks.md#text-extraction-script) writes: `gitleaks dir` skips program files. | Any source, test fixture, workflow or bundled resource |
| DASA-1.3.1 | All programs | No administrator rights for normal use. | UNKNOWN | `persephone-ui.exe` in the MSI asks for `asInvoker`; the other four Windows programs carry no execution level. The Linux entry `src-tauri/linux/main.desktop` starts the program directly. Nothing asks for elevation in source. Missing: a run of the installed app from a standard account on each OS. | Install and use the app from a standard account. | `src-tauri/windows-app-manifest.xml`, `src-tauri/build.rs`, `src-tauri/linux/`, new helpers |
| DASA-1.3.2 | Core | Tokens and credentials are stored safely; no raw password on disk; tokens expire. | UNKNOWN | Neither the password nor the token is in any profile file: `crates/core/tests/account.rs` `given_valid_credentials_then_rooms_and_history_come_from_the_homeserver_and_survive_a_restart`. Tokens are in the encrypted stores (DASA-1.2.2). Each sign-in makes a new session, and call tokens are made for each call (ADR-0056). The SDK refreshes tokens: `crates/core/src/account.rs` calls `handle_refresh_tokens`. Missing: password sign-in does not ask for a refresh token, so on some homeservers its access token may never expire. No run shows the lifetime. | Sign in with a password on each supported homeserver and read the token's lifetime. | `crates/core/src/account.rs`, `oauth_login.rs`, `session.rs`, SDK updates |
| DASA-1.3.3 | Core | Local unlock uses a salted, hashed verifier, limits guesses and protects cached material. | PASS | The optional passphrase (ADR-0006, ADR-0050) is never stored or compared: Argon2id (64 MiB, 3 passes) derives the key that opens the sealed store key. Five entries, with a wait that doubles. `crates/core/src/passphrase.rs` `given_a_sealed_key_then_only_its_passphrase_opens_it`, `given_wrong_entries_then_the_wait_doubles`, `given_parameter_sets_then_only_bounded_ones_are_accepted`; `crates/core/tests/session.rs` `given_wrong_passphrases_at_unlock_then_the_session_is_rejected_until_a_right_one`. | Run these tests. Enter wrong passphrases in the app. | `crates/core/src/passphrase.rs`, `session.rs`, `store.rs`, `argon2` |
| DASA-1.4.1 | All programs | Untrusted input does not break a security boundary. | UNKNOWN | The six published faults that let a homeserver break the encryption boundary are fixed ([G5](#gaps)); `crates/core/tests/conversations.rs` `given_a_server_that_hides_the_encryption_event_then_a_new_room_is_still_encrypted`. Persephone's own controls hold in tests: bounded typed frames, `crates/core-protocol/src/lib.rs` `given_unknown_command_field_or_kind_then_receive_refuses`, `given_oversized_control_header_then_body_is_never_read`; `crates/contracts/tests/contracts.rs` `serde_rejects_unknown_fields_and_variants`; bounded answers, `crates/core/src/calls/sfu.rs` `given_oversized_response_then_refused`; checked room IDs, `crates/core/tests/serve.rs` `given_subscriptions_then_bad_rooms_and_too_many_are_refused`, `given_call_commands_then_room_ids_are_checked_and_synthetic_data_has_no_call`. Missing: no parser is fuzzed, and no hostile input was sent to the running programs. | Send malformed, oversized and hostile input to each entry point; fuzz the frame and image parsers. | Every parser, protocol crate, `crates/core/src/views.rs`, `matrix_views.rs`, `bounded.rs`, SDK updates |
| DASA-1.4.2 | Core, UI, workers | No OS command injection. | PASS | No shell runs with data. A checked link goes to `ShellExecuteW`, `NSWorkspace` or the OpenURI portal: `crates/core/src/links.rs` `given_links_at_the_opener_then_only_serialized_checked_links_open`. The UI and workers start from fixed paths with fixed arguments: `crates/media-broker/src/windows.rs` `given_environment_block_then_only_runtime_variables_are_passed`. | Run these tests. Search for new process starts. | `crates/core/src/links.rs`, `ui_host.rs`, `platform/`, `crates/media-broker/`, any `Command` |
| DASA-1.4.3 | Core, UI | No path traversal. | PASS | `crates/core/src/files.rs` `given_file_names_then_they_are_safe_to_save`; `crates/core/src/platform/windows/pick.rs` `given_reparse_points_then_they_are_refused`; `crates/core/src/recovery_file.rs` `given_a_symbolic_link_then_it_is_not_followed`; `frontend/tests/build.test.mjs` 'production output is self-contained and loads only its own bundles'. | Run these tests. Receive files with hostile names. | `crates/core/src/files.rs`, `pick.rs`, `recovery_file.rs`, `profiles.rs`, `platform/*/save.rs` |
| DASA-1.4.4 | Media worker, core | Untrusted files are parsed safely; no external entities or unsafe deserialization. | PASS | Received images are PNG or JPEG only, found by signature, and decoded in a WebAssembly guest in the contained worker (ADR-0003). Received files are saved, never opened or run. Persephone parses no XML, and JSON goes into closed types. `crates/core/src/media/tests.rs` `given_file_signatures_then_only_png_and_jpeg_are_recognised`, `given_a_declared_length_over_the_cap_then_the_body_is_never_read`; `crates/media-sandbox/tests/sandbox.rs` `given_wasi_or_unknown_imports_then_module_is_refused_before_instantiation`; `crates/media-decoder/src/strip.rs` `given_jpeg_with_metadata_when_stripped_then_only_coding_segments_and_orientation_remain`; `crates/media-decoder/src/lib.rs` `given_png_header_claiming_huge_dimensions_then_too_large_without_decoding`. | Run these tests. | `crates/media-*`, `crates/core/src/media.rs`, `files.rs`, any new file format |
<<<<<<< HEAD
| DASA-1.5.1 | All programs | No component with a known vulnerability of CVSS 7.0 or higher; medium ones are assessed. | UNKNOWN | `python tools/dev.py audit` on 22 December 2026, with `matrix-sdk` 0.20.1: 806 packages, 8 advisories ([audit result](../evidence/rust-advisories.json)), none high ([G5](#gaps) is closed). Two entries are one medium `glib` fault, assessed in the [dependency review](../evidence/dependencies.md). Six are "unmaintained" notices. `npm audit`: no finding (Vite 8.4.4). Missing: an advisory check of libwebrtc, bundled SQLite and aws-lc, the vendored crates and the system web engines ([G3](#gaps)). Each release has a CycloneDX SBOM. | `python tools/dev.py audit`; `npm audit` in `frontend/`; the `Dependency scan` job. | `Cargo.toml`, `Cargo.lock`, `frontend/package-lock.json`, `third_party/`, `tools/webrtc.json`, release images |
| DASA-1.5.2 | All programs | Libraries are not loaded from places an attacker controls. | UNKNOWN | Artifact check: no `RPATH` or `RUNPATH` in the `.deb` programs and none in the macOS app; the AppImage programs use only `$ORIGIN/../lib` inside its image. On Windows the core and UI allow only Microsoft-signed images and prefer System32 from the first statement of `main`: `crates/core/src/platform/windows/harden.rs` `hardening_blocks_unsigned_images`. Missing: Windows loads imports such as `VCRUNTIME140.dll` and `credui.dll` before `main`, so a planted copy in the program folder needs the Test Guide's dummy-DLL test. | Artifact check. On Windows, put dummy DLLs in the program and working folders and start the app. | `crates/core/src/platform/windows/harden.rs`, `src-tauri/src/harden.rs`, `crates/media-broker/`, linker flags, bundling, new native libraries |
=======
| DASA-1.5.1 | All programs | No component with a known vulnerability of CVSS 7.0 or higher; medium ones are assessed. | FAIL | `python tools/dev.py audit` on 22 December 2026: 806 packages, 14 advisories ([audit result](../evidence/rust-advisories.json)). Six are faults in the pinned `matrix-sdk` 0.20.0, fixed in 0.20.1; they have no published score, but let a homeserver get message keys, so they count as high ([G5](#gaps)). Two entries are one medium `glib` fault, assessed in the [dependency review](../evidence/dependencies.md). Six are "unmaintained" notices. `npm audit`: no finding (Vite 8.4.4). Not covered: libwebrtc, bundled SQLite and aws-lc, vendored crates, system web engines ([G3](#gaps)). Each release has a CycloneDX SBOM. | `python tools/dev.py audit`; `npm audit` in `frontend/`; the `Dependency scan` job. | `Cargo.toml`, `Cargo.lock`, `frontend/package-lock.json`, `third_party/`, `tools/webrtc.json`, release images |
| DASA-1.5.2 | All programs | Libraries are not loaded from places an attacker controls. | UNKNOWN | Artifact check: no `RPATH` or `RUNPATH` in the `.deb`, `.rpm` and Arch programs and none in the macOS app; the AppImage programs use only `$ORIGIN/../lib` inside its image. On Windows the core and UI allow only Microsoft-signed images and prefer System32 from the first statement of `main`: `crates/core/src/platform/windows/harden.rs` `hardening_blocks_unsigned_images`. Missing: Windows loads imports such as `VCRUNTIME140.dll` and `credui.dll` before `main`, so a planted copy in the program folder needs the Test Guide's dummy-DLL test. | Artifact check. On Windows, put dummy DLLs in the program and working folders and start the app. | `crates/core/src/platform/windows/harden.rs`, `src-tauri/src/harden.rs`, `crates/media-broker/`, linker flags, bundling, new native libraries |
>>>>>>> claude/casa-dasa-security-baseline-3193d5
| DASA-1.6.1 | Release files | Updates come over encrypted channels. | PASS | There is no updater. Users download from GitHub Releases over HTTPS ([release guide](../release.md), [PRIVACY.md](../../PRIVACY.md)). `src-tauri/tauri.conf.json` has `createUpdaterArtifacts` false. | Check that no updater was added and that each download link is `https`. | An updater, download links, `site/`, `README.md` |
| DASA-1.6.2 | Release files | Update packages are signed and checked before installation. | FAIL | The only published files are unsigned, and so is their `SHA256SUMS`, so a user cannot check a new version's origin. Signing exists for tag runs only, and no tag run has succeeded ([G6](#gaps)). | Publish a signed release; change a file and check that verification fails. | `.github/workflows/release.yml`, `tools/sign_windows.ps1`, signing keys, an updater |
| DASA-1.6.3 | Installers | Installers are signed by a trusted authority and run with least privilege. | FAIL | The published MSI has no signature (Windows programs in it have an empty certificate table). The release guide accepts a self-signed certificate, which does not chain to a trusted authority ([G6](#gaps)). The NSIS installer is per-user (`installMode` `currentUser`). | `signtool verify /pa /v`; `spctl`; GPG check of `SHA256SUMS`. | `.github/workflows/release.yml`, `src-tauri/tauri.conf.json`, `tools/sign_windows.ps1` |
| DASA-1.7.1 | Core, UI, workers | IPC endpoints accept only the right processes. | UNKNOWN | The core makes each pipe and gives it to the child it starts; there is no endpoint to connect to by name. `crates/media-broker/src/windows.rs` `given_helper_pipes_then_it_inherits_only_its_two_ends`; `src-tauri/tests/ipc.rs` `given_wrong_invoke_key_then_the_request_is_dropped_unanswered`. Any local process can reach the OAuth listener (CASA-3.2.2). Missing: a list of the running app's endpoints on each OS and a connection attempt from another account. | List pipes and sockets of the running app; try to connect from another account. | `crates/core/src/ui_host.rs`, `platform/`, `crates/media-broker/`, `src-tauri/src/core_link.rs`, `oauth_login.rs` |
| DASA-1.7.2 | Core, UI, workers | Sensitive data in IPC is protected. | UNKNOWN | Messages, image pixels and call keys cross inherited pipes, which other accounts cannot open by design. Passwords, tokens and the recovery key never cross to the UI: `src-tauri/tests/ipc.rs` `given_encryption_commands_then_only_codes_cross_and_secrets_are_refused`. Missing: the same runtime check as DASA-1.7.1. | As DASA-1.7.1. | As DASA-1.7.1; `crates/core-protocol/`, `crates/call-protocol/` |
| DASA-1.8.1 | UI, core | Error messages show no internal details. | PASS | Errors reach the page as fixed codes: `src-tauri/src/lib.rs` `given_core_errors_then_each_page_error_is_a_fixed_code`; `src-tauri/tests/ipc.rs` `given_unreachable_core_then_the_page_gets_only_a_generic_error`. | Run these tests. Cause errors in the app and read the text. | `src-tauri/src/lib.rs`, `crates/core-protocol/`, `frontend/src/App.svelte`, any new error text |
| DASA-1.8.2 | All programs | No debug modes in shipped builds. | UNKNOWN | Release builds use no features; no published program contains the text of the `dev-disposable-servers` build (`PERSEPHONE_DEV_`, `DEVELOPMENT BUILD`), and the Linux programs have no debug sections. Tauri's devtools feature is off (`src-tauri/Cargo.toml`). `crates/core/src/calls/sfu.rs` `given_dev_feature_then_ws_loopback_only`. Function names stay in the programs (`strip = "debuginfo"`). Missing: whether a variable such as `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` can turn on remote debugging in the web view; the core does not remove it from the UI's environment. | Start the release app with remote debugging switches and try the devtools shortcuts, on each OS. | `Cargo.toml` profiles and features, `src-tauri/Cargo.toml`, `crates/core/src/ui_host.rs`, `release.yml` |
| DASA-1.9.1 | Core, UI | One OS user cannot read another's data. | UNKNOWN | Profiles are in per-user folders, private on Unix: `crates/core/tests/session.rs` `given_a_new_profile_path_then_the_created_directories_are_private`; `crates/core/src/platform/unix.rs` `given_a_saved_file_then_its_mode_is_owner_only`; `crates/core/src/platform/windows/profile.rs` `given_the_current_user_then_the_default_profile_is_under_local_app_data`; `crates/core/src/platform/windows/save.rs` `given_a_new_private_file_then_only_its_owner_is_let_in`. Missing: a read attempt from a second account on each OS, also on the web view's data folder. An existing parent folder keeps its mode. | Use the app as one user; try to read its folders as another. | `crates/core/src/store.rs`, `profiles.rs`, `diagnostics.rs`, `platform/`, web view data folder |
| DASA-1.10.1 | Core | Secret fields are masked. | UNKNOWN | `crates/core/src/platform/linux/credentials.rs` `given_secret_prompts_then_each_has_one_hidden_entry`; `crates/core/src/platform/macos/credentials.rs` `given_secret_prompts_then_each_has_one_secure_field`. Windows uses the system credential dialog. The recovery key is shown only after the user asks for a new one. Missing: check 5 of the [Windows hand checks](../evidence/native-windows-hand-checks.md) is "not run". | Open each secret prompt on each OS. | `crates/core/src/platform/*/credentials.rs`, `prompt_text.rs`, any new secret field |
| DASA-1.10.2 | UI, call worker | The user sees when the camera, microphone or screen is used; titles and notifications show no sensitive data. | UNKNOWN | Notifications are off by default, never hold message text, and hold names only when allowed: `src-tauri/tests/ipc.rs` `given_notifications_with_and_without_names_then_only_named_ones_show_names`; `crates/core/tests/account_settings.rs` `given_desktop_notifications_then_only_names_wait_to_be_shown`. The host sets the fixed window titles `Persephone` and `Persephone call`. The page's own title holds the open room's name (`frontend/src/App.svelte`). Missing: whether any OS shows the page title, and a check of the call indicators on each OS. | Open a room and read the window title, task switcher and share picker. Make a video call and look for the indicators. | `src-tauri/src/lib.rs`, `src-tauri/src/capture.rs`, `frontend/src/App.svelte`, call views, notifications |

### 2 Windows annex

| ID | Component | Requirement | Status | Evidence | How to verify | Affected by |
| --- | --- | --- | --- | --- | --- | --- |
| DASA-2.1.1 | Windows programs | ASLR and DEP. | PASS | Artifact check of the MSI and the NSIS package: `DYNAMICBASE` and `NXCOMPAT` in all five programs. NSIS's own installer, uninstaller and plug-ins have both too. | Artifact check; it runs in the `windows-build` job. | Linker flags, `Cargo.toml` profiles, Rust version, new programs |
| DASA-2.1.2 | Windows programs | Control Flow Guard. | FAIL | Artifact check: no program has the `GUARD_CF` flag or a guard function table. The toolchain is Rust's MSVC target with Microsoft's linker, which supports it; nothing sets `-C control-flow-guard` ([G7](#gaps)). Other limits on injected code are listed in DASA-1.5.2. | Artifact check. | As DASA-2.1.1; `third_party/`, libwebrtc |
| DASA-2.1.3 | Windows programs | High-entropy ASLR. | PASS | Artifact check of the MSI and the NSIS package: `HIGHENTROPYVA` in all five programs. It does not apply to NSIS's own 32-bit programs. | Artifact check. | As DASA-2.1.1 |
| DASA-2.1.4 | Windows programs | SafeSEH, or 64-bit only. | UNKNOWN | Artifact check: all five Persephone programs are x64. NSIS's own installer, uninstaller and plug-ins are 32-bit. They have `NO_SEH`, so they use no handler that SafeSEH could check, but no SafeSEH table. Missing: an assessor's or the owner's decision whether `NO_SEH` meets the criterion for these programs, which Persephone ships but does not build. | Artifact check; `llvm-readobj --file-headers` on the installer and `uninstall.exe`. | A 32-bit target |
| DASA-2.2.1 | Windows programs | Valid Authenticode signature from a trusted root, with a timestamp. | FAIL | The certificate table is empty in all five published programs. A tag run would sign them, but the workflow also accepts a self-signed certificate ([G6](#gaps)). | `signtool verify /pa /v`; the `windows-verify` job. | `.github/workflows/release.yml`, `tools/sign_windows.ps1`, the certificate |
| DASA-2.3.1 | Core, media broker | Windows IPC objects have explicit access rules. | UNKNOWN | The pipes are private to the core and its children. The code gives some no explicit security descriptor (`crates/media-broker/src/windows.rs`), and Rust's standard library makes the others. Missing: the access rules of each pipe object in the running app. | List the pipes of the running app and read their rules with AccessChk. | `crates/media-broker/src/windows.rs`, `crates/core/src/ui_host.rs`, `platform/windows/` |

### 3 macOS annex

| ID | Component | Requirement | Status | Evidence | How to verify | Affected by |
| --- | --- | --- | --- | --- | --- | --- |
| DASA-3.1.1 | macOS programs | PIE, and ARC for Objective-C and Swift. | PASS | Artifact check of the `.app.zip` and the `.dmg`: PIE in all four programs, both architectures. Persephone's own code is Rust, so ARC does not apply to it. | Artifact check; it runs in the `macos-build` job. | Linker flags, Objective-C or Swift source, new programs |
| DASA-3.1.2 | macOS programs | Stack canaries. | FAIL | Artifact check: `persephone-media-worker` has none in either architecture; the other three have them ([G7](#gaps)). | Artifact check. | Compiler flags, `Cargo.toml` profiles, Rust version |
| DASA-3.2.1 | macOS app | Developer ID signature and notarization. | FAIL | The published app has only the linker's ad-hoc signature, on arm64, and no Developer ID ([G6](#gaps)). | `spctl -a -t exec -vv`; `stapler validate -v`; the `macos-sign` job. | `.github/workflows/release.yml`, Apple certificate |
| DASA-3.3.1 | macOS app | Hardened Runtime. | FAIL | The published programs' code directory flags are `0x20002` (ad-hoc, linker-signed), without the `runtime` flag. A tag run signs with it and checks it ([G6](#gaps)). | `codesign -dv --verbose=4`. | As DASA-3.2.1; `src-tauri/tauri.conf.json` |
| DASA-3.3.2 | macOS app | No dangerous entitlements. | PASS | The published programs, in the `.app.zip` and the `.dmg`, hold no entitlements, in XML or DER form. `src-tauri/entitlements/call-worker.plist` gives the call worker only the microphone and the camera, and `macos-sign` fails on any other key. | `codesign -d --entitlements :-` on each program. | `src-tauri/entitlements/`, `.github/workflows/release.yml` |

### 4 Linux annex

| ID | Component | Requirement | Status | Evidence | How to verify | Affected by |
| --- | --- | --- | --- | --- | --- | --- |
| DASA-4.1.1 | Linux programs | PIE and a non-executable stack. | PASS | Artifact check of the `.deb`, `.rpm` and AppImage, x64 and arm64, and of the `.pkg.tar.zst`: both in all four programs. | Artifact check; it runs in the `linux` jobs. | Linker flags, `Cargo.toml` profiles, Rust version, new programs |
| DASA-4.1.2 | Linux programs | Full RELRO and stack canaries. | FAIL | Artifact check: full RELRO in all four. No stack canary in `persephone-ui` and `persephone-media-worker` ([G7](#gaps)). | Artifact check. | As DASA-4.1.1 |
| DASA-4.1.3 | Linux programs | `FORTIFY_SOURCE`. | FAIL | Artifact check: no fortified function in `persephone-ui` and `persephone-media-worker`; the other two have them from their C and C++ parts ([G7](#gaps)). | Artifact check. | As DASA-4.1.1; C and C++ dependencies |
| DASA-4.2.1 | Linux packages | A channel with a signature that the user can check. | FAIL | `SHA256SUMS` of the only published files is unsigned, and there is no signed repository or AppImage signature. A tag run would sign it with GPG and cosign ([G6](#gaps)). | Verify `SHA256SUMS.asc` of a published release. | `.github/workflows/release.yml`, GPG key, packaging |

## Selected CASA requirements

A CASA requirement is selected when both are true:

1. Persephone itself does what the requirement is about, or has the surface it
   names. The homeserver's duty is not a reason to select it.
2. No DASA row covers it fully.

A PASS here is about Persephone's side only. It never shows that a homeserver
meets the server's side.

| ID | Component | Requirement | Status | Evidence | How to verify | Affected by |
| --- | --- | --- | --- | --- | --- | --- |
| CASA-2.1.1 | Core, call worker | Passwords and session tokens are never put in URLs (V3.1.1). | FAIL | The LiveKit protocol puts the SFU token in the WebSocket URL's query (`third_party/livekit-net-0.2.0/src/lib.rs`, see `redact_url_strips_query_token`). See [G2](#gaps). For the homeserver, the token goes in the `Authorization` header and passwords go in request bodies. The OAuth redirect carries a single-use code, not a session token. | Log the request lines at a test homeserver and SFU. | `crates/core/src/calls/`, `crates/call-worker/`, `third_party/livekit-net-0.2.0/`, `account.rs` |
| CASA-2.2.1 | Core | Users can sign out, and sign-out ends the session (V3.3.1). | PASS | The core asks the homeserver to revoke the session and deletes the store key at once; the next start deletes the files. If revocation fails, the profile is still wiped and the user is warned. `crates/core/tests/account.rs` `given_sign_out_then_the_session_is_revoked_and_the_profile_is_wiped`, `given_the_server_cannot_revoke_then_sign_out_still_wipes_and_warns`; `crates/core/tests/store.rs` `given_an_interrupted_or_unrevoked_sign_out_then_opening_wipes_and_reports_it`, `given_a_signed_out_profile_then_opening_wipes_it_and_starts_fresh`. Live runs: [sign-out](../evidence/sign-out.md). | Run these tests. Sign out against a live homeserver and reuse the token. | `crates/core/src/account.rs`, `session.rs`, `store.rs` |
| CASA-2.2.2 | Core | After a password change, the user can end other sessions (V3.3.3). | PASS | `crates/core/tests/account_settings.rs` `given_the_passwords_then_the_password_changes_and_other_sessions_stay`, `given_a_mismatch_then_the_core_asks_again_and_signs_out_others`. Persephone has no password-reset flow. | Run these tests. | `crates/core/src/account_changes.rs`, `sessions.rs` |
| CASA-2.4.1 | Core | Sensitive account changes need re-authentication (V3.7.1). | PASS | The password, or a confirmation, is asked in the core's own window (ADR-0019, ADR-0020, ADR-0021, ADR-0026). The homeserver enforces it. `crates/core/tests/account_settings.rs` `given_a_wrong_password_or_a_closed_window_then_the_change_stops`, `given_an_email_address_then_it_is_confirmed_and_added_with_the_password`, `given_a_phone_number_then_its_code_and_the_password_are_asked_in_the_core`, `given_recovery_then_the_key_changes_only_after_a_yes_and_is_saved_by_the_core`. | Run these tests. | `crates/core/src/account_changes.rs`, `sessions.rs`, `security.rs`, `recovery_file.rs` |
| CASA-3.1.5 | OAuth listener | Protection against forged requests (V4.2.2). | UNKNOWN | The listener takes only `GET /callback` with a query: `crates/core/src/oauth_login.rs` `given_a_redirect_then_its_query_arrives_and_strays_are_refused`. A forged callback is stopped by the SDK's state check. Missing: a test of that check through Persephone ([E1](#evidence-to-strengthen)). The UI channel has its own rows (LOCAL-WEB-2, LOCAL-WEB-5). | Send a callback with a wrong state during a sign-in. | `crates/core/src/oauth_login.rs`, `account.rs`, any new listener |
| CASA-3.2.1 | Core | OAuth uses the authorization code flow with PKCE. | UNKNOWN | The core uses only the SDK's authorization code login (ADR-0030; `crates/core/src/account.rs`). Password sign-in is the Matrix login API, not an OAuth grant. Missing: a test or a recorded run that shows the PKCE challenge ([E1](#evidence-to-strengthen)). | Sign in against a test provider and read the request. | `crates/core/src/account.rs`, `oauth_login.rs`, SDK updates |
| CASA-3.2.2 | OAuth listener, core | OAuth checks `redirect_uri` and `state`. | UNKNOWN | Each attempt registers one loopback redirect on a port that the system chooses. `crates/core/src/oauth_login.rs` `given_requests_then_only_the_callback_query_is_taken`. The SDK checks the state. Missing: a test that a wrong state is refused ([E1](#evidence-to-strengthen)). | As CASA-3.1.5. | As CASA-3.2.1 |
| CASA-3.3.1 | Project accounts | Administrative access needs multi-factor authentication (V4.3.1). | UNKNOWN | The app has no administrative interface. These accounts decide what users install, so the row covers them. `gh api orgs/OMG-Software` gives `two_factor_requirement_enabled` true (22 December 2026). Missing: the owner's confirmation for the Apple, Windows certificate, GPG key and SonarQube Cloud accounts. | The owner checks each account. | New project accounts, services and environments |
| CASA-4.1.3 | Core | No weak cryptography; at least 112-bit security. | PASS | Persephone has no cryptography of its own (ADR-0002). The SDK uses Curve25519, Ed25519, AES-256 and HMAC-SHA-256; the store ChaCha20-Poly1305; the passphrase seal Argon2id and XChaCha20-Poly1305: `crates/core/src/passphrase.rs` `given_parameter_sets_then_only_bounded_ones_are_accepted`. Feature choices are in `crates/core/Cargo.toml`. | Review the features and algorithms. | `crates/core/Cargo.toml`, `passphrase.rs`, `platform/unix.rs`, `calls/` keys, SDK updates |
| CASA-4.1.4 | Core | Cryptographic failures are safe and leak nothing (V6.2.1). | PASS | Changed data and wrong keys are refused and nothing is reset. `crates/core/src/passphrase.rs` `given_a_changed_byte_then_the_sealed_key_is_refused`; `crates/core/tests/store.rs` `given_dpapi_then_wrapping_is_randomized_and_tamper_evident`, `given_another_profiles_key_then_the_stores_refuse_it_and_keep_their_data`. | Run these tests. | `crates/core/src/passphrase.rs`, `store.rs`, `vault.rs`, `platform/*/vault.rs` |
| CASA-5.1.1 | OAuth listener | Protection against HTTP parameter pollution (V5.1.1). | UNKNOWN | The listener passes the callback's whole query to the SDK: `crates/core/src/oauth_login.rs` `given_requests_then_only_the_callback_query_is_taken`. Missing: a test of a repeated `code` or `state` ([E1](#evidence-to-strengthen)). | Send a callback with repeated parameters. | `crates/core/src/oauth_login.rs` |
| CASA-5.1.2 | Core | Redirects and links go only to allowed places, or the user is warned (V5.1.5). | PASS | The HTTP client follows no redirect (`crates/core/src/homeserver.rs`). A link opens only after the core's window shows its plain address (ADR-0024): `crates/core/src/links.rs` `given_each_answer_then_a_link_opens_only_after_yes`, `given_links_then_only_plain_web_links_are_accepted`, `given_disguised_links_then_the_question_shows_their_plain_form`. The user can turn the question off ([S3](#switches-that-loosen-a-control)). | Run these tests. | `crates/core/src/links.rs`, `homeserver.rs`, `bounded.rs`, `platform/linux/portal.rs` |
| CASA-5.1.8 | Core | No database injection (V5.3.4). | PASS | Persephone writes no SQL: `grep -rnE '"(SELECT\|INSERT\|UPDATE\|DELETE\|CREATE TABLE\|PRAGMA) \|rusqlite' crates/core/src crates/core/Cargo.toml` finds nothing (exit 1, 22 December 2026). Its records go through the SDK's key-value API (`crates/core/src/personal.rs`). See [E6](#evidence-to-strengthen). | Run the search. | `crates/core/src/personal.rs`, `room_search.rs`, any direct database use |
| CASA-6.4.1 | Project page | No subdomain takeover (V10.3.3). | PASS | The page is on `omg-software.github.io` with no custom domain: `gh api repos/OMG-Software/Persephone/pages` gives `cname` null and `https_enforced` true (22 December 2026). The owner keeps the organisation name. | Run the command. Check any new DNS record. | `site/`, `.github/workflows/pages.yml`, a custom domain |
| CASA-6.6.1 | UI | Sign-out clears browser storage (V8.2.3). | UNKNOWN | The page uses no web storage: `grep -rnE 'localStorage\|sessionStorage\|indexedDB\|document\.cookie' frontend/src` finds nothing (exit 1, 22 December 2026). Missing: an inspection of the web view's data folder after sign-out ([E5](#evidence-to-strengthen)). The core's stores are in CASA-2.2.1. | Sign out, then search the web view's data folder. | `frontend/src/`, `src-tauri/src/lib.rs` |

## CASA requirements not selected

Each other CASA requirement is here, so that none is lost. "Before" is its
status in the CASA-only minimum. If the reason stops being true, select the
requirement.

| ID | Before | Covered by | Why not selected |
| --- | --- | --- | --- |
| CASA-1.1.1 (V2.2.1) | Met | DASA-1.3.3 | The homeserver checks the account password. |
| CASA-1.1.2 (V2.3.1) | Not applicable | none | Persephone makes no initial password or activation code. |
| CASA-1.1.3 (V2.4.1) | Met | DASA-1.3.2, DASA-1.3.3 | The homeserver stores account passwords. |
| CASA-1.2.1 (V2.5.4) | By design | DASA-1.2.4, DASA-1.8.2 | No public interface. Harness credentials exist only in S1 builds: `crates/core/src/credentials.rs` `given_a_bad_profile_password_then_the_dev_source_refuses_it`, `given_a_recovery_file_outside_local_then_the_dev_source_refuses_it`. |
| CASA-1.3.1 (V2.7.2) | Not applicable | none | Persephone makes and checks no out-of-band code. The homeserver does (ADR-0020). |
| CASA-1.3.2 (V2.7.3) | Not applicable | none | As CASA-1.3.1. |
| CASA-1.3.3 (V2.7.6) | Not applicable | none | As CASA-1.3.1. |
| CASA-1.3.4 (V2.7.6) | Not applicable | none | As CASA-1.3.1. |
| CASA-2.2.3 (none) | Not applicable | none | Persephone issues no token. |
| CASA-2.3.1 (V3.4.1) | Not applicable | none | No cookies: `reqwest` has no cookie store in `crates/core/Cargo.toml`, and the page holds no token. |
| CASA-2.3.2 (V3.4.2) | Not applicable | none | As CASA-2.3.1. |
| CASA-2.3.3 (V3.5.2) | By design | DASA-1.2.4, DASA-1.3.2 | Session tokens are issued by the homeserver. |
| CASA-2.3.4 (V3.5.3) | Not applicable | none | Persephone issues no token and trusts the contents of none; the core checks only the shape of the SFU token: `crates/core/src/calls/sfu.rs` `given_malformed_jwt_then_refused`. |
| CASA-3.1.1 (V4.1.1) | Met | LOCAL-WEB-5 | The trusted service layer is the homeserver. |
| CASA-3.1.2 (V4.1.2) | By design | LOCAL-CORE-1 | Server duty. |
| CASA-3.1.3 (V4.1.5) | Met | LOCAL-CORE-2 | Server duty. |
| CASA-3.1.4 (V4.2.1) | By design | DASA-1.4.1 | The homeserver controls access to other users' data. |
| CASA-3.1.6 (V4.3.2) | Not applicable | none | Persephone serves no directory. |
| CASA-4.1.1 (V9.1.2) | Gap | DASA-1.1.1, DASA-1.1.3 | Same topic for a client. |
| CASA-4.1.2 (V9.2.1) | Gap | DASA-1.1.2 | Same topic for a client. |
| CASA-5.1.3 (V5.2.4) | Met | LOCAL-WEB-3, DASA-1.4.4 | Our web view row is stricter. |
| CASA-5.1.4 (V5.2.5) | By design | LOCAL-WEB-6 | No server templates. |
| CASA-5.1.5 (V5.2.6) | Met | LOCAL-CORE-3 | Server duty; the core's own destinations have a row. |
| CASA-5.1.6 (V5.3.10) | Not applicable | DASA-1.4.4 | Same topic. Persephone parses no XML. |
| CASA-5.1.7 (V5.3.3) | Met | LOCAL-WEB-6 | Our web view row covers it. |
| CASA-5.1.9 (V5.3.8) | Met | DASA-1.4.2 | Same topic. |
| CASA-5.1.10 (V5.3.9) | Met | DASA-1.4.3 | Same topic. |
| CASA-5.2.1 (V12.2.1) | Met | DASA-1.4.4 | Persephone takes no uploads. |
| CASA-6.1.1 (none) | Gap | DASA-1.5.1 | Same topic. |
| CASA-6.2.1 (V14.3.2) | Met | DASA-1.8.2 | Same topic. |
| CASA-6.3.1 (V14.5.2) | By design | LOCAL-WEB-5 | No remote client sends an Origin header to Persephone. |
| CASA-6.5.1 (V7.1.1) | Gap | DASA-1.2.1 | Same topic. |
| CASA-6.7.1 (V6.4.1) | Met | DASA-1.2.2, DASA-1.3.2 | Server-side secrets. |

## Local controls

These are Persephone's own rows. They are not part of DASA or CASA.

| ID | Component | Requirement | Status | Evidence | How to verify | Affected by |
| --- | --- | --- | --- | --- | --- | --- |
| LOCAL-WEB-1 | UI | The renderer is isolated from the keys and contained. | UNKNOWN | The web view runs in its own keyless process (ADR-0004), and the core does not start it without containment: `crates/core/src/ui_host.rs` `given_no_containment_then_the_ui_is_not_started`. Missing: a test of the web engine's own renderer sandbox on each OS. On macOS the UI's memory is not capped (accepted, ADR-0011). | Inspect the renderer process's restrictions in the running app. | `crates/core/src/ui_host.rs`, `platform/*/ui.rs`, `src-tauri/`, web engine versions |
| LOCAL-WEB-2 | UI | Web content has no direct native access. | PASS | No plugin command and no remote origin is allowed: `src-tauri/tests/ipc.rs` `given_core_plugin_commands_then_every_one_is_denied`, `given_allowed_command_from_remote_origin_then_it_is_rejected`, `given_wrong_invoke_key_then_the_request_is_dropped_unanswered`. | Run these tests. | `src-tauri/capabilities/`, `src-tauri/Cargo.toml`, Tauri plugins |
| LOCAL-WEB-3 | UI | A restrictive CSP; no `eval` or inline script. | PASS | `src-tauri/tests/ipc.rs` `given_shell_config_then_security_settings_are_restrictive`. A manual probe in WebView2 is in the [shell evidence](../evidence/tauri-shell.md). | Run this test. | `src-tauri/tauri.conf.json`, `frontend/`, Vite settings |
| LOCAL-WEB-4 | UI | No navigation away and no new windows. | PASS | `src-tauri/src/lib.rs` `given_urls_then_only_the_bundled_app_origin_is_navigable`; both windows refuse new windows (`main_window`, `call_window`). A manual probe is in the [shell evidence](../evidence/tauri-shell.md). | Run this test. Try `window.open` in the app. | `src-tauri/src/lib.rs`, any new window |
| LOCAL-WEB-5 | UI, core | Native commands are allowlisted, and the core validates each one. | PASS | `src-tauri/tests/ipc.rs` `given_unregistered_command_then_it_is_rejected`, `given_the_call_window_then_only_call_commands_are_allowed`, `given_oversized_arguments_then_the_ui_refuses_without_calling_the_core`; `crates/core-protocol/src/lib.rs` `given_unknown_command_field_or_kind_then_receive_refuses`. | Run these tests. | `src-tauri/build.rs`, `capabilities/`, `src-tauri/src/`, `crates/core-protocol/`, `crates/contracts/` |
| LOCAL-WEB-6 | UI, core | Received content is inert text; no cross-site scripting. | PASS | `frontend/tests/render.test.mjs` 'hostile sender names and message bodies render as inert text'; `frontend/tests/bridge.test.mjs` 'no source uses raw HTML insertion'; `crates/core/src/markdown.rs` `given_html_then_it_stays_text`, `given_html_images_and_bad_links_then_none_reach_the_formatted_body` (ADR-0075). | Run these tests. | `frontend/src/`, `crates/core/src/markdown.rs`, `views.rs`, `matrix_views.rs` |
| LOCAL-CORE-1 | Core | Trust decisions are made in the core, not the page. | PASS | Device trust, identity approval and consent to an unencrypted send live in the core and the SDK store (ADR-0005, ADR-0007). `crates/core/tests/account.rs` `given_an_unverified_device_then_an_encrypted_room_send_fails_without_any_send_request`, `given_an_unencrypted_room_then_sending_needs_consent_once_and_keeps_the_transaction_id`. See [E3](#evidence-to-strengthen). | Run these tests. | `crates/core/src/sending.rs`, `outbox.rs`, `identities.rs`, `verification.rs`, `contacts.rs` |
| LOCAL-CORE-2 | Core, workers | Controls fail closed, also on errors. | PASS | `crates/core/tests/store.rs` `given_no_vault_then_a_new_profile_stays_locked_and_creates_no_key_or_store`; `crates/core/tests/serve.rs` `given_a_protocol_violation_then_the_core_stops_serving_without_replying_to_it`; `crates/core/src/ui_host.rs` `given_no_containment_then_the_ui_is_not_started`; `crates/media-broker/tests/contained_worker.rs` `given_worker_started_without_containment_then_it_refuses_before_reading_input`. | Run these tests. | `crates/core/src/session.rs`, `store.rs`, `ui_host.rs`, `crates/media-broker/`, `crates/media-worker/` |
| LOCAL-CORE-3 | Core | Requests go only to checked destinations. | PASS | Discovery accepts only `https` homeservers, and SFU addresses must be `wss://` and bounded. A call member can name another SFU (ADR-0054): the core asks the user first, and refuses IP literals, local names and redirects. A public name that resolves to a private address is not stopped (recorded in ADR-0054). Messages never start a request. `crates/core/src/discovery.rs` `given_well_known_bodies_then_only_valid_https_homeservers_are_named`; `crates/core/src/calls/sfu.rs` `given_unsafe_sfu_url_then_refused`, `given_http_service_then_refused_without_request`; `crates/core/src/calls/other_sfu.rs` `given_ip_literal_hosts_then_they_are_never_another_sfu`, `given_local_host_names_then_they_are_never_another_sfu`, `given_hosts_then_each_is_asked_once_and_the_answer_decides`. | Run these tests. | `crates/core/src/discovery.rs`, `homeserver.rs`, `proxy.rs`, `bounded.rs`, `calls/` |

## Summary

`python tools/check_baseline.py` checks these counts.

| Standard | PASS | FAIL | UNKNOWN | N/A | Total |
| --- | --- | --- | --- | --- | --- |
| DASA | 13 | 12 | 16 | 0 | 41 |
| CASA (selected) | 8 | 1 | 6 | 0 | 15 |
| LOCAL | 8 | 0 | 1 | 0 | 9 |

## Gaps

G1 to G4 were recorded on 21 December 2026, and feature work waits for them
(rule 4). G5 to G8 were found on 22 December 2026. Do not delete an entry when
it closes: mark it closed, with the date and the evidence.

| ID | Requirements | Gap | What closes it |
| --- | --- | --- | --- |
| G1 | DASA-1.1.1, DASA-1.1.2, DASA-1.1.3 (was CASA-4.1.1, CASA-4.1.2) | Open. libwebrtc makes two of the call worker's connections with its own stack: DTLS-SRTP to the SFU, and TURN over TLS (`turns:`). Their versions and the TURN certificate checks are not measured. Plain `turn:` over UDP or TCP has no TLS, so the network path sees the TURN user name, which can contain the Matrix user ID. Media keeps its frame encryption in every case. Recorded in the amendment of 19 November 2026 to [ADR-0043](../adr/0043-make-audio-calls-through-matrixrtc-in-a-contained-call-worker.md). | A live run records the negotiated DTLS and `turns:` versions with a packet capture, and a test shows whether `turns:` refuses a bad certificate. Then an owner decision accepts the result or restricts TURN, for example to `turns:` URIs only, or to none. |
| G2 | CASA-2.1.1 | Open. The LiveKit signalling protocol sends the SFU token in the WebSocket URL query (`third_party/livekit-net-0.2.0/src/lib.rs`, see its test `redact_url_strips_query_token`). TLS 1.3 protects it on the network path, but the SFU, its logs and any intermediary that ends TLS can see the URL. Persephone's diagnostic log removes it (`crates/core/src/diagnostics.rs` `given_secrets_when_recorded_then_file_has_none`). | Find out whether the SFU accepts the token in an `Authorization` header (not checked). If it does, send it there through the vendored `livekit-net`, with a test that the URL has no token. If it does not, the owner decides whether to accept the residual risk. |
| G3 | DASA-1.5.1 (was CASA-6.1.1) | Open, partly closed. Closed on 22 December 2026: Vite is 8.4.4, past the critical advisory CVE-2026-140097 (fixed in 8.3.7); `npm audit` finds nothing; and the `Dependency scan` job audits both lockfiles on each change and each day. Correction: the first version said that the audit does not run in CI. `release.yml` already ran it on each push to `main`, but it passes whatever it finds, so nobody saw G5. Still open: the audit does not cover the prebuilt libwebrtc archive, the vendored crates under `third_party/`, bundled native code (SQLite, aws-lc), the system libraries that the AppImage bundles (such as GnuTLS) or the system web engines. | List the native components and how their advisories are followed, libwebrtc first. Record each result in the evidence. |
| G4 | DASA-1.2.1 (was CASA-6.5.1) | Open. The diagnostic log's secret filter is best-effort for free text from libraries (ADR-0058). It is not shown that no credential can reach the file while the log is on. | An owner decision: either keep library free text out of the file (structured fields only), or show the filter complete for each library target that can write there, with tests. Until then, the log stays off at every start and needs the user's confirmation. |
| G5 | DASA-1.5.1, DASA-1.4.1 | Closed on 22 December 2026. The SDK is 0.20.1, the audit lists none of the six, and the [dependency review](../evidence/dependencies.md#matrix-sdk-0201-22-december-2026) has the checks. The gap was: the pinned `matrix-sdk` and `matrix-sdk-crypto` 0.20.0 had six advisories of 17 December 2026: RUSTSEC-2026-0699 to RUSTSEC-2026-0704. A malicious homeserver could inject a signing key during emoji or QR verification (Persephone does not compile the QR code), replace a running verification, get an identity marked as verified when the user enters the recovery key, read room history through a verification invite, or have a new encrypted room treated as unencrypted. The core calls the other affected functions (`crates/core/src/verification.rs`, `security.rs`, `conversations.rs`). | Done. No live run against a hostile homeserver was made. |
| G6 | DASA-1.6.2, DASA-1.6.3, DASA-2.2.1, DASA-3.2.1, DASA-3.3.1, DASA-4.2.1 | Open. The only downloads, linked from `README.md` and the project page, are unsigned. The `release` environment has the two Windows secrets but not the Apple and GPG ones, so a tag run stops at `preflight`. A self-signed Windows certificate does not meet DASA-1.6.3 or DASA-2.2.1. | The owner gets a Windows certificate from a trusted authority, an Apple Developer ID and a GPG key, and a signed release passes `windows-verify` and `macos-sign`. Then decide whether `latest` stays public without signatures. |
| G7 | DASA-2.1.2, DASA-3.1.2, DASA-4.1.2, DASA-4.1.3 | Open. Some programs lack Control Flow Guard, stack canaries or fortified functions. The media worker and, on Linux, the UI are almost pure Rust, which is memory-safe outside `unsafe` code, but the Test Guide asks for the mitigations in every first-party program. | Set the compiler options, or an owner exception for the pure Rust programs. The artifact check in `release.yml` then shows no "known" line. |
| G8 | DASA-1.2.4, DASA-1.5.1 | Open. `Secret scan` and `Dependency scan` run on every change and each day, but they are not required checks, so a failing scan does not stop a merge. The baseline's scan rules are therefore not enforced yet; the author's gate and the review are the only stop. | The owner adds both checks to the "Protect main" ruleset after `security.yml` is on `main`, and `REQUIRED_CHECKS` in `tests/tools/test_workflows.py` gets the same names. |

## Known program gaps

The artifact check reads this table. It fails when a program lacks a mitigation
that is not listed here for it in that build, so a FAIL cannot get worse unseen.
A build is a package type and an architecture; `exe` and `app` are the Windows
and macOS programs before packing. When a program passes in one build, remove
that build, in a row of its own if others remain. Do not add one.

All listed builds were measured on 22 December 2026.

| Requirement | Missing | Programs | Builds |
| --- | --- | --- | --- |
| DASA-2.1.2 | no Control Flow Guard | persephone, persephone-ui, persephone-media-worker, persephone-call-worker, persephone-screen-helper | exe x64 |
| DASA-3.1.2 | no stack canary | persephone-media-worker | app x64, app arm64 |
| DASA-4.1.2 | no stack canary | persephone-ui, persephone-media-worker | deb x64, deb arm64, rpm x64, rpm arm64, appimage x64, appimage arm64 |
| DASA-4.1.3 | no fortified function | persephone-ui, persephone-media-worker | deb x64, deb arm64, rpm x64, rpm arm64, appimage x64, appimage arm64 |

## Known advisories

The `Dependency scan` job fails on any Rust advisory that is not in this
table for the locked version. Add a row only with an assessment. A row does not accept the fault.

| Advisory | Component | Assessment |
| --- | --- | --- |
| GHSA-wrw7-89jp-8q8g | `glib` 0.18.5 | Medium. The affected iterator is not used ([dependency review](../evidence/dependencies.md)). Waits for a Tauri release with newer GTK bindings. |
| RUSTSEC-2024-0429 | `glib` 0.18.5 | The same fault as GHSA-wrw7-89jp-8q8g. |
| RUSTSEC-2024-0370 | `proc-macro-error` 1.0.4 | Unmaintained; no known fault. |
| RUSTSEC-2024-0388 | `derivative` 2.2.0 | Unmaintained; no known fault. |
| RUSTSEC-2026-0370 | `zvariant` 5.15.1 | Unmaintained; no known fault. |
| RUSTSEC-2026-0371 | `zbus_names` 4.3.5 | Unmaintained; no known fault. |
| RUSTSEC-2026-0372 | `zvariant_derive` 5.15.1 | Unmaintained; no known fault. |
| RUSTSEC-2026-0543 | `chrono` 0.4.45 | Unmaintained; no known fault. |

## Exceptions

Only the owner can approve an exception. Record the ID, the reason, the owner
and the expiry date. After that date the exception is void.

| ID | Reason | Owner | Expires |
| --- | --- | --- | --- |
| None | | | |

## Evidence to strengthen

These entries name evidence that is weaker than it should be. They do not
set a status; the requirement tables do. Do not make this
evidence weaker, and add the missing test when you work in the area.

| ID | Requirements | Missing evidence |
| --- | --- | --- |
| E1 | CASA-3.1.5, CASA-3.2.1, CASA-3.2.2, CASA-5.1.1 | The SDK checks PKCE and the state, not Persephone code. There is no end-to-end OAuth test and no recorded run against a live provider. The SDK's handling of a repeated query parameter is not tested. |
| E2 | DASA-1.1.2 | No automated test shows that the core refuses an untrusted homeserver certificate. `tests/matrix/tests/tls_policy.rs` tests TLS versions only. |
| E3 | LOCAL-CORE-1 | The send pause after an identity change (ADR-0007) is shown by live runs only ([identity changes](../evidence/identity-changes.md)), not by an automated test. |
| E4 | DASA-1.8.2 | Closed on 22 December 2026: `tests/tools/test_workflows.py` `test_release_builds_use_no_cargo_features`. The published programs of commit `4f74c07` hold no text of a development build. |
| E5 | CASA-6.6.1 | That the page keeps nothing in web storage is shown by a source search (no `localStorage`, `sessionStorage`, `indexedDB` or `document.cookie` in `frontend/src`), not by a test. The web view's data folder was not inspected after a sign-out. |
| E6 | CASA-5.1.8 | That Persephone writes no SQL is shown by a source search only. |

## Switches that loosen a control

Rule 3 forbids a new switch, build feature or environment variable that turns
a control off or loosens it, and a change of any default below to a looser
value. These existed on 21 December 2026. Each needs owner approval to become
looser. Add any that you find.

| ID | Switch | What it loosens | Limit |
| --- | --- | --- | --- |
| S1 | Cargo feature `dev-disposable-servers` (`crates/core`, `crates/call-worker`, `crates/call-protocol`; it turns on `dev-private-network` in `crates/media-broker`) | Accepts plain `http` and `ws` on loopback addresses for disposable servers, and enables S2. | Off by default. Release builds use no features. Never ship or distribute a build with it ([development guide](../development.md#signing-the-app-in-to-a-disposable-server)). |
| S2 | `PERSEPHONE_DEV_PROFILE`, `PERSEPHONE_DEV_RECOVERY_FILE`, `PERSEPHONE_DEV_PASSPHRASE_FILE`, `PERSEPHONE_DEV_IDENTITY_ANSWER_FILE`, `PERSEPHONE_DEV_PICK_FILE` | Answer the core's native prompts from files. | Read only in S1 builds. The recovery, passphrase, identity-answer and pick files must be under `.local`. The harness profile named by `PERSEPHONE_DEV_PROFILE` can be at any path; its size is bounded, and its entries answer only for the matching homeserver host. The core prints `DEVELOPMENT BUILD`. |
| S3 | User setting: ask before opening a link | Off means links open without the core's question (ADR-0024). | On by default. Links still pass the same checks and open at most once a second (`crates/core/src/links.rs` `given_the_question_off_then_links_open_at_most_once_a_second`). |
| S4 | User setting: capture protection (Windows) | Off lets screen capture include the main window (ADR-0045). | On by default, per account. |
| S5 | User setting: names in desktop notifications | Shows sender and room names in the OS notification (ADR-0022). | Off by default. Message text is never shown. |
| S6 | Profile passphrase | Without it, the OS vault alone wraps the store key (ADR-0050). | Off by default, an owner decision. |
| S7 | User setting: user-directory search | Sends search text to the homeserver (ADR-0014). | Off by default. |
| S8 | User setting: load room pictures automatically | Downloads pictures without a request (ADR-0041). | Off by default; pictures still decode in the contained worker. |
| S9 | User settings: send typing notices and read receipts | Discloses activity to the room (ADR-0023). | Sent only when turned on. |
| S10 | Direct call connection when the profile has a proxy | The SFU and TURN server see this computer's address (ADR-0043). | Only after a confirmation in the core's own window, for each call. |

## Project rules beyond the baseline

The project's own security rules are stricter than this baseline. Rule 3 protects them
in the same way. They are in [AGENTS.md](../../AGENTS.md) ("Architecture and
security constraints"), the child `AGENTS.md` files, and the accepted
[ADRs](../adr/index.md). Examples:

- The UI process and the web view hold no keys, tokens or stores (ADR-0004).
- TLS 1.3 only, with certificate checks, on every connection. G1 also breaks
  this rule for two call connections.
- Received content is inert text: no raw HTML, link previews or external
  fetches.
- Untrusted images are decoded only in the WebAssembly guest inside the
  contained worker (ADR-0003). The Windows worker is not network-denied, and
  Linux and macOS containment is CI-tested only; see the
  [feasibility workbench](../planning/feasibility.md).
- Room keys go only to cross-signed devices, and an encrypted send never falls
  back to plaintext (ADR-0005, ADR-0007).
- Missing secrets fail closed and never select plaintext storage.
- SDK store handoff needs explicit stop-and-join ownership
  ([SDK lifecycle](../architecture/sdk-lifecycle.md)).
- Releases are signed (ADR-0012), dependencies are locked, and workflow
  actions are pinned by commit ([workflow guidance](../../.github/AGENTS.md)).

## Sources and credit

This document summarises two specifications by the App Defense Alliance's
Application Security Assessment Working Group, at the pinned commit:

- the [DASA Specification](https://github.com/appdefensealliance/ASA-WG/blob/v2.2.0/DASA/DASA%20Specification.md)
  and [DASA Test Guide](https://github.com/appdefensealliance/ASA-WG/blob/v2.2.0/DASA/DASA%20Test%20Guide.md); and
- the [CASA Specification](https://github.com/appdefensealliance/ASA-WG/blob/v2.2.0/CASA/CASA%20Specification.md)
  and [CASA Test Guide](https://github.com/appdefensealliance/ASA-WG/blob/v2.2.0/CASA/CASA%20Test%20Guide.md).

They are licensed under
[CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/). The
requirement summaries in the tables above are adapted from them: they are
shortened and reworded, and the App Defense Alliance has not reviewed or
endorsed them. Those summaries are available under CC BY-SA 4.0.

The ASVS references are to
[OWASP ASVS 4.0.3](https://github.com/OWASP/ASVS/tree/v4.0.3), © The OWASP
Foundation, licensed under CC BY-SA 3.0. CASA 3.2.1, 3.2.2, 4.1.3 and 6.1.1
cite no ASVS requirement. The test guide cites V3.3.4 for CASA 2.2.3, which
does not match it.

## Revision history

| Date | Change |
| --- | --- |
| 21 December 2026 | First version: the 48 CASA 2.1.1 requirements with statuses and evidence, four gaps (G1 to G4), the existing switches and the code-area map. |
| 21 December 2026 | The owner confirmed that the recorded gaps come before feature work. |
| 21 December 2026 | 6.1.1 and G3 record the open critical Vite advisory that Dependabot reports. |
| 21 December 2026 | Review fixes: rules 1 and 4 state the baseline (no new gap; feature work waits while gaps are open); 2.2.3's ASVS mismatch; sign-out deletes the store files at the next start; 5.1.5 covers member-named SFU services; the harness profile path in 1.2.1 and S2; the evidence-section introduction. |
| 22 December 2026 | The owner chose DASA with selected CASA items. This document moved here from `docs/casa-requirements.md`. The pin is now release 2.2.0. It has all 41 DASA rows, 15 selected CASA rows, the reason for each of the other 33, and 9 `LOCAL-*` rows. The statuses are PASS, FAIL, UNKNOWN and N/A. New gaps: G5 to G8. G3 is partly closed and corrected, and E4 is closed. |
| 22 December 2026 | `matrix-sdk` 0.20.1 closes G5. DASA-1.4.1 and DASA-1.5.1 go from FAIL to UNKNOWN. |

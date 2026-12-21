# CASA security minimum

Status: in force. Last updated: 21 December 2026.

This document sets the security minimum for all work on Persephone. The
minimum is the App Defense Alliance's Cloud Application Security Assessment
(CASA) specification, version 2.1.1 (3 June 2026), which is based on OWASP
ASVS 4.0.3. For each CASA requirement, this document says how Persephone
meets it, names the code or test that proves it, and gives it a status.

Meeting CASA is a minimum, not a security approval. The project's feasibility
and production security gates stay open, and Persephone is not ready for
high-risk use ([feasibility workbench](planning/feasibility.md)). The
project's own rules in [AGENTS.md](../AGENTS.md) and the accepted
[ADRs](adr/index.md) are stricter than CASA in many places. They stay in force.

The requirement summaries below are our own words, not the specification's
text. See [Sources and credit](#sources-and-credit).

## Rules for every change

These rules apply to every agent and contributor and to every kind of change:
features, fixes, refactors, dependency updates, build and CI changes, and
documentation. A change does not need a "security" label to weaken a control.

1. **All work meets or exceeds CASA.** A change meets the minimum when it
   adds no gap and erodes nothing (rule 3). The open entries in
   [Gaps](#gaps) record how far Persephone is below the minimum. They are
   work to close, not room for another gap.
2. **The author of a pull request is responsible for it.** This includes an
   agent that prepares a pull request for its human. Before opening the pull
   request, the author checks the change against this document. The pull
   request names each requirement that the change touches by its CASA ID
   (with its ASVS reference where it has one) and says how each still holds,
   or says why the change touches none. A reviewer's check is a
   second line of defence, not a substitute for the author's. A pull request
   that does not name its requirements is sent back.
3. **No erosion.** A change must not:
   - lower the status of a requirement (for example, from Met or By design to
     Gap);
   - remove or weaken the code or test named here as evidence;
   - widen a "Not applicable" reason, or add a surface that makes the reason
     untrue;
   - add a switch, build feature or environment variable that turns a control
     off or loosens it (see [Switches that loosen a control](#switches-that-loosen-a-control));
   - loosen a project security rule that goes beyond CASA (see
     [Project rules beyond CASA](#project-rules-beyond-casa)).

   If the work cannot be done without one of these, stop and ask the owner
   before you raise the pull request.
4. **A failure against CASA blocks the change, whatever its severity.** Record
   a newly found gap in [Gaps](#gaps). While any gap is open, feature work
   (a change that adds or extends what the app does) waits. A change that
   closes a gap, and any other change that is not feature work and erodes
   nothing, can go ahead.

When a change affects a requirement, update its entry here in the same pull
request: the evidence names, the status reason and, if it changes, the
summary counts. Keep removed or renamed evidence visible until the
replacement is named.

## Statuses

| Status | Meaning |
| --- | --- |
| Met | Persephone implements the control, and the named code or test shows it. |
| By design | The architecture leaves no way to break the requirement. The named design and its checks show this. |
| Not applicable | The requirement concerns something Persephone does not have. The reason says what that is. The status is wrong as soon as the reason stops being true. |
| Owner | The control depends on how the project's accounts and services are run, not on the code. The owner confirms it; the repository cannot prove it. |
| Gap | Persephone does not meet the requirement, or does not show that it does. Each gap is in [Gaps](#gaps). |

## How CASA applies to a desktop client

CASA is written for web applications and web APIs. Persephone is a desktop
client with no server of its own. Its server is the user's Matrix homeserver,
which another project runs. For this document:

- The **trusted service layer** is the key-holding core (`crates/core`). The
  web view UI and everything it shows are untrusted (ADR-0004).
- A requirement about the server's own duties (password storage at the
  server, issuing tokens, cookies) is Not applicable when Persephone does not
  do that thing. The homeserver is responsible for it. The reason names what
  would make the requirement apply.
- A requirement about a surface that Persephone does have (the OAuth loopback
  listener, the UI-to-core channel, the call worker's connections) applies to
  that surface.

## Requirements

Each table lists the CASA ID, the ASVS 4.0.3 reference that the CASA test
guide cites, a summary, the status, and how Persephone meets it with its
evidence. Paths are repository paths. A name in `code` style after a path is a
test function or test title in that file.

### 1 Authentication

| CASA (ASVS) | Requirement | Status | How Persephone meets it, and evidence |
| --- | --- | --- | --- |
| 1.1.1 (V2.2.1) | Sign-in resists brute force. | Met | The homeserver checks the account password and applies its own limits. The only secret that Persephone checks is the optional profile passphrase (ADR-0006, ADR-0050). The core allows 5 entries per unlock, and the wait doubles after each wrong entry. `crates/core/src/passphrase.rs` `given_wrong_entries_then_the_wait_doubles`; `crates/core/tests/session.rs` `given_wrong_passphrases_at_unlock_then_the_session_is_rejected_until_a_right_one`. |
| 1.1.2 (V2.3.1) | Initial passwords and activation codes that the system issues are random, short-lived and not permanent. | Not applicable | Persephone issues no initial passwords or activation codes. The homeserver issues registration tokens and codes. It applies if Persephone starts to generate such a code. |
| 1.1.3 (V2.4.1) | Stored passwords resist offline attack. | Met | Persephone stores no account password. The core takes it in its own window and holds it in `Zeroizing` memory (`crates/core/src/credentials.rs`). `crates/core/tests/account.rs` `given_valid_credentials_then_rooms_and_history_come_from_the_homeserver_and_survive_a_restart` finds neither the password nor the token in any profile file. The profile passphrase is never stored: Argon2id derives the key that seals the store key. `crates/core/src/passphrase.rs` `given_a_sealed_key_then_only_its_passphrase_opens_it`, `given_parameter_sets_then_only_bounded_ones_are_accepted`. |
| 1.2.1 (V2.5.4) | No default or shared credentials on exposed interfaces. | By design | Persephone has no built-in accounts and no listening network service. Its only listener is the one-request OAuth redirect on `127.0.0.1` (`crates/core/src/oauth_login.rs`). Harness credentials exist only in builds with the `dev-disposable-servers` feature, which release builds do not use (S1, S2). `crates/core/src/credentials.rs` `given_a_bad_profile_password_then_the_dev_source_refuses_it`, `given_a_recovery_file_outside_local_then_the_dev_source_refuses_it`. |
| 1.3.1 (V2.7.2) | Out-of-band codes and reset links expire. | Not applicable | Persephone does not generate or check out-of-band codes. The homeserver sends and checks email and phone codes (ADR-0020); the core only passes on the code that the user types (`crates/core/tests/account_settings.rs` `given_a_phone_number_then_its_code_and_the_password_are_asked_in_the_core`). Device verification is the SDK's emoji comparison (ADR-0002), not a code that Persephone issues. It applies if Persephone starts to generate or check such a code. |
| 1.3.2 (V2.7.3) | An out-of-band code works only once. | Not applicable | Same reason as 1.3.1. |
| 1.3.3 (V2.7.6) | Out-of-band codes come from a secure random source. | Not applicable | Same reason as 1.3.1. |
| 1.3.4 (V2.7.6) | Out-of-band codes resist guessing. | Not applicable | Same reason as 1.3.1. |

### 2 Session management

| CASA (ASVS) | Requirement | Status | How Persephone meets it, and evidence |
| --- | --- | --- | --- |
| 2.1.1 (V3.1.1) | Passwords and session tokens are never put in URLs. | Gap | Met for the homeserver: the SDK sends the access token in the `Authorization` header, and passwords go only in request bodies. Not met for calls: the LiveKit signalling protocol puts the SFU token in the WebSocket URL query. See [G2](#gaps). The OAuth redirect carries an authorization code in its query, as RFC 8252 requires; that code is single-use with PKCE and is not a session token. |
| 2.2.1 (V3.3.1) | Users can sign out, and sign-out ends the session at the server. | Met | Sign out asks the homeserver to revoke the session and deletes the store key at once, so the encrypted stores can no longer be read. The store files themselves are deleted at the next start. If revocation fails, the profile is still wiped and the user is warned. `crates/core/tests/account.rs` `given_sign_out_then_the_session_is_revoked_and_the_profile_is_wiped`, `given_the_server_cannot_revoke_then_sign_out_still_wipes_and_warns`; `crates/core/tests/store.rs` `given_an_interrupted_or_unrevoked_sign_out_then_opening_wipes_and_reports_it`. Live runs: [sign-out evidence](evidence/sign-out.md). |
| 2.2.2 (V3.3.3) | After a password change, the user can end other sessions. | Met | The password change offers to sign out the account's other sessions, and the homeserver does it. `crates/core/tests/account_settings.rs` `given_the_passwords_then_the_password_changes_and_other_sessions_stay`, `given_a_mismatch_then_the_core_asks_again_and_signs_out_others`. Persephone has no password-reset flow. |
| 2.2.3 (none; guide cites V3.3.4) | Stateless tokens that cannot be revoked expire within 24 hours. | Not applicable | Persephone issues no tokens. The homeserver and the OAuth provider issue and expire them. It applies if Persephone issues a token. The test guide cites V3.3.4, but V3.3.4 is about viewing and ending active sessions, and no ASVS 4.0.3 requirement matches this one. Check a change against the CASA requirement itself. |
| 2.3.1 (V3.4.1) | Session cookies have the `Secure` attribute. | Not applicable | Persephone uses no cookies. The core's HTTP client has no cookie store (`reqwest` without its cookie feature, `crates/core/Cargo.toml`), and the page holds no token (ADR-0004). It applies if a cookie store is turned on or a session reaches the page. |
| 2.3.2 (V3.4.2) | Session cookies have the `HttpOnly` attribute. | Not applicable | Same reason as 2.3.1. |
| 2.3.3 (V3.5.2) | Per-sign-in session tokens, not static API keys. | By design | Each sign-in creates a new Matrix device session and token. Call tokens come from the homeserver for each call (ADR-0056). No source file or build holds a static API key. |
| 2.3.4 (V3.5.3) | Stateless tokens are signed and checked against tampering and substitution. | Not applicable | Persephone issues no stateless tokens and makes no access decision from one. The homeserver and the SFU check their own tokens. The core only checks the shape of the SFU token before it passes it on (`crates/core/src/calls/sfu.rs` `given_malformed_jwt_then_refused`). It applies if Persephone issues a token or trusts the contents of one. |
| 2.4.1 (V3.7.1) | Sensitive account changes need re-authentication or a second check. | Met | The password change, new email addresses and phone numbers, and signing out other sessions need the password in the core's own window. A new recovery key and a profile reset need a confirmation there. `crates/core/tests/account_settings.rs` `given_a_wrong_password_or_a_closed_window_then_the_change_stops`, `given_an_email_address_then_it_is_confirmed_and_added_with_the_password`, `given_recovery_then_the_key_changes_only_after_a_yes_and_is_saved_by_the_core`. ADR-0019, ADR-0020, ADR-0021, ADR-0026. |

### 3 Access control

| CASA (ASVS) | Requirement | Status | How Persephone meets it, and evidence |
| --- | --- | --- | --- |
| 3.1.1 (V4.1.1) | Least-privilege access rules on a trusted layer. | Met | The core is the trusted layer. The UI can ask only for named operations, and the core validates each request. Tauri capabilities are a first filter (ADR-0004). `src-tauri/tests/ipc.rs` `given_unregistered_command_then_it_is_rejected`, `given_core_plugin_commands_then_every_one_is_denied`, `given_the_call_window_then_only_call_commands_are_allowed`; `crates/core-protocol/src/lib.rs` `given_unknown_command_field_or_kind_then_receive_refuses`. |
| 3.1.2 (V4.1.2) | Users cannot change the data that access decisions rely on. | By design | Trust decisions (device trust, identity approval, encryption, consent to an unencrypted send) live in the core and the SDK store. The page can only ask, and approvals happen in the core's own windows (ADR-0005, ADR-0007). `crates/core/tests/account.rs` `given_an_unverified_device_then_an_encrypted_room_send_fails_without_any_send_request`, `given_an_unencrypted_room_then_sending_needs_consent_once_and_keeps_the_transaction_id`. |
| 3.1.3 (V4.1.5) | Access control fails closed, also on errors. | Met | No vault means a locked profile; a protocol violation stops the channel; missing containment stops the UI or worker. `crates/core/tests/store.rs` `given_no_vault_then_a_new_profile_stays_locked_and_creates_no_key_or_store`; `crates/core/tests/serve.rs` `given_a_protocol_violation_then_the_core_stops_serving_without_replying_to_it`; `crates/core/src/ui_host.rs` `given_no_containment_then_the_ui_is_not_started`; `crates/media-broker/tests/contained_worker.rs` `given_worker_started_without_containment_then_it_refuses_before_reading_input`. |
| 3.1.4 (V4.2.1) | Records are safe from insecure direct object references. | By design | One core process serves one account (ADR-0015), so there are no other users' records in it. The core checks the room IDs that the page sends. The homeserver controls access to other users' data. `crates/core/tests/serve.rs` `given_subscriptions_then_bad_rooms_and_too_many_are_refused`, `given_call_commands_then_room_ids_are_checked_and_synthetic_data_has_no_call`. |
| 3.1.5 (V4.2.2) | Strong protection against cross-site request forgery. | Met | Persephone has no web forms. Its request surfaces refuse forged requests: the UI channel refuses other origins and wrong invoke keys, and the OAuth listener takes only `GET /callback`, whose state the SDK checks. `src-tauri/tests/ipc.rs` `given_allowed_command_from_remote_origin_then_it_is_rejected`, `given_wrong_invoke_key_then_the_request_is_dropped_unanswered`; `crates/core/src/oauth_login.rs` `given_a_redirect_then_its_query_arrives_and_strays_are_refused`. |
| 3.1.6 (V4.3.2) | Directory listing is off. | Not applicable | Persephone serves no directory. The page loads only bundled assets, and the OAuth listener answers one path. The project page is static on GitHub Pages. It applies if Persephone serves files over HTTP. |
| 3.2.1 (no ASVS) | OAuth uses the authorization code flow with PKCE; no implicit or password grant. | Met | OIDC sign-in uses the SDK's OAuth support, which uses the authorization code flow with PKCE (ADR-0030; `crates/core/src/account.rs`, `crates/core/src/oauth_login.rs`). Password sign-in uses the Matrix login API, not an OAuth password grant. Evidence is thin: see [E1](#evidence-to-strengthen). |
| 3.2.2 (no ASVS) | OAuth checks `redirect_uri` and `state`. | Met | Each attempt registers one loopback redirect on a port that the system chooses. The SDK checks the state. The listener refuses other requests. `crates/core/src/oauth_login.rs` `given_requests_then_only_the_callback_query_is_taken`, `given_a_redirect_then_its_query_arrives_and_strays_are_refused`. See [E1](#evidence-to-strengthen). |
| 3.3.1 (V4.3.1) | Administrative interfaces need multi-factor authentication. | Owner | The app has no administrative interface. The project's administrative surfaces are the GitHub organisation and repository, the `release` environment, the signing accounts (Windows certificate, Apple Developer ID, GPG key) and SonarQube Cloud. The owner confirms that each needs multi-factor authentication. |

### 4 Communications and cryptography

| CASA (ASVS) | Requirement | Status | How Persephone meets it, and evidence |
| --- | --- | --- | --- |
| 4.1.1 (V9.1.2) | TLS on every connection, TLS 1.2 or later, strong cipher suites. | Gap | The core's homeserver client, its `/sfu/get` request and the worker's LiveKit signalling accept only TLS 1.3, which is stricter than CASA. `tests/matrix/tests/tls_policy.rs` `given_policy_client_when_connecting_then_client_hello_offers_only_tls_1_3`, `given_policy_client_when_server_selects_tls_1_2_then_client_aborts_with_protocol_version`; `crates/core/src/homeserver.rs` `given_other_urls_then_they_are_refused`, `given_plain_http_then_only_development_builds_accept_loopback_literals`. Not shown for the call's DTLS-SRTP and TURN connections, which libwebrtc makes. See [G1](#gaps). |
| 4.1.2 (V9.2.1) | Only trusted certificates; private CAs only when configured. | Gap | The core checks certificates against the OS trust store (`rustls-platform-verifier`). No code turns certificate checks off, and there is no custom-CA setting. Not shown for TURN over TLS. See [G1](#gaps) and [E2](#evidence-to-strengthen). |
| 4.1.3 (no ASVS) | No weak cryptography; at least 112-bit security. | Met | Persephone has no cryptography of its own (ADR-0002). The SDK uses Curve25519, Ed25519, AES-256 and HMAC-SHA-256. The store uses ChaCha20-Poly1305, the passphrase seal uses Argon2id and XChaCha20-Poly1305, and TLS is 1.3 only. Feature choices are in `crates/core/Cargo.toml`. |
| 4.1.4 (V6.2.1) | Cryptographic failures fail safely and leak nothing. | Met | Authenticated encryption refuses changed data and wrong keys without resetting anything. Errors reach the page as fixed codes. `crates/core/src/passphrase.rs` `given_a_changed_byte_then_the_sealed_key_is_refused`; `crates/core/tests/store.rs` `given_dpapi_then_wrapping_is_randomized_and_tamper_evident`, `given_another_profiles_key_then_the_stores_refuse_it_and_keep_their_data`; `src-tauri/src/lib.rs` `given_core_errors_then_each_page_error_is_a_fixed_code`. |

### 5 Data validation and sanitisation

| CASA (ASVS) | Requirement | Status | How Persephone meets it, and evidence |
| --- | --- | --- | --- |
| 5.1.1 (V5.1.1) | Defend against HTTP parameter pollution. | By design | Persephone reads HTTP parameters only on the OAuth redirect. It takes only `GET /callback`, and a forged answer fails the SDK's state check. UI requests are typed frames that refuse unknown fields. `crates/core/src/oauth_login.rs` `given_requests_then_only_the_callback_query_is_taken`; `crates/contracts/tests/contracts.rs` `serde_rejects_unknown_fields_and_variants`. |
| 5.1.2 (V5.1.5) | Redirects go only to allowlisted places, or the user is warned. | Met | The HTTP client follows no redirects (`crates/core/src/homeserver.rs`). A link opens only after the core's own window shows its plain address, and only `http` and `https` links without credentials are accepted (ADR-0024). `crates/core/src/links.rs` `given_each_answer_then_a_link_opens_only_after_yes`, `given_links_then_only_plain_web_links_are_accepted`, `given_disguised_links_then_the_question_shows_their_plain_form`. The user can turn the question off; see [S3](#switches-that-loosen-a-control). |
| 5.1.3 (V5.2.4) | No `eval()` or dynamic code execution. | Met | The CSP has no `unsafe-eval` or `unsafe-inline`. `src-tauri/tests/ipc.rs` `given_shell_config_then_security_settings_are_restrictive`. The only other code that runs is the bundled decoder module, inside the WebAssembly sandbox with an import allowlist: `crates/media-sandbox/tests/sandbox.rs` `given_wasi_or_unknown_imports_then_module_is_refused_before_instantiation`. |
| 5.1.4 (V5.2.5) | No template injection. | By design | Svelte compiles its templates at build time, and received data is bound only as text. Markdown becomes a bounded tree, never HTML (ADR-0075). `crates/core/src/markdown.rs` `given_html_then_it_stays_text`; `frontend/tests/bridge.test.mjs` 'no source uses raw HTML insertion'. |
| 5.1.5 (V5.2.6) | No server-side request forgery. | Met | The core connects to the homeserver and to addresses that it advertises, after checks: discovery accepts only `https` homeservers, and SFU addresses must be `wss://` and bounded. One destination comes from other users: a call member's `foci_preferred` can name another SFU service that the homeserver did not advertise (ADR-0054). The core posts a call-token request to it only after the user agrees in the core's own window, which names the host. The URL must be `https://`, the host must be a public-looking DNS name (no IP literal, `localhost`, single label, `.local`, `.home.arpa` or `.internal`), no redirect is followed, and at most 3 such services are used for each call. A public name that resolves to a private address is not stopped (recorded in ADR-0054). Message content never starts a request, and there are no link previews. `crates/core/src/discovery.rs` `given_well_known_bodies_then_only_valid_https_homeservers_are_named`; `crates/core/src/calls/sfu.rs` `given_unsafe_sfu_url_then_refused`, `given_http_service_then_refused_without_request`; `crates/core/src/calls/other_sfu.rs` `given_ip_literal_hosts_then_they_are_never_another_sfu`, `given_local_host_names_then_they_are_never_another_sfu`, `given_hosts_then_each_is_asked_once_and_the_answer_decides`. |
| 5.1.6 (V5.3.10) | Safe XML handling. | Not applicable | Persephone parses no XML. No Persephone crate depends on an XML parser, and the decoder accepts only PNG and JPEG. It applies if Persephone parses XML or SVG from any source. |
| 5.1.7 (V5.3.3) | Context-aware output encoding prevents cross-site scripting. | Met | Received content is shown as inert text; no source inserts raw HTML; the CSP blocks inline scripts. `frontend/tests/render.test.mjs` 'hostile sender names and message bodies render as inert text'; `frontend/tests/bridge.test.mjs` 'no source uses raw HTML insertion'; `crates/core/src/markdown.rs` `given_html_images_and_bad_links_then_none_reach_the_formatted_body`; `src-tauri/tests/ipc.rs` `given_shell_config_then_security_settings_are_restrictive`. |
| 5.1.8 (V5.3.4) | No database injection. | By design | Persephone writes no SQL. The SDK's SQLite stores use bound parameters, and Persephone's own records go through the SDK's key-value API (`crates/core/src/personal.rs`). Evidence is a source search: no SQL text in `crates/core/src`. |
| 5.1.9 (V5.3.8) | No OS command injection. | Met | No shell runs with data. A checked link goes to `ShellExecuteW`, `NSWorkspace` or the OpenURI portal, never a shell. `crates/core/src/links.rs` `given_links_at_the_opener_then_only_serialized_checked_links_open`. The core starts its UI and workers from fixed paths with fixed arguments: `crates/media-broker/src/windows.rs` `given_environment_block_then_only_runtime_variables_are_passed`. |
| 5.1.10 (V5.3.9) | No file inclusion or path traversal. | Met | The page loads only its bundled files. Received file names are made safe before the Save dialog, and picked or saved paths refuse links and reparse points. `frontend/tests/build.test.mjs` 'production output is self-contained and loads only its own bundles'; `crates/core/src/files.rs` `given_file_names_then_they_are_safe_to_save`; `crates/core/src/platform/windows/pick.rs` `given_reparse_points_then_they_are_refused`; `crates/core/src/recovery_file.rs` `given_a_symbolic_link_then_it_is_not_followed`. |
| 5.2.1 (V12.2.1) | Files are limited to expected types and are never executed. | Met | Received images are recognised by signature (PNG and JPEG only) and decoded only in the contained WebAssembly worker (ADR-0003). Received files are only saved through the core's Save dialog; Persephone never opens or runs them. Sizes are capped before the body is read, and sent images lose their metadata (ADR-0009). `crates/core/src/media/tests.rs` `given_file_signatures_then_only_png_and_jpeg_are_recognised`, `given_a_declared_length_over_the_cap_then_the_body_is_never_read`; `crates/media-decoder/src/strip.rs` `given_jpeg_with_metadata_when_stripped_then_only_coding_segments_and_orientation_remain`. |

### 6 Configuration, logging and data protection

| CASA (ASVS) | Requirement | Status | How Persephone meets it, and evidence |
| --- | --- | --- | --- |
| 6.1.1 (no ASVS) | No component with a known vulnerability of CVSS 7.0 or higher. | Gap | The last OSV audit of `Cargo.lock` (10 December 2026) found eight advisories: six "unmaintained" notices and one moderate unsoundness in `glib`, listed twice. None is rated high ([`rust-advisories.json`](evidence/rust-advisories.json), [dependency review](evidence/dependencies.md)). GitHub's Dependabot alerts (checked 21 December 2026) also report a critical advisory in `frontend/package-lock.json`: Vite 8.3.4, CVE-2026-140097 (GHSA-p4f5-76q4-ffq7), remote code execution through a network-exposed development server, fixed in 8.3.7. The project's commands run only `vite build` and no development server, and the app does not contain Vite, so the vulnerable code is not reached; the advisory is still open. The audit does not cover the npm lockfile, the prebuilt libwebrtc, bundled native code or the system web engines, and it does not run in CI. See [G3](#gaps). |
| 6.2.1 (V14.3.2) | Debug modes are off in production. | Met | `dev-disposable-servers` is not a default feature, and release builds use no features (`.github/workflows/release.yml`). The `PERSEPHONE_DEV_*` variables are read only in builds with that feature. Tauri's devtools feature is off. `crates/core/src/homeserver.rs` `given_plain_http_then_only_development_builds_accept_loopback_literals`; `crates/core/src/calls/sfu.rs` `given_dev_feature_then_ws_loopback_only`. See [E4](#evidence-to-strengthen). |
| 6.3.1 (V14.5.2) | The Origin header is not used for authentication or access decisions. | By design | The core decides from the request alone and treats every UI frame as untrusted. Tauri's origin check is an extra filter of the web view runtime, not a header from a remote client. Persephone has no CORS policy. `crates/core-protocol/src/lib.rs` `given_unknown_command_field_or_kind_then_receive_refuses`. |
| 6.4.1 (V10.3.3) | No subdomain takeover. | Owner | The app has no domain. The project page is on `omg-software.github.io` with no custom domain (no `CNAME` in `site/` or `.github/workflows/pages.yml`). The owner keeps the GitHub organisation name and any future DNS records. |
| 6.5.1 (V7.1.1) | Logs hold no credentials or payment data. | Gap | The diagnostic log is off at every start and needs the user's confirmation (ADR-0058). Persephone's own records hold metadata only, and every line passes a secret filter. The filter is best-effort for free text from libraries, so it is not shown that no credential can reach the file. `crates/core/src/diagnostics.rs` `given_new_log_then_it_is_off`, `given_secrets_when_recorded_then_file_has_none`; `crates/core/src/diagnostics/redact.rs` `given_credentials_in_text_then_replaced`. See [G4](#gaps). |
| 6.6.1 (V8.2.3) | Sign-out clears confidential data from client storage. | Met | Sign out deletes the store key at once, so the encrypted stores can no longer be read; the next start deletes the store files. The page keeps nothing in web storage. `crates/core/tests/account.rs` `given_sign_out_then_the_session_is_revoked_and_the_profile_is_wiped`; `crates/core/tests/store.rs` `given_a_signed_out_profile_then_opening_wipes_it_and_starts_fresh`. See [E5](#evidence-to-strengthen). |
| 6.7.1 (V6.4.1) | Tokens, keys and other secrets are stored securely. | Met | Tokens and keys are in the SDK's encrypted stores. The OS vault (DPAPI, Keychain or Secret Service) wraps the store key, and the optional passphrase seals it again. The page holds no secret (ADR-0004). `crates/core/tests/store.rs` `given_dpapi_then_no_profile_file_holds_the_raw_key_or_the_marker`; `tests/storage/tests/encrypted_stores.rs` `encrypted_olm_account_pickle_is_absent_from_database_and_sidecars`. Release signing secrets are in the `release` environment only: `tests/tools/test_workflows.py` `test_a_secret_next_to_dependency_code`. |

### Summary

| Status | Count | Requirements |
| --- | --- | --- |
| Met | 22 | 1.1.1, 1.1.3, 2.2.1, 2.2.2, 2.4.1, 3.1.1, 3.1.3, 3.1.5, 3.2.1, 3.2.2, 4.1.3, 4.1.4, 5.1.2, 5.1.3, 5.1.5, 5.1.7, 5.1.9, 5.1.10, 5.2.1, 6.2.1, 6.6.1, 6.7.1 |
| By design | 8 | 1.2.1, 2.3.3, 3.1.2, 3.1.4, 5.1.1, 5.1.4, 5.1.8, 6.3.1 |
| Not applicable | 11 | 1.1.2, 1.3.1, 1.3.2, 1.3.3, 1.3.4, 2.2.3, 2.3.1, 2.3.2, 2.3.4, 3.1.6, 5.1.6 |
| Owner | 2 | 3.3.1, 6.4.1 |
| Gap | 5 | 2.1.1, 4.1.1, 4.1.2, 6.1.1, 6.5.1 |
| Total | 48 | |

## Gaps

These gaps were recorded when this document was first written, on 21 December
2026. Under rule 4 they come before feature work. The owner confirmed this on
21 December 2026: the recorded gaps are not exempt, and feature work waits
until they are closed. Other changes that erode nothing can go ahead. Some
need an upstream change or an owner decision. Each entry says what closes it. Do not delete an entry
when it closes: mark it closed, with the date and the evidence.

| ID | Requirements | Gap | What closes it |
| --- | --- | --- | --- |
| G1 | 4.1.1, 4.1.2 | Open. libwebrtc makes two of the call worker's connections with its own stack: DTLS-SRTP to the SFU, and TURN over TLS (`turns:`). Their versions and the TURN certificate checks are not measured. Plain `turn:` over UDP or TCP has no TLS, so the network path sees the TURN user name, which can contain the Matrix user ID. Media keeps its frame encryption in every case. Recorded in the amendment of 19 November 2026 to [ADR-0043](adr/0043-make-audio-calls-through-matrixrtc-in-a-contained-call-worker.md). | A live run records the negotiated DTLS and `turns:` versions with a packet capture, and a test shows whether `turns:` refuses a bad certificate. Then an owner decision accepts the result or restricts TURN, for example to `turns:` URIs only, or to none. |
| G2 | 2.1.1 | Open. The LiveKit signalling protocol sends the SFU token in the WebSocket URL query (`third_party/livekit-net-0.2.0/src/lib.rs`, see its test `redact_url_strips_query_token`). TLS 1.3 protects it on the network path, but the SFU, its logs and any intermediary that ends TLS can see the URL. Persephone's diagnostic log removes it (`crates/core/src/diagnostics.rs` `given_secrets_when_recorded_then_file_has_none`). | Find out whether the SFU accepts the token in an `Authorization` header (not checked). If it does, send it there through the vendored `livekit-net`, with a test that the URL has no token. If it does not, the owner decides whether to accept the residual risk. |
| G3 | 6.1.1 | Open. The dependency audit covers only `Cargo.lock`. It does not cover `frontend/package-lock.json`, the prebuilt libwebrtc archive, the vendored crates under `third_party/`, bundled native code (SQLite, aws-lc) or the system web engines. It runs by hand (`python tools/dev.py audit`) and not in CI, so its result ages between runs. Dependabot, turned on in the repository settings, has reported a critical Vite advisory in the npm lockfile since 16 December 2026 (see 6.1.1). | Update Vite to 8.3.7 or later. Audit the npm lockfile. List the native components and how their advisories are followed, libwebrtc first. Run the audit on a schedule or before every release, and record each result in the evidence. |
| G4 | 6.5.1 | Open. The diagnostic log's secret filter is best-effort for free text from libraries (ADR-0058). It is not shown that no credential can reach the file while the log is on. | An owner decision: either keep library free text out of the file (structured fields only), or show the filter complete for each library target that can write there, with tests. Until then, the log stays off at every start and needs the user's confirmation. |

## Evidence to strengthen

These entries name evidence that is weaker than it should be. They do not
change any status; the requirement tables give each status. Do not make this
evidence weaker, and add the missing test when you work in the area.

| ID | Requirements | Missing evidence |
| --- | --- | --- |
| E1 | 3.2.1, 3.2.2, 5.1.1 | The SDK checks PKCE and the state, not Persephone code. There is no end-to-end OAuth test and no recorded run against a live provider. The SDK's handling of a repeated query parameter is not tested. |
| E2 | 4.1.2 | No automated test shows that the core refuses an untrusted homeserver certificate. `tests/matrix/tests/tls_policy.rs` tests TLS versions only. |
| E3 | 3.1.2 | The send pause after an identity change (ADR-0007) is shown by live runs only ([identity changes](evidence/identity-changes.md)), not by an automated test. |
| E4 | 6.2.1 | No test checks that the release workflow builds without `dev-disposable-servers`. A check in `tests/tools/test_workflows.py` would cover it. |
| E5 | 6.6.1 | That the page keeps nothing in web storage is shown by a source search (no `localStorage`, `sessionStorage`, `indexedDB` or `document.cookie` in `frontend/src`), not by a test. The web view's data folder was not inspected after a sign-out. |
| E6 | 5.1.8 | That Persephone writes no SQL is shown by a source search only. |

## Switches that loosen a control

Rule 3 forbids a new switch, build feature or environment variable that turns
a control off or loosens it, and a change of any default below to a looser
value. These existed on 21 December 2026. Each needs owner approval to become
looser. Add any that you find.

| ID | Switch | What it loosens | Limit |
| --- | --- | --- | --- |
| S1 | Cargo feature `dev-disposable-servers` (`crates/core`, `crates/call-worker`, `crates/call-protocol`; it turns on `dev-private-network` in `crates/media-broker`) | Accepts plain `http` and `ws` on loopback addresses for disposable servers, and enables S2. | Off by default. Release builds use no features. Never ship or distribute a build with it ([development guide](development.md#signing-the-app-in-to-a-disposable-server)). |
| S2 | `PERSEPHONE_DEV_PROFILE`, `PERSEPHONE_DEV_RECOVERY_FILE`, `PERSEPHONE_DEV_PASSPHRASE_FILE`, `PERSEPHONE_DEV_IDENTITY_ANSWER_FILE`, `PERSEPHONE_DEV_PICK_FILE` | Answer the core's native prompts from files. | Read only in S1 builds. The recovery, passphrase, identity-answer and pick files must be under `.local`. The harness profile named by `PERSEPHONE_DEV_PROFILE` can be at any path; its size is bounded, and its entries answer only for the matching homeserver host. The core prints `DEVELOPMENT BUILD`. |
| S3 | User setting: ask before opening a link | Off means links open without the core's question (ADR-0024). | On by default. Links still pass the same checks and open at most once a second (`crates/core/src/links.rs` `given_the_question_off_then_links_open_at_most_once_a_second`). |
| S4 | User setting: capture protection (Windows) | Off lets screen capture include the main window (ADR-0045). | On by default, per account. |
| S5 | User setting: names in desktop notifications | Shows sender and room names in the OS notification (ADR-0022). | Off by default. Message text is never shown. |
| S6 | Profile passphrase | Without it, the OS vault alone wraps the store key (ADR-0050). | Off by default, an owner decision. |
| S7 | User setting: user-directory search | Sends search text to the homeserver (ADR-0014). | Off by default. |
| S8 | User setting: load room pictures automatically | Downloads pictures without a request (ADR-0041). | Off by default; pictures still decode in the contained worker. |
| S9 | User settings: send typing notices and read receipts | Discloses activity to the room (ADR-0023). | Sent only when turned on. |
| S10 | Direct call connection when the profile has a proxy | The SFU and TURN server see this computer's address (ADR-0043). | Only after a confirmation in the core's own window, for each call. |

## Project rules beyond CASA

The project's own security rules are stricter than CASA. Rule 3 protects them
in the same way. They are in [AGENTS.md](../AGENTS.md) ("Architecture and
security constraints"), the child `AGENTS.md` files, and the accepted
[ADRs](adr/index.md). Examples:

- The UI process and the web view hold no keys, tokens or stores (ADR-0004).
- TLS 1.3 only, with certificate checks, on every connection. G1 also breaks
  this rule for two call connections.
- Received content is inert text: no raw HTML, link previews or external
  fetches.
- Untrusted images are decoded only in the WebAssembly guest inside the
  contained worker (ADR-0003). The Windows worker is not network-denied, and
  Linux and macOS containment is CI-tested only; see the
  [feasibility workbench](planning/feasibility.md).
- Room keys go only to cross-signed devices, and an encrypted send never falls
  back to plaintext (ADR-0005, ADR-0007).
- Missing secrets fail closed and never select plaintext storage.
- SDK store handoff needs explicit stop-and-join ownership
  ([SDK lifecycle](architecture/sdk-lifecycle.md)).
- Releases are signed (ADR-0012), dependencies are locked, and workflow
  actions are pinned by commit ([workflow guidance](../.github/AGENTS.md)).

## Code areas and the requirements they touch

Use this table to find the requirements that a change touches. A change to a
test named as evidence touches the requirements that the test proves.

| Area | Requirements |
| --- | --- |
| `crates/core/src/account.rs`, `oauth_login.rs`, `credentials.rs`, `platform/*/credentials.rs` | 1.1.3, 1.2.1, 2.1.1, 2.4.1, 3.2.1, 3.2.2, 5.1.1, 5.1.9 |
| `crates/core/src/session.rs`, `store.rs`, `vault.rs`, `passphrase.rs`, `platform/*/vault.rs` | 1.1.1, 1.1.3, 2.2.1, 3.1.3, 4.1.3, 4.1.4, 6.6.1, 6.7.1 |
| `crates/core/src/homeserver.rs`, `discovery.rs`, `proxy.rs`, `bounded.rs` | 4.1.1, 4.1.2, 5.1.2, 5.1.5, 6.2.1 |
| `crates/core/src/account_changes.rs`, `sessions.rs`, `security.rs`, `recovery_file.rs`, `registration.rs` | 1.1.2, 1.3.1–1.3.4, 2.2.2, 2.4.1, 5.1.10 |
| `crates/core/src/links.rs`, `markdown.rs`, `views.rs`, `matrix_views.rs` | 5.1.2, 5.1.4, 5.1.7, 5.1.9 |
| `crates/core/src/files.rs`, `pick.rs`, `media.rs`, `media/` | 5.1.10, 5.2.1 |
| `crates/core/src/sending.rs`, `outbox.rs`, `identities.rs`, `verification.rs`, `contacts.rs` | 3.1.2, 4.1.3 |
| `crates/core/src/calls/` | 2.1.1, 2.3.3, 2.3.4, 4.1.1, 5.1.5, 6.2.1 |
| `crates/core/src/diagnostics.rs`, `diagnostics/` | 6.5.1 |
| `crates/core/src/main.rs`, `lib.rs`, `ui_host.rs`, `personal.rs` | 3.1.1, 3.1.3, 3.1.4, 5.1.8, 6.2.1 |
| `crates/core-protocol/`, `crates/contracts/` | 3.1.1, 3.1.3, 5.1.1, 6.3.1 |
| `src-tauri/` (capabilities, permissions, `tauri.conf.json`, `src/`) | 3.1.1, 3.1.5, 4.1.4, 5.1.3, 5.1.7, 5.1.10, 6.2.1, 6.3.1 |
| `frontend/` | 2.3.1, 2.3.2, 5.1.3, 5.1.4, 5.1.7, 5.1.10, 6.6.1 |
| `crates/media-*` | 3.1.3, 5.1.3, 5.1.6, 5.2.1 |
| `crates/call-worker/`, `crates/call-protocol/`, `crates/screen-helper/`, `third_party/` | 2.1.1, 4.1.1, 4.1.2, 6.1.1, 6.5.1 |
| `Cargo.toml` files, `Cargo.lock`, `frontend/package-lock.json` | 2.3.1, 4.1.3, 5.1.6, 6.1.1, 6.2.1 |
| `tools/` (`dev.py`, `audit_dependencies.py`, `release.py`, `sign_windows.ps1`) | 6.1.1, 6.2.1 |
| `.github/workflows/`, `.github/keys/`, `.github/scripts/` | 3.3.1, 6.1.1, 6.2.1, 6.7.1 |
| `site/`, `.github/workflows/pages.yml` | 3.1.6, 6.4.1 |
| `tests/`, and test files under `crates/`, `src-tauri/` and `frontend/` | The requirements whose evidence they are |
| `docs/` (this document, ADRs, evidence) | Any requirement whose status, reason or evidence the change alters |

## Sources and credit

This document summarises the App Defense Alliance
[CASA Specification, version 2.1.1](https://github.com/appdefensealliance/ASA-WG/blob/v2.1.1/CASA/CASA%20Specification.md)
(3 June 2026) and its
[Test Guide](https://github.com/appdefensealliance/ASA-WG/blob/v2.1.1/CASA/CASA%20Test%20Guide.md),
by the Application Security Assessment Working Group. The specification is
licensed under
[CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/). The
requirement summaries in the tables above are adapted from it: they are
shortened and reworded, and the App Defense Alliance has not reviewed or
endorsed them. Those summaries are available under CC BY-SA 4.0.

The ASVS references are to
[OWASP ASVS 4.0.3](https://github.com/OWASP/ASVS/tree/v4.0.3), © The OWASP
Foundation, licensed under CC BY-SA 3.0. CASA 3.2.1, 3.2.2, 4.1.3 and 6.1.1
cite no ASVS requirement. The test guide cites V3.3.4 for CASA 2.2.3, which
does not match it.

The sources were checked on 21 December 2026. The working group also
publishes a desktop profile (DASA, from release 2.2.0). This project has not
adopted it; that is an owner decision.

## Revision history

| Date | Change |
| --- | --- |
| 21 December 2026 | First version: the 48 CASA 2.1.1 requirements with statuses and evidence, four gaps (G1 to G4), the existing switches and the code-area map. |
| 21 December 2026 | The owner confirmed that the recorded gaps come before feature work. |
| 21 December 2026 | 6.1.1 and G3 record the open critical Vite advisory that Dependabot reports. |
| 21 December 2026 | Review fixes: rules 1 and 4 state the baseline (no new gap; feature work waits while gaps are open); 2.2.3's ASVS mismatch; sign-out deletes the store files at the next start; 5.1.5 covers member-named SFU services; the harness profile path in 1.2.1 and S2; the evidence-section introduction. |

# Rust dependency and advisory review

## Current workspace audit

*Superseded on 17 November 2026: [`rust-advisories.json`](rust-advisories.json) now holds a newer run; see [OSV advisories, 17 November 2026](#osv-advisories-17-november-2026). The text below records the 19 October run.*

Checked 19 October 2026 against the single root [`Cargo.lock`](../../Cargo.lock). The OSV result of that day queried 418 exact crate/version pairs in five batches and completed without query failures. It contains two maintenance advisories:

| Crate | Advisory | Classification |
| --- | --- | --- |
| `anymap2 0.13.0` | [RUSTSEC-2026-0319](https://rustsec.org/advisories/RUSTSEC-2026-0319.html) | Unmaintained; the advisory recommends `anymap3`. |
| `derivative 2.2.0` | [RUSTSEC-2024-0388](https://rustsec.org/advisories/RUSTSEC-2024-0388.html) | Unmaintained; the advisory suggests alternatives. |

These records identify maintenance status, not an executed exploit or proof of a reachable vulnerability. The JSON preserves the exact OSV responses and package versions. `cargo-audit` was checked and was not installed, so no `cargo audit` run is claimed. The result covers the root Rust lockfile; it does not review npm packages, system libraries, packaged artifacts, or exploitability.

The root workspace check passed 39 Rust tests and 3 frontend tests, with formatting, Clippy, TypeScript, generated-contract drift, and frontend build checks also passing. Dependency policy, file-level native/build license review, other-target graphs, and the OS sandbox acceptance gates remain open. The maintenance disposition is recorded below.

## Maintenance disposition and compiled-graph review

Checked 20 October 2026 against the same root lockfile (unchanged, SHA-256
`599ee5f0…d830`), using Cargo's feature resolver. Only the Windows x64 graph
resolves offline: Linux, macOS, Windows ARM64 and wasm targets need crate sources
that were never downloaded, and none were fetched for this review. Facts that
depend on target-gated dependencies are therefore established for Windows x64
only. Feature-gated facts below were also traced in the cached manifests.

| Crate | Compiled for our features? | Path | Disposition |
| --- | --- | --- | --- |
| `derivative 2.2.0` | **No** (lockfile entry only) | `matrix-sdk` → optional `matrix-sdk-indexeddb` → `matrix_indexed_db_futures` → `wasm_evt_listener` → `derivative` | Not reachable: `matrix-sdk-indexeddb` is an optional dependency enabled only by matrix-sdk's `indexeddb` feature, which no workspace manifest selects. No action; recheck if a browser store is ever enabled. |
| `anymap2 0.13.0` | **Yes**, unconditionally | `matrix-sdk 0.19.1` (required dependency) | **Retain at the current pin; adopt the upstream fix in the next matrix-sdk release.** Do not patch or fork. |

For `anymap2`, matrix-sdk uses one type-keyed map in
`event_handler/mod.rs`. It is filled through `Client::add_event_handler_context`
and read when a handler that takes a `Ctx<T>` argument runs. Source review of
`anymap2 0.13.0`:

- Its 23 `unsafe` sites are unchecked downcasts. Each is reached only after a
  lookup by `TypeId::of::<T>()` in the safe `Map` API. The `RawMap` insert
  methods that could break that invariant are themselves `unsafe`, and matrix-sdk
  does not use them.
- Cloning goes through per-trait `clone_to_any*` methods. No trait-object
  transmute is involved.
- Its single `mem::transmute::<TypeId, u64>` is inside a `#[cfg(test)]` test
  and is not compiled for consumers.
- The production `TypeIdHasher` asserts it receives exactly one 8-byte write.
  `TypeId` is 16 bytes on rustc 1.99.1, but std still hashes it as one `u64`
  write, measured for six types. A toolchain change there would make context
  registration panic, not corrupt memory.

Upstream replaced the crate in
[matrix-org/matrix-rust-sdk#7185](https://github.com/matrix-org/matrix-rust-sdk/pull/7185)
("Switch to anymap3"), merged to `main` on 2 October 2026 and closing
[matrix-org/matrix-rust-sdk#7184](https://github.com/matrix-org/matrix-rust-sdk/issues/7184).
It changed only the manifest, lockfile and `event_handler/mod.rs`. matrix-sdk
0.19.1 (18 September 2026) is still the latest release, so no pinned release
contains the fix. Two regression tests in
[`dependency_contracts.rs`](../../tests/matrix/tests/dependency_contracts.rs)
guard the retained crate. One checks the single-`u64` `TypeId` hashing contract.
The other inserts and replaces event-handler contexts through the public SDK API
against a mock server and confirms no request is sent.

### Compiled graph, Windows x64

Cargo's feature resolver compiles **284 third-party packages** for normal and
build dependencies; 9 more are test-only (`wiremock` and its dependencies). This
is fewer than the 418 lockfile entries the OSV query covered, because the
lockfile also records optional and other-target dependencies.

- **Native code:** `aws-lc-sys`/`aws-lc-rs` (the sole TLS crypto provider) and
  `libsqlite3-sys` (bundled SQLite). `ring`, OpenSSL, `native-tls`, QUIC
  (`quinn`, `h3`) and `wasm-bindgen` are absent. A raw `cargo metadata` walk lists
  `ring` and `quinn`; that graph is not feature-pruned and overstates the build.
- **Selected features:** `matrix-sdk` uses `e2e-encryption` and `rustls-aws-lc-rs`
  with defaults off. `matrix-sdk-sqlite` uses `bundled` and `crypto-store`, plus
  its defaults: `state-store`, `event-cache-store` and `media-store`. `reqwest`
  adds `gzip`, `http2` and `stream`. `rustls` has `aws-lc-rs`, `std` and
  **`tls12`**. reqwest 0.13.5 enables `tls12` itself, so it cannot be removed
  without patching reqwest. The owner decided on **TLS 1.3 only** (20 October
  2026). It is enforced at runtime: every Matrix HTTP client is built from
  `policy_http_client_builder()`, which sets a TLS 1.3 minimum.
  [`tls_policy.rs`](../../tests/matrix/tests/tls_policy.rs) captures the real
  ClientHello (`supported_versions` is TLS 1.3 only) and shows the client
  aborts with a fatal `protocol_version` alert when a server selects TLS 1.2.
  Unrestricted-client controls show both checks would detect a regression.
  rustls still lists TLS 1.2 cipher suites in the ClientHello; that is a
  fingerprint detail, not a negotiable version.
- **Licenses (declared metadata):** all compiled packages are permissive (MIT,
  Apache-2.0, BSD, ISC, Zlib, Unicode-3.0, BSL-1.0, CC0, Unlicense combinations),
  except seven MPL-2.0 crates: `as_variant`, `eyeball`, `eyeball-im`, `readlock`,
  `readlock-tokio`, `imbl` and `imbl-sized-chunks` (the last two MPL-2.0+). None
  of their source files carries the Exhibit B "Incompatible With Secondary
  Licenses" notice; the matches are only the license template text. MPL-2.0 §3.3
  therefore permits combination into this GPL-3.0-only work. Four of them
  (`eyeball`, `eyeball-im`, `readlock`, `readlock-tokio`) ship no license file in
  their crate package, so release notices must supply the MPL text.

Later the same day the WebAssembly decoder added 21 third-party packages (`wasmi` 2.0.0 and its 7 crates in the host; `png` 0.18.1, `zune-jpeg` 0.5.15 and their dependencies in the guest; `wat`/`wast`/`wasm-encoder` for tests only), all MIT, Apache-2.0, Zlib or 0BSD. No existing version changed. The 284-package count above predates them. See the [WebAssembly decoder evidence](wasm-decoder.md).

The Tauri shell then added 202 package versions to the lockfile (Tauri 2.12.4, tauri-build 2.7.3, wry, tao, webview2-com and their dependencies) and `@tauri-apps/api` 2.12.4 to the frontend (no dependencies; `npm audit` reports 0 advisories). No existing version changed. The pinned Tauri releases were six days old when adopted; see the [Tauri shell evidence](tauri-shell.md). Their licence review is pending.

This is a metadata and source-notice review, not a legal opinion. It does not
cover file-level licenses inside `aws-lc-sys` or bundled SQLite, npm packages,
system libraries or packaged artifacts. Those, an SBOM, and the Linux/macOS
graphs remain release work.

## Matrix SDK in the core (21 October 2026)

The sign-in slice makes `persephone-core`, the application binary, depend
directly on `matrix-sdk` 0.19.1 (`e2e-encryption`, `rustls-aws-lc-rs`, default
features off, as in the Matrix test programs), `reqwest` 0.13.5 (default
features off) and `url` 2.5.8, with `wiremock` 0.6.5 for tests. All were already
in the root lockfile at these versions; only the core's dependency list
changed. `anymap2` (above) is therefore now compiled into the shipped core, not
only the test programs; the disposition and its regression tests are unchanged.
The UI process gains none of these.

## Advisory after the Tauri shell: `glib`

Checked 21 October 2026 against the root lockfile at `f6094cc` (SHA-256
`ae58ec4f…5eca`). GitHub Dependabot raised alert 1,
[GHSA-wrw7-89jp-8q8g](https://github.com/advisories/GHSA-wrw7-89jp-8q8g)
(medium), which the advisory links to
[RUSTSEC-2024-0429](https://rustsec.org/advisories/RUSTSEC-2024-0429.html):
unsound `Iterator` and `DoubleEndedIterator` implementations for
`glib::VariantStrIter`. Affected versions are `>= 0.15.0, < 0.20.0`; 0.20.0 is
the first patched release. The lockfile holds `glib 0.18.5`, added with the
Tauri shell after the OSV audit above, which therefore did not cover it. OSV
has not been re-queried for this entry.

| Crate | Compiled for our features? | Path | Disposition |
| --- | --- | --- | --- |
| `glib 0.18.5` | **Linux only**; not compiled for Windows x64 | `persephone-desktop` → `tauri 2.12.4` → `gtk`/`webkit2gtk`/`muda`/`tao` → `glib` (Tauri's GTK 0.18 stack) | **Retain at the current pin; adopt a fixed GTK binding through a Tauri release.** Recheck before any Linux build is distributed. |

Run from the repository root on Windows 11 Pro x64 (build 26200) with Cargo
1.99.1, `CARGO_HOME=.local/cache/cargo`, cached sources and no network. These
commands resolve the dependency graph only; no build of any type was run, and
no output was retained beyond the results below.

| Command | Exit | Result |
| --- | --- | --- |
| `cargo tree --locked --offline -i glib@0.18.5 --target x86_64-pc-windows-msvc -e normal` | 0 | Nothing to print: `glib` is not in the Windows x64 graph |
| `cargo tree --locked --offline -i glib@0.18.5 --target x86_64-unknown-linux-gnu -e normal --prefix none` | 0 | 18 distinct packages: `glib` and 17 that depend on it directly or transitively |
| `grep -rlE 'VariantStrIter\|str_iter\(\|array_iter_str' <source> --include=*.rs`, once for each of the 17 dependents | 1 for each (no match) | 0 matches. Sources are `.local/cache/cargo/registry/src/index.crates.io-1949cf8c6b5b557f/<name>-<version>` for registry crates and `src-tauri` for `persephone-desktop` |
| The same `grep` on `.local/cache/cargo/registry/src/index.crates.io-1949cf8c6b5b557f/glib-0.18.5` | 0 | 3 files: `variant_iter.rs` (the type, its `Iterator` and `DoubleEndedIterator` impls and tests), `variant.rs` (`Variant::array_iter_str`, which creates it, with a doc example and tests) and `lib.rs` (its re-export) |
| `grep -rqw glib src-tauri/src src-tauri/Cargo.toml` | 1 (no match) | `src-tauri` does not use `glib` directly |

The 17 dependents are `atk` 0.18.2, `cairo-rs` 0.18.5, `gdk` 0.18.2,
`gdk-pixbuf` 0.18.5, `gio` 0.18.4, `gtk` 0.18.2, `javascriptcore-rs` 1.1.2,
`muda` 0.20.0, `pango` 0.18.3, `soup3` 0.5.0, `tao` 0.37.1, `tauri` 2.12.4,
`tauri-runtime` 2.12.2, `tauri-runtime-wry` 2.12.2, `webkit2gtk` 2.0.2, `wry`
0.57.0 and `persephone-desktop` 0.0.0. None of the 17 dependents matches; in
`glib` itself only the API's definition, re-export, tests and doc example
match. This is a textual search, not proof that no caller reaches the iterator
through another API, and no Linux build or Linux test has been run. Moving to
`glib` 0.20 needs GTK bindings that Tauri 2.12.4 does not use; patching or
forking the GTK stack is out of scope.

## First Linux and macOS builds (22 October 2026)

The macOS and Linux CI jobs ([development guide](../development.md#continuous-integration)) are the first builds of this lockfile for other targets. `Cargo.lock` is unchanged (SHA-256 `946730d6…2c35`); no dependency version or feature changed.

- **`glib 0.18.5` is now compiled.** The Fedora 44 job log of run 39747084371 shows Cargo compiling `glib v0.18.5`, `gtk`, `webkit2gtk` and `persephone-desktop`, so the [GTK stack above](#advisory-after-the-tauri-shell-glib) is in the Linux graph, as the earlier `cargo tree` result predicted. These are CI build and test artifacts only and are not distributed. The disposition is unchanged: retain the pin, adopt a fixed GTK binding through a Tauri release, and recheck before any Linux build is distributed.
- **No new advisory.** On 22 October 2026, after the first push of the CI branch, GitHub Dependabot lists one open alert, the same `glib` alert 1 ([GHSA-wrw7-89jp-8q8g](https://github.com/advisories/GHSA-wrw7-89jp-8q8g)). OSV was not re-queried.
- **Native code.** `aws-lc-sys` and `libsqlite3-sys` build with each image's C compiler (GCC on Linux, Apple Clang on macOS). The Fedora 44 container, which passed, installed no CMake, NASM or Go (only the `cmake-filesystem` directory package came in as a dependency). So the `aws-lc-sys` build there needed only a C toolchain. Hosted runners preinstall more tools, so their jobs do not show this.
- **System libraries not reviewed.** Linux jobs link the distribution's WebKitGTK 4.1, GTK 3 and libsoup 3 (for example `webkit2gtk4.1-devel 2.54.1` on Fedora 44). Arch installs the current rolling release, so its versions change from run to run. Their versions, licences and advisories are not part of this review. The macOS job links only system frameworks.

## Profile passphrase (23 October 2026)

[ADR-0006](../adr/0006-require-an-unlock-secret-for-the-local-profile.md) adds two direct dependencies to `persephone-core`. The owner accepted `argon2` on 23 October 2026. The UI process gains neither.

| Crate | Features | Lockfile | Compiled for Windows x64 |
| --- | --- | --- | --- |
| `argon2 =0.6.0` (RustCrypto, published 27 August 2026, not yanked) | `default-features = false`, `alloc`, `zeroize` | New | Yes |
| `chacha20poly1305 =0.11.0` | `default-features = false`, `alloc`, `zeroize` | Already present (matrix-sdk-store-encryption, `alloc`) | Yes, as before; `zeroize` is added by feature unification |

`Cargo.lock` gains four entries: `argon2 0.6.0`, `blake2 0.11.0`, `password-hash 0.6.1` and `phc 0.6.1`. Only `argon2` and `blake2` are compiled. `password-hash` and `phc` are optional dependencies of `argon2` that the chosen features leave off: `cargo tree --locked -p persephone-core -e normal --target x86_64-pc-windows-msvc -i password-hash` prints nothing. `argon2`'s other dependencies (`base64ct 1.8.3`, `cpufeatures 0.3.1`, `digest 0.11.3`) were already in the lockfile. New `Cargo.lock` SHA-256: `16664f13…b451`. Before: `946730d6…2c35`. After merging `main` with the key-refresh change (`futures-core` added there), the lockfile is `ba36db15…a54f` (`main`: `4c606ea8…f597`), with the same four entries added.

Review notes:

- To our knowledge, `argon2` has no independent audit. It is pure Rust and has no build script or native code.
- `argon2::hash_password_into` frees its working memory without zeroing it. The core therefore passes its own zeroizing buffer to `hash_password_into_with_memory` ([`passphrase.rs`](../../crates/core/src/passphrase.rs)).
- The `parallel` feature (`rayon`) is off, so the four lanes run one after another.

### OSV query, 23 October 2026

`python tools/audit_dependencies.py --output .local/runs/unlock-secret/rust-advisories.json` (exit 0) queried 644 of 644 crate/version pairs in 7 batches and found 8 advisories. The committed [`rust-advisories.json`](rust-advisories.json) (19 October) is not replaced by this run. None is for `argon2`, `blake2`, `password-hash` or `phc`. Compared with 19 October:

| Crate | Advisory | Relation to this change |
| --- | --- | --- |
| `ctutils 0.4.3` | RUSTSEC-2026-0385, non-constant-time mask generation and `u128` comparisons (published 23 October 2026) | Already compiled through `digest 0.11.3` for `vodozemac`. `blake2` adds a second path to it. The passphrase check runs on a local file that an attacker can already test offline, so a timing difference gives no extra access there. Not reviewed further. |
| `rustls-webpki 0.103.15` | RUSTSEC-2026-0382, may accept distrusted intermediates | Not related. Affects TLS certificate checks; needs its own review. |
| `webpki-root-certs 1.0.9` | RUSTSEC-2026-0383, bundled roots trust distrusted emSign intermediates | Not related. Same issue as the row above. |
| `proc-macro-error 1.0.4`, `glib 0.18.5` | RUSTSEC-2024-0370, RUSTSEC-2024-0429 | Not related. `glib` is recorded above. `proc-macro-error` was not in the 19 October result. |

## Linux platform layer: GTK and zbus in the core (13 November 2026)

[ADR-0010](../adr/0010-linux-platform-layer.md) adds two direct, Linux-only dependencies to `persephone-core` (`[target.'cfg(target_os = "linux")'.dependencies]`). Both were already in the lockfile through Tauri; no version changed and no package was added. Before this change, GTK and glib were compiled only into the UI process on Linux; now the key-holding core links them too.

| Crate | Features | Used for |
| --- | --- | --- |
| `gtk =0.18.2` (with `glib 0.18.5` through `gtk::glib`) | `default-features = false` | Prompts and file choosers on the core's `core-gtk` thread |
| `zbus =5.19.0` | `default-features = false`, `async-io`, `blocking-api` | Secret Service vault, systemd user scope for the UI, OpenURI portal |

`Cargo.lock` changes only in `persephone-core`'s own dependency list, which gains `gtk` and `zbus` (`git diff Cargo.lock`: 2 lines added). SHA-256 before: `a3e9b1bf…f129` (`630b59b`); after: `1ad1b07e…2fb3`. The `zbus` features are those its existing lock entry already resolves (`async-io` with `async-executor`, `async-process` and `blocking`); the `tokio` integration is off.

**glib advisory, checked for the core's use.** [RUSTSEC-2024-0429](https://rustsec.org/advisories/RUSTSEC-2024-0429.html) ([GHSA-wrw7-89jp-8q8g](https://github.com/advisories/GHSA-wrw7-89jp-8q8g)) reports unsound `Iterator` and `DoubleEndedIterator` implementations for `glib::VariantStrIter` in `glib >= 0.15.0, < 0.20.0`; the lockfile holds `0.18.5`. `grep -rlE 'VariantStrIter|str_iter\(|array_iter_str' crates/core/src` exits 1 (no match): the core does not create that iterator. The only `glib` item the core imports by name is `glib::translate::ToGlibPtr`, to read an entry's text; it also uses the `glib` traits in `gtk::prelude`. The [earlier search](#advisory-after-the-tauri-shell-glib) found no use in `gtk` 0.18.2 or the other GTK bindings. As before, this is a textual search, not proof that no path reaches the iterator. The disposition is unchanged: retain the pin, adopt a fixed GTK binding through a Tauri release, and recheck before any Linux build is distributed. OSV was not re-queried for this change.

Checks run on 13 November 2026 in WSL Ubuntu 24.04 (Rust 1.99.1, GTK 3.24, debug build, `CARGO_TARGET_DIR` outside the repository): `cargo fmt --all -- --check` (exit 0), `cargo clippy --locked -p persephone-core --all-targets -- -D warnings` (exit 0) and `cargo test --locked -p persephone-core` with no display (exit 0; the library's two live tests are ignored by default). On Windows 11, `cargo check --locked -p persephone-core --all-targets` (exit 0). The two live tests were then run by hand in the same WSL: the Secret Service test against a disposable GNOME Keyring under `dbus-run-session`, with a throwaway `HOME` (passed, also when run a second time over the stored item; with the collection locked and no display for the unlock prompt, storing failed after 48 s instead of returning a secret), and the scope test against the session's systemd user manager (passed: the process was placed in its own scope, `memory.max` read back as 2147483648, the cgroup counted one process, and the scope was gone after the run). No GTK window, file chooser or OpenURI portal was exercised (WSL has no `xdg-desktop-portal`), and the application was not launched.

## OSV advisories, 17 November 2026

The triage below is of the run made on 17 November 2026 at `2026-11-17T21:37:23+00:00` (`python tools/dev.py audit`, during the video-call change of ADR-0048 and ADR-0049). The committed [`rust-advisories.json`](rust-advisories.json) is the later run after the upgrade (see [Upgrade applied](#upgrade-applied-17-november-2026)). Both replace the 19 October result in the [first section](#current-workspace-audit). The triaged run queried 757 crate/version pairs in 8 batches with no query failures and found 17 advisory entries. The 757 pairs are exactly the registry packages of the current `Cargo.lock` (SHA-256 `9e7f8b52…aae6`; compared by a script, no pair missing on either side). `cargo audit` was not run.

**None of the advisories comes from the video-call change.** Every advised crate version is in the lockfile of `main` (`cfe0194`). They are new reports against versions that were already locked. The two advisories of 19 October (`anymap2`, `derivative`) are unchanged and keep their disposition above.

Reachability was traced on 17 November 2026 with `cargo tree --locked --offline -i <crate>` for `x86_64-pc-windows-msvc`, `x86_64-unknown-linux-gnu` and `aarch64-apple-darwin`, in the `tools/dev.py` Cargo home after `cargo fetch --locked`. Source facts come from the cached crate sources. A text search is not proof that no path reaches a function.

| Crate | Advisory | Compiled into | Finding | Disposition |
| --- | --- | --- | --- | --- |
| `vodozemac 0.11.1` | [RUSTSEC-2026-0510](https://rustsec.org/advisories/RUSTSEC-2026-0510.html): `Ed25519PublicKey::from_base64` and `Ed25519SecretKey::from_base64` panic on input that decodes to 31 or 33 bytes | Core (all OS) | **Reachable from any remote user.** `from_base64` accepts the padded length (44 characters) and then decodes without padding; `copy_from_slice` panics when the result is not 32 bytes (`src/types/ed25519.rs`). `matrix-sdk-crypto 0.19.1` parses every received device key (`src/types/device_keys.rs:237`) and every cross-signing key (`src/types/cross_signing/common.rs:124`) with it. A user whose keys the core fetches can publish such a key and make the key-holding core panic, again on each key query. The release profile unwinds (no `panic = "abort"`); the effect of an unwinding panic in the SDK's key-query task was not tested. | **Upgrade to 0.11.2 (fixed).** A dry run changes only `vodozemac`. |
| `vodozemac 0.11.1` | [RUSTSEC-2026-0451](https://rustsec.org/advisories/RUSTSEC-2026-0451.html): Olm root-key ratchet leaves root and chain keys in freed memory | Core | Reached: the core runs Olm. Exposure needs a memory read of the core (another bug, a core dump, swap). The core is dumpable on Linux by decision ([ADR-0046](../adr/0046-do-not-block-same-user-attach-to-the-linux-core.md)), so a same-user attacker can read it anyway; the fix shortens how long old keys stay readable. | Same upgrade. |
| `vodozemac 0.11.1` | [RUSTSEC-2026-0445](https://rustsec.org/advisories/RUSTSEC-2026-0445.html): degraded zeroization through dependency features | Core | Same exposure model as the row above. | Same upgrade. |
| `rustls-webpki 0.103.15` | [RUSTSEC-2026-0382](https://rustsec.org/advisories/RUSTSEC-2026-0382.html): may accept paths through distrusted emSign intermediates whose private keys are known | Core (Linux), call worker (all OS) | The core connects through `reqwest` with `rustls-platform-verifier 0.7.1`, which uses the OS verifier on Windows and macOS and `rustls-webpki` on Linux. The call worker uses LiveKit with `rustls-tls-native-roots`, so `rustls-webpki` checks its homeserver and SFU connections on every OS. An attacker with such an intermediate could pass a forged certificate where the trust store still allows the path. | **Upgrade to 0.103.16 (fixed).** A dry run changes only `rustls-webpki`. |
| `webpki-root-certs 1.0.9` | [RUSTSEC-2026-0383](https://rustsec.org/advisories/RUSTSEC-2026-0383.html): bundled roots include `emSign ECC Root CA - G3` | Not compiled for any of the three targets | Lockfile entry only; no shipped program uses the bundled roots. | Optional upgrade to 1.0.10 to clear the record. A dry run changes only this crate. |
| `ctutils 0.4.3` | [RUSTSEC-2026-0385](https://rustsec.org/advisories/RUSTSEC-2026-0385.html): non-constant-time mask generation, and `u128` comparisons on 32-bit targets | Core | Reached through `digest 0.11.3` and `hmac` for `vodozemac`, and through `blake2` (see [23 October](#osv-query-23-october-2026)). No release target is 32-bit. A remote timing attack on a MAC check in a client is not practical, but the core holds keys. | **Upgrade to 0.4.4 (fixed).** A dry run changes only `ctutils`. |
| `rustix 1.1.5` | [RUSTSEC-2026-0486](https://rustsec.org/advisories/RUSTSEC-2026-0486.html): xattr functions mark unwritten bytes as initialized | Core, host, call worker (Linux); core (macOS) | Not reached by text search: in the cached sources of all locked crates, only `rustix` itself, `libc`, `linux-raw-sys` and `seccompiler` name the xattr calls (definitions and system-call names), and no crate calls the `rustix::fs` xattr functions. | Optional upgrade to 1.1.6. A dry run changes only `rustix`. |
| `libsqlite3-sys 0.38.2` | [RUSTSEC-2026-0459](https://rustsec.org/advisories/RUSTSEC-2026-0459.html) (CVE-2026-119375): bundled SQLite before 3.54.0 can return uninitialized page-cache memory for a crafted database and `-wal` pair | Core (`bundled` through `matrix-sdk-sqlite`) | The core opens only its own profile stores. The attack needs files planted in the profile folder, which needs same-user write access, which already gives full control of the profile. No fixed version fits: `rusqlite 0.40.2` requires `libsqlite3-sys ^0.38.2`, and the fix is in 0.39. | **Retain.** Adopt through a Matrix SDK release that moves to a fixed `rusqlite`. |
| `glib 0.18.5` | RUSTSEC-2024-0429 / GHSA-wrw7-89jp-8q8g | Core, host (Linux) | Recorded [above](#linux-platform-layer-gtk-and-zbus-in-the-core-13-november-2026); not re-checked. | Unchanged. |
| `chrono 0.4.45` | [RUSTSEC-2026-0543](https://rustsec.org/advisories/RUSTSEC-2026-0543.html): unmaintained | Core (`oauth2` under `matrix-sdk`), call worker (`livekit`) | Maintenance notice, no vulnerability. Not a direct dependency. | Retain; adopt replacements through the SDK and LiveKit. |
| `proc-macro-error 1.0.4` | [RUSTSEC-2024-0370](https://rustsec.org/advisories/RUSTSEC-2024-0370.html): unmaintained | Build time only (Linux GTK macros) | A procedural macro; no runtime code ships. | Retain. |
| `zbus_names 4.3.5`, `zvariant 5.15.1`, `zvariant_derive 5.15.1` | [RUSTSEC-2026-0371](https://rustsec.org/advisories/RUSTSEC-2026-0371.html), [RUSTSEC-2026-0370](https://rustsec.org/advisories/RUSTSEC-2026-0370.html), [RUSTSEC-2026-0372](https://rustsec.org/advisories/RUSTSEC-2026-0372.html): unmaintained, merged into `zbus` 6 | Core, host (Linux) | Maintenance notices for the split crates of `zbus 5.19.0`, which the core uses directly and Tauri also uses. Moving to `zbus` 6 is a major change. | Retain; move to `zbus` 6 together with Tauri. |

**Recommended lock change.** One `cargo update --precise` for each of `vodozemac 0.11.2`, `rustls-webpki 0.103.16` and `ctutils 0.4.4`; optionally `rustix 1.1.6` and `webpki-root-certs 1.0.10`. Each dry run (`cargo update --dry-run -p <crate>@<version> --precise <fixed>`, 17 November 2026) updated only the named crate. The lockfile was compared byte for byte before and after the dry runs and was unchanged. `vodozemac` comes first: it is the only remotely triggered finding. The owner approved the three fixed upgrades on 17 November 2026; the two optional ones were not made.

### Upgrade applied, 17 November 2026

Commands (Cargo 1.99.1, Cargo home `.local/cache/cargo`): `cargo update -p vodozemac@0.11.1 --precise 0.11.2`, `cargo update -p rustls-webpki@0.103.15 --precise 0.103.16`, `cargo update -p ctutils@0.4.3 --precise 0.4.4`.

* The workspace uses `resolver = "3"` with `rust-version = "1.96"`, so the re-resolution also moved four unrelated edges to older versions already in the lock (`num_enum_derive` to `proc-macro-crate 1.3.1`, `prost-build` and `prost-derive` to `itertools 0.13.0`, `tempfile` to `getrandom 0.3.4`). These four lines were restored by hand. `cargo metadata --locked --offline` then accepted the lock, and `cargo fetch --locked` and `cargo metadata` left it byte for byte unchanged.
* The resulting diff: the three versions and checksums, and `zeroize` added to the dependency lists of `aes`, `block-buffer`, `cipher`, `digest` and `hybrid-array`. These are the zeroization features that RUSTSEC-2026-0445 says 0.11.1 had lost. No package was added or removed. Lock SHA-256 after: `20f07510…e963`.
* The fixed `Ed25519PublicKey::from_base64` and `Ed25519SecretKey::from_base64` in `vodozemac 0.11.2` check the decoded length before `copy_from_slice` and return `InvalidKeyLength` (read in the cached source).
* `python tools/dev.py audit` (exit 0; `generated_at_utc` `2026-11-17T23:51:24+00:00`) queried 757 of 757 pairs in 8 batches without failures and found 12 advisory entries: the 17 above without the three `vodozemac` entries, `rustls-webpki` and `ctutils`. The 12 keep the dispositions in the table.

## matrix-sdk 0.20.1, 22 December 2026

`matrix-sdk` and its six sibling crates go from 0.20.0 to 0.20.1 (17 December 2026), a security release. 0.21.0 was not taken: 0.20.1 is the smallest fixed version.

| Advisory | Fault in 0.20.0 | Where Persephone meets it |
| --- | --- | --- |
| [RUSTSEC-2026-0699](https://rustsec.org/advisories/RUSTSEC-2026-0699.html) | A cross-signing key object with an extra key is accepted. | Emoji verification (`crates/core/src/verification.rs`) |
| [RUSTSEC-2026-0700](https://rustsec.org/advisories/RUSTSEC-2026-0700.html) | A started emoji comparison can be replaced. | The same |
| [RUSTSEC-2026-0701](https://rustsec.org/advisories/RUSTSEC-2026-0701.html) | A server key is trusted in QR verification of own devices. | Not compiled: the SDK's `qrcode` feature is off, and `matrix-sdk-qrcode` is not in the lockfile. |
| [RUSTSEC-2026-0702](https://rustsec.org/advisories/RUSTSEC-2026-0702.html) | The recovery key can mark a server's identity as verified. | `recover` in `crates/core/src/security.rs`. The status page reads the SDK's `is_verified`, so a recovery that imports no private keys now shows "unverified". |
| [RUSTSEC-2026-0703](https://rustsec.org/advisories/RUSTSEC-2026-0703.html) (rated critical by the SDK's authors) | A verification invite can share an encrypted room's history. | `request_contact` in `crates/core/src/verification.rs`. An invitation that the user makes still shares history. |
| [RUSTSEC-2026-0704](https://rustsec.org/advisories/RUSTSEC-2026-0704.html) | A new encrypted room can count as unencrypted. | `create_room` and `start` in `crates/core/src/conversations.rs` |

* **Source review.** The difference between the published 0.20.0 and 0.20.1 crates was read. Outside tests, the code changes only fix these faults. The SDK also refuses to start or continue a verification when this device's private keys do not match the account's public identity; the core then starts no comparison.
* **Lock change.** `cargo update` also moved unrelated edges (`windows-sys`, `syn`, `getrandom`). They were not kept: only the version and checksum of the seven SDK crates change, and `cargo metadata --locked` accepts the result. Lock SHA-256 before: `26717033…0856`; after: `62ed2c27…6f37`.
* **New test.** `crates/core/tests/conversations.rs` `given_a_server_that_hides_the_encryption_event_then_a_new_room_is_still_encrypted` covers RUSTSEC-2026-0704. It fails with 0.20.0 (`encryption_state()` is not `Encrypted`) and passes with 0.20.1. The other faults have no test here; the SDK's authors test them.
* **Audit.** `python tools/dev.py audit` queried 806 of 806 pairs and found 8 advisory entries, none of these six.
* **Not run.** No live homeserver, and no run against a hostile one.

## Dependency update, 23 December 2026

All Rust and npm dependencies were checked. Each update is the newest compatible release that was published by 9 December 2026, 14 days earlier, as for `tract-onnx` in [ADR-0068](../adr/0068-add-background-blur-backgrounds-colour-filters-and-a-mirrored-preview-to-call-video.md). The two newer versions, `matrix-sdk` 0.20.1 (a security release) and Vite 8.4.4, were already pinned. The rest of `Cargo.lock` was refreshed under the same limit.

| Direct dependency | From | To |
| --- | --- | --- |
| `tauri`, `@tauri-apps/api` | 2.12.4 | 2.13.0 |
| `tauri-build` | 2.7.3 | 2.8.0 |
| `tauri-plugin-notification` | 2.7.0 | 2.8.1 |
| `gtk` | 0.18.2 | 0.19.0 |
| `tract-onnx` | 0.23.10 | 0.23.11 |
| `sha2` | 0.11.1 | 0.11.3 |
| `anyhow` | 1.0.104 | 1.0.105 |
| `getrandom` | 0.4.3 | 0.4.4 |
| `log` | 0.4.34 | 0.4.35 |
| `wat` (tests) | 1.261.0 | 1.264.0 |
| `svelte` | 5.57.2 | 5.60.2 |
| `@sveltejs/vite-plugin-svelte` | 7.3.1 | 7.3.3 |
| `svelte-check` | 4.7.7 | 4.7.9 |

* **Advisories.** `python tools/dev.py audit` queried 810 of 810 pairs and found 5 advisory entries; there were 8. Tauri 2.13.0 uses GTK bindings 0.19, so `glib` goes from 0.18.5 to 0.22.11 (GHSA-wrw7-89jp-8q8g, RUSTSEC-2024-0429) and `proc-macro-error` (RUSTSEC-2024-0370) is gone. The other five are maintenance notices with unchanged dispositions. `npm audit` finds nothing.
* **Tauri review.** Between the published 2.12.4 and 2.13.0 crates, `src/ipc/protocol.rs` and `src/ipc/authority.rs` are identical, so the findings of the [IPC review](tauri-ipc.md) still apply. The page now loads from `tauri://localhost/` with a final slash on Linux and macOS; the navigation check compares the scheme and host, so it still accepts only the app. The notification plugin changes only Android options.
* **Tauri CLI stays at 2.12.3.** From 2.13.0 the bundler downloads a prebuilt GStreamer plugin and puts it in every `.deb` and `.rpm`, also when the `asset://` protocol is off (`copy_gst_plugin` in `tauri-bundler`). Persephone does not use it. The bundle-type marker that the CLI looks for in the program is the same in both versions. No bundle was built with this pair here; the release workflow does that on `main`.
* **Compiled graph.** `cargo tree` for Linux x64, Windows x64 and macOS arm64 was compared for each program. The features of `rustls`, `reqwest`, `matrix-sdk`, `aws-lc-rs`, `wasmi` and `tauri` are the same. The only new crate that every network program compiles is `utf_types`, under `utf8_iter`, by the same author.
* **Not taken.** `matrix-sdk` 0.21.0 (six days old, breaking), and `rusqlite`, which must match the SDK's. `livekit` 0.13 or later: the three vendored crates need their patches again. `windows` and `windows-sys` 0.101 (breaking; needs a Windows build). `zbus` 6 (breaking; the notification plugin still needs 5). TypeScript 7 (`svelte-check` needs 7.1, which is too new). CI actions, the Rust and Node.js versions and the release tools were not changed.
* **Checks.** On Fedora 45 x64 with Rust 1.100.1 and Node.js 24.22.3, every command of `python tools/dev.py check` was run, some at the same time, and each exited 0: 1553 workspace tests, 424 call worker tests and 1136 core tests with the development feature (these repeat the core's own), Clippy, format, contracts, frontend and Python tests. No source code changed. Lock SHA-256 before: `62ed2c27…6f37`; after: `2d00c9a8…bb88`.
* **Not run.** Windows and macOS builds, Rust 1.99.1 (the version CI pins), the ignored live Linux tests (Secret Service and UI scope), a release bundle and its mitigation check, live homeservers and calls. The app was not started, so the GTK 0.19 windows have not been seen.

## Historical per-package inventory

Before the repository restructure, five separate Rust lockfiles were audited: matrix (412 registry entries), storage (260), resources (0), Windows sandbox (2), and contracts (20), for 418 distinct crate/version pairs after deduplication. Those counts and package-specific notes describe that earlier workspace shape. They are not the scope of the current single-lockfile result above, and the current JSON must not be interpreted as five separate lockfile reports.

In that earlier layout, the Matrix SDK package selected version 0.19.1 with default features disabled and explicit end-to-end encryption and AWS-LC rustls features. The separate storage package used Matrix SDK 0.19.1 crates and enabled SQLite state, event-cache, media, crypto-store, and bundled features. These were feasibility configurations; they do not set approved application feature policy. The current workspace manifests are the source of truth for present package configuration.

The earlier package metadata noted that all five Rust packages were unpublished and declared `GPL-3.0-only`. It also recorded exact storage and DTO-generator dependency pins in the [storage evidence](storage.md) and [contracts evidence](contracts.md). Those lockfile and test details remain historical run facts, not a current per-package dependency audit.

The previous graph review found `anymap2` under the Matrix SDK package and did not find `derivative` in the selected target feature graph, despite its earlier lockfile entry. Recheck reachability against the current workspace before making a maintenance decision. The current lockfile-level OSV matches alone do not establish reachability.

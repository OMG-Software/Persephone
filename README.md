<img src="src-tauri/icons/128x128.png" alt="" width="96" height="96" align="right">

# Persephone

Persephone is a Matrix desktop client for Windows, Linux and macOS, written in
Rust. It is tested against Merovingian first and works with other standard
homeservers. The first release will have one account, rooms, message history,
text and image messages, and end-to-end encrypted chats. It is made for
everyone, but engineered to withstand a targeted attack, not only everyday
threats.

Project page: <https://omg-software.github.io/Persephone/> (source in
[`site/`](site)).

> [!WARNING]
> Persephone is in early development. No milestone has passed its acceptance
> gates, and its production security gates are open. Do not use it for real or
> high-risk conversations yet.

## Screenshots

A Windows development build signed in to a disposable local Merovingian
server. The accounts, rooms and messages are synthetic.

An encrypted room with text and an image message. The room list shows each
room's encryption and unread count, and the members are on the right.

![The Persephone window. The room list is on the left, the encrypted Project
planning room is open in the middle with a conversation between Alice and Bob
and an image of a beta schedule, and the two members are on the right](site/screenshots/room-history.png)

Hostile room names and messages show as text. The markup and the
`javascript:` link below do not run. A web link (`http` or `https`) becomes a
link, and Persephone asks in its own window before it opens one. The
right-to-left override still reverses its own line, but bidirectional
isolation keeps it out of the text around it.

![A room whose name is an HTML image tag, with messages that contain a script
tag, a javascript: link, a right-to-left override and control characters, each
shown as plain text](site/screenshots/hostile-content.png)

Settings, Security & encryption, after setting up encryption: cross-signing
is ready, this device is verified and recovery is set up.

![The Security and encryption settings page with three status cards: cross-signing
ready, this device verified, and recovery set up](site/screenshots/security-settings.png)

The sign-in page. Persephone asks for the username and password in a separate
Windows window, so the page never sees the password.

![The sign-in page with the matrix.org server selected, a Continue button, a
single sign-on button and a link to create an account](site/screenshots/sign-in.png)

## Status

The [milestone status](docs/architecture/development-plan.md#milestone-status)
lists each deliverable. The [feasibility workbench](docs/planning/feasibility.md)
lists recorded results and open gates.

| OS | State |
| --- | --- |
| Windows | Runs. Live-tested against disposable Merovingian and Synapse servers, and with Element Web. |
| macOS | Builds and passes CI. It has its Keychain vault, prompts and UI host, but it has never run with a display. Its file panels, link opening and idle lock are new and have not yet been through macOS CI. |
| Linux | Builds and passes CI. It has its Secret Service vault, GTK prompts and file choosers, and a UI host with a systemd memory cap, but the app has never been launched with a display. |

On Windows, the app can do these things today:

- Keep an encrypted local profile. The profile opens with no prompt by default, bound to
  your computer account. You can turn on a passphrase in Settings, Security
  ([ADR-0006](docs/adr/0006-require-an-unlock-secret-for-the-local-profile.md),
  [ADR-0050](docs/adr/0050-make-the-profile-passphrase-optional-and-off-by-default.md)).
- Sign in with a password through the core's own native prompt, and sign out.
  Sign-out revokes the session and deletes the local profile. Source also
  includes `.well-known` discovery and browser-based OIDC sign-in. No live
  OAuth-provider run is recorded; see proposed
  [ADR-0027](docs/adr/0027-discover-the-homeserver-through-well-known-in-the-core.md)
  and [ADR-0030](docs/adr/0030-sign-in-with-oidc-through-the-browser-and-a-loopback-redirect.md).
- Show the room list and message history. Sliding Sync is preferred, with
  classic sync as the fallback.
- Send and receive encrypted text. Room keys go only to cross-signed devices,
  and you verify your own devices and your contacts by comparing emoji.
  Sending pauses when a contact's identity changes. Sending to an unencrypted
  room needs your consent.
- Start an encrypted direct conversation by Matrix ID, and accept or decline
  direct-message invitations
  ([ADR-0014](docs/adr/0014-start-encrypted-direct-conversations-by-matrix-id.md)).
  This is new and has automated tests only; no live run is recorded yet.
- Send and receive images. Received images load only when you ask. Sent images
  have their metadata removed.
- Make end-to-end encrypted voice and video calls through MatrixRTC, in a
  contained call worker that never gets the Matrix token or keys
  ([ADR-0043](docs/adr/0043-make-audio-calls-through-matrixrtc-in-a-contained-call-worker.md)
  and later; ADR-0056, call tokens from the homeserver, is accepted, and the
  others are still proposed). Calls are outside the first release's
  scope. One live audio call with Element Call is
  [recorded](docs/evidence/live-calls.md); the camera picture in the
  contained worker is [checked](docs/evidence/camera-windows.md). Settings
  can test the microphone, speaker and camera.
- Show connection health and keep an opt-in diagnostic log, both in
  Settings, Diagnostics. The log is off at each start; see the
  [privacy notice](PRIVACY.md#diagnostic-log).

The current source also adds per-room drafts, local room organisation, bounded
cache search with filters, ignore and report controls, date navigation, shared
pins and attachment browsing. These tools keep
Matrix authority in the core. Search terms stay local; date navigation and
attachment browsing request room history. Shared pins expose event references
as room state. See [Room tools](docs/room-tools.md). Automated checks are
recorded in [the verification record](docs/evidence/room-navigation-media-health.md).
Native UI and live-server acceptance remain open. This does not establish
security readiness.

Not done yet: Linux and macOS runs, keyboard and screen-reader checks, signed
releases, and an independent security review.

## Downloads

The [`latest` pre-release](https://github.com/OMG-Software/Persephone/releases/tag/latest)
is the newest build of `main`. It is unsigned, and it is replaced after each
merge. A build publishes only if its commit is still the tip of `main` when
the build ends. After quick merges, `latest` can therefore be behind `main`
until the newest build ends. To see which build you have, read the revision
in the app's version line. No signed release is available yet. See
[Releases](docs/release.md).

On Linux, install your distribution's package: the `.deb` on Debian and
Ubuntu, the `.rpm` on Fedora and openSUSE, or the `.pkg.tar.zst` on Arch
Linux (`sudo pacman -U <file>`). Use the AppImage only when none of these
fits.

## Architecture

Persephone runs as separate processes, so that the code that draws hostile
content holds no secrets
([ADR-0004](docs/adr/0004-separate-the-key-holding-core-from-the-web-view-process.md)).

```mermaid
flowchart LR
    S["Homeserver"] <-->|"TLS"| C["Core: persephone<br/>sessions, Matrix SDK, keys, stores"]
    C -->|"Bounded text and pixels"| U["UI: persephone-ui<br/>Tauri web view, no keys"]
    U -->|"Narrow, validated requests"| C
    C -->|"Encoded image"| W["Media worker<br/>WebAssembly decoder"]
    W -->|"Bounded pixels"| C
```

- **Core** ([`crates/core`](crates/core)). The entry process. It owns the
  sessions, the Matrix SDK and its cryptography, the encrypted stores, the keys
  and the media broker.
- **UI** ([`src-tauri/`](src-tauri), [`frontend/`](frontend)). A keyless Tauri
  host with a bundled Svelte interface. It relays each allowed command to the
  core as one bounded frame.
- **Media worker**. A contained process that decodes images in a WebAssembly
  guest. The guest has no network or file access. On Windows, the worker
  process itself is not network-denied yet
  ([ADR-0003](docs/adr/0003-run-untrusted-media-decoding-in-a-webassembly-sandbox.md)).

## Why a web view

A common belief is that a native UI toolkit is safer than a web view. For
Persephone, the web view is the more secure design. The page that draws
hostile content runs in the engine's renderer sandbox, under a UI process that
holds no keys. Only bundled code runs. Received text stays inert, and received
images never reach the web engine's decoders. The UI can ask only for narrow
operations that the core validates.

This is a design argument, not a tested ranking. Persephone's own controls
are verified on Windows only, and it has not tested the renderer sandbox. The
[security design note](docs/architecture/security-design.md#why-a-web-view)
gives the full reasons, the evidence for each control and the limits.

## Development

Run these commands from the repository root. They use the committed
`Cargo.lock` and `frontend/package-lock.json`.

| Command | Purpose |
| --- | --- |
| `python tools/dev.py bootstrap` | Install the locked frontend dependencies (run once) |
| `python tools/dev.py check` | Rust, frontend, contract drift and Python harness checks |
| `python tools/dev.py audit` | OSV dependency audit (needs network access) |
| `python tools/dev.py sandbox --offline` | Windows native containment gate |

The sandbox gate currently exits 1 on Windows, because the AppContainer worker
is not network-denied. Image decoding is therefore done in the WebAssembly
guest (ADR-0003). On other OSes the command exits 2 as unsupported. After a
build, run the app with `.local/build/rust/debug/persephone.exe`. Add `--demo`
to see synthetic rooms without a profile. See [Development](docs/development.md)
for prerequisites, output paths and the component layout.

## Documentation

- [Documentation index](docs/README.md): plans, decisions, evidence and research
- [Architecture decision records](docs/adr/index.md)
- [Security policy](SECURITY.md) and [privacy notice](PRIVACY.md)
- [Security baseline](docs/security/baseline.md): the minimum that every change keeps, and the open gaps
- [Contributing](CONTRIBUTING.md): how to make a change, raise a pull request and review one

## License

The GNU General Public License v3.0 applies. See [LICENSE](LICENSE).

Persephone is an [OMG Software](https://github.com/OMG-Software) project. The
app icon comes from the OMG Software project icon set.

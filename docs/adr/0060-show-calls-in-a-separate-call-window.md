# Show calls in a separate call window

* Status: proposed
* Deciders: project owner
* Date: 2026-11-24

Technical Story: on 23 November 2026 the owner asked for a call window that
opens when a call starts. It shows a grid of every participant, with a
placeholder camera icon for anyone without video, and a participant list down
the right side that can be collapsed, with a level meter and a mute mark under
each name. The owner chose a separate operating system window. The owner also
asked for "Minimise to tray" at the bottom of the main menu, above "Exit".

## Context and Problem Statement

The call bar and the video tiles of ADR-0048 sit at the top of the main
window, above the room. A call with several cameras leaves little room for the
timeline, and a person without video has no tile. A second window is a second
web view. How does Persephone add it without giving that view more authority
than a call needs?

## Decision Drivers

* Keep the web view keyless (ADR-0004), with explicit commands per window.
* Keep the main window's navigation, new-window and capture rules for the
  new window.
* Keep the call bar in the main window, so the call can be controlled when
  the call window is closed.

## Considered Options

* A separate window with its own page and its own capability
* A panel inside the main window
* A second instance of the main page in a new window

## Decision Outcome

Chosen option: "A separate window with its own page and its own capability",
because it gives the owner the window they chose and the smallest set of
commands.

### Window

* The host creates the window `call` with the bundled `call.html` only. It
  uses the main window's navigation rule and refuses new windows.
* The capability `call` lets that window call `watch_session`,
  `call_status`, `call_video_frame`, `call_leave`, `call_mute`,
  `call_deafen`, `call_volume`, `call_camera`, `call_screen`,
  `close_call_window` and `call_window_ready`, and nothing else. It cannot read rooms, members,
  messages, account settings or files, start a call or start a device test.
* The main window opens it with `open_call_window` when a call starts to
  join, once for each call. The call bar has a "Call window" button that
  opens it again. It closes itself four seconds after the call ends. When the
  main window goes, the host closes it.
* On 25 November 2026 the owner asked to show the call's controls, video,
  volume, level meter and participants in the call window only. While the
  call window opens, the main window's call bar shows only the phone icon,
  the room, the phase, the "Call window" button, a "Leave" button and,
  after a declined ring (ADR-0052), the "Declined" note, which the call
  window does not show. It
  also shows the camera, screen share and device change notes, so a camera
  that did not start, a running or refused screen share and a failed
  microphone or speaker are seen while the call window is closed. The
  volume, the level meter and the participants show with the controls only. When the call window cannot open for
  the call, the call bar shows all of its controls and the main window shows
  the video tiles under it, so the call can still be muted or left. A later
  open that works makes the bar short again. An ended call still shows its
  reason and "Dismiss". This replaces the driver above for an open call
  window: the bar keeps the controls only when the call window cannot open,
  and its "Call window" button reopens a closed call window.
* Also on 25 November 2026 the owner asked for both the "Leave" button in
  the short bar and a ready signal. A shown window does not prove that its
  page works, so after its first `call_status` read the call page calls
  `call_window_ready`. The host accepts it from the `call` window only, and
  forgets it when a new call window is made or the call page loads again.
  `open_call_window` returns only when the page is ready. When the page
  does not say so within 10 seconds, the open fails with `unavailable`, and
  the main window shows the call's controls. At most four opens wait at
  once; another one fails at once. While an open waits, the "Call window"
  button reads "Opening the call window…" and takes no clicks. "Leave" in
  the short bar covers the wait, and a call page that stops working later.
* The host keeps each window's session, sound level and level channels under
  the window's label. Room subscriptions belong to the main window only. A
  call window that closes or reloads drops only its own channels.
* Capture protection (ADR-0045) applies to the call window as to the main
  window, through one applier for each window.

### Content

* The grid has a cell for you, one for each other device in the call and one
  for a shared screen. A cell shows its camera picture, or a placeholder
  camera icon. A speaking device has an outline.
* The participant list shows you and each device, each with a level meter
  (ADR-0059) and a "Microphone off" mark. A button hides and shows it.
* The window shows user IDs, not display names, because it has no access to
  the room's members. It uses the default theme, because it cannot read the
  account settings.

### Tray

* "Minimise to tray" (`minimise_to_tray`, main window only) hides both
  windows and shows a tray icon with the app's own icon and name. Its menu
  item "Show Persephone" brings the windows back and removes the icon. On
  Windows and macOS a left click does the same. Linux sends no icon clicks
  (Tauri 2.12.4), so there the menu is the way back. A call keeps running.
* Where no tray icon can be made, the command fails with `unavailable` and
  the windows stay shown. On Linux a built icon does not prove that a tray
  host shows it, so there the windows minimise instead of hiding and keep
  their taskbar entry. The app is never left with no window and no way back.
* The host registers the tray menu handler once, when the app starts, so a
  minimise and restore cycle does not add handlers.
* This needs Tauri's `tray-icon` feature. Its crate was already in the
  lockfile at the same version.

### Amendment of 27 November 2026 (proposed, needs owner approval)

* The owner asked for a microphone gain control in the call window, right
  below the volume control. The capability `call` also lets the call window
  call `call_microphone`. The command, its validation and its core handler
  are the ones of ADR-0062; the call window sends the call's own automatic
  level flag with the new gain, and takes both from `CallStatus`
  (`autoLevel`, `micGain`), which the core now fills from the running
  call's microphone settings.
* The owner also asked for a full screen view of someone's screen share.
  The call window uses the web view's DOM Fullscreen API on the tile of a
  screen share. On macOS and Linux the web view turns its window full
  screen by itself (wry sets element full screen on macOS; WebKitGTK does
  it by default), and Escape leaves it. On Windows wry 0.57 leaves the
  web view's full-screen event unhandled, so the element would fill only the
  window. The capability `call` therefore also lets the call window call
  `set_call_fullscreen { on }`. It is host-only and never relayed to the
  core. It addresses the call window by its fixed label, and turns that
  window full screen on Windows only; elsewhere it does nothing, as a second
  request would fight the web view. The page sends it on each
  `fullscreenchange` event with whether an element is in full screen, so
  Escape, the exit button and the end of the share send `false`. The main
  window does not have the permission. The page only scales the picture it
  already has; it never asks for a larger one.

### Amendment of 3 December 2026 (proposed, needs owner approval)

* On 3 December 2026 the owner reported that the received-image viewer
  (PR #122) filled only the window, and on Linux not even that, and asked
  for full screen. The viewer never asked for full screen on any platform:
  it was a modal `<dialog>` sized to the window. In WebKitGTK 2.52 under a
  headless Weston on Linux Mint 22.3, the viewer filled the 1000×700 web
  view of a 1280×800 output, and nothing requested full screen. The report
  that it did not fill the window on Linux was not reproduced there.
* The viewer now opens in full screen with the DOM Fullscreen API, as the
  screen share does. The full-screen element is a frame inside the dialog,
  because the Fullscreen API refuses a dialog element. Escape and the bar's
  button leave full screen and keep the viewer open in the window; closing
  the viewer leaves full screen. Where full screen is refused, the viewer
  fills the window as before.
* For Windows, the capability `main` also lets the main window call
  `set_main_fullscreen { on }`, with the same rules as `set_call_fullscreen`:
  host-only, never relayed to the core, the main window addressed by its
  fixed label, Windows only, and refused for the call window. The main page
  sends it on each `fullscreenchange` event. A compromised main page can
  turn its own window full screen on Windows without a click; it can already
  draw anything inside the window, and the call window already has the same
  command.

### Amendment of 6 December 2026 (proposed, needs owner approval)

* On 6 December 2026 the owner asked to show the call in the main window, in
  place of the chat, with a button that pops it out into its own window.
  Selecting another room shows that room, and the call does not end and is
  not muted. Selecting the call's room again shows the call again. This
  changes the chosen option: the call is a panel inside the main window by
  default, and the separate window of this record is its pop-out.
* One component, `CallView.svelte`, is the call view of both pages. The main
  window shows it in place of the call room's timeline, composer and member
  list while a call joins or runs, the call's room is open and the call
  window is closed. The call window's page is a shell around the same view.
  Each page reads the call and its levels itself, and puts each command
  reply in its own order. In the main window the view also shows the room's
  name and the display names of the call room's members, which the call
  window cannot read.
* The page keeps the view's volume and gain sends for its life, so each
  stays one send at a time, newest last, when the view goes and comes back.
  The call's room shows the view also when the bounded room list leaves the
  room out. A draft of the call's room that cannot be saved shows its error,
  "Retry draft" and "Discard draft" above the view, because another room
  opens only once the draft is saved.
* A new call no longer opens the call window. Answering a ring opens the
  call's room, so the answered call shows, as a call started from the room
  header does.
* "Pop out" in the head of the main window's view opens the call window with
  `open_call_window`, with the rules above: the open returns when the call
  page is ready, and fails after 10 seconds. After an open that worked, the
  call window holds the call, also a next call, and the call's room shows its
  chat. When the open fails, the call stays in the main window, the view says
  so, and the main window closes the call window that did not become ready.
* The call window's head has "Return to the main window", which calls
  `close_call_window` (already in its capability). Every close of the call
  window puts the call back in the main window: that button, the window's
  own close, and its close four seconds after the call ends. When the call
  window is destroyed, the host drops its channels and sends `"callWindow"`
  on the main window's session channel only. The message names no call and
  carries no content. The main window then drops the replies of every open
  that started before, and shows the call again.
* The call bar shows only where the view does not. An ended call shows its
  reason and "Dismiss", as before. A call that joins or runs shows the room,
  the phase, "Show call" when another room is open (it opens the call's
  room) or "Call window" when the call window holds the call (it brings that
  window to the front), "Leave", and the "Declined", camera, screen share and
  device change notes. The view shows the "Declined" note too. The bar's full
  controls and the main window's video tiles are removed: they were the
  fallback for a call window that could not open, and the view in the main
  window is now that fallback.
* The capability `main` also gets `call_stats` and `call_stats_read`
  (ADR-0066), so the main window's view has the technical details. The host
  keeps each window's statistics channel and page count under the window's
  label, as before, and the core reads while any window has a channel. The
  main window already reads the call's status, levels and participants, so
  the readings give it no new kind of data. The capability `call` does not
  change.
* The technical details panel lies over the view, not over the whole page,
  so in the main window it does not cover the room list.
* Positive: the call and the rooms are in one window, and the call can still
  have a window of its own. The main window's view shows names.
* Negative: while the view shows, the call room's chat, room header and
  member list do not show; pop out the call to read the room. The view is
  part of the room view, so the settings pages hide it, and the call goes on.
  The main page does not know about a call window that was open before the
  page loaded again; it then shows the call too, until that window closes.

### Positive Consequences

* Calls with video no longer take space from the timeline.
* The call window has fewer commands than the main window.

### Negative Consequences

* A second web view uses more memory during a call.
* Names and the chosen theme are not shown in the call window.
* The page code for the grid repeats some of `CallVideo.svelte`.
* A call page that stops working after it said it is ready leaves the main
  window with "Leave" only, not mute. The "Call window" button only shows the
  same window, which still counts as ready, so it does not bring the full bar
  back. That needs the call window closed and opened again, or its page
  loaded again.

# Flash the taskbar, ring for calls, play call tones, and notify of all one-to-one messages

* Status: proposed
* Deciders: project owner
* Date: 2026-11-30

Technical Story: on 30 November 2026 the owner asked for a join and a leave
tone in calls, a ringtone and a taskbar flash for incoming calls, a taskbar
flash as a notification option, and a notification level of "all messages in
one-to-one chats". The owner chose that the tones and the ringtone play in the
app windows, on the system's default output.

## Context and Problem Statement

Persephone notifies through the account's push rules and content-free desktop
notifications (ADR-0022). The levels are all messages, mentions and keywords,
and nothing. A mix of default rules that another client set reads as
`custom`, and Element's usual default (every message in one-to-one rooms,
mentions in groups) is such a mix.

An incoming call shows a prompt in the main window and an "Incoming call"
desktop notification (ADR-0052). It makes no sound: ADR-0052 has no bundled
ringtone. A user who does not look at the screen, or who turned desktop
notifications off, misses the call. A call has no sound when another device
joins or leaves it.

The call worker holds the call's audio devices (ADR-0043). The page plays and
captures no call audio. The worker runs only during a call or a device test,
and on Linux it cannot open a new connection to the sound server after its
containment's second stage (ADR-0049).

Facts on 30 November 2026, from the locked sources:

* wry 0.57.0 turns autoplay on by default (`autoplay: true`): on Windows it
  adds `--autoplay-policy=no-user-gesture-required` to WebView2, on Linux it
  sets WebKitGTK's autoplay policy to allow, and on macOS it needs no user
  action for media. tauri-runtime-wry 2.12.2 does not change it. So a page
  can start Web Audio without a click.
* The page's content security policy has `media-src 'none'`. A Web Audio
  oscillator loads no media, so the policy does not apply to it.
* tao 0.37.1 `request_user_attention`: on Windows, `Critical` flashes the
  window and its taskbar button until the window comes to the front
  (`FLASHW_ALL | FLASHW_TIMERNOFG`), and `Informational` flashes the taskbar
  button four times (`FLASHW_TRAY`). On macOS they are the application's
  critical and informational requests (the Dock icon bounces until the app
  is active, or once). On Linux both set the GTK urgency hint.
* The standard push rules `.m.rule.room_one_to_one` and
  `.m.rule.encrypted_room_one_to_one` match rooms with exactly two members.
  The SDK sets them through `set_default_room_notification_mode` with
  `IsOneToOne::Yes`.

## Decision Drivers

* No message text, room name or person name leaves the core for a flash or a
  sound.
* The page gets no new capability, permission or file, and no new
  dependency.
* The call worker gets no new authority and no new connection.
* A ring and a join cannot start a sound that does not stop.
* The level stays the account's push rules, so other clients agree.

## Considered Options

* Sounds: Web Audio tones made in the main window; tones played by the call
  worker on the call's speaker; sound files.
* Flash: Tauri's `request_user_attention` in the UI process; nothing (the
  desktop notification only).
* One-to-one level: the four default rules, one-to-one rules on and group
  rules on mentions; a level kept in Persephone only.

## Decision Outcome

Chosen options: "Web Audio tones made in the main window" (owner choice),
"Tauri's `request_user_attention` in the UI process" and "the four default
rules".

### Notification level

* `NotificationLevel` gains `one_to_one`: every message in the two
  one-to-one default rules, mentions and keywords only in the two group
  default rules. The core reads it from the four rules, as for the other
  levels, and sets it the same way. Rooms with their own rule keep it.
* Element's usual default now reads as `one_to_one` instead of `custom`.
* The settings page offers "All messages in one-to-one chats, and mentions
  and keywords elsewhere", and says that a one-to-one chat is a room with two
  members.

### Taskbar flash

* `AccountSettings.flash_taskbar`, on by default. Kept in the encrypted
  profile like the other settings. A record from before it reads as on.
* The core's notification handler runs while desktop notifications or the
  flash are on. `Event::Notification` gains `toast` (show a desktop
  notification) and `flash`. A notification from an older core has neither
  and reads as a desktop notification with no flash.
* The names go only with a desktop notification whose names are on. With
  the flash alone, the core sends empty names, and the UI process empties
  them again if any arrive.
* The UI process asks for attention to the main window while it does not
  have the focus: `Critical` for an incoming call, `Informational` for a
  message. A focused window gets neither a desktop notification nor a flash.
* A ring sends the same event with `call` set. The flash for a call
  therefore follows the push rules and the ring checks of ADR-0052, and the
  setting.
* The core and the UI process keep one waiting message notification and one
  waiting call notification, each replaced by a newer one of its kind. A
  message never replaces a waiting call. When both wait, the message goes
  first and the call last, so the call's `Critical` request is the last one
  that the UI process makes.

### Ringtone and call tones

* `AccountSettings.ring_sound` and `call_tones`, on by default.
* `frontend/src/callSounds.ts` makes each sound from sine notes with Web
  Audio: no sound file, no media element, no network. Each note fades in
  over 10 ms and out exponentially, so it does not click.
  * Ringtone: two rising three-note chimes (C5, E5, G5) at 30 percent, one
    ring every 3 seconds while the main window shows a ring.
  * Join: two rising notes (D5, A5) at 20 percent. Leave: the same notes,
    falling.
* The main window plays them. It has the rings, the call status and the
  settings already, so the call window needs no new command or permission.
* A tone plays when the set of other devices (user ID and device ID) changes
  between two statuses of one active call in one room. The members there at
  the join, and those gone when the call ends, make no tone. A join wins
  over a leave in the same change. At most one tone plays in each second, so
  a burst of changes plays once.
* No sound starts while the call is deafened (ADR-0055). The ringtone stops
  at once when the core ends the ring (an answer, a decline, its expiry, or a
  lock) and when the call is deafened: the notes of the ring that plays are
  stopped too, also those not yet started. A join or leave tone that already
  plays is not stopped; it ends within 0.3 seconds.
* A repeat schedules no ring while the last ring has not ended on the audio
  clock. A suspended audio context does not advance that clock, so it never
  collects rings that would all play at once when it resumes, and a stop
  reaches every ring note that can still sound.
* The ringtone starts only after the account's saved settings have been read
  (or failed to load, which keeps the defaults), so an account that turned it
  off never hears it while they load.
* The audio context is made at the first sound only. Where Web Audio is
  missing or refused, nothing plays and nothing fails.

### Positive Consequences

* Calls ring audibly and flash the taskbar, also with desktop notifications
  off.
* No name leaves the core for a flash, and no new capability, permission,
  dependency or file is added.
* Element's default level shows as a level that can be chosen.

### Negative Consequences

* The sounds play on the system's default output, not on the speaker chosen
  for the call. A user with a headset chosen in Persephone and speakers as
  the system default hears the tones on the speakers. The settings page says
  so. Playing them through the call worker needs a sound connection that the
  worker keeps open from before containment on Linux, and a worker started
  for each ring; that is a later step if needed.
* The page now makes sound. It is local only and never reaches the call.
* A new field in the account settings: an older build reads a newer record
  (it ignores unknown fields), but a newer page cannot save to an older core.
  The core and the page ship together.
* The flash is on by default, so existing users see it after an update.
* Wayland compositors may ignore the GTK urgency hint.
* Not verified live: no run with another client, on any OS, by ear or by
  eye.

## Pros and Cons of the Options

### Web Audio tones in the main window

* Good, because it works now on all three OSes, with no file and no new
  authority.
* Bad, because it plays on the system's default output.

### Tones in the call worker

* Good, because they play on the call's speaker and follow its device
  changes.
* Bad, because on Linux the worker cannot connect to the sound server after
  its second stage, and a ring with no call has no worker.

### Sound files

* Bad, because a file needs a licence, a media element and a `media-src`
  change, and adds nothing that code cannot make.

### Desktop notification only, no flash

* Bad, because the owner asked for the flash, and a desktop notification
  can be off.

### A level kept in Persephone only

* Bad, because other clients and push gateways would not agree
  (ADR-0022).

## Links

* [ADR-0022](0022-notify-through-push-rules-and-content-free-desktop-notifications.md)
* [ADR-0043](0043-make-audio-calls-through-matrixrtc-in-a-contained-call-worker.md)
* [ADR-0049](0049-contain-the-call-worker-on-linux-and-macos.md)
* [ADR-0052](0052-ring-for-incoming-calls-and-show-active-calls.md)
* [ADR-0055](0055-add-deafen-and-a-call-volume-to-calls.md)
* [ADR-0060](0060-show-calls-in-a-separate-call-window.md)

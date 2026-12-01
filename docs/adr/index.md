<!-- Maintained by hand. Add a line here in the same commit as a new ADR. -->
# Architecture Decision Records

## Accepted Records

* [0000 - Use Tauri for the desktop client](0000-use-tauri-for-the-desktop-client.md)
* [0001 - Prefer Sliding Sync with classic sync fallback](0001-prefer-sliding-sync-with-classic-sync-fallback.md)
* [0002 - Use SDK-owned Matrix cryptography and explicit features](0002-use-sdk-owned-matrix-cryptography-and-explicit-features.md)
* [0003 - Run untrusted media decoding in a WebAssembly sandbox](0003-run-untrusted-media-decoding-in-a-webassembly-sandbox.md)
* [0004 - Separate the key-holding core from the web view process](0004-separate-the-key-holding-core-from-the-web-view-process.md)
* [0005 - Share room keys only with cross-signed devices](0005-share-room-keys-only-with-cross-signed-devices.md)
* [0006 - Require an unlock secret for the local profile](0006-require-an-unlock-secret-for-the-local-profile.md)
* [0007 - Block sending to a changed contact identity until approved](0007-block-sending-to-a-changed-contact-identity-until-approved.md)
* [0009 - Strip sent image metadata and load received images on request](0009-strip-sent-image-metadata-and-load-received-images-on-request.md)
* [0010 - Protect keys and contain processes on Linux](0010-linux-platform-layer.md)
* [0011 - Protect keys and contain processes on macOS](0011-macos-platform-layer.md)
* [0012 - Sign releases and publish them as drafts](0012-sign-and-publish-releases-as-drafts.md)
* [0014 - Start encrypted direct conversations by Matrix ID](0014-start-encrypted-direct-conversations-by-matrix-id.md)
* [0015 - Keep accounts in separate profiles and switch by restart](0015-keep-accounts-in-separate-profiles-and-switch-by-restart.md)
* [0038 - Unlock the profile with a passkey through the PRF extension](0038-unlock-the-profile-with-a-passkey-through-prf.md)
* [0039 - Obtain SDK stop-and-join upstream instead of forking or gating on task counts](0039-obtain-sdk-stop-and-join-upstream-instead-of-forking.md)
* [0040 - Use an existing key backup, or start a new one after a confirmation](0040-use-an-existing-key-backup-or-start-a-new-one-after-a-confirmation.md)
* [0042 - Accept a pasted image from the page as hostile bytes](0042-accept-a-pasted-image-from-the-page-as-hostile-bytes.md)
* [0044 - Report code loaded into Persephone and ask the user to review it](0044-report-code-loaded-into-persephone-and-ask-the-user-to-review-it.md)
* [0045 - Exclude the main window from screen capture by default](0045-exclude-the-main-window-from-screen-capture-by-default.md)
* [0046 - Do not block same-user attach to the Linux core](0046-do-not-block-same-user-attach-to-the-linux-core.md)
* [0047 - Report loaded code on Linux and macOS](0047-report-loaded-code-on-linux-and-macos.md)
* [0050 - Make the profile passphrase optional and off by default](0050-make-the-profile-passphrase-optional-and-off-by-default.md)
* [0056 - Get call tokens from the homeserver when it issues them](0056-get-call-tokens-from-the-homeserver-when-it-issues-them.md)

## Proposed Records

* [0008 - Restart the core process to finish a lock after the client ran](0008-restart-the-core-process-to-finish-a-lock-after-the-client-ran.md)
* [0013 - Open a default profile when none is given](0013-open-a-default-profile-when-none-is-given.md)
* [0016 - Create encrypted rooms and answer every invitation](0016-create-encrypted-rooms-and-answer-every-invitation.md)
* [0017 - Configure joined rooms through one closed change call](0017-configure-joined-rooms-through-one-closed-change-call.md)
* [0018 - Register accounts with secrets entered in the core](0018-register-accounts-with-secrets-in-the-core.md)
* [0019 - Change the password with secrets entered in the core](0019-change-the-password-with-secrets-entered-in-the-core.md)
* [0020 - Add email addresses and phone numbers without an identity server](0020-add-email-addresses-and-phone-numbers-without-an-identity-server.md)
* [0021 - Save the recovery key to a file from the core](0021-save-the-recovery-key-to-a-file-from-the-core.md)
* [0022 - Notify through push rules and content-free desktop notifications](0022-notify-through-push-rules-and-content-free-desktop-notifications.md)
* [0023 - Show typing notices and read receipts, and send them only when turned on](0023-show-typing-and-receipts-and-send-them-only-when-turned-on.md)
* [0024 - Open links only after the core asks in its own window](0024-open-links-only-after-the-core-asks-in-its-own-window.md)
* [0025 - Lock after system idle time measured in the core](0025-lock-after-system-idle-time-measured-in-the-core.md)
* [0026 - Alert on new sessions, and sign them out with the password in the core](0026-alert-on-new-sessions-and-sign-them-out-with-the-password-in-the-core.md)
* [0027 - Discover the homeserver through .well-known in the core](0027-discover-the-homeserver-through-well-known-in-the-core.md)
* [0028 - Route every connection through the profile's SOCKS5 proxy](0028-route-every-connection-through-the-profiles-socks5-proxy.md)
* [0029 - Send and save files through the core's own dialogs](0029-send-and-save-files-through-the-cores-own-dialogs.md)
* [0030 - Sign in with OIDC through the browser and a loopback redirect](0030-sign-in-with-oidc-through-the-browser-and-a-loopback-redirect.md)
* [0031 - Reserve the SDK's copies of a send in a budget of their own](0031-reserve-the-sdks-copies-of-a-send-in-a-budget-of-their-own.md)
* [0032 - Keep bounded room drafts in the encrypted profile](0032-keep-bounded-room-drafts-in-the-encrypted-profile.md)
* [0033 - Search only the existing encrypted event cache](0033-search-only-the-existing-encrypted-event-cache.md)
* [0034 - Ignore users and report events through the homeserver](0034-ignore-users-and-report-events-through-the-homeserver.md)
* [0035 - Keep favourites and room sections local to the profile](0035-keep-favourites-and-room-sections-local-to-the-profile.md)
* [0036 - Bound room navigation and inspection in the core](0036-bound-room-navigation-and-inspection-in-the-core.md)
* [0037 - Browse public room directories and join only listed rooms](0037-browse-public-room-directories-and-join-only-listed-rooms.md)
* [0041 - Load room pictures in the core, on request or when turned on](0041-load-room-pictures-in-the-core-on-request-or-when-turned-on.md)
* [0043 - Make audio calls through MatrixRTC in a contained call worker](0043-make-audio-calls-through-matrixrtc-in-a-contained-call-worker.md)
* [0048 - Add camera video to calls in the call worker](0048-add-camera-video-to-calls-in-the-call-worker.md)
* [0049 - Contain the call worker on Linux and macOS](0049-contain-the-call-worker-on-linux-and-macos.md)
* [0051 - Tier CI by event and run the full matrix in the merge queue](0051-tier-ci-by-event-and-run-the-full-matrix-in-the-merge-queue.md)
* [0052 - Ring for incoming calls and show active calls](0052-ring-for-incoming-calls-and-show-active-calls.md)
* [0053 - Share the screen in calls on Linux and Windows](0053-share-the-screen-in-calls-on-linux-and-windows.md)
* [0054 - Connect to call members on other SFUs](0054-connect-to-call-members-on-other-sfus.md)
* [0055 - Add deafen and a call volume to calls](0055-add-deafen-and-a-call-volume-to-calls.md)
* [0057 - Share presence at most once a second and show contacts' presence](0057-share-presence-at-most-once-a-second-and-show-contacts-presence.md)
* [0058 - Write a diagnostic log only when the user turns it on](0058-write-a-diagnostic-log-only-when-the-user-turns-it-on.md)
* [0059 - Test call devices, show each participant's level and switch devices during a call](0059-test-call-devices-show-each-participants-level-and-switch-devices-during-a-call.md)
* [0060 - Show calls in a separate call window](0060-show-calls-in-a-separate-call-window.md)
* [0061 - Offer to create a default keyring on Linux](0061-offer-to-create-a-default-keyring-on-linux.md)
* [0062 - Set the microphone gain and the automatic level in calls](0062-set-the-microphone-gain-and-automatic-level-in-calls.md)
* [0063 - Explain a refused call join, let moderators allow it, and leave a call after 30 seconds alone](0063-explain-a-refused-call-join-and-leave-a-call-after-30-seconds-alone.md)
* [0064 - Share the screen in calls on macOS](0064-share-the-screen-in-calls-on-macos.md)
* [0065 - Choose the large video and change devices in the call window](0065-choose-the-large-video-and-change-devices-in-the-call-window.md)
* [0066 - Show call statistics on request](0066-show-call-statistics-on-request.md)
* [0067 - Capture the Windows screen in a helper outside the call worker](0067-capture-the-windows-screen-in-a-helper-outside-the-call-worker.md)
* [0068 - Add background blur, backgrounds, colour filters and a mirrored preview to call video](0068-add-background-blur-backgrounds-colour-filters-and-a-mirrored-preview-to-call-video.md)
* [0069 - Build an Arch Linux package from the x86_64 .deb](0069-build-an-arch-linux-package-from-the-deb.md)
* [0070 - Choose the camera send resolution](0070-choose-the-camera-send-resolution.md)
* [0071 - Tell call members when you are deafened](0071-tell-call-members-when-you-are-deafened.md)
* [0072 - Offer a desktop entry for the Linux AppImage](0072-offer-a-desktop-entry-for-the-linux-appimage.md)
* [0073 - Flash the taskbar, ring for calls, play call tones, and notify of all one-to-one messages](0073-flash-the-taskbar-ring-for-calls-and-play-call-tones.md)
* [0074 - Add strong noise suppression with RNNoise](0074-add-strong-noise-suppression-with-rnnoise.md)
* [0075 - Show Markdown in messages without rendering HTML](0075-show-markdown-in-messages-without-rendering-html.md)
* [0076 - Copy a message as text, Markdown or an image](0076-copy-a-message-as-text-markdown-or-an-image.md)

## Superseded Records

* None

## Records with non-standard statuses

* None

Use [template.md](template.md) for new records. Follow Merovingian's MADR 2.1.2
layout: `NNNN-title-in-lowercase-with-dashes.md`, no numbers in headings, and
mandatory status and date. Add each record to this index; preserve superseded
records and their numbers.

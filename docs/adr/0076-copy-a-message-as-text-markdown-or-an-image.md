# Copy a message as text, Markdown or an image

* Status: proposed
* Deciders: project owner
* Date: 2026-12-01

Technical Story: on 1 December 2026 the owner asked for the three icon
buttons of OMGCode's chat cards (copy text, copy as Markdown, copy as an
image) "on the top left corner of every message", and for copy as an image
to show an error that says it failed because screen capture is blocked, when
the setting blocks screen capture. The owner then chose text messages only,
and to build on [ADR-0075](0075-show-markdown-in-messages-without-rendering-html.md).
After trying the bar at the top left, the owner moved it, because it covered
the sender's name: the buttons go at the top right, before the react and
reply buttons. The owner also asked for reply and pin buttons on image
messages, without copy buttons.

## Context and Problem Statement

Before this record, the page wrote nothing to the clipboard. A user could
select message text with the pointer and copy it with the system shortcut,
but there was no button for it and no way to copy a message as a picture.

The web view is keyless and untrusted (ADR-0004). It has no command that
writes files or reads the screen. Its content security policy is
`img-src 'self'`, so it cannot load the `data:` or `blob:` images that
HTML-to-image libraries draw through. Capture protection (ADR-0045) hides
the main window from screenshots and screen sharing by default, with a
setting on the Security page.

With ADR-0075, a formatted message's `body` is the Markdown source that the
sender typed, and the page shows a tree of blocks parsed from it. A plain
message's `body` is the text as sent.

How can a user copy one message as text, as Markdown and as an image,
without new host authority and without going around their capture setting?

## Decision Drivers

* The owner's request, with the OMGCode buttons as the model (OMGCode
  ADR-0068).
* No new command, capability, plugin or dependency for the web view.
* The capture setting stays meaningful: a picture of a message is a capture
  of the window's content.
* Received content stays inert text. Nothing is fetched.
* Fail closed: when the setting is unknown, treat capture as blocked.

## Considered Options

* The web Clipboard API from the page, with the image repainted on a canvas
* A Tauri clipboard plugin through new host commands
* A native capture of the window through a new host command, cropped to the
  message
* An HTML-to-image library in the page

## Decision Outcome

Proposed option: "the web Clipboard API from the page, with the image
repainted on a canvas", because it is the only option that needs no new host
authority and no new dependency, and OMGCode uses the same design.

* Only text messages (timeline items of kind `message`) get the buttons.
  Images, files, notices and room changes do not. An image message's
  actions are reply, pin and report; a reply to it quotes "Image".
* The buttons are in the message's header row, at the top right, before the
  react and reply buttons. They show on pointer hover and keyboard focus,
  and while a result shows. The buttons, in order, are "Copy text", "Copy as
  Markdown" and "Copy as image". Each accessible name includes the sender,
  in a `<bdi>`. A result message floats under them, so the message does not
  move.
* **Copy as Markdown** writes `body` exactly.
* **Copy text** writes the message as the page shows it, without Markdown
  marks (`messageText` in `frontend/src/copyText.ts`). When the page shows
  the plain body, it writes `body`. Otherwise it writes the blocks: blank
  lines between blocks, a line break for each break, a link as its text and
  then its address in brackets (only the address when the two are the
  same), a code block exactly, quote lines with `> `, list items with `• `
  or their number, nested items indented, and a rule as `———`.
* **Copy as image** repaints the message on a canvas and writes one PNG
  (`frontend/src/messageImage.ts`, adapted from OMGCode's `capture.ts`).
  It paints the avatar, the name, the time, "(edited)", the reply quote and
  the body. It leaves out each part marked `data-capture="skip"`: the copy
  bar, the message actions and the reactions. Links in the body are buttons
  and are painted. The canvas is at most 8,192 pixels on a side and
  4,096 × 4,096 pixels in area, the device scale (at most 2) is reduced to
  fit, and at most 50,000 text runs are painted. A larger message is
  refused. The PNG goes to `ClipboardItem` as a pending blob, so the write
  starts inside the click, as WebKit requires.
* **One encoder in the page.** The browser's own PNG encoder
  (`canvas.toBlob`) makes the image. The page-source check in
  `frontend/tests/image.test.mjs` banned `toBlob` in every page file, with
  object URLs, `toDataURL`, `blob:` and `data:image`. It now allows
  `toBlob` in `messageImage.ts` only. The other bans stay for every file:
  the PNG is never made into a URL, shown in an `<img>`, or sent to the
  host. This changes the image rule of the first image work, and the owner
  must approve it with this record.
* **Capture protection.** While "Hide Persephone from screenshots and screen
  sharing" is on, Copy as image paints nothing and writes nothing. It shows
  "Copy failed: screen capture is blocked in Settings, Security." This
  applies on every platform, also on Linux, where the window itself cannot
  be hidden (ADR-0047), because the switch records the user's choice. The
  page treats the setting as on until the account settings load. Copy text
  and Copy as Markdown are not blocked: they copy the same characters as a
  selection with the pointer.
* **Clipboard only.** A button writes to the clipboard on a click. Nothing
  reads the clipboard. There is no fallback to `document.execCommand`.
  A button shows "Copied" for 1.5 seconds, or "Copy failed" and a visible
  message for 4 seconds. When capture is blocked, the "Copy failed" and the
  blocked message show for 6 seconds, because that message is longer. A
  status region announces a success to screen readers, and the message is
  an alert. The message lets clicks through to the message under it.

This rule is not a security boundary. The page can read its own content, and
a compromised page could write it to the clipboard without these buttons.
The rule keeps the buttons consistent with the user's capture choice.

### Positive Consequences

* A user can take one message out of Persephone as text, Markdown or a
  picture, with one click.
* The web view gets no new command, capability or dependency, and the
  content security policy does not change.
* With capture protection on, the buttons give no new way to make a picture
  of a message.

### Negative Consequences

* Copied text and images leave Persephone's protection. Any program of the
  same user can read the clipboard, and clipboard history or clipboard sync
  in the operating system can keep them. This was already true for a manual
  selection.
* The image is a repaint, not a screenshot. Shadows, gradients, outlines,
  underlines (also of links) and text ellipses are not drawn, and glyph
  positions can differ a little from the screen. Each word is drawn on its
  own, so a bidirectional override that spans several words can be drawn in
  a different order than on the screen.
* Bidirectional controls and invisible characters are copied as received,
  as a selection with the pointer already copies them.
* The node tests run without a browser engine. They cover the text rules,
  the capture rule, the clipboard calls with stubs, the painter's size
  limits, and its walk and drawing on a hand-made layout with a recording
  canvas. They do not show that a real browser lays out the message the
  same way. On 1 December 2026 the buttons were also tried by hand in a
  Chromium browser pane, on a preview page that mounts `Message.svelte`
  with a recording clipboard in place of the real one: the blocked message,
  the text and Markdown copies, and images of a plain, a formatted and a
  right-to-left message that matched the screen apart from the limits
  above. That check was manual, and no test repeats it. A real clipboard
  write in WebView2, WKWebView or WebKitGTK has not been tried, and
  WebKitGTK's support for `ClipboardItem` with a pending blob is not
  verified.

## Pros and Cons of the Options

### The web Clipboard API, with a canvas repaint

* Good, because it needs no host command, capability or dependency.
* Good, because the same painter is in use in OMGCode.
* Bad, because the image is an approximation of the screen.
* Bad, because WebKitGTK's support for `ClipboardItem` with a pending blob
  is not verified.

### A Tauri clipboard plugin

* Good, because the host writes the clipboard on every platform in the same
  way.
* Bad, because it adds a plugin, a capability and commands that let the web
  view write any bytes to the clipboard through the host.

### A native capture cropped to the message

* Good, because the image would be exact.
* Bad, because it adds a screen-reading command to the host for a cosmetic
  feature, with a different path on each platform, and it conflicts with
  the purpose of capture protection.

### An HTML-to-image library

* Bad, because the content security policy refuses the `data:` and `blob:`
  images that such libraries draw through.
* Bad, because it adds a large dependency to the web view.

## Links

* Builds on [ADR-0075](0075-show-markdown-in-messages-without-rendering-html.md)
* Respects [ADR-0045](0045-exclude-the-main-window-from-screen-capture-by-default.md)
  and [ADR-0047](0047-report-loaded-code-on-linux-and-macos.md)
* Keeps [ADR-0004](0004-separate-the-key-holding-core-from-the-web-view-process.md)
* Follows OMGCode ADR-0068, "Name replies by model and copy them as Markdown,
  text, or an image"

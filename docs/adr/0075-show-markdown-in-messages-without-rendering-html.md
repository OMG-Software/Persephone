# Show Markdown in messages without rendering HTML

* Status: proposed
* Deciders: project owner
* Date: 2026-12-01

Technical Story: on 1 December 2026 the owner asked: "Persephone should
support markdown and render markdown correctly. It SHOULD NOT render html or
automatically fetch html content as this would be a security risk."

## Context and Problem Statement

A Matrix text message has a plain `body`. A formatted message also has
`format: org.matrix.custom.html` and a `formatted_body` in HTML. Persephone
showed only `body`, as plain text, and sent only `body`. Formatting from
other clients was lost, and Markdown that the user typed reached other
clients as raw asterisks and backticks.

Element, the mautrix bridges and most other clients write the Markdown
source that the sender typed into `body`, and the HTML that they made from
it into `formatted_body`. The HTML is untrusted: it can hold tags,
attributes, remote images and links that hide their target. The web view is
untrusted too (ADR-0004), and its guidance forbids raw HTML and remote
images.

How can Persephone show and send formatted messages without rendering HTML
and without fetching anything?

## Decision Drivers

* Received HTML is never parsed, rendered or fetched.
* Received content stays inert text in the web view: no `{@html}`, no
  anchors, no images.
* Formatting looks the same in Persephone as in other clients, for the
  Markdown that chat users write.
* Plain-text messages from bridges, bots and older clients do not change.
* Bounded work and output in the core; no new dependency in the web view.

## Considered Options

* Sanitize `formatted_body` and render the allowed HTML subset.
* Parse `body` as Markdown in the web view with a JavaScript library.
* Parse `body` as Markdown in the core and send the page a closed, bounded
  tree of blocks and spans.

## Decision Outcome

Proposed option: "parse `body` as Markdown in the core", because it is the
only option that renders no HTML, keeps the parser out of the web view, and
uses one parser for what Persephone shows and what it sends.

### Received messages

* The core parses `body` only when the event says that it is formatted:
  `format` is `org.matrix.custom.html`. It never reads `formatted_body`. A
  message without that format stays plain text, as before. This applies to
  text, notice and emote messages, and to the new content of an edit.
* The parser is pulldown-cmark 0.13.6 (CommonMark), with strikethrough
  only. Tables, task lists, footnotes, math and heading attributes are off,
  so their text stays as written.
* `TimelineItem::Message` and `TimelineItem::Edit` get `formatted`: a list
  of `TextBlock` values, or none. The block kinds are paragraph, heading
  (levels 1 to 6), code block, quote, list (bullets, or numbers from a
  start) and rule. A paragraph or heading holds `TextSpan` values: text with
  a set of marks (`strong`, `emphasis`, `strike`, `code`), an optional link,
  or a line break.
* HTML in the Markdown, inline or as a block, becomes text: the page shows
  the tags as typed.
* An image becomes a link with its alt text (or its address when the alt
  text is empty). Nothing is fetched.
* A link keeps its target only when `links::checked` accepts it (`http` or
  `https`, a host, no user name or password, at most 2048 bytes, no hidden
  characters). Otherwise only its text is shown. A link with no text shows
  its address as written instead, as an image with no alt text does: as a
  link when its target is kept, and as plain text, with no button, when it
  is refused (`[](javascript:alert(1))` shows that address as text). The
  kept target is the
  address as the `url` crate writes it after that check, which is the
  address that opening it uses. The page shows a link as a button, and
  opening it follows ADR-0024: the core asks in its own window and shows the
  full address. Bare `http` and `https` addresses in text are still found by
  the page, as in plain messages. An address that runs on into the next
  span (across a mark or a link) stays text, because the part in one span
  is not the address that the sender wrote.
* A soft line break is shown as a line break, as in other chat clients, so
  that lines the sender typed stay lines.
* Text in the tree follows the body's projection rule: a control character
  other than tab and newline becomes U+FFFD, also when a character
  reference such as `&#7;` names it.
* Limits, checked while the tree is built: at most 8 nested quotes and
  lists (deeper containers are flattened into the eighth level), at most
  1024 blocks, list items and spans, and at most 32 KiB of estimated JSON.
  A body over a limit gets no `formatted`, and the page shows it as plain
  text. With the 16 KiB body limit, one message item still fits a page.
* A reply to a reread of chosen events (`timeline_events`) has no way to
  ask again for an item that it leaves out. When that reply is over the
  page limit, the core first removes the formatting of its items, last
  first, and leaves an item out only when no formatting is left.
* A pinned message's preview takes the newest edit's body and formatting
  together; after a plain edit it has no formatting. When the pinned reply
  is over the page limit, the previews lose their formatting, newest first,
  before a preview is left out; one is left out only when even plain
  previews do not fit, and then the others keep their formatting.
* The page renders the tree with Svelte text nodes and fixed elements
  (`p`, `pre`, `code`, `blockquote`, `ul`, `ol`, `li`, `hr`, `strong`,
  `em`, `s`, `br`) and a button for each link. Headings are styled
  paragraphs, not page headings, so messages cannot add entries to the
  page's heading navigation. Each block has `dir="auto"`. The page stops
  at the same depth limit.

### Sent messages

* The core parses the user's text with the same parser and options. When it
  has no formatting (only paragraphs, line breaks and text that is the same
  as its source), the message is sent as plain text, as before.
* Otherwise the core sends `body` (the Markdown source as typed) with
  `format: org.matrix.custom.html` and a `formatted_body` that pulldown-cmark
  writes, after these changes: HTML in the source becomes escaped text,
  line by line, with its blank lines kept (as in the received tree), an
  image becomes a link, a link that `links::checked` refuses becomes its
  text (or, when it has no text, its address as written, as escaped text),
  a kept link's target is the checked address as the `url` crate
  writes it (the same as in the received tree), written into `href` with
  only HTML attribute escaping (pulldown-cmark's own writer percent-encodes
  `[` and `]`, which breaks an IPv6 host), a soft line break becomes
  `<br />`, and a control character in text, in a link title, in a code
  block's language or in the address shown for a link without text becomes
  U+FFFD.
* `body` and `formatted_body` together are at most 16 KiB (the message
  limit). A body that leaves no room for HTML is sent as plain text before
  it is parsed. The HTML writer stops at that budget, so larger HTML is never
  built, and the message is sent as plain text. A formatted event is never
  larger than the largest plain one. Edits carry the formatted text in
  `m.new_content` and a `* ` fallback in both bodies.
* HTML that would nest more than 100 elements (the Matrix specification's
  limit: receiving clients remove deeper elements) is not sent either; the
  message goes as plain text.

### Positive Consequences

* Messages from Element and the bridges show their formatting, and other
  clients show the formatting that the user typed.
* No received HTML is parsed. Remote images, styles, colours, spoilers and
  HTML-only mentions cannot reach the page or cause a fetch.
* The web view gains no parser and no dependency. Its input is a closed set
  of types that the host checks with `deny_unknown_fields`.

### Negative Consequences

* A new parser in the core: pulldown-cmark 0.13.6 (MIT, released on
  30 October 2026) with pulldown-cmark-escape 0.11.0 and unicase. It reads
  every formatted body from other people. Its known slow cases were fixed
  in the 0.10 to 0.13 series; the limits above bound its output, and the
  16 KiB body limit bounds its input.
* A sender whose `body` is not Markdown, but who sent `formatted_body` (for
  example a bridge that writes plain text beside HTML), can see a character
  such as `*` or `_` read as Markdown. The text is still all shown.
* Formatting that exists only in the HTML (colours, spoilers, tables,
  mention pills) is not shown. The message's text is.
* A formatted message that is too large for a limit is shown, or sent, as
  plain text.

## Pros and Cons of the Options

### Sanitize `formatted_body` and render the allowed HTML subset

* Good, because it shows exactly what the sender's client made.
* Bad, because it parses and renders received HTML, which the owner ruled
  out, and a sanitizer bug in the web view is a script or fetch route.

### Parse `body` as Markdown in the web view

* Good, because the timeline contract would need only a flag.
* Bad, because it adds a parser library to the web view, which now has only
  Svelte and the Tauri API, and sending would need a second parser in the
  core.

### Parse `body` as Markdown in the core

* Good, because the web view gets only typed, bounded data.
* Good, because one parser makes both what is shown and what is sent.
* Bad, because the parsed tree makes a page larger than the body alone, so
  it needs its own limits.

## Links

* Refines [ADR-0004](0004-separate-the-key-holding-core-from-the-web-view-process.md)
* Uses [ADR-0024](0024-open-links-only-after-the-core-asks-in-its-own-window.md)

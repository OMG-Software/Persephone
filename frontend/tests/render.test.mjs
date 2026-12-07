import assert from 'node:assert/strict';
import { after, before, test } from 'node:test';
import { createServer } from 'vite';
import { IDLE_CALL } from '../src/calls.ts';
import { CallSliders } from '../src/callSliders.ts';

/** Sliders that send nothing, for a view that is only rendered. */
const idleSliders = () => new CallSliders(async () => {}, async () => {});

let vite;
let Message;
let render;

before(async () => {
  // Test files run in parallel: each server keeps its own dependency cache,
  // and none discovers dependencies mid-run, so no server finds another's
  // pre-bundle outdated (ERR_OUTDATED_OPTIMIZED_DEP).
  vite = await createServer({
    configFile: './vite.config.js',
    cacheDir: 'node_modules/.vite-tests/render',
    optimizeDeps: { noDiscovery: true },
    ssr: { optimizeDeps: { noDiscovery: true } },
    server: { middlewareMode: true, hmr: false, ws: false },
    appType: 'custom'
  });
  ({ default: Message } = await vite.ssrLoadModule('/src/Message.svelte'));
  ({ render } = await vite.ssrLoadModule('svelte/server'));
});

after(async () => {
  await vite?.close();
});

test('hostile sender names and message bodies render as inert text', () => {
  const hostileName = '" onmouseover="alert(1) <img src=x onerror=alert(2)>';
  const hostileBody = '<script>alert(3)</script><svg onload=alert(4)></svg>';
  const { body: html } = render(Message, {
    props: { name: hostileName, body: hostileBody }
  });

  assert.match(html, /&lt;img/);
  assert.match(html, /&lt;script>/);
  assert.match(html, /&lt;svg/);
  assert.match(html, /aria-label="Message from &quot; onmouseover=&quot;alert\(1\) &lt;img/);
  // The copy bar's icons are the only SVG; none comes from the message.
  assert.doesNotMatch(html, /<(?:img|script)\b/i);
  assert.doesNotMatch(html, /<svg(?![^>]*class="icon )/i);
});

test('a text message has three copy buttons named with an isolated sender', () => {
  const { body: html } = render(Message, {
    props: { name: '@a:s', body: 'hi', onreply: () => {}, onreact: () => {} }
  });

  assert.match(html, /<div class="message-copy"[^>]*role="group"[^>]*aria-label="Copy message"[^>]*data-capture="skip"/);
  for (const action of ['Copy text', 'Copy as Markdown', 'Copy as image']) {
    assert.match(html, new RegExp(`${action}[^<]*(?:<!--[^>]*-->\\s*)*from <bdi>`));
  }
  assert.match(html, /<span class="message-actions" data-capture="skip">/);
  // The group around both bars is left out too: Two-tone draws it as a
  // floating frame, which a copied image must not show.
  assert.match(html, /<div class="message-tools" data-capture="skip">/);
  // An empty status region is in place before any copy, so a success is announced.
  assert.match(html, /<p class="visually-hidden" role="status"><\/p>/);
  // In the header, after the sender, and before React and Reply.
  const head = html.indexOf('class="message-head"');
  assert.ok(head !== -1 && head < html.indexOf('class="message-copy"'));
  assert.ok(html.indexOf('class="message-copy"') < html.indexOf('class="message-actions"'));
});

test('a hostile sender name stays escaped in the copy button names', () => {
  const hostile = '<img src=x onerror=alert(1)>';
  const { body: html } = render(Message, { props: { name: hostile, body: 'hi' } });

  assert.match(html, /Copy as image[^<]*(?:<!--[^>]*-->\s*)*from <bdi>[^]*?&lt;img/);
  assert.doesNotMatch(html, /<img\b/i);
});

test('message view contains no raw HTML insertion or attribute spreading', async () => {
  const { readFile } = await import('node:fs/promises');
  for (const file of ['Message.svelte', 'MessageText.svelte']) {
    const source = await readFile(new URL(`../src/${file}`, import.meta.url), 'utf8');
    assert.doesNotMatch(source, /\{@html\b|\binnerHTML\b|\{@const\s+.*\bspread\b/i, file);
    assert.doesNotMatch(source, /\.\.\.\w+/, file);
    assert.doesNotMatch(source, /<a\b|<img\b|href=|src=/, file);
  }
});

test('GIVEN formatted text WHEN a message renders THEN fixed elements hold escaped text, links are buttons, and nothing is an anchor or image', () => {
  const text = (t, marks = [], link = null) => ({ kind: 'text', text: t, marks, link });
  const paragraph = (...spans) => ({ kind: 'paragraph', spans });
  const formatted = [
    { kind: 'heading', level: 2, spans: [text('Title <b>')] },
    paragraph(
      text('bold', ['strong']),
      text(' '),
      text('both', ['strong', 'emphasis']),
      text(' '),
      text('gone', ['strike']),
      text(' '),
      text('<img src=x onerror=alert(1)>', ['code']),
      { kind: 'break' },
      text('site', [], 'https://example.org/a'),
      text(' <script>alert(2)</script>')
    ),
    { kind: 'quote', blocks: [paragraph(text('quoted'))] },
    { kind: 'list', start: 3, items: [{ blocks: [paragraph(text('three'))] }] },
    { kind: 'list', start: null, items: [{ blocks: [paragraph(text('dot'))] }] },
    { kind: 'code', text: '<svg onload=alert(3)>\n  x' },
    { kind: 'rule' }
  ];
  const shown = (props) =>
    render(Message, { props: { name: '@a:s', body: 'the source', formatted, ...props } })
      .body.replace(/<!--.*?-->/g, '');
  const html = shown({ onlink: () => {} });

  assert.doesNotMatch(html, /<(?:a|img|script|b|h\d)\b/i);
  assert.doesNotMatch(html, /<svg(?![^>]*class="icon )/i);
  assert.doesNotMatch(html, /\shref=/);
  assert.doesNotMatch(html, /the source/);
  assert.match(html, /<p dir="auto" class="text-heading text-h2">Title &lt;b><\/p>/);
  assert.match(
    html,
    /<strong>bold<\/strong> <strong><em>both<\/em><\/strong> <s>gone<\/s> <code class="text-code">&lt;img src=x onerror=alert\(1\)><\/code><br\s*\/?>/
  );
  assert.match(
    html,
    /<button type="button" class="link body-link" title="Open https:\/\/example\.org\/a">site<\/button> &lt;script>alert\(2\)&lt;\/script>/
  );
  // Blocks may have white space between them; inline text has none added.
  const blocks = html.replace(/>\s+</g, '><');
  assert.match(blocks, /<blockquote class="text-quote" dir="auto"><p dir="auto">quoted<\/p><\/blockquote>/);
  assert.match(blocks, /<ol class="text-list" start="3"><li dir="auto"><p dir="auto">three<\/p><\/li><\/ol>/);
  assert.match(blocks, /<ul class="text-list"><li dir="auto"><p dir="auto">dot<\/p><\/li><\/ul>/);
  assert.match(html, /<pre class="text-block-code" dir="auto"><code>&lt;svg onload=alert\(3\)>\n {2}x<\/code><\/pre>/);
  assert.match(html, /<hr class="text-rule"\s*\/?>/);

  // Without a way to open links, the link is text.
  const plainLinks = shown({});
  assert.doesNotMatch(plainLinks, /<button[^>]*body-link/);
  assert.match(plainLinks, />site &lt;script>/);

  // Nested past the page's limit, the plain body shows instead.
  let deep = [paragraph(text('deep'))];
  for (let n = 0; n < 9; n += 1) deep = [{ kind: 'quote', blocks: deep }];
  assert.match(shown({ formatted: deep }), /<p dir="auto">the source<\/p>/);
});

test('GIVEN hostile local-search content WHEN a result renders THEN metadata and snippets remain inert', async () => {
  const { default: SearchHit } = await vite.ssrLoadModule('/src/SearchHit.svelte');
  const hostile = '<img src=x onerror=alert(1)><script>alert(2)</script>';
  const { body: html } = render(SearchHit, { props: {
    hit: { roomId: hostile, eventId: hostile, sender: hostile, body: hostile }, onselect() {}
  } });
  assert.match(html, /&lt;img/);
  assert.match(html, /&lt;script>/);
  assert.match(html, /<bdi>/);
  assert.match(html, /dir="auto"/);
  assert.doesNotMatch(html, /<(?:img|script)\b/i);
});

test('GIVEN hostile custom section names WHEN rooms render THEN names remain isolated and inert', async () => {
  const { default: RoomList } = await vite.ssrLoadModule('/src/RoomList.svelte');
  const { body: html } = render(RoomList, { props: {
    rooms: [{ roomId: '!r:s', displayName: '<script>room</script>', unreadCount: 0, encryption: 'encrypted', contact: false }],
    preferences: [{ roomId: '!r:s', favourite: false, section: '<img src=x onerror=alert(1)>' }],
    selected: null, truncated: false, onselect() {}
  } });
  assert.match(html, /<bdi>&lt;img/);
  assert.match(html, /&lt;script>/);
  assert.doesNotMatch(html, /<(?:img|script)\b/i);
});

test('GIVEN a report dialog WHEN rendered THEN report disclosure and separate ignore confirmation are visible', async () => {
  const { default: ReportAbuse } = await vite.ssrLoadModule('/src/ReportAbuse.svelte');
  const { body: html } = render(ReportAbuse, { props: {
    roomId: '!r:s', eventId: '$<script>x</script>', sender: '@<img>:s', onclose() {}, onmanageignore() {}
  } });
  assert.match(html, /own homeserver receives this room ID, event ID, and reason/);
  assert.match(html, /operator can read the reason/);
  assert.match(html, /Confirm and send report/);
  assert.match(html, /Ignoring is a separate action/);
  assert.match(html, /shared rooms/);
  assert.match(html, /Manage ignored users/);
  assert.match(html, /sender text above can be shortened/);
  assert.doesNotMatch(html, /<(?:img|script)\b/i);
});

test('GIVEN projected timeline sender text WHEN a report is offered THEN it never authorizes an ignore request', async () => {
  const { readFile } = await import('node:fs/promises');
  const source = await readFile(new URL('../src/ReportAbuse.svelte', import.meta.url), 'utf8');
  assert.doesNotMatch(source, /setIgnoredUser|ignoredUsers/);
  assert.match(source, /reportAbuse\(roomId, eventId, reason\)/);
});

test('GIVEN a hostile saved draft WHEN previewed THEN body and reply reference remain inert and isolated', async () => {
  const { default: DraftPreview } = await vite.ssrLoadModule('/src/DraftPreview.svelte');
  const hostile = '<script>alert(1)</script><img src=x onerror=alert(2)>';
  const { body: html } = render(DraftPreview, { props: { roomId: hostile, draft: { body: hostile, replyTo: hostile } } });
  assert.match(html, /<pre[^>]*dir="auto"/);
  assert.match(html, /<bdi>&lt;script>/);
  assert.doesNotMatch(html, /<(?:img|script)\b/i);
});

test('GIVEN orphaned room preferences WHEN listed THEN cleanup names only local profile changes', async () => {
  const { default: StoredRoomGroups } = await vite.ssrLoadModule('/src/StoredRoomGroups.svelte');
  const { body: html } = render(StoredRoomGroups, { props: {
    preferences: [{ roomId: '!left:<script>x</script>', favourite: true, section: '<img src=x>' }, { roomId: '!joined:s', favourite: true, section: null }],
    joinedRooms: ['!joined:s'], onchanged() {}
  } });
  assert.match(html, /Remove saved group/);
  assert.match(html, /only changes the local profile/);
  assert.doesNotMatch(html, /!joined:s/);
  assert.doesNotMatch(html, /<(?:img|script)\b/i);
});

test('GIVEN the Lock button WHEN rendered THEN help text describes it and says what Lock does', async () => {
  const { default: TipButton } = await vite.ssrLoadModule('/src/TipButton.svelte');
  const { LOCK_HELP } = await import('../src/help.ts');
  const { createRawSnippet } = await vite.ssrLoadModule('svelte');
  const { body: html } = render(TipButton, {
    props: {
      id: 'lock-help',
      help: LOCK_HELP,
      onclick() {},
      children: createRawSnippet(() => ({ render: () => '<span>Lock</span>' }))
    }
  });

  // Screen readers get the text through the button; the tip is shown on
  // hover and on keyboard focus (style.css).
  assert.match(html, /<button[^>]*aria-describedby="lock-help"/);
  assert.match(html, /<span[^>]*\bid="lock-help"[^>]*\brole="tooltip"|<span[^>]*\brole="tooltip"[^>]*\bid="lock-help"/);
  assert.ok(html.includes(LOCK_HELP), html);
  // What it closes, what it does not do, and what unlocking needs.
  assert.match(LOCK_HELP, /encrypted profile on this computer/);
  assert.match(LOCK_HELP, /clears the screen/);
  assert.match(LOCK_HELP, /does not sign you out of the server/);
  assert.match(LOCK_HELP, /passphrase/);
  assert.match(LOCK_HELP, /restart Persephone/);
});

test('GIVEN a pending dialog operation WHEN dismissal is disabled THEN its Close control is disabled', async () => {
  const { default: FeatureDialog } = await vite.ssrLoadModule('/src/FeatureDialog.svelte');
  const { createRawSnippet } = await vite.ssrLoadModule('svelte');
  for (const closeDisabled of [true, false]) {
    const { body: html } = render(FeatureDialog, { props: {
      title: 'Operation', onclose() {}, closeDisabled,
      children: createRawSnippet(() => ({ render: () => '<p>Pending operation</p>' }))
    } });
    const close = html.match(/<button\b[^>]*>Close<\/button>/)?.[0];
    assert.ok(close, html);
    assert.equal(/\bdisabled\b/.test(close), closeDisabled);
  }
});


test('GIVEN hostile pin metadata WHEN rendered THEN isolate inert text and disable unauthorized unpin', async () => {
  const { default: Row } = await vite.ssrLoadModule('/src/PinnedMessageRow.svelte');
  const hostile = '<img src=x onerror=alert(1)>';
  const { body: html } = render(Row, { props: {
    item: { kind: 'message', sender: hostile, body: hostile }, canManage: false, busy: false, onview() {}, onunpin() {}
  } });
  assert.match(html, /<bdi>&lt;img/);
  assert.match(html, /dir="auto"/);
  assert.doesNotMatch(html, /<img\b/);
  assert.match(html, /disabled="" aria-label="Unpin: [^"]*">Unpin/);
  assert.match(html, /aria-label="View in timeline: Message from &lt;img/);
  assert.match(html, /aria-label="Unpin: Message from &lt;img/);
});

test('GIVEN unavailable pinned content WHEN rendered THEN retain a view control and explain absence', async () => {
  const { default: Row } = await vite.ssrLoadModule('/src/PinnedMessageRow.svelte');
  const { body: html } = render(Row, { props: { canManage: true, busy: false, onview() {}, onunpin() {} } });
  assert.match(html, /Message content is unavailable/);
  assert.match(html, /View in timeline/);
  assert.match(html, /aria-label="View in timeline: Unavailable pinned message"/);
  assert.match(html, /aria-label="Unpin: Unavailable pinned message"/);
  assert.doesNotMatch(html, /disabled/);
});


test('GIVEN a timeline pin action WHEN rendered THEN its accessible name identifies the isolated sender', async () => {
  const { default: Timeline } = await vite.ssrLoadModule('/src/Timeline.svelte');
  const { body: html } = render(Timeline, { props: {
    title: 'Room', roomId: '!r:s', items: [{ kind: 'message', event_id: '$e', sender: '<sender>', body: 'body', origin_server_ts: 0 }],
    hasOlder: false, loading: false, error: null, onolder() {}, onpin() {}
  } });
  const shown = html.replace(/<!--.*?-->/g, '');
  assert.match(shown, /<span class="visually-hidden">Pin message from <bdi>&lt;sender><\/bdi><\/span><\/button> <span class="action-tip" aria-hidden="true">Pin message<\/span>/);
});


test('GIVEN an image and a file WHEN the timeline renders THEN the image can be replied to and pinned, with no copy buttons', async () => {
  const { default: Timeline } = await vite.ssrLoadModule('/src/Timeline.svelte');
  const picture = { kind: 'image', event_id: '$i', sender: '<sender>', origin_server_ts: 0, name: 'a.png', mimetype: 'image/png', size: 4, width: 2, height: 2 };
  const file = { kind: 'file', event_id: '$f', sender: '@b:s', origin_server_ts: 0, name: 'a.txt', mimetype: 'text/plain', size: 4 };
  const rendered = (item) => render(Timeline, { props: {
    title: 'Room', roomId: '!r:s', items: [item],
    hasOlder: false, loading: false, error: null, onolder() {}, onpin() {}, onreply() {}
  } }).body.replace(/<!--.*?-->/g, '');

  const image = rendered(picture);
  assert.match(image, /<span class="visually-hidden">Reply to <bdi>&lt;sender><\/bdi><\/span>/);
  assert.match(image, /<span class="visually-hidden">Pin message from <bdi>&lt;sender><\/bdi><\/span>/);
  assert.doesNotMatch(image, /message-copy|Copy text|Copy as/);

  const attachment = rendered(file);
  assert.match(attachment, /Pin message from/);
  assert.doesNotMatch(attachment, /Reply to|message-copy/);
});

test('GIVEN identical pinned messages WHEN controls render THEN both action names include distinct event IDs', async () => {
  const { default: Row } = await vite.ssrLoadModule('/src/PinnedMessageRow.svelte');
  const rendered = ['$one', '$two'].map((eventId) => render(Row, { props: {
    item: { kind: 'message', event_id: eventId, sender: '@alice:example.org', body: 'Same text' },
    eventId, canManage: true, busy: false, onview() {}, onunpin() {}
  } }).body);
  for (const [index, id] of ['$one', '$two'].entries()) {
    assert.ok(rendered[index].includes(`aria-label="View in timeline: Message from @alice:example.org: Same text; event ${id}"`));
    assert.ok(rendered[index].includes(`aria-label="Unpin: Message from @alice:example.org: Same text; event ${id}"`));
  }
});

test('GIVEN hostile caller and room names WHEN the ring prompt renders THEN they stay inert and isolated, and video needs a camera', async () => {
  const { default: RingPrompt } = await vite.ssrLoadModule('/src/RingPrompt.svelte');
  const hostile = '<img src=x onerror=alert(1)><script>alert(2)</script>';
  const rings = [{ ringId: 1, roomId: '!r:s', caller: hostile, kind: 'direct', intent: 'video', secondsLeft: 30, endsAt: 30_000 }];
  const props = { rings, roomNames: new Map([['!r:s', hostile]]), busy: new Set(), onanswer() {}, ondecline() {} };
  const { body: withCamera } = render(RingPrompt, { props: { ...props, camera: true } });
  assert.match(withCamera, /Incoming call/);
  assert.match(withCamera, /<bdi>&lt;img/);
  assert.doesNotMatch(withCamera, /<(?:img|script)\b/i);
  assert.match(withCamera, />Answer</);
  assert.match(withCamera, />Answer with video</);
  assert.match(withCamera, />Decline</);
  const { body: noCamera } = render(RingPrompt, { props: { ...props, camera: false } });
  assert.match(noCamera, />Answer</);
  assert.doesNotMatch(noCamera, /Answer with video/);
  const { body: busy } = render(RingPrompt, { props: { ...props, camera: true, busy: new Set(['!r:s']) } });
  assert.equal((busy.match(/disabled/g) ?? []).length, 3);
  const { body: none } = render(RingPrompt, { props: { ...props, rings: [], camera: true } });
  assert.doesNotMatch(none, /Answer|Decline/);
});

test('GIVEN a room ring WHEN the ring prompt renders THEN it says who started a call where, with Join and Dismiss, and video needs a camera', async () => {
  const { default: RingPrompt } = await vite.ssrLoadModule('/src/RingPrompt.svelte');
  const hostile = '<img src=x onerror=alert(1)><script>alert(2)</script>';
  const rings = [{ ringId: 1, roomId: '!r:s', caller: hostile, kind: 'room', intent: 'audio', secondsLeft: 30, endsAt: 30_000 }];
  const props = { rings, roomNames: new Map([['!r:s', hostile]]), busy: new Set(), onanswer() {}, ondecline() {} };
  const { body: withCamera } = render(RingPrompt, { props: { ...props, camera: true } });
  assert.match(withCamera, /started a call in/);
  assert.doesNotMatch(withCamera, /Incoming call/);
  assert.match(withCamera, /<bdi>&lt;img/);
  assert.doesNotMatch(withCamera, /<(?:img|script)\b/i);
  assert.match(withCamera, />Join</);
  assert.match(withCamera, />Join with video</);
  assert.match(withCamera, />Dismiss</);
  assert.doesNotMatch(withCamera, />Answer|>Decline</);
  const { body: noCamera } = render(RingPrompt, { props: { ...props, camera: false } });
  assert.match(noCamera, />Join</);
  assert.doesNotMatch(noCamera, /Join with video/);
});

test('GIVEN a room with a call and one without WHEN the room list renders THEN only the first shows the call mark', async () => {
  const { default: RoomList } = await vite.ssrLoadModule('/src/RoomList.svelte');
  const room = (roomId, hasCall) => ({ roomId, displayName: roomId, unreadCount: 0, encryption: 'encrypted', contact: null, pictureId: null, hasCall });
  const { body: html } = render(RoomList, { props: {
    rooms: [room('!a:s', true), room('!b:s', false)], selected: null, truncated: false, onselect() {}
  } });
  assert.equal((html.match(/Call in progress/g) ?? []).length, 1);
});

test('GIVEN a call whose ring was declined WHEN the call bar or the call view renders THEN it says Declined and the call goes on', async () => {
  const { default: CallBar } = await vite.ssrLoadModule('/src/CallBar.svelte');
  const { default: CallView } = await vite.ssrLoadModule('/src/CallView.svelte');
  const status = { ...IDLE_CALL, phase: 'active', roomId: '!r:s', ringDeclined: true };
  const props = { dismissed: false, place: 'room', roomName: 'Plans', onleave() {}, ondismiss() {} };
  const { body: declined } = render(CallBar, { props: { ...props, status } });
  assert.match(declined, />Declined</);
  assert.match(declined, />Leave</);
  const { body: plain } = render(CallBar, { props: { ...props, status: { ...status, ringDeclined: false } } });
  assert.doesNotMatch(plain, /Declined/);
  // While the call shows, the bar is hidden, so the call view says it.
  const { body: view } = render(CallView, { props: { status, run: async () => {}, sliders: idleSliders() } });
  assert.match(view, /class="note call-window-note call-declined" role="status">Declined</);
  const { body: quiet } = render(CallView, { props: { status: { ...status, ringDeclined: false }, run: async () => {}, sliders: idleSliders() } });
  assert.doesNotMatch(quiet, /Declined/);
});

test('GIVEN a call that shows elsewhere WHEN the call bar renders THEN it shows the room, the phase, a way to the call and Leave only', async () => {
  const { default: CallBar } = await vite.ssrLoadModule('/src/CallBar.svelte');
  const status = {
    ...IDLE_CALL, phase: 'active', roomId: '!r:s', muted: true, camera: 'not_found', screen: 'on', ringDeclined: true,
    participants: [{ userId: '@a:s', deviceId: 'D', speaking: true, reachable: false, keyed: false, sharing: true, muted: true, deafened: false }]
  };
  const props = { dismissed: false, roomName: 'Plans', onleave() {}, ondismiss() {} };
  const controls = /call-mute|call-deafen|class="secondary call-camera"|class="secondary call-screen"|type="range"|role="meter"|call-people|@a:s/;

  // Another room is open, and the call goes on: "Show call" opens its room.
  const { body: room } = render(CallBar, { props: { ...props, status, place: 'room' } });
  assert.match(room, /<bdi>Plans<\/bdi>/);
  assert.match(room, />In call</);
  assert.match(room, /class="secondary call-show"[^>]*>[\s\S]*?Show call/);
  assert.doesNotMatch(room, /call-window-open/);
  assert.match(room, />Declined</);
  // The camera and screen share notes still show: the call view is not shown.
  assert.match(room, /class="call-camera-note note"[^>]*>The chosen camera is not connected</);
  assert.match(room, /class="call-screen-note note"[^>]*>You are sharing your screen</);
  assert.match(room, /class="secondary call-leave"[^>]*>Leave</);
  assert.doesNotMatch(room, controls);
  assert.doesNotMatch(room, /call-device-note/);
  // A device change still shows, and the bar stays short.
  const { body: changed } = render(CallBar, { props: { ...props, status: { ...status, deviceChange: 'failed' }, place: 'room' } });
  assert.match(changed, /class="call-device-note note"/);
  assert.match(changed, /rejoin/);
  assert.doesNotMatch(changed, controls);

  // The call window holds the call: its button brings that window to the
  // front, and is off while an open waits for the call page.
  const { body: popped } = render(CallBar, { props: { ...props, status, place: 'window' } });
  assert.match(popped, /class="secondary call-window-open"[^>]*>[\s\S]*?Call window/);
  assert.doesNotMatch(popped, /call-window-open"[^>]*disabled|call-show/);
  assert.doesNotMatch(popped, controls);
  const { body: opening } = render(CallBar, { props: { ...props, status, place: 'window', opening: true } });
  assert.match(opening, /class="secondary call-window-open"[^>]*disabled[^>]*>[\s\S]*?Opening the call window…/);
  assert.match(opening, /class="secondary call-leave"/);

  // The call shows in this window: only the live region is left.
  const { body: here } = render(CallBar, { props: { ...props, status, place: 'here' } });
  assert.doesNotMatch(here, /class="call-bar"|call-leave|call-show|call-window-open|Declined/);
  assert.match(here, /aria-live="polite"[^>]*>\s*In call\s*</);

  // An ended call still says why, and can be dismissed.
  const { body: ended } = render(CallBar, { props: { ...props, status: { ...status, phase: 'ended', ended: 'internal' }, place: 'none' } });
  assert.match(ended, /call-dismiss/);
  assert.doesNotMatch(ended, /call-window-open|call-show|call-leave/);
});

test('GIVEN an active call and a sound level WHEN the call view renders THEN your meter shows it, loud near full scale, and only while the call is active', async () => {
  const { default: CallView } = await vite.ssrLoadModule('/src/CallView.svelte');
  const view = (phase, ownLevel) =>
    render(CallView, { props: { status: { ...IDLE_CALL, phase, roomId: '!r:s' }, ownLevel, run: async () => {}, sliders: idleSliders() } }).body;
  const quiet = view('active', 50);
  assert.match(quiet, /role="meter" aria-label="Your microphone"[^>]*aria-valuenow="50" aria-valuetext="−30 dB"/);
  assert.match(quiet, /scaleX\(0\.5\)/);
  assert.doesNotMatch(quiet, /class="call-level[^"]*loud/);
  assert.match(view('active', 95), /class="call-level[^"]*loud/);
  // A call that still joins shows no level yet.
  assert.match(view('joining', 95), /aria-label="Your microphone"[^>]*aria-valuenow="0"/);
});

test('GIVEN the call view in the main window WHEN it renders THEN it names the room, shows display names, the page buttons and its note, and has every control', async () => {
  const { default: CallView } = await vite.ssrLoadModule('/src/CallView.svelte');
  const { createRawSnippet } = await vite.ssrLoadModule('svelte');
  const person = { userId: '@a:s', deviceId: 'A', speaking: false, reachable: true, keyed: true, sharing: false, muted: false, deafened: false };
  const status = { ...IDLE_CALL, phase: 'active', roomId: '!r:s', participants: [person] };
  const headerAction = createRawSnippet(() => ({ render: () => '<button type="button" class="secondary call-pop-out">Pop out</button>' }));
  const { body } = render(CallView, {
    props: {
      status,
      run: async () => {},
      sliders: idleSliders(),
      embedded: true,
      roomName: '<b>Plans</b>',
      names: new Map([['@a:s', 'Ann']]),
      notice: 'The call window could not open. The call stays in this window.',
      headerAction
    }
  });
  assert.match(body, /<section class="call-window call-embedded" aria-label="Call">/);
  const head = body.slice(body.indexOf('class="call-window-head"'), body.indexOf('</header>'));
  // The room name is inert text.
  assert.match(head, /<p class="call-room"><bdi>&lt;b>Plans&lt;\/b><\/bdi><\/p>/);
  const phase = head.indexOf('class="call-phase"');
  const popOut = head.indexOf('call-pop-out');
  assert.ok(phase >= 0 && popOut > phase && head.indexOf('call-roster-toggle') > popOut, 'the page buttons follow the phase');
  // The display name, with the user ID beside it, in the tile and the roster.
  assert.equal((body.match(/<bdi class="person-name">Ann<\/bdi>/g) ?? []).length, 2);
  assert.match(body, /role="alert">The call window could not open\. The call stays in this window\.</);
  assert.match(body, /class="secondary call-stats-button"/);
  assert.match(body, /class="secondary call-devices-button"/);
  assert.match(body, />Leave</);
  // In the main window no call means no view, so it offers no Close.
  const { body: none } = render(CallView, { props: { status: IDLE_CALL, run: async () => {}, sliders: idleSliders(), embedded: true } });
  assert.match(none, /No call is running\./);
  assert.doesNotMatch(none, />Close</);
});

test('GIVEN a call with a camera on and one off WHEN the call window renders THEN each device has a cell and a roster row with a meter and a mute mark', async () => {
  const { default: CallWindow } = await vite.ssrLoadModule('/src/CallWindow.svelte');
  const person = (userId, deviceId, muted, deafened = false) => ({ userId, deviceId, speaking: false, reachable: true, keyed: true, sharing: false, muted, deafened });
  const hostile = '@<img src=x onerror=alert(1)>:s';
  const initialStatus = {
    phase: 'active', roomId: '!r:s', muted: true, deafened: false, volume: 100, ended: null, joinError: null,
    camera: 'off', screen: 'off', ringDeclined: false, deviceChange: null,
    participants: [person('@a:s', 'A', false), person(hostile, 'B', true, true)],
    video: [{ tile: 2, participant: { userId: '@a:s', deviceId: 'A' }, own: false, stream: 3 }]
  };
  const { body: html } = render(CallWindow, { props: { initialStatus } });
  // Three cells: yours and B's with placeholders, A's with a canvas (hidden
  // until its first picture comes).
  assert.equal((html.match(/class="video-tile call-cell/g) ?? []).length, 3);
  assert.equal((html.match(/<canvas/g) ?? []).length, 1);
  assert.equal((html.match(/class="call-placeholder"/g) ?? []).length, 3);
  // The roster is open, with a meter for you and for each device.
  assert.match(html, /aria-expanded="true"/);
  assert.match(html, />\s*Hide participants\s*</);
  const roster = html.slice(html.indexOf('id="call-roster"'));
  assert.doesNotMatch(roster.slice(0, roster.indexOf('>')), /hidden/);
  assert.equal((roster.match(/role="meter"/g) ?? []).length, 3);
  assert.match(roster, /aria-label="Your microphone"/);
  assert.match(roster, /aria-labelledby="call-roster-name-1"/);
  // Muted: you and B, in the grid and in the roster.
  assert.equal((html.match(/aria-label="Microphone off"/g) ?? []).length, 4);
  // Deafened: B only, in the grid and in the roster, beside the mic mark.
  assert.equal((html.match(/aria-label="Deafened"/g) ?? []).length, 2);
  // User IDs are inert text.
  assert.match(html, /&lt;img/);
  assert.doesNotMatch(html, /<img\b/i);
  assert.match(html, />Leave</);

  // One icon button opens the technical details; the panel is closed.
  assert.equal((html.match(/aria-label="Technical details"/g) ?? []).length, 1);
  assert.match(html, /class="secondary call-stats-button"[^>]*aria-expanded="false"[^>]*aria-controls="call-window-stats"/);
  assert.doesNotMatch(html, /class="call-stats"/);

  // Closing the window puts the call back in the main window.
  assert.match(html, /class="secondary call-return"[^>]*>[\s\S]*?Return to the main window/);

  const { body: idle } = render(CallWindow, { props: {} });
  assert.match(idle, /No call is running\./);
  assert.match(idle, />Close</);
  assert.doesNotMatch(idle, /role="meter"|class="video-tile|call-return/);
});

test('GIVEN a call with a screen share WHEN the call window renders THEN the gain slider sits below the volume and only the share has a full screen button', async () => {
  const { default: CallWindow } = await vite.ssrLoadModule('/src/CallWindow.svelte');
  const person = (userId, deviceId, sharing) => ({ userId, deviceId, speaking: false, reachable: true, keyed: true, sharing, muted: false });
  const initialStatus = {
    phase: 'active', roomId: '!r:s', muted: false, deafened: false, volume: 60, ended: null, joinError: null,
    camera: 'off', screen: 'off', ringDeclined: false, deviceChange: null, mirror: true, autoLevel: false, micGain: 250, strongNoise: false,
    participants: [person('@a:s', 'A', true)],
    video: [
      { tile: 1, participant: { userId: '@a:s', deviceId: 'A' }, own: false, stream: 2 },
      { tile: 5, participant: { userId: '@a:s', deviceId: 'A' }, own: false, stream: 3 }
    ]
  };
  const { body: html } = render(CallWindow, { props: { initialStatus } });
  const volume = html.indexOf('class="call-volume"');
  const gain = html.indexOf('class="call-gain"');
  assert.ok(volume >= 0 && gain > volume, 'the gain comes right after the volume');
  assert.match(html, /class="call-levels"/);
  const gainHtml = html.slice(gain, html.indexOf('</label>', gain));
  assert.match(gainHtml, /Microphone gain/);
  assert.match(gainHtml, /max="400"/);
  assert.match(gainHtml, /step="5"/);
  assert.match(gainHtml, /value="250"/);
  assert.match(gainHtml, /aria-valuetext="250%"/);
  assert.match(gainHtml, /<output class="note">250%<\/output>/);
  // One full screen button, for the share only, beside the feed button.
  assert.equal((html.match(/class="secondary call-fullscreen"/g) ?? []).length, 1);
  assert.match(html, /aria-label="Full screen" title="Full screen"/);
  assert.doesNotMatch(html, /<button[^>]*call-feed[^>]*>(?:(?!<\/button>)[\s\S])*call-fullscreen/);
});

test('GIVEN the call window device panel WHEN it renders THEN its head has the refresh button and its own close button, and the controls sit in the field grid', async () => {
  const { default: CallWindowDevices } = await vite.ssrLoadModule('/src/CallWindowDevices.svelte');
  const { body } = render(CallWindowDevices, { props: {} });
  const head = body.slice(body.indexOf('class="call-window-devices-head"'), body.indexOf('</header>'));
  assert.match(head, /<h2>Call devices<\/h2>/);
  assert.match(head, />\s*(?:Refresh devices|Looking for devices…)\s*</);
  assert.match(head, /<button[^>]*class="secondary call-window-devices-close"[^>]*aria-label="Close call devices"[^>]*title="Close call devices"/);
  // The selects are in the field grid, each in a field box with its label.
  const fields = body.slice(body.indexOf('class="call-window-devices-fields"'));
  const selects = (fields.match(/<select/g) ?? []).length;
  assert.equal(selects, 6, 'microphone, speaker, camera, quality, background, filter');
  assert.equal((fields.match(/<div class="call-field">\s*<label/g) ?? []).length, selects);
});

test('GIVEN the technical details panel WHEN it renders before a reading THEN it waits, has a close button and shows no table', async () => {
  const { default: CallStats } = await vite.ssrLoadModule('/src/CallStats.svelte');
  const { body } = render(CallStats, { props: { onclose() {} } });
  assert.match(body, /id="call-window-stats" class="call-stats" role="dialog" aria-label="Technical details"/);
  assert.match(body, /aria-label="Close technical details"/);
  assert.match(body, /Waiting for the first reading\./);
  assert.doesNotMatch(body, /<table/);
});

test('GIVEN statistics tables WHEN their captions render THEN a device shows its user ID and its own isolated device ID, a hostile device ID stays inert, and a part of the call shows its title', async () => {
  const { default: CallStatsCaption } = await vite.ssrLoadModule('/src/CallStatsCaption.svelte');
  const section = (more) => ({ key: 'k', title: '', userId: null, deviceId: null, rows: [], ...more });
  const caption = (more) => render(CallStatsCaption, { props: { section: section(more) } }).body;

  const device = caption({ userId: '@bob:s', deviceId: 'PHONE' });
  assert.match(device, /<bdi>@bob:s<\/bdi>/);
  assert.match(device, /class="call-stats-device">\(<span class="visually-hidden">device <\/span><bdi>PHONE<\/bdi>\)<\/span>/);

  // A device ID with a right-to-left override and markup is escaped text in
  // its own <bdi>. The markup shows the escaping and the wrapper only, not how
  // a browser draws the override.
  const hostile = caption({ userId: '@eve:s', deviceId: '\u202e<img src=x onerror=alert(1)>' });
  assert.match(hostile, /<bdi>\u202e&lt;img src=x onerror=alert\(1\)(?:>|&gt;)<\/bdi>\)<\/span>/);
  assert.doesNotMatch(hostile, /<img/);

  const own = caption({ title: 'Your microphone' });
  assert.match(own, /Your microphone/);
  assert.doesNotMatch(own, /<bdi>|call-stats-device/);
});

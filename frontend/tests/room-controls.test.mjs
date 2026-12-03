import assert from 'node:assert/strict';
import { after, before, test } from 'node:test';
import { createServer } from 'vite';

let vite;
let render;
let MemberList;
let RoomList;
let Menu;
let Message;
let Timeline;
let RoomOrganisation;
let RoomGroups;
let createRawSnippet;

before(async () => {
  // A cache of its own: test files run in parallel (see views.test.mjs).
  vite = await createServer({
    configFile: './vite.config.js',
    cacheDir: 'node_modules/.vite-tests/room-controls',
    optimizeDeps: { noDiscovery: true },
    ssr: { optimizeDeps: { noDiscovery: true } },
    server: { middlewareMode: true, hmr: false, ws: false },
    appType: 'custom'
  });
  ({ default: MemberList } = await vite.ssrLoadModule('/src/MemberList.svelte'));
  ({ default: RoomList } = await vite.ssrLoadModule('/src/RoomList.svelte'));
  ({ default: Menu } = await vite.ssrLoadModule('/src/Menu.svelte'));
  ({ default: Message } = await vite.ssrLoadModule('/src/Message.svelte'));
  ({ default: Timeline } = await vite.ssrLoadModule('/src/Timeline.svelte'));
  ({ default: RoomOrganisation } = await vite.ssrLoadModule('/src/RoomOrganisation.svelte'));
  ({ default: RoomGroups } = await vite.ssrLoadModule('/src/RoomGroups.svelte'));
  ({ render } = await vite.ssrLoadModule('svelte/server'));
  ({ createRawSnippet } = await vite.ssrLoadModule('svelte'));
});

after(async () => {
  await vite?.close();
});

const hostile = '<img src=x onerror=alert(1)>';
const shown = (html) => html.replace(/<!--.*?-->/g, '');
const row = (userId, trust, extra = {}) => ({ userId, name: null, trust, own: false, invited: false, ...extra });
const members = (props) =>
  shown(
    render(MemberList, {
      props: { onverify() {}, onmessage() {}, oncancelask() {}, onretry() {}, ...props }
    }).body
  );

test('GIVEN room members WHEN listed THEN each unverified person has a Verify icon and each verified person a verified icon', () => {
  const html = members({
    rows: [
      row('@me:s', 'verified', { own: true }),
      row('@amy:s', 'unverified', { name: hostile }),
      row('@bob:s', 'verified'),
      row('@cat:s', 'changed'),
      row('@dan:s', 'no_identity'),
      row('@eve:s', 'unknown')
    ],
    canVerify: true
  });
  assert.doesNotMatch(html, /<img/, 'names are escaped');
  assert.match(html, /<bdi class="member-name">&lt;img src=x onerror=alert\(1\)><\/bdi>/);
  assert.equal((html.match(/class="icon-action member-verify"/g) ?? []).length, 1, 'only the unverified person');
  assert.match(html, /<span class="visually-hidden">Verify <bdi>&lt;img src=x onerror=alert\(1\)><\/bdi><\/span>/);
  assert.match(html, /aria-hidden="true">Verify<\/span>/, 'the label is a tooltip');
  assert.match(html, /class="member-mark verified" role="img" aria-label="Verified"/);
  assert.match(html, /class="member-mark changed" role="img" aria-label="Identity changed"/);
  assert.match(html, /class="member-mark no_identity" role="img" aria-label="Has not set up encryption"/);
  assert.equal((html.match(/member-mark verified/g) ?? []).length, 1, 'own and unknown trust show no verified icon');
  assert.match(html, /<span class="member-own">You<\/span>/);
  assert.doesNotMatch(html, /Verify this device to verify other people/);
});

test('GIVEN the member panel WHEN it can collapse THEN its heading has a Hide members button, and none without the callback', () => {
  const collapsible = members({ rows: [row('@amy:s', 'verified')], oncollapse() {} });
  assert.match(collapsible, /<div class="member-heading"><h2 id="members-heading">/);
  assert.match(collapsible, /<span class="action-anchor tip-start"><button type="button" class="icon-action[^"]*"[^>]*>/);
  assert.match(collapsible, /aria-hidden="true">Hide members<\/span>/);
  const fixed = members({ rows: [row('@amy:s', 'verified')] });
  assert.doesNotMatch(fixed, /Hide members/);
  assert.match(fixed, /id="members-heading"/, 'the heading still names the panel');
});

test('GIVEN this device is not verified, or a verification runs WHEN members are listed THEN Verify is disabled', () => {
  const unverifiedDevice = members({ rows: [row('@amy:s', 'unverified')], canVerify: false });
  assert.match(unverifiedDevice, /class="icon-action member-verify" disabled/);
  assert.match(unverifiedDevice, /Verify this device to verify other people\./);
  const busy = members({ rows: [row('@amy:s', 'unverified')], canVerify: true, verifying: true });
  assert.match(busy, /class="icon-action member-verify" disabled/);
});

test('GIVEN a member with no direct conversation WHEN Verify was pressed THEN the panel offers to start one, with its failure', () => {
  const html = members({
    rows: [row('@amy:s', 'unverified', { name: hostile }), row('@bob:s', 'unverified')],
    canVerify: true,
    asking: '@amy:s',
    messageFailure: 'The conversation could not be started.'
  });
  assert.equal((html.match(/class="member-ask"/g) ?? []).length, 1);
  assert.match(html, /Start one with <bdi>&lt;img src=x onerror=alert\(1\)><\/bdi>, then verify them there\./);
  assert.match(html, />Start conversation<\/button>/);
  assert.match(html, /role="alert">The conversation could not be started\./);
  assert.match(members({ rows: [row('@amy:s', 'unverified')], asking: '@amy:s', messageBusy: true }), /disabled[^>]*>Opening…/);
});

test('GIVEN the member list WHEN loading, failed or cut short THEN it says so', () => {
  assert.match(members({ rows: null }), /role="status">Loading members…/);
  const failed = members({ rows: null, failed: true });
  assert.match(failed, /The members could not be loaded\./);
  assert.match(failed, />Try again<\/button>/);
  assert.doesNotMatch(failed, /Loading members/);
  const cut = members({ rows: [row('@a:s', 'unverified'), row('@b:s', 'verified', { invited: true })], truncated: true });
  assert.match(cut, /<span class="member-count">2\+<\/span>/);
  assert.match(cut, /Showing the first 2 members\./);
  assert.match(cut, /<span class="member-id">Invited<\/span>/);
});

const room = (roomId, displayName) => ({ roomId, displayName, unreadCount: 0, encryption: 'encrypted', contact: null });

test('GIVEN rooms WHEN a favourite action is given THEN each room has a star toggle with a stable name and a tooltip', () => {
  const html = shown(
    render(RoomList, {
      props: {
        rooms: [room('!a:s', hostile), room('!b:s', 'Plain')],
        truncated: false,
        selected: null,
        preferences: [{ roomId: '!a:s', favourite: true, section: null }],
        onselect() {},
        onfavourite() {}
      }
    }).body
  );
  assert.doesNotMatch(html, /<img/);
  assert.equal((html.match(/favourite-toggle/g) ?? []).length, 2);
  assert.match(html, /aria-pressed="true"><svg class="icon filled"[\s\S]*?<span class="visually-hidden">Favourite <bdi>&lt;img/);
  assert.match(html, /aria-hidden="true">Remove from favourites</);
  assert.match(html, /aria-pressed="false"><svg class="icon "[\s\S]*?<span class="visually-hidden">Favourite <bdi>Plain<\/bdi>/);
  assert.match(html, /aria-hidden="true">Add to favourites</);
  // The star is a sibling of the room button, never nested in it.
  assert.doesNotMatch(html, /class="room-row"[^]*?<button[^]*?<\/button>\s*<\/button>/);
});

test('GIVEN rooms WHEN no favourite action is given or a change is saving THEN no star shows, or the stars are disabled', () => {
  const props = { rooms: [room('!a:s', 'A')], truncated: false, selected: null, onselect() {} };
  assert.doesNotMatch(render(RoomList, { props }).body, /favourite-toggle/);
  assert.match(render(RoomList, { props: { ...props, onfavourite() {}, favouriteBusy: true } }).body, /favourite-toggle" disabled/);
});

test('GIVEN a closed menu WHEN rendered THEN the icon trigger is a labelled menu button and no commands are in the page', () => {
  const html = shown(
    render(Menu, { props: { id: 'room-menu', label: 'Room menu', items: [{ label: 'Room settings', onselect() {} }] } }).body
  );
  assert.match(html, /<button id="room-menu-button" type="button" class="icon-button menu-trigger" aria-haspopup="menu" aria-expanded="false">/);
  assert.match(html, /<span class="visually-hidden">Room menu<\/span>/);
  assert.match(html, /aria-hidden="true">Room menu<\/span>/);
  assert.doesNotMatch(html, /role="menu"/);
  assert.doesNotMatch(html, /Room settings/);
});

test('GIVEN a message WHEN its actions show THEN each is an icon with its label as a tooltip and the sender in its name', () => {
  const html = shown(
    render(Message, {
      props: {
        name: hostile,
        body: 'hello',
        onreact() {},
        onreply() {},
        onedit() {},
        ondelete() {},
        onpin() {},
        onreport() {}
      }
    }).body
  );
  assert.doesNotMatch(html, /<img/);
  const actions = [
    ['React', 'React to <bdi>&lt;img src=x onerror=alert\\(1\\)><\\/bdi>'],
    ['Reply', 'Reply to <bdi>&lt;img src=x onerror=alert\\(1\\)><\\/bdi>'],
    ['Edit', 'Edit your message'],
    ['Delete', 'Delete your message'],
    ['Pin message', 'Pin message from <bdi>&lt;img src=x onerror=alert\\(1\\)><\\/bdi>'],
    ['Report message', 'Report message from <bdi>&lt;img src=x onerror=alert\\(1\\)><\\/bdi>']
  ];
  for (const [tip, name] of actions) {
    assert.match(html, new RegExp(`<span class="visually-hidden">${name}</span></button> <span class="action-tip" aria-hidden="true">${tip}</span>`), tip);
  }
  assert.match(html, /aria-expanded="false"><svg/, 'React says whether the quick reactions are open');
  assert.doesNotMatch(html, /class="link"/, 'no text buttons');
});

test('GIVEN a message without action handlers WHEN rendered THEN no action bar shows', () => {
  assert.doesNotMatch(render(Message, { props: { name: '@a:s', body: 'hi' } }).body, /message-actions/);
});

test('GIVEN images, files and notices WHEN pin and report are offered THEN they are icons, and a notice cannot be pinned', () => {
  const html = shown(
    render(Timeline, {
      props: {
        title: 'Room',
        roomId: '!r:s',
        items: [
          { kind: 'image', event_id: '$i', sender: '@img:s', origin_server_ts: 0, name: 'a.png', size: 1, width: 1, height: 1, encrypted: true },
          { kind: 'file', event_id: '$f', sender: '@file:s', origin_server_ts: 0, name: 'a.txt', size: 1, encrypted: true },
          { kind: 'notice', event_id: '$n', sender: '@b:s', notice: 'undecryptable', origin_server_ts: 0 },
          { kind: 'notice', event_id: '$own', sender: '@me:s', notice: 'undecryptable', origin_server_ts: 0 }
        ],
        hasOlder: false,
        loading: false,
        error: null,
        onolder() {},
        onpin() {},
        onreport() {},
        ownUserId: '@me:s'
      }
    }).body
  );
  assert.equal((html.match(/class="item-actions"/g) ?? []).length, 4);
  for (const sender of ['@img:s', '@file:s']) {
    assert.match(html, new RegExp(`<span class="visually-hidden">Pin message from <bdi>${sender}</bdi></span>`), sender);
    assert.match(html, new RegExp(`<span class="visually-hidden">Report message from <bdi>${sender}</bdi></span>`), sender);
  }
  assert.doesNotMatch(html, /Pin message from <bdi>@b:s/, 'a notice cannot be pinned');
  assert.equal((html.match(/<span class="visually-hidden">Report message from <bdi>@b:s<\/bdi>/g) ?? []).length, 1);
  assert.doesNotMatch(html, /Report message from <bdi>@me:s/, 'own events cannot be reported');
});

test('GIVEN an image with reactions WHEN rendered THEN its bar offers React and its reactions show under it', () => {
  const items = [
    { kind: 'image', event_id: '$i', sender: '@img:s', origin_server_ts: 0, name: 'a.png', size: 1, width: 1, height: 1, encrypted: true },
    { kind: 'file', event_id: '$f', sender: '@file:s', origin_server_ts: 0, name: 'a.txt', size: 1, encrypted: true },
    { kind: 'reaction', event_id: '$r1', sender: '@me:s', reacts_to: '$i', key: '<b>bold</b>', origin_server_ts: 0 },
    { kind: 'reaction', event_id: '$r2', sender: '@a:s', reacts_to: '$i', key: '👍', origin_server_ts: 0 },
    { kind: 'reaction', event_id: '$r3', sender: '@b:s', reacts_to: '$i', key: '👍', origin_server_ts: 0 }
  ];
  const props = { title: 'Room', roomId: '!r:s', items, hasOlder: false, loading: false, error: null, onolder() {}, onreply() {}, ownUserId: '@me:s' };
  const html = shown(render(Timeline, { props: { ...props, onreact() {}, onunreact() {} } }).body);
  assert.equal((html.match(/React to <bdi>@img:s<\/bdi>/g) ?? []).length, 1, 'the image offers React');
  assert.doesNotMatch(html, /React to <bdi>@file:s/, 'a file does not');
  assert.ok(html.indexOf('React to <bdi>@img:s') < html.indexOf('Reply to <bdi>@img:s'), 'React comes before Reply, as on text');
  assert.doesNotMatch(html, /Quick reactions/, 'the quick reactions start closed');
  assert.doesNotMatch(html, /<b>bold/);
  assert.match(html, /aria-pressed="false"[^>]*><bdi>👍<\/bdi> <span class="count">2<\/span>/, 'the most used first');
  assert.match(html, /aria-pressed="true"[^>]*><bdi>&lt;b>bold&lt;\/b><\/bdi> <span class="count">1<\/span>/, 'our own pressed');
  assert.ok(html.indexOf('<bdi>👍</bdi>') < html.indexOf('<bdi>&lt;b>bold'));

  const without = shown(render(Timeline, { props }).body);
  assert.doesNotMatch(without, /React to/, 'no React where reacting is not offered');
  assert.match(without, /disabled=""[^>]*><bdi>👍<\/bdi> <span class="count">2<\/span>/, 'the reactions still show');
});

test('GIVEN this account and others in a room WHEN the timeline renders THEN only this account\'s items are marked own', () => {
  // Two-tone draws `own` items as bubbles on the right, without a name or
  // picture (style.css), so the mark must follow the sender exactly.
  const items = [
    { kind: 'message', event_id: '$mine', sender: '@me:s', body: 'mine', origin_server_ts: 0, reply_to: null },
    { kind: 'message', event_id: '$theirs', sender: '@b:s', body: 'theirs', origin_server_ts: 1, reply_to: null },
    { kind: 'message', event_id: '$near', sender: '@me:s2', body: 'near', origin_server_ts: 2, reply_to: null },
    { kind: 'notice', event_id: '$note', sender: '@me:s', notice: 'undecryptable', origin_server_ts: 3 }
  ];
  const marks = (ownUserId) => {
    const html = shown(
      render(Timeline, {
        props: { title: 'Room', roomId: '!r:s', items, hasOlder: false, loading: false, error: null, onolder() {}, ownUserId }
      }).body
    );
    return Object.fromEntries(
      [...html.matchAll(/<li data-event-id="([^"]+)"([^>]*)>/g)].map(([, id, attributes]) => [
        id,
        /\bclass="[^"]*\bown\b/.test(attributes)
      ])
    );
  };
  assert.deepEqual(marks('@me:s'), { $mine: true, $theirs: false, $near: false, $note: true });
  // Before the account's ID is known, nothing is own.
  assert.deepEqual(marks(null), { $mine: false, $theirs: false, $near: false, $note: false });
});

test('GIVEN a favourite change is saving WHEN the header star and the room-group dialog show THEN both wait for it', () => {
  const header = render(Timeline, {
    props: { title: 'Room', items: [], hasOlder: false, loading: false, error: null, onolder() {}, onfavourite() {}, favouriteBusy: true }
  }).body;
  assert.match(header, /class="icon-action favourite-toggle" disabled/);
  const section = (favouriteSaving) =>
    render(RoomOrganisation, {
      props: { roomId: '!r:s', preferences: [], favouriteSaving, onchanged() {}, onclose() {} }
    }).body;
  assert.match(section(true), /<button type="submit" class="secondary" disabled/);
  assert.doesNotMatch(section(false), /<button type="submit" class="secondary" disabled/);
});

test('GIVEN a room menu WHEN the header shows THEN the menu renders at the end of the header', () => {
  const menu = createRawSnippet(() => ({ render: () => '<button type="button" id="menu-probe">Room menu</button>' }));
  const html = shown(render(Timeline, {
    props: { title: 'Room', items: [], hasOlder: false, loading: false, error: null, onolder() {}, menu }
  }).body);
  assert.match(html, /<span class="header-end"><button type="button" id="menu-probe">Room menu<\/button><\/span>\s*<\/header>/);
});

const groupRoom = (roomId, displayName = null) => ({ roomId, displayName, unreadCount: 0, encryption: 'encrypted', contact: null });
const groupsDialog = (props) =>
  shown(render(RoomGroups, { props: { onchanged() {}, onbusy() {}, onclose() {}, ...props } }).body);

test('GIVEN saved groups WHEN the room-groups dialog shows THEN each group is listed once as inert text with its joined-room count', () => {
  const html = groupsDialog({
    rooms: [groupRoom('!a:s', 'A'), groupRoom('!b:s', 'B'), groupRoom('!c:s', 'C')],
    preferences: [
      { roomId: '!a:s', favourite: false, section: hostile },
      { roomId: '!b:s', favourite: true, section: hostile },
      { roomId: '!c:s', favourite: false, section: 'Work' },
      { roomId: '!stale:s', favourite: false, section: 'Work' }
    ]
  });
  assert.match(html, /aria-label="Room groups"/);
  assert.doesNotMatch(html, /<img/, 'group names are escaped');
  assert.match(html, /<bdi>&lt;img src=x onerror=alert\(1\)><\/bdi> <span class="note">\(2 rooms\)<\/span>/);
  assert.match(html, /<bdi>Work<\/bdi> <span class="note">\(1 room\)<\/span>/, 'rooms outside the room list are not counted');
  assert.equal((html.match(/>Edit rooms</g) ?? []).length, 2);
  assert.equal((html.match(/>Remove group</g) ?? []).length, 2);
  assert.match(html, /<button type="button" class="primary">New group<\/button>/);
});

test('GIVEN no groups, or a favourite change saving WHEN the room-groups dialog shows THEN it says so, or its controls wait', () => {
  const empty = groupsDialog({ rooms: [groupRoom('!a:s')], preferences: [] });
  assert.match(empty, /No groups yet\./);
  const waiting = groupsDialog({
    rooms: [groupRoom('!a:s')], preferences: [{ roomId: '!a:s', favourite: false, section: 'Work' }], favouriteSaving: true
  });
  assert.match(waiting, /<button type="button" class="secondary" disabled="">Edit rooms<\/button>/);
  assert.match(waiting, /<button type="button" class="secondary" disabled="">Remove group<\/button>/);
  assert.match(waiting, /<button type="button" class="primary" disabled="">New group<\/button>/);
});

test('GIVEN existing groups WHEN the room-group dialog shows THEN it offers their names as suggestions', () => {
  const html = shown(render(RoomOrganisation, {
    props: {
      roomId: '!r:s', onchanged() {}, onclose() {},
      preferences: [{ roomId: '!x:s', favourite: false, section: 'Work' }, { roomId: '!y:s', favourite: false, section: hostile }]
    }
  }).body);
  assert.match(html, /aria-label="Room group"/);
  assert.match(html, /list="room-section-groups"/);
  assert.match(html, /<datalist id="room-section-groups"><option value="&lt;img src=x onerror=alert\(1\)>"><\/option><option value="Work"><\/option><\/datalist>/);
  assert.doesNotMatch(html, /<img/);
});

test('GIVEN members with presence WHEN listed THEN each known status is a labelled dot on the picture, and none shows otherwise', () => {
  const html = members({
    rows: [
      row('@amy:s', 'verified', { presence: 'online' }),
      row('@bob:s', 'verified', { presence: 'unavailable' }),
      row('@cat:s', 'verified', { presence: 'offline' }),
      row('@dan:s', 'verified', { presence: null }),
      row('@eve:s', 'verified', { presence: '<b>online</b>' })
    ]
  });
  assert.match(html, /<span class="presence-avatar"><span class="avatar small [^"]*" aria-hidden="true">[^<]*<\/span> <span class="presence-mark online" role="img" aria-label="Online" title="Online"><\/span>/);
  assert.match(html, /class="presence-mark unavailable" role="img" aria-label="Away" title="Away"/);
  assert.match(html, /class="presence-mark offline" role="img" aria-label="Offline" title="Offline"/);
  assert.equal((html.match(/presence-mark/g) ?? []).length, 3, 'nothing for an unknown status');
  assert.doesNotMatch(html, /<b>/);
});

test('GIVEN a menu with trigger content WHEN it renders THEN that content is the button, its label the accessible name, and no tip shows', () => {
  const html = shown(
    render(Menu, {
      props: {
        id: 'presence-menu',
        label: 'Your presence: Away',
        items: [{ label: 'Away', checked: true, onselect() {} }],
        side: 'above',
        trigger: createRawSnippet(() => ({ render: () => '<span class="presence-text">Away</span>' }))
      }
    }).body
  );
  assert.match(html, /<button id="presence-menu-button" type="button" class="text-menu-trigger menu-trigger" aria-label="Your presence: Away" aria-haspopup="menu" aria-expanded="false"[^>]*><span class="presence-text">Away<\/span><\/button>/);
  assert.doesNotMatch(html, /action-tip/);
  const plain = shown(render(Menu, { props: { id: 'm', label: 'More', items: [] } }).body);
  assert.match(plain, /class="icon-button menu-trigger"/);
  assert.doesNotMatch(plain, /aria-label=/, 'an icon trigger is named by its hidden text');
  assert.match(plain, /<span class="action-tip"[^>]*>More<\/span>/);
});

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { CallWindowOpener, callGrid, callPlace, SelfClose, statsStayOpen } from '../src/callWindow.ts';
import {
  DEVICE_CHANGE_TEXT,
  DEVICE_TEST_LABEL,
  IDLE_CALL,
  IDLE_DEVICE_TEST,
  deviceKey,
  deviceTestActive,
  deviceTestText,
  levelMap,
  parseLevels
} from '../src/calls.ts';

const person = (userId, deviceId, more = {}) => ({
  userId,
  deviceId,
  speaking: false,
  reachable: true,
  keyed: true,
  sharing: false,
  muted: false,
  deafened: false,
  ...more
});

test('GIVEN a call with cameras on and off WHEN the grid is made THEN every device has a cell, with its tile or a placeholder', () => {
  const status = {
    ...IDLE_CALL,
    phase: 'active',
    muted: true,
    deafened: true,
    participants: [person('@a:s', 'A', { speaking: true }), person('@b:s', 'B', { muted: true, deafened: true })],
    video: [
      { tile: 0, participant: null, own: true, stream: 1 },
      { tile: 2, participant: { userId: '@a:s', deviceId: 'A' }, own: false, stream: 3 },
      { tile: 5, participant: { userId: '@b:s', deviceId: 'B' }, own: false, stream: 4 }
    ]
  };
  const cells = callGrid(status);
  assert.deepEqual(
    cells.map((cell) => [cell.own, cell.userId, cell.tile, cell.screen, cell.muted, cell.deafened, cell.speaking]),
    [
      [true, null, 0, false, true, true, false],
      [false, '@a:s', 2, false, false, false, true],
      // B shares a screen but has no camera: a placeholder, then the screen.
      [false, '@b:s', null, false, true, true, false],
      [false, '@b:s', 5, true, false, false, false]
    ]
  );
  assert.equal(new Set(cells.map((cell) => cell.key)).size, cells.length, 'keys are unique');
});

test('GIVEN a call with no video WHEN the grid is made THEN you and each device show placeholders', () => {
  const cells = callGrid({ ...IDLE_CALL, phase: 'active', participants: [person('@a:s', 'A')] });
  assert.deepEqual(cells.map((cell) => cell.tile), [null, null]);
  // A device's cell has the key that the roster and the tiles use.
  assert.equal(cells[1].key, deviceKey('@a:s', 'A'));
});

test('GIVEN level lists WHEN parsed THEN only bounded lists pass, and a device left out is silent', () => {
  const bob = { userId: '@bob:s', deviceId: 'B', level: 30 };
  assert.deepEqual(parseLevels([bob]), [bob]);
  assert.deepEqual(parseLevels([]), []);
  for (const bad of [
    null,
    {},
    [null],
    [{ ...bob, level: -1 }],
    [{ ...bob, level: 2.5 }],
    [{ ...bob, deviceId: 7 }],
    [{ userId: '@bob:s', level: 1 }],
    [{ ...bob, userId: 'é'.repeat(128) }],
    Array(33).fill(bob)
  ]) {
    assert.equal(parseLevels(bad), null, JSON.stringify(bad)?.slice(0, 60));
  }
  const map = levelMap([bob]);
  assert.equal(map.get(deviceKey('@bob:s', 'B')), 30);
  assert.equal(map.get(deviceKey('@carol:s', 'C')), undefined);
  // The key keeps the two IDs apart: no ID can stand for another pair.
  assert.notEqual(deviceKey('@a:s', 'B/C'), deviceKey('@a:s/B', 'C'));
});

test('GIVEN each device test state THEN only the newest test has a text, and every state has one', () => {
  assert.equal(deviceTestText(IDLE_DEVICE_TEST, 'microphone'), '');
  for (const state of ['starting', 'running', 'done', 'not_found', 'denied', 'unsupported', 'unavailable', 'in_call', 'failed']) {
    for (const kind of ['microphone', 'speaker', 'camera']) {
      const status = { test: kind, state, stream: 0 };
      assert.notEqual(deviceTestText(status, kind), '', `${kind} ${state}`);
      assert.equal(deviceTestText(status, kind === 'camera' ? 'speaker' : 'camera'), '');
      assert.equal(deviceTestActive(status, kind), state === 'starting' || state === 'running');
    }
  }
  assert.match(deviceTestText({ test: 'microphone', state: 'running', stream: 0 }, 'microphone'), /meter/);
  assert.match(deviceTestText({ test: 'speaker', state: 'running', stream: 0 }, 'speaker'), /tone/);
  assert.match(deviceTestText({ test: 'camera', state: 'denied', stream: 0 }, 'camera'), /privacy/);
  // The camera reports a privacy block as unavailable, so its text names both.
  const camera = deviceTestText({ test: 'camera', state: 'unavailable', stream: 0 }, 'camera');
  assert.match(camera, /another app/i);
  assert.match(camera, /privacy/);
  assert.doesNotMatch(deviceTestText({ test: 'microphone', state: 'unavailable', stream: 0 }, 'microphone'), /privacy/);
  assert.deepEqual(Object.keys(DEVICE_TEST_LABEL), ['microphone', 'speaker', 'camera']);
  assert.deepEqual(Object.keys(DEVICE_CHANGE_TEXT).sort(), ['failed', 'kept', 'not_found', 'unsupported']);
  // Only a change that may have stopped the sound asks to rejoin.
  assert.doesNotMatch(DEVICE_CHANGE_TEXT.kept, /rejoin/);
  assert.match(DEVICE_CHANGE_TEXT.failed, /rejoin/);
});

test('GIVEN a call the window saw WHEN it ends THEN the window closes after the delay, unless it is brought to the front first', (context) => {
  context.mock.timers.enable({ apis: ['setTimeout'] });
  let closes = 0;
  const close = new SelfClose(() => (closes += 1), 4000);

  // No call seen: nothing closes.
  close.status(false);
  context.mock.timers.tick(5000);
  assert.equal(closes, 0);

  // A call that ends closes the window after the delay, once.
  close.status(true);
  close.status(false);
  close.status(false);
  context.mock.timers.tick(3999);
  assert.equal(closes, 0);
  context.mock.timers.tick(1);
  assert.equal(closes, 1);

  // Brought to the front during the delay: it stays, also after more
  // status reads.
  close.status(true);
  close.status(false);
  context.mock.timers.tick(2000);
  close.shown();
  close.status(false);
  context.mock.timers.tick(10000);
  assert.equal(closes, 1);

  // Focus during the call does not stop the close after it.
  close.status(true);
  close.shown();
  close.status(false);
  context.mock.timers.tick(4000);
  assert.equal(closes, 2);

  // A new call during the delay keeps the window.
  close.status(true);
  close.status(false);
  close.status(true);
  context.mock.timers.tick(10000);
  assert.equal(closes, 2);
  close.stop();
});

test('GIVEN a window whose first status is an ended call WHEN it reads it THEN it closes after the delay; an idle first status or a later ended one does not', (context) => {
  context.mock.timers.enable({ apis: ['setTimeout'] });
  let closes = 0;
  // Opened for a call that ended before the first read.
  const late = new SelfClose(() => (closes += 1), 4000);
  late.status(false, true);
  context.mock.timers.tick(4000);
  assert.equal(closes, 1);

  // Opened by hand with no call: it stays.
  const idle = new SelfClose(() => (closes += 1), 4000);
  idle.status(false, false);
  idle.status(false, true);
  context.mock.timers.tick(10000);
  assert.equal(closes, 1, 'only the first status counts');

  // Brought to the front during the delay: a later ended status does not
  // arm it again.
  const kept = new SelfClose(() => (closes += 1), 4000);
  kept.status(false, true);
  kept.shown();
  kept.status(false, true);
  context.mock.timers.tick(10000);
  assert.equal(closes, 1);
});

// Opens that the test settles by hand, in the order it chooses.
function opener() {
  const opens = [];
  const reports = [];
  const calls = new CallWindowOpener(
    () =>
      new Promise((resolve, reject) => {
        opens.push({ resolve, reject });
      }),
    (failed) => reports.push(failed)
  );
  return { calls, opens, reports };
}
const settled = () => new Promise((resolve) => setTimeout(resolve, 0));

test('GIVEN a call window open WHEN it fails and a later open works THEN the main window shows the call, then stops', async () => {
  const { calls, opens, reports } = opener();
  calls.open();
  opens[0].reject('unavailable');
  await settled();
  assert.deepEqual(reports, [true]);
  calls.open();
  opens[1].resolve();
  await settled();
  assert.deepEqual(reports, [true, false]);
});

test('GIVEN two opens WHEN the older one fails last THEN its failure counts for nothing', async () => {
  const { calls, opens, reports } = opener();
  calls.open();
  calls.open();
  opens[1].resolve();
  await settled();
  opens[0].reject('unavailable');
  await settled();
  assert.deepEqual(reports, [false]);
});

test('GIVEN two opens WHEN the older one fails while the newer one still waits THEN only the newer reply counts', async () => {
  const { calls, opens, reports } = opener();
  calls.open();
  calls.open();
  opens[0].reject('unavailable');
  await settled();
  assert.deepEqual(reports, [], 'no full bar while the newer open runs');
  opens[1].resolve();
  await settled();
  assert.deepEqual(reports, [false]);

  // The same with a newer open that fails: its own failure counts.
  const second = opener();
  second.calls.open();
  second.calls.open();
  second.opens[0].reject('unavailable');
  await settled();
  assert.deepEqual(second.reports, []);
  second.opens[1].reject('unavailable');
  await settled();
  assert.deepEqual(second.reports, [true]);
});

test('GIVEN two opens WHEN the newer one fails after the older one worked THEN the window counts as open', async () => {
  const { calls, opens, reports } = opener();
  calls.open();
  calls.open();
  opens[0].resolve();
  await settled();
  opens[1].reject('unavailable');
  await settled();
  assert.deepEqual(reports, [false]);
});

test('GIVEN two opens WHEN the newer one fails first and the older one works last THEN the window counts as open', async () => {
  const { calls, opens, reports } = opener();
  calls.open();
  calls.open();
  opens[1].reject('unavailable');
  await settled();
  opens[0].resolve();
  await settled();
  assert.deepEqual(reports, [true, false]);
});

test('GIVEN an open that waits WHEN the call ends THEN neither its failure nor its success counts', async () => {
  const { calls, opens, reports } = opener();
  calls.open();
  calls.open();
  calls.forget();
  opens[0].resolve();
  opens[1].reject('unavailable');
  await settled();
  assert.deepEqual(reports, []);
  // The next call's open counts again.
  calls.open();
  opens[2].reject('unavailable');
  await settled();
  assert.deepEqual(reports, [true]);
});

test('GIVEN an open that throws at once WHEN it is asked THEN that is a failed open', async () => {
  const reports = [];
  const calls = new CallWindowOpener(
    () => {
      throw 'unavailable';
    },
    (failed) => reports.push(failed)
  );
  calls.open();
  await settled();
  assert.deepEqual(reports, [true]);
});

const inRoom = (roomId, phase) => ({ ...IDLE_CALL, phase, roomId });

for (const phase of ['joining', 'active']) {
  test(`GIVEN details open for a call in room A WHEN a ${phase} status for room B comes THEN the panel closes`, () => {
    assert.equal(statsStayOpen(inRoom('!a:s', 'active'), inRoom('!b:s', phase)), false);
  });
}

test('GIVEN details open for a call in room A WHEN its status changes within the same call THEN the panel stays open', () => {
  assert.equal(statsStayOpen(inRoom('!a:s', 'joining'), inRoom('!a:s', 'active')), true);
  assert.equal(statsStayOpen(inRoom('!a:s', 'active'), inRoom('!a:s', 'active')), true);
});

test('GIVEN details open WHEN the call ends or goes idle THEN the panel closes', () => {
  assert.equal(statsStayOpen(inRoom('!a:s', 'active'), { ...inRoom('!a:s', 'ended') }), false);
  assert.equal(statsStayOpen(inRoom('!a:s', 'active'), IDLE_CALL), false);
});

test('GIVEN an ended call in room A WHEN a new call in room A comes THEN the panel closes', () => {
  for (const phase of ['joining', 'active']) {
    assert.equal(statsStayOpen(inRoom('!a:s', 'ended'), inRoom('!a:s', phase)), false);
  }
  assert.equal(statsStayOpen(IDLE_CALL, inRoom('!a:s', 'joining')), false);
});

test('GIVEN a call WHEN the main window places it THEN it shows in its own room unless the call window holds it, and nowhere once it stops', () => {
  const call = (phase, roomId = '!call:s') => ({ ...IDLE_CALL, phase, roomId });
  // Its room is open: the call takes the chat's place, also while it joins.
  assert.equal(callPlace(call('joining'), false, '!call:s'), 'here');
  assert.equal(callPlace(call('active'), false, '!call:s'), 'here');
  // Another room, or none, is open: the call goes on behind it.
  assert.equal(callPlace(call('active'), false, '!other:s'), 'room');
  assert.equal(callPlace(call('active'), false, null), 'room');
  // The call window holds it, whichever room is open.
  assert.equal(callPlace(call('active'), true, '!call:s'), 'window');
  assert.equal(callPlace(call('joining'), true, '!other:s'), 'window');
  // No call joins or runs: the call bar alone shows an ended one.
  for (const phase of ['idle', 'ended']) {
    assert.equal(callPlace(call(phase), false, '!call:s'), 'none');
    assert.equal(callPlace(call(phase), true, '!call:s'), 'none');
  }
  // A call with no room never takes a room's place.
  assert.equal(callPlace(call('active', null), false, null), 'room');
});

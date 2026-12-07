import assert from 'node:assert/strict';
import { test } from 'node:test';
import { CallSliders } from '../src/callSliders.ts';

const deferred = () => {
  let resolve;
  let reject;
  const promise = new Promise((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
};
const flush = () => new Promise((resolve) => setImmediate(resolve));

// Sliders whose sends wait until the test ends them, in one shared order.
const setup = () => {
  const sent = [];
  const waits = [];
  const send = (kind) => (value) => {
    sent.push([kind, value]);
    const wait = deferred();
    waits.push(wait);
    return wait.promise;
  };
  const sliders = new CallSliders(send('volume'), send('gain'));
  return { sliders, sent, waits };
};

// A view that writes down what it hears.
const view = () => {
  const heard = [];
  return { heard, outcomes: { volume: (failed) => heard.push(['volume', failed]), gain: (failed) => heard.push(['gain', failed]) } };
};

test('GIVEN a view that goes while a gain waits and another is due WHEN a new view chooses a newer gain THEN one send goes at a time and the newest goes last', async () => {
  const { sliders, sent, waits } = setup();
  const first = view();
  const detachFirst = sliders.attach(first.outcomes);
  sliders.setGain(110);
  sliders.setGain(120);
  detachFirst();
  // The view comes back while 110 still waits.
  const second = view();
  sliders.attach(second.outcomes);
  assert.equal(sliders.gainDraft, 120);
  sliders.setGain(140);
  assert.deepEqual(sent, [['gain', 110]]);
  waits[0].resolve();
  await flush();
  // 120 was replaced by 140 before it could go.
  assert.deepEqual(sent, [['gain', 110], ['gain', 140]]);
  waits[1].resolve();
  await flush();
  assert.deepEqual(sent, [['gain', 110], ['gain', 140]]);
  assert.equal(sliders.gainDraft, null);
  assert.deepEqual(first.heard, []);
  assert.deepEqual(second.heard, [['gain', false]]);
});

test('GIVEN volume sends WHEN the newest fails THEN the view that shows hears the failure once, and the volume never waits for the gain', async () => {
  const { sliders, sent, waits } = setup();
  const shown = view();
  sliders.attach(shown.outcomes);
  sliders.setGain(130);
  sliders.setVolume(30);
  sliders.setVolume(60);
  // The two sliders have their own queues.
  assert.deepEqual(sent, [['gain', 130], ['volume', 30]]);
  assert.equal(sliders.volumeDraft, 60);
  waits[1].resolve();
  await flush();
  assert.deepEqual(sent.at(-1), ['volume', 60]);
  waits[2].reject(new Error('refused'));
  await flush();
  assert.equal(sliders.volumeDraft, null);
  assert.deepEqual(shown.heard, [['volume', true]]);
});

test('GIVEN sends that wait WHEN the session changes THEN nothing due is sent, the view shows the call again, and the old send reports nothing', async () => {
  const { sliders, sent, waits } = setup();
  const shown = view();
  sliders.attach(shown.outcomes);
  sliders.setVolume(30);
  sliders.setVolume(70);
  sliders.setGain(150);
  sliders.clear();
  assert.equal(sliders.volumeDraft, null);
  assert.equal(sliders.gainDraft, null);
  assert.deepEqual(shown.heard, [['volume', false], ['gain', false]]);
  waits[0].resolve();
  waits[1].reject(new Error('gone'));
  await flush();
  assert.deepEqual(sent, [['volume', 30], ['gain', 150]]);
  assert.deepEqual(shown.heard, [['volume', false], ['gain', false]]);
});

test('GIVEN two views WHEN the older lets go after the newer came THEN the newer still hears the outcome', async () => {
  const { sliders, waits } = setup();
  const older = view();
  const newer = view();
  const detachOlder = sliders.attach(older.outcomes);
  sliders.attach(newer.outcomes);
  detachOlder();
  sliders.setVolume(50);
  waits[0].resolve();
  await flush();
  assert.deepEqual(older.heard, []);
  assert.deepEqual(newer.heard, [['volume', false]]);
});

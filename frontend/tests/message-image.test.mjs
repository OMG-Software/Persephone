import assert from 'node:assert/strict';
import { test } from 'node:test';
import {
  CAPTURE_PADDING,
  CAPTURING_CLASS,
  MAX_CANVAS_AREA,
  MAX_CANVAS_SIDE,
  captureScale,
  isSkipped,
  isTransparent,
  listMarker,
  markerBaseline,
  markerPlace,
  messagePng
} from '../src/messageImage.ts';

test('GIVEN an item with text WHEN its marker baseline is found THEN it is on the line of that text', () => {
  // The text can be in a nested list that starts the item: the browser puts
  // the outer marker on that same first line.
  assert.equal(markerBaseline(40, 30, 12, 4, 20), 52);
});

test('GIVEN an item with no text WHEN its marker baseline is found THEN it is on the item first line', () => {
  // An empty bullet: top 30, half-leading (20 - 12 - 4) / 2 = 2, ascent 12.
  assert.equal(markerBaseline(null, 30, 12, 4, 20), 44);
  // A line shorter than the font: no negative half-leading.
  assert.equal(markerBaseline(null, 30, 12, 4, 10), 42);
});

test('GIVEN an ordered list WHEN its markers are made THEN they count from its start', () => {
  assert.equal(listMarker(true, null, 0, 'decimal'), '1.');
  assert.equal(listMarker(true, '3', 2, 'decimal'), '5.');
  assert.equal(listMarker(true, 'x', 1, 'decimal'), '2.', 'a start that is not a number counts from 1');
});

test('GIVEN a bullet list inside the timeline list WHEN its markers are made THEN the browser marker kind decides', () => {
  // The timeline is itself a list, so a top-level message list is "nested"
  // by its ancestors; only the computed kind tells the levels apart.
  assert.equal(listMarker(false, null, 0, 'disc'), '•');
  assert.equal(listMarker(false, null, 0, 'circle'), '◦');
  assert.equal(listMarker(false, null, 0, 'square'), '▪');
});

test('GIVEN a list with no marker style WHEN its markers are made THEN none is drawn', () => {
  assert.equal(listMarker(false, null, 0, 'none'), null);
  assert.equal(listMarker(true, '2', 0, 'none'), null);
});

test('GIVEN list items in each direction WHEN a marker is placed THEN it sits outside the inline start', () => {
  assert.deepEqual(markerPlace('ltr', 40, 200), { x: 34, align: 'right' });
  assert.deepEqual(markerPlace('rtl', 40, 200), { x: 246, align: 'left' });
});

test('GIVEN a small image WHEN scaled THEN the device scale is used up to 2', () => {
  assert.equal(captureScale(300, 100, 1), 1);
  assert.equal(captureScale(300, 100, 1.5), 1.5);
  assert.equal(captureScale(300, 100, 3), 2);
});

test('GIVEN a device scale below 1 or not a number WHEN scaled THEN the scale is 1', () => {
  assert.equal(captureScale(300, 100, 0.5), 1);
  assert.equal(captureScale(300, 100, Number.NaN), 1);
});

test('GIVEN a tall image WHEN scaled THEN the scale is reduced to fit the side limit', () => {
  const scale = captureScale(100, 12000, 2);
  assert.ok(scale !== null);
  assert.ok(scale < 1);
  assert.ok(scale * 12000 <= MAX_CANVAS_SIDE + 1e-6);
});

test('GIVEN a wide and tall image WHEN scaled THEN the canvas area stays within the limit', () => {
  const scale = captureScale(5000, 5000, 2);
  assert.ok(scale !== null);
  assert.ok(scale * 5000 * (scale * 5000) <= MAX_CANVAS_AREA + 1);
});

test('GIVEN an image that needs less than half scale WHEN scaled THEN it is refused', () => {
  assert.equal(captureScale(20000, 100, 1), null);
  assert.equal(captureScale(100, 20000, 1), null);
  assert.equal(captureScale(10000, 10000, 1), null);
});

test('GIVEN a zero, negative or infinite size WHEN scaled THEN it is refused', () => {
  assert.equal(captureScale(0, 100, 1), null);
  assert.equal(captureScale(100, -1, 1), null);
  assert.equal(captureScale(Number.POSITIVE_INFINITY, 100, 1), null);
});

test('GIVEN computed colours WHEN checked THEN only fully transparent ones are transparent', () => {
  for (const colour of [
    '',
    'transparent',
    'rgba(0, 0, 0, 0)',
    'rgba(10, 20, 30, 0)',
    'rgb(0 0 0 / 0)'
  ]) {
    assert.equal(isTransparent(colour), true, colour);
  }
  for (const colour of [
    'rgb(0, 0, 0)',
    'rgba(0, 0, 0, 0.5)',
    'rgba(0, 0, 0, 1)',
    'rgb(0 0 0 / 50%)'
  ]) {
    assert.equal(isTransparent(colour), false, colour);
  }
});

test('GIVEN elements WHEN checked THEN only data-capture="skip" is skipped, not buttons', () => {
  const element = (tag, attribute) => ({
    tagName: tag,
    getAttribute: (name) => (name === 'data-capture' ? (attribute ?? null) : null)
  });
  assert.equal(isSkipped(element('DIV', 'skip')), true);
  assert.equal(isSkipped(element('BUTTON', 'skip')), true);
  assert.equal(isSkipped(element('BUTTON')), false);
  assert.equal(isSkipped(element('BUTTON', 'keep')), false);
});

function fakeElement(width, height, log) {
  return {
    parentElement: null,
    getAttribute: () => null,
    classList: {
      add: (name) => log.push(['add', name]),
      remove: (name) => log.push(['remove', name])
    },
    getBoundingClientRect: () => ({ left: 0, top: 0, width, height })
  };
}

function fakeContext() {
  return { scale() {}, fillRect() {}, save() {}, restore() {} };
}

// Installs a fake document and getComputedStyle (every element is display:none, so nothing paints).
async function withFakeDom(canvasFactory, run) {
  const names = ['document', 'getComputedStyle'];
  const saved = names.map((name) => [name, Object.getOwnPropertyDescriptor(globalThis, name)]);
  Object.defineProperty(globalThis, 'document', {
    value: { createElement: () => canvasFactory() },
    configurable: true,
    writable: true
  });
  Object.defineProperty(globalThis, 'getComputedStyle', {
    value: () => ({ display: 'none', backgroundColor: 'transparent', visibility: 'visible' }),
    configurable: true,
    writable: true
  });
  try {
    return await run();
  } finally {
    for (const [name, descriptor] of saved) {
      if (descriptor) {
        Object.defineProperty(globalThis, name, descriptor);
      } else {
        delete globalThis[name];
      }
    }
  }
}

test('GIVEN a message larger than the limits WHEN painted THEN it rejects and removes the capturing class', async () => {
  const log = [];
  let canvases = 0;
  await withFakeDom(
    () => {
      canvases += 1;
      return {};
    },
    async () => {
      const promise = messagePng(fakeElement(40000, 100, log));
      assert.ok(promise instanceof Promise);
      await assert.rejects(promise, /too large/);
    }
  );
  assert.deepEqual(log, [
    ['add', CAPTURING_CLASS],
    ['remove', CAPTURING_CLASS]
  ]);
  assert.equal(canvases, 0);
});

test('GIVEN no 2D context WHEN painted THEN it rejects and removes the capturing class', async () => {
  const log = [];
  await withFakeDom(
    () => ({ getContext: () => null }),
    async () => {
      await assert.rejects(messagePng(fakeElement(100, 50, log)), /canvas is not available/);
    }
  );
  assert.deepEqual(log.at(-1), ['remove', CAPTURING_CLASS]);
});

test('GIVEN a canvas that cannot encode WHEN painted THEN it rejects', async () => {
  const log = [];
  await withFakeDom(
    () => ({ getContext: () => fakeContext(), toBlob: (callback) => callback(null) }),
    async () => {
      await assert.rejects(messagePng(fakeElement(100, 50, log)), /could not be encoded/);
    }
  );
  assert.deepEqual(log.at(-1), ['remove', CAPTURING_CLASS]);
});

test('GIVEN a working canvas WHEN painted THEN it sizes the canvas with padding and resolves the PNG', async () => {
  const log = [];
  const canvas = {
    getContext: () => fakeContext(),
    toBlob: (callback, type) => {
      assert.equal(type, 'image/png');
      callback(new Blob(['png'], { type }));
    }
  };
  const blob = await withFakeDom(
    () => canvas,
    () => messagePng(fakeElement(100, 50, log))
  );
  assert.equal(blob.type, 'image/png');
  assert.equal(canvas.width, 100 + 2 * CAPTURE_PADDING);
  assert.equal(canvas.height, 50 + 2 * CAPTURE_PADDING);
  assert.deepEqual(log, [
    ['add', CAPTURING_CLASS],
    ['remove', CAPTURING_CLASS]
  ]);
});

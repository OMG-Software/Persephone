import assert from 'node:assert/strict';
import { test } from 'node:test';
import {
  CAPTURE_PADDING,
  CAPTURING_CLASS,
  MAX_CANVAS_AREA,
  MAX_CANVAS_SIDE,
  MAX_TEXT_RUNS,
  captureScale,
  isSkipped,
  isTransparent,
  layoutZoom,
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

// ---------------------------------------------------------------------------------------------
// The DOM walk and the drawing, against a fake DOM and a recording canvas context.
// Only the members that src/messageImage.ts reads are faked.
// ---------------------------------------------------------------------------------------------

const PAD = CAPTURE_PADDING;
const LINE = 16;
const CHAR = 6;
const STYLE_DEFAULTS = {
  display: 'block',
  visibility: 'visible',
  backgroundColor: 'rgba(0, 0, 0, 0)',
  color: 'rgb(0, 0, 0)',
  fontStyle: 'normal',
  fontWeight: '400',
  fontSize: '16px',
  fontFamily: 'Arial',
  lineHeight: '20px',
  direction: 'ltr',
  listStyleType: 'disc',
  textDecorationLine: 'none',
  overflowX: 'visible',
  overflowY: 'visible',
  borderTopLeftRadius: '0px',
  ...borders('0px', 'none', 'rgb(0, 0, 0)')
};

function borders(width, style, colour) {
  return Object.fromEntries(
    ['Top', 'Right', 'Bottom', 'Left'].flatMap((side) => [
      [`border${side}Width`, width],
      [`border${side}Style`, style],
      [`border${side}Color`, colour]
    ])
  );
}

// An element with a box. `rects` replaces the fragment boxes of an inline element.
function node(tag, { style = {}, attrs = {}, rect, rects, children = [] } = {}) {
  const box = { left: 0, top: 0, width: 100, height: 50, ...rect };
  const element = {
    nodeType: 1,
    tagName: tag,
    parentElement: null,
    childNodes: children,
    children: children.filter((child) => child.nodeType === 1),
    style: { ...STYLE_DEFAULTS, ...style },
    getAttribute: (name) => attrs[name] ?? null,
    classList: { add() {}, remove() {} },
    getBoundingClientRect: () => box,
    getClientRects: () => rects ?? [box]
  };
  for (const child of children) {
    child.parentElement = element;
  }
  return element;
}

// A text node. Each character is CHAR wide. `place(start, end)` may return other boxes.
function text(data, { left = 0, top = 0, place } = {}) {
  const box = (start, end) => ({
    left: left + start * CHAR,
    top,
    width: (end - start) * CHAR,
    height: LINE
  });
  return {
    nodeType: 3,
    data,
    textContent: data,
    parentElement: null,
    rects: place ?? ((start, end) => [box(start, end)])
  };
}

function textsOf(root) {
  return root.childNodes.flatMap((child) => (child.nodeType === 3 ? [child] : textsOf(child)));
}

// A canvas context that records the drawing calls with the style current at each call.
function recorder(calls, metrics) {
  const state = {
    fillStyle: '',
    strokeStyle: '',
    font: '',
    textAlign: '',
    textBaseline: '',
    direction: '',
    lineWidth: 0,
    dash: []
  };
  const note = (op, extra = {}) => calls.push({ op, ...extra });
  return Object.assign(state, {
    scale: (x, y) => note('scale', { x, y }),
    save: () => note('save'),
    restore: () => note('restore'),
    clip: () => note('clip'),
    beginPath: () => {},
    closePath: () => {},
    moveTo: () => {},
    rect: (x, y, w, h) => note('rect', { x, y, w, h }),
    arcTo: (...args) => note('arcTo', { args }),
    fill: () => note('fill', { fillStyle: state.fillStyle }),
    stroke: () =>
      note('stroke', {
        strokeStyle: state.strokeStyle,
        lineWidth: state.lineWidth,
        dash: state.dash
      }),
    setLineDash: (dash) => {
      state.dash = dash;
    },
    fillRect: (x, y, w, h) => note('fillRect', { x, y, w, h, fillStyle: state.fillStyle }),
    fillText: (run, x, y) =>
      note('fillText', {
        run,
        x,
        y,
        fillStyle: state.fillStyle,
        font: state.font,
        align: state.textAlign,
        direction: state.direction
      }),
    measureText: () => metrics
  });
}

// Paints `root` and returns the recorded calls. The globals are restored afterwards.
async function paintCalls(
  root,
  {
    deviceScale = 1,
    metrics = { fontBoundingBoxAscent: 12, fontBoundingBoxDescent: 4 },
    png = messagePng
  } = {}
) {
  const names = ['document', 'getComputedStyle', 'NodeFilter', 'devicePixelRatio'];
  const saved = names.map((name) => [name, Object.getOwnPropertyDescriptor(globalThis, name)]);
  const calls = [];
  const canvas = {
    getContext: () => recorder(calls, metrics),
    toBlob: (callback, type) => callback(new Blob(['png'], { type }))
  };
  const define = (name, value) =>
    Object.defineProperty(globalThis, name, { value, configurable: true, writable: true });
  define('document', {
    createElement: () => canvas,
    createRange: () => {
      let target;
      let from = 0;
      let to = 0;
      return {
        setStart: (owner, at) => {
          target = owner;
          from = at;
        },
        setEnd: (owner, at) => {
          target = owner;
          to = at;
        },
        getClientRects: () => target.rects(from, to)
      };
    },
    createTreeWalker: (start) => {
      const queue = textsOf(start);
      return { nextNode: () => queue.shift() ?? null };
    }
  });
  define('getComputedStyle', (element) => element.style);
  define('NodeFilter', { SHOW_TEXT: 4 });
  define('devicePixelRatio', deviceScale);
  try {
    return { calls, canvas, blob: await png(root) };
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

const drawn = (calls, op) => calls.filter((call) => call.op === op);
const words = (calls) => drawn(calls, 'fillText').map((call) => call.run);
const boxes = (calls, op) => drawn(calls, op).map(({ x, y, w, h }) => [x, y, w, h]);

test('GIVEN a name and a body WHEN painted THEN each word is drawn at its box with its font and colour', async () => {
  const name = node('SPAN', {
    style: { display: 'inline', color: 'rgb(1, 2, 3)', fontWeight: '700' },
    rect: { left: 0, top: 0, width: 30, height: LINE },
    children: [text('Ann', { left: 0, top: 0 })]
  });
  const body = node('DIV', {
    style: { color: 'rgb(9, 9, 9)', fontStyle: 'italic' },
    rect: { left: 0, top: 20, width: 100, height: 30 },
    children: [text('Hi  there', { left: 0, top: 20 })]
  });
  const { calls, blob } = await paintCalls(node('DIV', { children: [name, body] }));
  assert.equal(blob.type, 'image/png');
  const runs = drawn(calls, 'fillText');
  assert.deepEqual(words(calls), ['Ann', 'Hi', 'there']);
  // The baseline is the box top plus the font ascent (12); the padding moves the origin.
  assert.deepEqual([runs[0].x, runs[0].y], [PAD, PAD + 12]);
  assert.equal(runs[0].fillStyle, 'rgb(1, 2, 3)');
  assert.equal(runs[0].font, 'normal 700 16px Arial');
  assert.deepEqual([runs[1].x, runs[1].y], [PAD, 20 + PAD + 12]);
  assert.equal(runs[1].font, 'italic 400 16px Arial');
  assert.equal(runs[1].fillStyle, 'rgb(9, 9, 9)');
  assert.equal(runs[2].x, PAD + 4 * CHAR, 'a run of spaces moves the next word');
  assert.equal(runs[2].align, 'left');
});

test('GIVEN a font with no metrics WHEN painted THEN the ascent is 0.8 of the font size', async () => {
  const metrics = { fontBoundingBoxAscent: 0, fontBoundingBoxDescent: 0 };
  const { calls } = await paintCalls(node('DIV', { children: [text('x')] }), { metrics });
  assert.equal(drawn(calls, 'fillText')[0].y, PAD + 16 * 0.8);
});

test('GIVEN a device scale of 2 WHEN painted THEN the context is scaled by it', async () => {
  const { calls } = await paintCalls(node('DIV'), { deviceScale: 2 });
  assert.deepEqual(drawn(calls, 'scale'), [{ op: 'scale', x: 2, y: 2 }]);
});

test('GIVEN a child marked skip WHEN painted THEN none of its text is drawn', async () => {
  const skipped = node('DIV', { attrs: { 'data-capture': 'skip' }, children: [text('hidden')] });
  const { calls } = await paintCalls(node('DIV', { children: [skipped, text('kept')] }));
  assert.deepEqual(words(calls), ['kept']);
});

test('GIVEN blank text WHEN painted THEN nothing is drawn for it', async () => {
  const { calls } = await paintCalls(node('DIV', { children: [text('  \n ')] }));
  assert.deepEqual(words(calls), []);
});

test('GIVEN hidden elements WHEN painted THEN they and their text are not drawn', async () => {
  const none = node('DIV', { style: { display: 'none' }, children: [text('none')] });
  const hidden = node('DIV', { style: { visibility: 'hidden' }, children: [text('hidden')] });
  const { calls } = await paintCalls(node('DIV', { children: [none, hidden, text('seen')] }));
  assert.deepEqual(words(calls), ['seen']);
});

test('GIVEN a text range with no box WHEN painted THEN the word is not drawn', async () => {
  const lost = text('gone', { place: () => [] });
  const { calls } = await paintCalls(node('DIV', { children: [lost] }));
  assert.deepEqual(words(calls), []);
});

test('GIVEN a background and a radius WHEN painted THEN a rounded fill is made in its colour', async () => {
  const root = node('DIV', {
    style: { backgroundColor: 'rgb(10, 20, 30)', borderTopLeftRadius: '8px' }
  });
  const { calls } = await paintCalls(root);
  const fills = drawn(calls, 'fill');
  assert.equal(fills.length, 1);
  assert.equal(fills[0].fillStyle, 'rgb(10, 20, 30)');
  assert.equal(drawn(calls, 'arcTo').length, 4);
});

test('GIVEN a radius above half the box WHEN painted THEN the corner is limited to half the short side', async () => {
  const root = node('DIV', {
    style: { backgroundColor: 'rgb(10, 20, 30)', borderTopLeftRadius: '99px' },
    rect: { width: 100, height: 20 }
  });
  const { calls } = await paintCalls(root);
  assert.equal(drawn(calls, 'arcTo')[0].args[4], 10);
});

test('GIVEN a square box with a background WHEN painted THEN a plain rectangle is filled', async () => {
  const root = node('DIV', { style: { backgroundColor: 'rgb(10, 20, 30)' } });
  const { calls } = await paintCalls(root);
  assert.deepEqual(boxes(calls, 'rect'), [[PAD, PAD, 100, 50]]);
  assert.equal(drawn(calls, 'fill').length, 1);
});

test('GIVEN a transparent background and no border WHEN painted THEN no box is painted', async () => {
  const { calls } = await paintCalls(node('DIV'));
  assert.deepEqual(drawn(calls, 'fill'), []);
  assert.deepEqual(drawn(calls, 'stroke'), []);
  assert.deepEqual(drawn(calls, 'rect'), []);
});

test('GIVEN four equal solid borders WHEN painted THEN one inset stroke is made', async () => {
  const root = node('DIV', { style: borders('2px', 'solid', 'rgb(5, 5, 5)') });
  const { calls } = await paintCalls(root);
  assert.deepEqual(drawn(calls, 'stroke'), [
    { op: 'stroke', strokeStyle: 'rgb(5, 5, 5)', lineWidth: 2, dash: [] }
  ]);
  assert.deepEqual(boxes(calls, 'rect'), [[PAD + 1, PAD + 1, 98, 48]]);
});

test('GIVEN dashed borders and a radius WHEN painted THEN the stroke is dashed and rounded', async () => {
  const root = node('DIV', {
    style: { ...borders('2px', 'dashed', 'rgb(5, 5, 5)'), borderTopLeftRadius: '6px' }
  });
  const { calls } = await paintCalls(root);
  assert.deepEqual(drawn(calls, 'stroke')[0].dash, [4, 3]);
  assert.equal(drawn(calls, 'arcTo')[0].args[4], 5, 'the radius shrinks by half the width');
});

test('GIVEN borders that differ WHEN painted THEN each visible side is a strip in its colour', async () => {
  const side = (name, width, colour) => ({
    [`border${name}Width`]: width,
    [`border${name}Style`]: 'solid',
    [`border${name}Color`]: colour
  });
  const root = node('DIV', {
    style: {
      ...side('Top', '3px', 'rgb(1, 1, 1)'),
      ...side('Right', '2px', 'rgb(2, 2, 2)'),
      ...side('Bottom', '4px', 'rgba(0, 0, 0, 0)'),
      ...side('Left', '5px', 'rgb(4, 4, 4)')
    }
  });
  const { calls } = await paintCalls(root);
  assert.deepEqual(drawn(calls, 'stroke'), []);
  assert.deepEqual(
    drawn(calls, 'fillRect').map(({ x, y, w, h, fillStyle }) => [fillStyle, x, y, w, h]),
    [
      ['rgb(1, 1, 1)', PAD, PAD, 100, 3],
      ['rgb(2, 2, 2)', PAD + 98, PAD, 2, 50],
      ['rgb(4, 4, 4)', PAD, PAD, 5, 50]
    ],
    'the transparent bottom side is not drawn'
  );
});

test('GIVEN borders with no width or no style WHEN painted THEN nothing is drawn for them', async () => {
  for (const style of [borders('0px', 'solid', 'red'), borders('2px', 'none', 'red')]) {
    const { calls } = await paintCalls(node('DIV', { style }));
    assert.deepEqual(drawn(calls, 'stroke').concat(drawn(calls, 'fillRect')), []);
  }
});

// "abcd": a and b on the first line, c and d on the next, 20px lower.
function wrappedWord(missing) {
  return text('abcd', {
    place: (start, end) => {
      const piece = (at) => ({
        left: (at % 2) * CHAR,
        top: at < 2 ? 0 : 20,
        width: CHAR,
        height: LINE
      });
      if (end - start === 1) {
        return start === missing ? [] : [piece(start)];
      }
      return [piece(start), piece(end - 1)];
    }
  });
}

test('GIVEN a word that wraps WHEN painted THEN each line is drawn as one run at its left', async () => {
  const { calls } = await paintCalls(node('DIV', { children: [wrappedWord(-1)] }));
  assert.deepEqual(
    drawn(calls, 'fillText').map(({ run, x, y }) => [run, x, y]),
    [
      ['ab', PAD, PAD + 12],
      ['cd', PAD, PAD + 20 + 12]
    ]
  );
});

test('GIVEN a right-to-left word that wraps WHEN painted THEN each line run is at its leftmost box', async () => {
  // The first letter of each line is the rightmost box.
  const rtl = text('abcd', {
    place: (start, end) => {
      const piece = (at) => ({
        left: at % 2 === 0 ? CHAR : 0,
        top: at < 2 ? 0 : 20,
        width: CHAR,
        height: LINE
      });
      return end - start === 1 ? [piece(start)] : [piece(start), piece(end - 1)];
    }
  });
  const { calls } = await paintCalls(node('DIV', { style: { direction: 'rtl' }, children: [rtl] }));
  assert.deepEqual(
    drawn(calls, 'fillText').map(({ run, x, y }) => [run, x, y]),
    [
      ['ab', PAD, PAD + 12],
      ['cd', PAD, PAD + 20 + 12]
    ]
  );
});

test('GIVEN a wrapped grapheme with no box WHEN painted THEN its text stays in the run', async () => {
  const { calls } = await paintCalls(node('DIV', { children: [wrappedWord(1)] }));
  assert.deepEqual(words(calls), ['ab', 'cd']);
});

test('GIVEN the width fields WHEN the layout zoom is found THEN it is the rect over the border box', () => {
  assert.equal(layoutZoom(100, { boxSizing: 'border-box', width: '100px' }), 1);
  assert.equal(layoutZoom(125, { boxSizing: 'border-box', width: '100px' }), 1.25);
  assert.equal(layoutZoom(200, { boxSizing: 'border-box', width: '100px' }), 2);
  const content = {
    boxSizing: 'content-box',
    width: '80px',
    paddingLeft: '5px',
    paddingRight: '5px',
    borderLeftWidth: '2px',
    borderRightWidth: '8px'
  };
  assert.equal(layoutZoom(100, content), 1);
  assert.equal(layoutZoom(200, content), 2);
});

test('GIVEN no usable width WHEN the layout zoom is found THEN it is 1', () => {
  assert.equal(layoutZoom(100, { boxSizing: 'border-box', width: 'auto' }), 1);
  assert.equal(layoutZoom(100, {}), 1);
  assert.equal(layoutZoom(0, { boxSizing: 'border-box', width: '100px' }), 1);
  assert.equal(layoutZoom(Number.NaN, { boxSizing: 'border-box', width: '100px' }), 1);
});

test('GIVEN a rect that is not a round multiple WHEN the layout zoom is found THEN it has three decimals', () => {
  assert.equal(layoutZoom(100.0004, { boxSizing: 'border-box', width: '75px' }), 1.333);
});

test('GIVEN a message at UI zoom 2 WHEN painted THEN lengths from style and the padding are doubled', async () => {
  const body = node('DIV', {
    rect: { left: 0, top: 0, width: 200, height: 100 },
    children: [text('hi', { left: 40, top: 30 })],
    style: {
      width: '100px',
      boxSizing: 'border-box',
      fontSize: '16px',
      borderTopLeftRadius: '4px',
      ...borders('1px', 'solid', 'rgb(5, 5, 5)')
    }
  });
  const { calls, canvas } = await paintCalls(body);
  assert.deepEqual([canvas.width, canvas.height], [200 + 4 * PAD, 100 + 4 * PAD]);
  const run = drawn(calls, 'fillText')[0];
  assert.equal(run.font, 'normal 400 32px Arial');
  // The rect positions are already zoomed; only the padding before them doubles.
  assert.deepEqual([run.x, run.y], [2 * PAD + 40, 2 * PAD + 30 + 12]);
  const stroke = drawn(calls, 'stroke')[0];
  assert.equal(stroke.lineWidth, 2);
  // The radius 8 less half the border width.
  assert.equal(drawn(calls, 'arcTo')[0].args[4], 7);
});

test('GIVEN no zoom WHEN painted THEN the font and border keep their computed sizes', async () => {
  const body = node('DIV', {
    children: [text('hi')],
    style: { width: '100px', boxSizing: 'border-box', ...borders('1px', 'solid', 'rgb(5, 5, 5)') }
  });
  const { calls, canvas } = await paintCalls(body);
  assert.deepEqual([canvas.width, canvas.height], [100 + 2 * PAD, 50 + 2 * PAD]);
  assert.equal(drawn(calls, 'fillText')[0].font, 'normal 400 16px Arial');
  assert.equal(drawn(calls, 'stroke')[0].lineWidth, 1);
});

test('GIVEN a line-through at UI zoom 2 WHEN painted THEN the line is two pixels thick', async () => {
  const struck = node('DEL', {
    style: { display: 'inline', textDecorationLine: 'line-through' },
    children: [text('out', { left: 0, top: 0 })]
  });
  const root = node('DIV', {
    rect: { left: 0, top: 0, width: 200, height: 100 },
    style: { width: '100px', boxSizing: 'border-box' },
    children: [struck]
  });
  const { calls } = await paintCalls(root);
  assert.deepEqual(boxes(calls, 'fillRect'), [[2 * PAD, 2 * PAD + LINE * 0.55, 3 * CHAR, 2]]);
});

test('GIVEN an inline element over two lines WHEN painted THEN each fragment gets its own box', async () => {
  const mark = node('SPAN', {
    style: { display: 'inline', backgroundColor: 'rgb(200, 200, 0)' },
    rect: { left: 0, top: 0, width: 100, height: 40 },
    rects: [
      { left: 50, top: 0, width: 50, height: LINE },
      { left: 0, top: 20, width: 30, height: LINE }
    ]
  });
  const { calls } = await paintCalls(node('DIV', { children: [mark] }));
  assert.deepEqual(boxes(calls, 'rect'), [
    [50 + PAD, PAD, 50, LINE],
    [PAD, 20 + PAD, 30, LINE]
  ]);
  assert.equal(drawn(calls, 'fill').length, 2);
});

test('GIVEN a block element WHEN painted THEN its bounding box is one fill', async () => {
  const block = node('DIV', {
    style: { backgroundColor: 'rgb(200, 200, 0)' },
    rects: [{ left: 0, top: 0, width: 1, height: 1 }]
  });
  const { calls } = await paintCalls(node('DIV', { children: [block] }));
  assert.deepEqual(boxes(calls, 'rect'), [[PAD, PAD, 100, 50]]);
});

test('GIVEN a line-through WHEN painted THEN it is drawn through its text and the inner text only', async () => {
  const inner = node('SPAN', { style: { display: 'inline' }, children: [text('in', { top: 0 })] });
  const struck = node('DEL', {
    style: { display: 'inline', textDecorationLine: 'line-through' },
    children: [text('out', { top: 0 }), inner]
  });
  const root = node('DIV', { children: [struck, text('plain', { top: 30 })] });
  const { calls } = await paintCalls(root);
  assert.deepEqual(boxes(calls, 'fillRect'), [
    [PAD, PAD + LINE * 0.55, 3 * CHAR, 1],
    [PAD, PAD + LINE * 0.55, 2 * CHAR, 1]
  ]);
});

test('GIVEN a clipping element WHEN painted THEN its children are drawn inside a clip', async () => {
  const clipped = node('DIV', { style: { overflowX: 'hidden' }, children: [text('in')] });
  const { calls } = await paintCalls(node('DIV', { children: [clipped] }));
  const order = calls
    .map((call) => call.op)
    .filter((op) => ['save', 'clip', 'fillText', 'restore'].includes(op));
  assert.deepEqual(order, ['save', 'clip', 'fillText', 'restore']);
});

test('GIVEN an inline element with overflow WHEN painted THEN it does not clip', async () => {
  const inline = node('SPAN', { style: { display: 'inline', overflowX: 'hidden' } });
  const { calls } = await paintCalls(node('DIV', { children: [inline] }));
  assert.deepEqual(drawn(calls, 'clip'), []);
});

// A list at left 40; each item is 200 wide and 20 high, with its text on its own line.
function list(tag, { attrs = {}, itemStyle = {}, items }) {
  return node(tag, {
    attrs,
    children: items.map((content, index) =>
      node('LI', {
        style: { display: 'list-item', ...itemStyle },
        rect: { left: 40, top: 20 * index, width: 200, height: 20 },
        children: content === null ? [] : [text(content, { left: 40, top: 20 * index })]
      })
    )
  });
}

test('GIVEN an ordered list from 3 WHEN painted THEN each item has its number before its start', async () => {
  const root = node('DIV', { children: [list('OL', { attrs: { start: '3' }, items: ['one', 'two'] })] });
  const { calls } = await paintCalls(root);
  const markers = drawn(calls, 'fillText').filter((call) => call.run.endsWith('.'));
  assert.deepEqual(
    markers.map(({ run, x, y, align, direction }) => [run, x, y, align, direction]),
    [
      ['3.', 40 + PAD - 6, PAD + 12, 'right', 'ltr'],
      ['4.', 40 + PAD - 6, 20 + PAD + 12, 'right', 'ltr']
    ]
  );
});

test('GIVEN a bullet list WHEN painted THEN each item has a bullet in the text colour', async () => {
  const root = node('DIV', {
    children: [list('UL', { itemStyle: { color: 'rgb(7, 7, 7)' }, items: ['x'] })]
  });
  const { calls } = await paintCalls(root);
  const bullet = drawn(calls, 'fillText')[0];
  assert.equal(bullet.run, '•');
  assert.equal(bullet.fillStyle, 'rgb(7, 7, 7)');
});

test('GIVEN an item with list-style none WHEN painted THEN no marker is drawn', async () => {
  const root = node('DIV', {
    children: [list('UL', { itemStyle: { listStyleType: 'none' }, items: ['x'] })]
  });
  const { calls } = await paintCalls(root);
  assert.deepEqual(words(calls), ['x']);
});

test('GIVEN a right-to-left list WHEN painted THEN the marker sits at the item right edge', async () => {
  const root = node('DIV', {
    children: [list('UL', { itemStyle: { direction: 'rtl' }, items: ['x'] })]
  });
  const { calls } = await paintCalls(root);
  const bullet = drawn(calls, 'fillText')[0];
  assert.deepEqual(
    [bullet.run, bullet.x, bullet.align, bullet.direction],
    ['•', 40 + PAD + 200 + 6, 'left', 'rtl']
  );
});

test('GIVEN an empty bullet WHEN painted THEN its marker is on the first line of the item', async () => {
  const root = node('DIV', { children: [list('UL', { items: [null] })] });
  const { calls } = await paintCalls(root);
  // Item top PAD, half-leading (20 - 12 - 4) / 2 = 2, ascent 12.
  assert.deepEqual(
    drawn(calls, 'fillText').map(({ run, y }) => [run, y]),
    [['•', PAD + 2 + 12]]
  );
});

test('GIVEN an item with no metrics and no line height WHEN painted THEN the marker uses the font size', async () => {
  const metrics = { fontBoundingBoxAscent: 0, fontBoundingBoxDescent: 0 };
  const root = node('DIV', {
    children: [list('UL', { itemStyle: { fontSize: '20px', lineHeight: 'normal' }, items: [null] })]
  });
  const { calls } = await paintCalls(root, { metrics });
  // Ascent 16, descent 4, line 1.2 * 20 = 24: half-leading (24 - 16 - 4) / 2 = 2.
  assert.equal(drawn(calls, 'fillText')[0].y, PAD + 2 + 16);
});

test('GIVEN an item that starts with blank text WHEN painted THEN the marker is on the first text line', async () => {
  const item = node('LI', {
    style: { display: 'list-item' },
    rect: { left: 40, top: 0, width: 200, height: 40 },
    children: [text('  ', { top: 0 }), text(' go', { left: 40, top: 20 })]
  });
  const root = node('DIV', { children: [node('UL', { children: [item] })] });
  const { calls } = await paintCalls(root);
  assert.deepEqual(
    drawn(calls, 'fillText').map(({ run, y }) => [run, y]),
    [
      ['•', 20 + PAD + 12],
      ['go', 20 + PAD + 12]
    ]
  );
});

test('GIVEN an item with no parent WHEN painted THEN no marker is drawn', async () => {
  const item = node('LI', { style: { display: 'list-item' }, children: [text('x')] });
  const { calls } = await paintCalls(item);
  assert.deepEqual(words(calls), ['x']);
});

test('GIVEN a transparent message in a coloured ancestor WHEN painted THEN the canvas is first filled with it', async () => {
  const root = node('DIV', { children: [text('x')] });
  const clear = node('DIV', { children: [root] });
  node('DIV', { style: { backgroundColor: 'rgb(30, 40, 50)' }, children: [clear] });
  const { calls } = await paintCalls(root);
  assert.deepEqual(calls[1], {
    op: 'fillRect',
    x: 0,
    y: 0,
    w: 100 + 2 * PAD,
    h: 50 + 2 * PAD,
    fillStyle: 'rgb(30, 40, 50)'
  });
});

test('GIVEN no coloured ancestor WHEN painted THEN the canvas stays transparent', async () => {
  const { calls } = await paintCalls(node('DIV', { children: [text('x')] }));
  assert.deepEqual(drawn(calls, 'fillRect'), []);
});

test('GIVEN more words than the text limit WHEN painted THEN it rejects and removes the capturing class', async () => {
  const log = [];
  const root = node('DIV', { children: [text('w '.repeat(MAX_TEXT_RUNS + 1))] });
  root.classList = {
    add: (name) => log.push(['add', name]),
    remove: (name) => log.push(['remove', name])
  };
  await assert.rejects(paintCalls(root), /too much text/);
  assert.deepEqual(log, [
    ['add', CAPTURING_CLASS],
    ['remove', CAPTURING_CLASS]
  ]);
});

test('GIVEN exactly the text limit WHEN painted THEN it succeeds', async () => {
  const root = node('DIV', { children: [text('w '.repeat(MAX_TEXT_RUNS))] });
  const { calls } = await paintCalls(root);
  assert.equal(drawn(calls, 'fillText').length, MAX_TEXT_RUNS);
});

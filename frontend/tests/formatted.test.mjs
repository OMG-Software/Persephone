import assert from 'node:assert/strict';
import { test } from 'node:test';
import { shownText, TEXT_DEPTH_MAX } from '../src/formatted.ts';
import { MAX_LINKS } from '../src/links.ts';

const text = (t, marks = [], link = null) => ({ kind: 'text', text: t, marks, link });
const paragraph = (...spans) => ({ kind: 'paragraph', spans });

test('GIVEN no formatted text WHEN shown THEN the plain body is used', () => {
  assert.equal(shownText(null, true), null);
  assert.equal(shownText(undefined, true), null);
  assert.equal(shownText([], true), null);
});

test('GIVEN marks out of order, repeated or unknown WHEN shown THEN each known mark shows once, in a fixed order', () => {
  const [block] = shownText([paragraph(text('x', ['code', 'strong', 'blink', 'strong', 'emphasis']))], true);
  assert.deepEqual(block, {
    kind: 'paragraph',
    pieces: [{ kind: 'text', run: { text: 'x', marks: ['strong', 'emphasis', 'code'] } }]
  });
});

test('GIVEN spans of one link and bare addresses WHEN shown THEN each link is one piece, and code never links', () => {
  const [block] = shownText(
    [
      paragraph(
        text('bold', ['strong'], 'https://example.org/a'),
        text(' rest', [], 'https://example.org/a'),
        text(' see https://example.org/b.'),
        { kind: 'break' },
        text('https://example.org/c', ['code'])
      )
    ],
    true
  );
  assert.deepEqual(block.pieces, [
    {
      kind: 'link',
      link: 'https://example.org/a',
      runs: [
        { text: 'bold', marks: ['strong'] },
        { text: ' rest', marks: [] }
      ]
    },
    { kind: 'text', run: { text: ' see ', marks: [] } },
    { kind: 'link', link: 'https://example.org/b', runs: [{ text: 'https://example.org/b', marks: [] }] },
    { kind: 'text', run: { text: '.', marks: [] } },
    { kind: 'break' },
    { kind: 'text', run: { text: 'https://example.org/c', marks: ['code'] } }
  ]);
});

test('GIVEN no way to open links WHEN shown THEN every link is text', () => {
  const [block] = shownText([paragraph(text('site', [], 'https://example.org/'), text(' https://example.org/x'))], false);
  assert.ok(block.pieces.every((piece) => piece.kind === 'text'));
});

test('GIVEN more links than a message shows WHEN shown THEN the rest stay text', () => {
  const spans = [];
  for (let n = 0; n < MAX_LINKS + 5; n += 1) {
    spans.push(text(`l${n}`, [], `https://example.org/${n}`), text(` https://example.org/bare${n} `));
  }
  const [block] = shownText([paragraph(...spans)], true);
  assert.equal(block.pieces.filter((piece) => piece.kind === 'link').length, MAX_LINKS);
});

test('GIVEN nesting at and past the depth limit WHEN shown THEN the limit shows and deeper falls back to plain text', () => {
  const nest = (depth) => {
    let blocks = [paragraph(text('deep'))];
    for (let n = 0; n < depth; n += 1) {
      blocks = n % 2 === 0 ? [{ kind: 'quote', blocks }] : [{ kind: 'list', start: null, items: [{ blocks }] }];
    }
    return blocks;
  };
  assert.notEqual(shownText(nest(TEXT_DEPTH_MAX), true), null);
  assert.equal(shownText(nest(TEXT_DEPTH_MAX + 1), true), null);
});

test('GIVEN an unknown block kind or odd numbers WHEN shown THEN the page falls back or keeps them in range', () => {
  assert.equal(shownText([{ kind: 'html', text: '<b>x</b>' }], true), null);
  const shown = shownText(
    [
      { kind: 'heading', level: 99, spans: [text('h')] },
      { kind: 'heading', level: 0, spans: [text('h')] },
      { kind: 'list', start: -4, items: [] },
      { kind: 'list', start: 3, items: [] },
      { kind: 'list', start: null, items: [] }
    ],
    true
  );
  assert.deepEqual(
    shown.map((block) => block.level ?? block.start),
    [6, 1, 1, 3, null]
  );
});

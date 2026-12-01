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

const links = (blocks) => shownText(blocks, true)[0].pieces.filter((piece) => piece.kind === 'link').map((piece) => piece.link);

test('GIVEN an address that runs on into the next span WHEN shown THEN no link is made from its first part', () => {
  // A mark inside the host: the first part would be another address.
  assert.deepEqual(links([paragraph(text('see https://exa'), text('mple.org/a', ['strong']))]), []);
  // Punctuation that looks like the end of a sentence, then more address.
  assert.deepEqual(links([paragraph(text('https://a.example.'), text('org', ['emphasis']))]), []);
  // Into a link the sender wrote.
  assert.deepEqual(links([paragraph(text('https://example.org/'), text('x', [], 'https://example.org/x'))]), [
    'https://example.org/x'
  ]);
  // Across empty spans too.
  assert.deepEqual(links([paragraph(text('https://exa'), text(''), text('mple.org'))]), []);
  // The text is all still there.
  const [block] = shownText([paragraph(text('see https://exa'), text('mple.org', ['strong']))], true);
  assert.equal(block.pieces.map((piece) => piece.run.text).join(''), 'see https://example.org');
});

test('GIVEN an address that ends where its span ends WHEN the next span does not go on with it THEN it is a link', () => {
  const address = 'https://example.org/a';
  // Sentence punctuation, a space, a break, a character no address has, or nothing.
  for (const next of [text('.'), text(') and'), text(' next'), { kind: 'break' }, text('<b>'), text('"q"')]) {
    assert.deepEqual(links([paragraph(text(address, ['strong']), next)]), [address], JSON.stringify(next));
  }
  assert.deepEqual(links([paragraph(text(`see ${address}`))]), [address]);
  // An address followed by text in its own span does not look further.
  assert.deepEqual(links([paragraph(text(`${address} and`), text('more', ['strong']))]), [address]);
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

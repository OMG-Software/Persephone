import assert from 'node:assert/strict';
import { test } from 'node:test';
import { messageText } from '../src/copyText.ts';
import { TEXT_DEPTH_MAX } from '../src/formatted.ts';

const text = (t, marks = [], link = null) => ({ kind: 'text', text: t, marks, link });
const paragraph = (...spans) => ({ kind: 'paragraph', spans });
const quote = (...blocks) => ({ kind: 'quote', blocks });
const list = (start, ...items) => ({ kind: 'list', start, items: items.map((blocks) => ({ blocks })) });

test('GIVEN no formatted text WHEN copied THEN the body is returned', () => {
  assert.equal(messageText('**a**', null), '**a**');
  assert.equal(messageText('**a**', undefined), '**a**');
  assert.equal(messageText('**a**', []), '**a**');
});

test('GIVEN marks and two paragraphs WHEN copied THEN no marks show and a blank line separates them', () => {
  const blocks = [paragraph(text('a', ['strong']), text('b', ['emphasis', 'strike']), text('c', ['code'])), paragraph(text('d'))];
  assert.equal(messageText('x', blocks), 'abc\n\nd');
});

test('GIVEN a link with another label WHEN copied THEN it reads label (address)', () => {
  const blocks = [paragraph(text('see '), text('docs', [], 'https://example.org/d'), text(' now'))];
  assert.equal(messageText('x', blocks), 'see docs (https://example.org/d) now');
});

test('GIVEN a link whose label is its address WHEN copied THEN the address shows once', () => {
  const blocks = [paragraph(text('https://example.org/a', [], 'https://example.org/a'))];
  assert.equal(messageText('x', blocks), 'https://example.org/a');
});

test('GIVEN one link split into spans with different marks WHEN copied THEN the label is joined and the address added once', () => {
  const url = 'https://example.org/a';
  const blocks = [paragraph(text('big', ['strong'], url), text(' deal', ['emphasis'], url))];
  assert.equal(messageText('x', blocks), `big deal (${url})`);
});

test('GIVEN two links in a row with different targets WHEN copied THEN each keeps its own address', () => {
  const blocks = [paragraph(text('a', [], 'https://example.org/1'), text('b', [], 'https://example.org/2'))];
  assert.equal(messageText('x', blocks), 'a (https://example.org/1)b (https://example.org/2)');
});

test('GIVEN a line break WHEN copied THEN it is a newline', () => {
  const blocks = [paragraph(text('a'), { kind: 'break' }, text('b'))];
  assert.equal(messageText('x', blocks), 'a\nb');
});

test('GIVEN a heading WHEN copied THEN it is plain text without hashes', () => {
  const blocks = [{ kind: 'heading', level: 2, spans: [text('Title')] }, paragraph(text('p'))];
  assert.equal(messageText('x', blocks), 'Title\n\np');
});

test('GIVEN a code block WHEN copied THEN the text stays exact minus one trailing newline and no fences', () => {
  assert.equal(messageText('x', [{ kind: 'code', text: '  a\n\nb\n' }]), '  a\n\nb');
  assert.equal(messageText('x', [{ kind: 'code', text: 'a\n\n' }]), 'a\n');
  assert.equal(messageText('x', [{ kind: 'code', text: 'a' }]), 'a');
});

test('GIVEN nested quotes with an empty line WHEN copied THEN each line has the prefix and empty lines have a bare mark', () => {
  const blocks = [quote(paragraph(text('a')), paragraph(text('b')), quote(paragraph(text('c'))))];
  assert.equal(messageText('x', blocks), '> a\n>\n> b\n>\n> > c');
});

test('GIVEN a bullet list WHEN copied THEN each item is one line', () => {
  const blocks = [list(null, [paragraph(text('a'))], [paragraph(text('b'))])];
  assert.equal(messageText('x', blocks), '• a\n• b');
});

test('GIVEN an ordered list from 3 WHEN copied THEN numbers count up from 3', () => {
  const blocks = [list(3, [paragraph(text('a'))], [paragraph(text('b'))])];
  assert.equal(messageText('x', blocks), '3. a\n4. b');
});

test('GIVEN an ordered list with a start that is not a safe whole number WHEN copied THEN it counts from 1', () => {
  for (const start of [-1, 1.5, Number.MAX_SAFE_INTEGER + 2]) {
    assert.equal(messageText('x', [list(start, [paragraph(text('a'))], [paragraph(text('b'))])]), '1. a\n2. b');
  }
});

test('GIVEN a nested list WHEN copied THEN it follows on the next line, indented by the marker width', () => {
  const blocks = [list(null, [paragraph(text('a')), list(7, [paragraph(text('b'))], [paragraph(text('c'))])], [paragraph(text('d'))])];
  assert.equal(messageText('x', blocks), '• a\n  7. b\n  8. c\n• d');
});

test('GIVEN a list item with two paragraphs WHEN copied THEN a blank line separates them and the second is indented', () => {
  const blocks = [list(9, [paragraph(text('a')), paragraph(text('b'))], [paragraph(text('c'))])];
  assert.equal(messageText('x', blocks), '9. a\n\n   b\n10. c');
});

test('GIVEN a rule between paragraphs WHEN copied THEN it is three em dashes', () => {
  const blocks = [paragraph(text('a')), { kind: 'rule' }, paragraph(text('b'))];
  assert.equal(messageText('x', blocks), 'a\n\n———\n\nb');
});

test('GIVEN nesting past the depth limit WHEN copied THEN the body is returned', () => {
  let blocks = [paragraph(text('deep'))];
  for (let i = 0; i <= TEXT_DEPTH_MAX; i += 1) blocks = [quote(...blocks)];
  assert.equal(messageText('the body', blocks), 'the body');
});

test('GIVEN a block kind this page does not know WHEN copied THEN the body is returned', () => {
  const blocks = [paragraph(text('a')), { kind: 'table', rows: [] }];
  assert.equal(messageText('the body', blocks), 'the body');
});

test('GIVEN bidirectional and zero-width characters WHEN copied THEN every character is kept', () => {
  // RLO, LRI, PDI, zero-width space, RLM and BOM, as escapes so that this
  // source file holds no raw bidirectional controls.
  const odd = 'a\u202Eb\u2066c\u2069d\u200Be\u200F\uFEFF';
  assert.equal(messageText('x', [paragraph(text(odd, ['strong']))]), odd);
  assert.equal(messageText('x', [{ kind: 'code', text: odd }]), odd);
});

import assert from 'node:assert/strict';
import { test } from 'node:test';
import {
  BLOCKED_MS,
  BLOCKED_TEXT,
  COPIED_LABEL,
  COPY_LABELS,
  FAILED_LABEL,
  FAILED_TEXT,
  FAILURE_MS,
  SUCCESS_MS,
  announcementFor,
  copyMessageImage,
  copyMessageText,
  feedbackFor,
  iconFor,
  labelFor
} from '../src/messageCopy.ts';

test('GIVEN no result WHEN the bar draws THEN each button has its own icon', () => {
  assert.equal(iconFor('text', null), 'copy');
  assert.equal(iconFor('markdown', null), 'markdown');
  assert.equal(iconFor('image', null), 'image');
});

test('GIVEN a result WHEN the bar draws THEN only the clicked button shows a tick or a cross', () => {
  for (const kind of ['text', 'markdown', 'image']) {
    assert.equal(iconFor(kind, feedbackFor(kind, 'copied')), 'check');
    assert.equal(iconFor(kind, feedbackFor(kind, 'failed')), 'close');
  }
  assert.equal(iconFor('image', feedbackFor('image', 'blocked')), 'close');
  assert.equal(iconFor('text', feedbackFor('image', 'copied')), 'copy');
});

function spies(overrides = {}) {
  const calls = { paint: [], write: [] };
  return {
    calls,
    options: {
      blocked: false,
      element: 'article',
      paint: (element) => {
        calls.paint.push(element);
        return Promise.resolve('png');
      },
      write: (image) => {
        calls.write.push(image);
        return Promise.resolve();
      },
      ...overrides
    }
  };
}

test('GIVEN capture is blocked WHEN copying as image THEN it neither paints nor writes', async () => {
  const { calls, options } = spies({ blocked: true });
  assert.equal(await copyMessageImage(options), 'blocked');
  assert.equal(calls.paint.length, 0);
  assert.equal(calls.write.length, 0);
});

test('GIVEN capture is allowed WHEN copying THEN write starts in the same turn with the painted image', async () => {
  const { calls, options } = spies();
  const pending = copyMessageImage(options);
  assert.deepEqual(calls.paint, ['article']);
  assert.equal(calls.write.length, 1);
  assert.equal(await calls.write[0], 'png');
  assert.equal(await pending, 'copied');
});

test('GIVEN the clipboard write rejects WHEN copying THEN the result is failed', async () => {
  const { options } = spies({ write: () => Promise.reject(new Error('denied')) });
  assert.equal(await copyMessageImage(options), 'failed');
});

test('GIVEN the clipboard write throws WHEN copying THEN the result is failed', async () => {
  const { options } = spies({
    write: () => {
      throw new Error('no clipboard');
    }
  });
  assert.equal(await copyMessageImage(options), 'failed');
});

test('GIVEN painting rejects WHEN copying THEN the result is failed', async () => {
  const { options } = spies({
    paint: () => Promise.reject(new Error('paint')),
    write: (image) => image.then(() => undefined)
  });
  assert.equal(await copyMessageImage(options), 'failed');
});

test('GIVEN no element WHEN copying THEN the result is failed and write is not called', async () => {
  for (const element of [null, undefined]) {
    const { calls, options } = spies({ element });
    assert.equal(await copyMessageImage(options), 'failed');
    assert.equal(calls.paint.length, 0);
    assert.equal(calls.write.length, 0);
  }
});

test('GIVEN a text write WHEN it succeeds or fails THEN copied or failed', async () => {
  const seen = [];
  assert.equal(await copyMessageText('hi', async (text) => void seen.push(text)), 'copied');
  assert.deepEqual(seen, ['hi']);
  assert.equal(await copyMessageText('hi', () => Promise.reject(new Error('x'))), 'failed');
});

test('GIVEN each result WHEN feedback is made THEN text and duration match', () => {
  assert.deepEqual(feedbackFor('text', 'copied'), { kind: 'text', result: 'copied', message: null, ms: SUCCESS_MS });
  assert.deepEqual(feedbackFor('markdown', 'failed'), {
    kind: 'markdown',
    result: 'failed',
    message: FAILED_TEXT,
    ms: FAILURE_MS
  });
  assert.deepEqual(feedbackFor('image', 'blocked'), {
    kind: 'image',
    result: 'blocked',
    message: BLOCKED_TEXT,
    ms: BLOCKED_MS
  });
  assert.equal(BLOCKED_TEXT, 'Copy failed: screen capture is blocked in Settings, Security.');
  assert.deepEqual([SUCCESS_MS, FAILURE_MS, BLOCKED_MS], [1500, 4000, 6000]);
});

test('GIVEN each result WHEN the status is read THEN only a success is announced, naming what was copied', () => {
  assert.equal(announcementFor(null), '');
  assert.equal(announcementFor(feedbackFor('text', 'copied')), 'Message text copied.');
  assert.equal(announcementFor(feedbackFor('markdown', 'copied')), 'Message Markdown copied.');
  assert.equal(announcementFor(feedbackFor('image', 'copied')), 'Message image copied.');
  // Failures are announced by the alert, so the status stays empty for them.
  assert.equal(announcementFor(feedbackFor('text', 'failed')), '');
  assert.equal(announcementFor(feedbackFor('image', 'blocked')), '');
});

test('GIVEN feedback on one button WHEN labels are read THEN only that button changes', () => {
  const copied = feedbackFor('text', 'copied');
  assert.equal(labelFor('text', copied), COPIED_LABEL);
  assert.equal(labelFor('markdown', copied), COPY_LABELS.markdown);
  assert.equal(labelFor('image', feedbackFor('image', 'blocked')), FAILED_LABEL);
  assert.equal(labelFor('image', null), 'Copy as image');
});

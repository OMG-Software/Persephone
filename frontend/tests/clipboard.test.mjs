import assert from 'node:assert/strict';
import { test } from 'node:test';
import { copyPng, copyText } from '../src/clipboard.ts';

function stubNavigator(clipboard) {
  const saved = Object.getOwnPropertyDescriptor(globalThis, 'navigator');
  Object.defineProperty(globalThis, 'navigator', { value: { clipboard }, configurable: true });
  return () => {
    if (saved) {
      Object.defineProperty(globalThis, 'navigator', saved);
    } else {
      delete globalThis.navigator;
    }
  };
}

function stubClipboardItem(value) {
  const had = Object.hasOwn(globalThis, 'ClipboardItem');
  const saved = globalThis.ClipboardItem;
  globalThis.ClipboardItem = value;
  return () => {
    if (had) {
      globalThis.ClipboardItem = saved;
    } else {
      delete globalThis.ClipboardItem;
    }
  };
}

class FakeItem {
  constructor(entries) {
    this.entries = entries;
  }
}

function recordingClipboard(extra = {}) {
  const calls = [];
  const clipboard = {
    calls,
    writeText: async (text) => {
      calls.push(['writeText', text]);
    },
    write: async (items) => {
      calls.push(['write', items]);
    },
    read: async () => {
      calls.push(['read']);
      return [];
    },
    readText: async () => {
      calls.push(['readText']);
      return '';
    },
    ...extra
  };
  return clipboard;
}

test('GIVEN a clipboard WHEN copyText runs THEN it writes the exact text and reads nothing', async () => {
  const clipboard = recordingClipboard();
  const restore = stubNavigator(clipboard);
  try {
    await copyText('  a *b*\né ');
    assert.deepEqual(clipboard.calls, [['writeText', '  a *b*\né ']]);
  } finally {
    restore();
  }
});

test('GIVEN no clipboard WHEN copyText runs THEN it rejects', async () => {
  const restore = stubNavigator(undefined);
  try {
    await assert.rejects(copyText('x'), /not available/);
  } finally {
    restore();
  }
});

test('GIVEN a clipboard that refuses WHEN copyText runs THEN it rejects with the cause', async () => {
  const restore = stubNavigator(
    recordingClipboard({
      writeText: async () => {
        throw new Error('denied');
      }
    })
  );
  try {
    await assert.rejects(copyText('x'), /denied/);
  } finally {
    restore();
  }
});

test('GIVEN a pending PNG WHEN copyPng is called THEN write starts before any await with that same promise', async () => {
  const clipboard = recordingClipboard();
  const restoreNav = stubNavigator(clipboard);
  const restoreItem = stubClipboardItem(FakeItem);
  try {
    const png = new Promise(() => {});
    const done = copyPng(png);
    // No await has happened yet: write must already have been called.
    assert.equal(clipboard.calls.length, 1);
    const [name, items] = clipboard.calls[0];
    assert.equal(name, 'write');
    assert.equal(items.length, 1);
    assert.ok(items[0] instanceof FakeItem);
    assert.deepEqual(Object.keys(items[0].entries), ['image/png']);
    assert.equal(items[0].entries['image/png'], png);
    await done.then(() => undefined);
    assert.ok(clipboard.calls.every(([call]) => call === 'write'));
  } finally {
    restoreItem();
    restoreNav();
  }
});

test('GIVEN no ClipboardItem WHEN copyPng runs THEN it rejects and does not call write', async () => {
  const clipboard = recordingClipboard();
  const restoreNav = stubNavigator(clipboard);
  const restoreItem = stubClipboardItem(undefined);
  try {
    await assert.rejects(copyPng(Promise.resolve(new Blob([]))), /cannot hold an image/);
    assert.deepEqual(clipboard.calls, []);
  } finally {
    restoreItem();
    restoreNav();
  }
});

test('GIVEN a failed paint WHEN copyPng rejects THEN the pending PNG is settled without an unhandled rejection', async () => {
  const restoreNav = stubNavigator(undefined);
  const restoreItem = stubClipboardItem(FakeItem);
  const unhandled = [];
  const listener = (reason) => unhandled.push(reason);
  process.on('unhandledRejection', listener);
  try {
    const png = Promise.reject(new Error('paint failed'));
    await assert.rejects(copyPng(png), /not available/);
    await new Promise((resolve) => setImmediate(resolve));
    assert.deepEqual(unhandled, []);
  } finally {
    process.off('unhandledRejection', listener);
    restoreItem();
    restoreNav();
  }
});

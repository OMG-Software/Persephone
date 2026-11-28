import assert from 'node:assert/strict';
import { test } from 'node:test';
import {
  AUTO_PICK,
  feedKeys,
  GRID_GAP,
  GRID_PICK,
  gridFit,
  keepPick,
  largeKey,
  MIN_TILE_WIDTH,
  NAME_LINE,
  selectFeed,
  showAll,
  splitFeeds
} from '../src/callView.ts';
import {
  DEVICE_SWITCH_TEXT,
  DEVICE_SAVED_TEXT,
  DEVICE_SWITCHING_TEXT,
  deviceSwitchText,
  feedLabel,
  SHOW_ALL_LABEL,
  SHOW_LARGE_LABEL
} from '../src/calls.ts';

const cameras = ['own', 'a', 'b'];
const withScreen = [...cameras, 'screen'];
const feed = (key) => ({ kind: 'feed', key });

test('GIVEN no pick and no screen share WHEN the large feed is read THEN the grid shows', () => {
  assert.equal(largeKey(AUTO_PICK, cameras), null);
});

test('GIVEN no pick WHEN a screen share starts THEN the screen is large', () => {
  assert.equal(largeKey(AUTO_PICK, withScreen), 'screen');
});

test('GIVEN a picked camera WHEN a screen share starts THEN the pick stays large', () => {
  assert.equal(largeKey(feed('a'), withScreen), 'a');
});

test('GIVEN the grid in view WHEN a camera is selected THEN it is large', () => {
  assert.deepEqual(selectFeed(AUTO_PICK, 'a', cameras), feed('a'));
});

test('GIVEN a large camera WHEN another feed is selected THEN that feed is large', () => {
  const next = selectFeed(feed('a'), 'b', cameras);
  assert.equal(largeKey(next, cameras), 'b');
  const { large, rest } = splitFeeds(cameras.map((key) => ({ key })), largeKey(next, cameras));
  assert.equal(large.key, 'b');
  assert.deepEqual(rest.map((cell) => cell.key), ['own', 'a']);
});

test('GIVEN a large camera WHEN it is selected again THEN the grid shows', () => {
  assert.equal(largeKey(selectFeed(feed('a'), 'a', cameras), cameras), null);
});

test('GIVEN the automatic large screen WHEN it is selected THEN the grid shows, also with the share on', () => {
  const next = selectFeed(AUTO_PICK, 'screen', withScreen);
  assert.deepEqual(next, GRID_PICK);
  assert.equal(largeKey(next, withScreen), null);
});

test('GIVEN a large feed WHEN Show all is chosen THEN the grid shows', () => {
  assert.equal(largeKey(showAll(), cameras), null);
  assert.equal(largeKey(showAll(), withScreen), null);
});

test('GIVEN a grid choice WHEN the screen share ends and another starts THEN the new share is large', () => {
  const after = keepPick(GRID_PICK, cameras);
  assert.deepEqual(after, AUTO_PICK);
  assert.equal(largeKey(after, withScreen), 'screen');
});

test('GIVEN a large feed WHEN it goes away THEN the grid shows', () => {
  assert.deepEqual(keepPick(feed('b'), ['own', 'a']), AUTO_PICK);
  assert.equal(largeKey(feed('b'), ['own', 'a']), null);
});

test('GIVEN a large camera WHEN that camera goes off THEN the pick drops and the grid shows', () => {
  const on = feedKeys([
    { key: 'own', tile: 0 },
    { key: 'a', tile: 1 }
  ]);
  assert.equal(largeKey(feed('a'), on), 'a');
  // The person stays in the call; only the picture is gone.
  const off = feedKeys([
    { key: 'own', tile: 0 },
    { key: 'a', tile: null }
  ]);
  assert.deepEqual(off, ['own']);
  assert.deepEqual(keepPick(feed('a'), off), AUTO_PICK);
  assert.equal(largeKey(feed('a'), off), null);
});

test('GIVEN a camera that is off WHEN its cell is selected THEN nothing changes', () => {
  const keys = feedKeys([
    { key: 'own', tile: null },
    { key: 'a', tile: 1 },
    { key: 'screen', tile: 5 }
  ]);
  assert.deepEqual(keys, ['a', 'screen']);
  assert.deepEqual(selectFeed(AUTO_PICK, 'own', keys), AUTO_PICK);
  assert.equal(largeKey(selectFeed(feed('a'), 'own', keys), keys), 'a');
});

test('GIVEN a large camera that went away WHEN a screen share runs THEN the screen is large', () => {
  assert.equal(largeKey(feed('b'), ['own', 'a', 'screen']), 'screen');
});

test('GIVEN the large feed is the screen WHEN the share ends THEN the grid shows', () => {
  assert.equal(largeKey(feed('screen'), cameras), null);
});

test('GIVEN a key that is not in the call WHEN it is selected THEN nothing changes', () => {
  assert.equal(largeKey(selectFeed(feed('a'), 'zzz', cameras), cameras), 'a');
  assert.equal(largeKey(selectFeed(AUTO_PICK, 'zzz', cameras), cameras), null);
});

test('GIVEN a feed button WHEN it is labelled THEN a large feed goes back to all and the others show large', () => {
  assert.equal(feedLabel(true), SHOW_ALL_LABEL);
  assert.equal(feedLabel(false), SHOW_LARGE_LABEL);
  assert.notEqual(SHOW_ALL_LABEL, SHOW_LARGE_LABEL);
});

test('GIVEN no large feed WHEN the cells are split THEN all stay in order', () => {
  const cells = cameras.map((key) => ({ key }));
  const split = splitFeeds(cells, null);
  assert.equal(split.large, null);
  assert.deepEqual(split.rest, cells);
});

test('GIVEN the device panel WHEN a change is read THEN each result has its own text', () => {
  assert.equal(deviceSwitchText(false, false, null), '');
  assert.equal(deviceSwitchText(true, true, null), DEVICE_SWITCHING_TEXT);
  assert.equal(deviceSwitchText(true, false, null), DEVICE_SAVED_TEXT);
  assert.ok(!/switched/i.test(DEVICE_SAVED_TEXT), 'no claim before the worker answers');
  for (const change of ['not_found', 'unsupported', 'kept', 'failed']) {
    assert.equal(deviceSwitchText(true, false, change), DEVICE_SWITCH_TEXT[change]);
    // A failure from before the panel opened shows too.
    assert.equal(deviceSwitchText(false, false, change), DEVICE_SWITCH_TEXT[change]);
    assert.equal(deviceSwitchText(false, true, change), DEVICE_SWITCHING_TEXT);
  }
  assert.match(DEVICE_SWITCH_TEXT.not_found, /not connected/);
  assert.match(DEVICE_SWITCH_TEXT.unsupported, /next call/);
  assert.match(DEVICE_SWITCH_TEXT.failed, /rejoin/);
});

// The space a grid of `count` tiles takes with this fit. A spanning screen
// fills four places in the first two rows.
const used = (fit, count) => {
  const places = fit.screenSpan ? count + 3 : count;
  const rows = Math.max(fit.screenSpan ? 2 : 1, Math.ceil(places / fit.columns));
  return { width: fit.rowWidth, height: rows * fit.tileHeight + (rows - 1) * GRID_GAP };
};

test('GIVEN one tile in a wide, low space WHEN the grid is fitted THEN the tile is as tall as the space allows', () => {
  const fit = gridFit(1, 1000, 300);
  assert.equal(fit.columns, 1);
  assert.equal(fit.tileWidth, Math.floor((300 - NAME_LINE) * (16 / 9)));
  assert.ok(fit.tileHeight <= 300);
  assert.equal(fit.rowWidth, fit.tileWidth);
});

test('GIVEN three tiles WHEN the device panel makes the space lower THEN the tiles shrink into one row and still fit', () => {
  const open = gridFit(3, 676, 503);
  const panel = gridFit(3, 676, 234);
  assert.deepEqual([open.columns, open.tileWidth], [2, 334]);
  assert.deepEqual([panel.columns, panel.tileWidth], [3, 220]);
  for (const [fit, height] of [[open, 503], [panel, 234]]) {
    const space = used(fit, 3);
    assert.ok(space.width <= 676 && space.height <= height, 'every tile fits');
  }
});

test('GIVEN a tall, narrow space WHEN the grid is fitted THEN the tiles stack in one column', () => {
  const fit = gridFit(3, 300, 900);
  assert.equal(fit.columns, 1);
  assert.equal(fit.tileWidth, 300);
  assert.equal(fit.screenSpan, false);
});

test('GIVEN a shared screen and two cameras WHEN the grid is fitted THEN the screen spans two columns and two rows, and all tiles fit', () => {
  const fit = gridFit(3, 676, 503, true);
  assert.equal(fit.screenSpan, true);
  assert.equal(fit.columns, 2);
  // Without the span, two columns would give 334px tiles, the screen
  // included; with it the screen gets two tiles and a gap: 2 × 238 + 8.
  assert.equal(gridFit(3, 676, 503).tileWidth, 334);
  assert.equal(fit.tileWidth, Math.floor(((503 - 2 * GRID_GAP) / 3 - NAME_LINE) * (16 / 9)));
  assert.equal(2 * fit.tileWidth + GRID_GAP, 484);
  const space = used(fit, 3);
  assert.ok(space.width <= 676 && space.height <= 503, 'every tile fits');
});

test('GIVEN a shared screen in a tall, narrow space WHEN one column fits best THEN the screen does not span', () => {
  const fit = gridFit(3, 300, 900, true);
  assert.equal(fit.columns, 1);
  assert.equal(fit.screenSpan, false);
  assert.equal(fit.tileWidth, 300);
});

test('GIVEN no shared screen WHEN the grid is fitted THEN nothing spans', () => {
  assert.equal(gridFit(3, 676, 503).screenSpan, false);
  assert.equal(gridFit(5, 356, 102).screenSpan, false);
});

// Whether `count` tiles of the narrowest size fit the space in some grid.
const narrowestFits = (count, width, height) => {
  for (let columns = 1; columns <= count; columns += 1) {
    const rows = Math.ceil(count / columns);
    const tileHeight = MIN_TILE_WIDTH / (16 / 9) + NAME_LINE;
    if (columns * MIN_TILE_WIDTH + (columns - 1) * GRID_GAP <= width && rows * tileHeight + (rows - 1) * GRID_GAP <= height) {
      return true;
    }
  }
  return false;
};

test('GIVEN any count, space and screen WHEN tiles of the narrowest size could all fit THEN the fitted tiles all fit, and none is narrower', () => {
  let checked = 0;
  for (const screen of [false, true]) {
    for (let count = screen ? 2 : 1; count <= 6; count += 1) {
      for (let width = 100; width <= 1920; width += 50) {
        for (let height = 60; height <= 1080; height += 40) {
          const fit = gridFit(count, width, height, screen);
          const at = `${count} tiles${screen ? ' with a screen' : ''} in ${width}x${height}`;
          assert.ok(fit.tileWidth >= MIN_TILE_WIDTH, `${at}: no tile is narrower`);
          assert.ok(fit.columns >= 1 && fit.columns <= count + (screen ? 1 : 0), at);
          if (fit.screenSpan) assert.ok(screen && fit.columns >= 2, `${at}: only a screen spans, in two columns or more`);
          if (!narrowestFits(count, width, height)) continue;
          const space = used(fit, count);
          assert.ok(space.width <= width && space.height <= height, `${at} fit`);
          checked += 1;
        }
      }
    }
  }
  assert.ok(checked > 2000, 'the sweep covers the fitting case');
});

test('GIVEN too many tiles for the space WHEN the grid is fitted THEN they keep the narrowest size or more, fill the width and scroll', () => {
  const fit = gridFit(5, 356, 102);
  assert.ok(fit.tileWidth >= MIN_TILE_WIDTH);
  assert.equal(fit.columns, 2);
  assert.ok(fit.rowWidth <= 356);
  assert.ok(used(fit, 5).height > 102, 'the rows go past the space');
});

test('GIVEN no tile or no measured space WHEN the grid is fitted THEN there is no fit', () => {
  for (const [count, width, height] of [
    [0, 500, 500],
    [3, 0, 500],
    [3, 500, 0],
    [3, -10, 500],
    [3, Number.NaN, 500],
    [3, 500, Number.POSITIVE_INFINITY]
  ]) {
    assert.equal(gridFit(count, width, height), null, `${count} in ${width}x${height}`);
  }
});

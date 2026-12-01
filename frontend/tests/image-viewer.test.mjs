import assert from 'node:assert/strict';
import { test } from 'node:test';
import { FIT_MARGIN, anchoredScroll, shownSize, zoomText, zoomable } from '../src/imageViewer.ts';

const window720p = { width: 1280, height: 720 };

test('GIVEN an image that fits the area WHEN shown THEN it is full size in both modes and cannot zoom', () => {
  const image = { width: 640, height: 480 };
  assert.equal(zoomable(image, window720p), false);
  assert.deepEqual(shownSize(image, window720p, 'full'), image);
  assert.deepEqual(shownSize(image, window720p, 'fit'), image, 'fit never makes an image larger');
  // Exactly as large as the area still fits: there is nothing to scroll.
  assert.equal(zoomable(window720p, window720p), false);
});

test('GIVEN an image larger than the area WHEN fitted THEN it keeps its shape inside the margins', () => {
  const image = { width: 2048, height: 1536 };
  assert.equal(zoomable(image, window720p), true);
  assert.deepEqual(shownSize(image, window720p, 'full'), image, 'full size is one image pixel for each CSS pixel');
  const fit = shownSize(image, window720p, 'fit');
  assert.equal(fit.height, window720p.height - 2 * FIT_MARGIN, 'the tall side fills the area less the margins');
  assert.ok(fit.width <= window720p.width - 2 * FIT_MARGIN);
  assert.ok(Math.abs(fit.width / fit.height - image.width / image.height) < 0.01, 'the aspect ratio is kept');
  assert.equal(zoomText(image, fit), '45%');
  assert.equal(zoomText(image, image), '100%');
});

test('GIVEN an image larger than the area on one side only WHEN fitted THEN that side decides the scale', () => {
  const panorama = { width: 2048, height: 300 };
  assert.equal(zoomable(panorama, window720p), true);
  assert.deepEqual(shownSize(panorama, window720p, 'fit'), { width: 1248, height: 182 });
  const tall = { width: 400, height: 2000 };
  assert.equal(zoomable(tall, window720p), true);
  assert.deepEqual(shownSize(tall, window720p, 'fit'), { width: 137, height: 688 });
});

test('GIVEN an area not measured yet WHEN shown THEN the image is full size and cannot zoom', () => {
  const image = { width: 2048, height: 2048 };
  for (const area of [
    { width: 0, height: 0 },
    { width: -5, height: 600 },
    { width: Number.NaN, height: 600 },
    { width: 800, height: Number.POSITIVE_INFINITY }
  ]) {
    assert.equal(zoomable(image, area), false, JSON.stringify(area));
    assert.deepEqual(shownSize(image, area, 'fit'), image, JSON.stringify(area));
  }
});

test('GIVEN an area smaller than its margins WHEN fitted THEN the image is still at least one pixel', () => {
  assert.deepEqual(shownSize({ width: 100, height: 100 }, { width: 20, height: 20 }, 'fit'), { width: 1, height: 1 });
});

test('GIVEN a click on a fitted image WHEN it goes to full size THEN the clicked point stays under the pointer', () => {
  // The image starts at 0 in the scrolled content and is 2048 wide at full
  // size. A click at 25% of it, 300 px from the stage's left edge, scrolls
  // the point 512 to 300.
  assert.equal(anchoredScroll(0, 2048, 0.25, 300), 212);
  // The point near the start cannot scroll before the start.
  assert.equal(anchoredScroll(0, 2048, 0.01, 600), 0);
  // A fraction outside 0 to 1, or not a number, is held to the image.
  assert.equal(anchoredScroll(0, 2000, 1.5, 0), 2000);
  assert.equal(anchoredScroll(0, 2000, -1, 0), 0);
  assert.equal(anchoredScroll(0, 2000, Number.NaN, 500), 500, 'an unknown point is the centre');
});

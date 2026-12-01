// Adapted from OMGCode's capture.ts (ADR-0068 there); serves Persephone's ADR-0076.
//
// Paints one message into a PNG on a canvas, from the layout the browser already computed.
// The content security policy refuses data and blob image URLs, so no HTML-to-image library
// can work. The canvas is encoded with toBlob for the clipboard only; no URL is made of it.
// Nothing is fetched or parsed, and the canvas only holds pixels drawn here.
// Not painted: shadows, gradients, images, outlines, underlines, text ellipses.
//
// Tests cover the exported helpers (size limits, colours, the skip rule, list markers and
// their place), messagePng's failures, and the DOM walk and drawing on a fake layout with a
// recording canvas. Only a browser engine shows that real layout and glyphs match, so
// ADR-0076 records the painted result as checked by hand.

export const MAX_CANVAS_SIDE = 8192;
export const MAX_CANVAS_AREA = 4096 * 4096;
export const MAX_TEXT_RUNS = 50_000;
/** Space around the message, in CSS pixels; the paint multiplies it by the layout zoom. */
export const CAPTURE_PADDING = 12;
const MAX_SCALE = 2;
const MIN_SCALE = 0.5;

/**
 * Class set on the element only during the synchronous paint; CSS uses it to hide
 * `[data-capture="skip"]` parts and the hover background.
 */
export const CAPTURING_CLASS = 'capturing';

const ELEMENT_NODE = 1;
const TEXT_NODE = 3;

interface Origin {
  x: number;
  y: number;
  /** Layout pixels per computed CSS pixel. */
  zoom: number;
}

/** The computed fields that give an element's border-box width in CSS pixels. */
export interface WidthStyle {
  width?: string;
  boxSizing?: string;
  paddingLeft?: string;
  paddingRight?: string;
  borderLeftWidth?: string;
  borderRightWidth?: string;
}

// Layout pixels per computed CSS pixel. Under CSS zoom, Chromium gives zoomed rects but
// unzoomed computed lengths, and WebKit gives both unzoomed; this ratio fits both without
// detecting the engine. A missing or `auto` width gives 1.
export function layoutZoom(rectWidth: number, style: WidthStyle): number {
  const width = px(style.width ?? '');
  if (width === 0) {
    return 1;
  }
  const cssWidth =
    style.boxSizing === 'border-box'
      ? width
      : width +
        px(style.paddingLeft ?? '') +
        px(style.paddingRight ?? '') +
        px(style.borderLeftWidth ?? '') +
        px(style.borderRightWidth ?? '');
  const zoom = Math.round((rectWidth / cssWidth) * 1000) / 1000;
  return Number.isFinite(zoom) && zoom > 0 ? zoom : 1;
}

interface Budget {
  runs: number;
}

/** The scale for a width by height CSS-pixel image, or null when the image is too large. */
export function captureScale(width: number, height: number, deviceScale: number): number | null {
  if (!(width > 0) || !(height > 0)) {
    return null;
  }
  const wanted = Number.isFinite(deviceScale) ? deviceScale : 1;
  let scale = Math.min(Math.max(wanted, 1), MAX_SCALE);
  scale = Math.min(scale, MAX_CANVAS_SIDE / width, MAX_CANVAS_SIDE / height);
  scale = Math.min(scale, Math.sqrt(MAX_CANVAS_AREA / (width * height)));
  return Number.isFinite(scale) && scale >= MIN_SCALE ? scale : null;
}

/** True when a computed colour paints nothing. */
export function isTransparent(colour: string): boolean {
  const value = colour.trim().toLowerCase();
  return (
    value === '' ||
    value === 'transparent' ||
    /^(rgba|hsla)\(.*,\s*0(\.0*)?%?\s*\)$/.test(value) ||
    /^[a-z-]+\(.*\/\s*0(\.0*)?%?\s*\)$/.test(value)
  );
}

/** True for a part of the message that the image leaves out, with its subtree. */
export function isSkipped(element: { getAttribute(name: string): string | null }): boolean {
  return element.getAttribute('data-capture') === 'skip';
}

/**
 * Paints `element` synchronously into a canvas and returns its PNG. Never throws: any failure
 * (too large, no 2D context, toBlob null) is a rejected promise.
 */
export function messagePng(element: HTMLElement): Promise<Blob> {
  try {
    let canvas: HTMLCanvasElement;
    // CSS removes the skipped parts from layout while the class is set. No frame is drawn
    // before it is removed, because the paint is synchronous.
    element.classList.add(CAPTURING_CLASS);
    try {
      canvas = paint(element);
    } finally {
      element.classList.remove(CAPTURING_CLASS);
    }
    return new Promise((resolve, reject) => {
      canvas.toBlob((blob) => {
        if (blob === null) {
          reject(new Error('The image could not be encoded.'));
        } else {
          resolve(blob);
        }
      }, 'image/png');
    });
  } catch (reason) {
    return Promise.reject(reason instanceof Error ? reason : new Error(String(reason)));
  }
}

function paint(element: HTMLElement): HTMLCanvasElement {
  const box = element.getBoundingClientRect();
  if (!(box.width > 0) || !(box.height > 0)) {
    throw new Error('The message has no visible area.');
  }
  // The rect is in zoomed pixels, so the padding is zoomed too.
  const zoom = layoutZoom(box.width, getComputedStyle(element));
  const padding = CAPTURE_PADDING * zoom;
  const width = box.width + 2 * padding;
  const height = box.height + 2 * padding;
  const scale = captureScale(width, height, globalThis.devicePixelRatio ?? 1);
  if (scale === null) {
    throw new Error('The message is too large to copy as an image.');
  }
  const canvas = document.createElement('canvas');
  canvas.width = Math.ceil(width * scale);
  canvas.height = Math.ceil(height * scale);
  const context = canvas.getContext('2d');
  if (context === null) {
    throw new Error('A canvas is not available.');
  }
  context.scale(scale, scale);
  const behind = backdrop(element);
  if (behind !== null) {
    context.fillStyle = behind;
    context.fillRect(0, 0, width, height);
  }
  paintElement(
    context,
    element,
    { x: box.left - padding, y: box.top - padding, zoom },
    { runs: MAX_TEXT_RUNS },
    false
  );
  return canvas;
}

/** The background of the nearest ancestor that paints one, or null. */
function backdrop(element: Element): string | null {
  for (let node = element.parentElement; node !== null; node = node.parentElement) {
    const colour = getComputedStyle(node).backgroundColor;
    if (!isTransparent(colour)) {
      return colour;
    }
  }
  return null;
}

/**
 * Paints `element` and its descendants relative to `origin` (viewport coordinates). `struck`
 * is set inside a line-through, which CSS draws through descendants although it is not inherited.
 */
function paintElement(
  context: CanvasRenderingContext2D,
  element: Element,
  origin: Origin,
  budget: Budget,
  struck: boolean
): void {
  if (isSkipped(element)) {
    return;
  }
  const style = getComputedStyle(element);
  if (style.display === 'none' || style.visibility === 'hidden') {
    return;
  }
  const strike = struck || style.textDecorationLine.includes('line-through');
  const box = element.getBoundingClientRect();
  const x = box.left - origin.x;
  const y = box.top - origin.y;
  const inline = style.display === 'inline';
  // A wrapped inline element has one box per line; its bounding box would cover other text.
  const fragments = inline ? Array.from(element.getClientRects()) : [box];
  for (const fragment of fragments) {
    paintBox(context, style, fragment, origin);
  }
  if (element.tagName === 'LI') {
    paintListMarker(context, element, style, { x, y, width: box.width }, origin);
  }
  const radius = Math.min(px(style.borderTopLeftRadius) * origin.zoom, box.width / 2, box.height / 2);
  const clips = !inline && (style.overflowX !== 'visible' || style.overflowY !== 'visible');
  if (clips) {
    context.save();
    roundedPath(context, x, y, box.width, box.height, radius);
    context.clip();
  }
  for (const child of Array.from(element.childNodes)) {
    if (child.nodeType === ELEMENT_NODE) {
      paintElement(context, child as Element, origin, budget, strike);
    } else if (child.nodeType === TEXT_NODE) {
      paintText(context, child as Text, style, origin, budget, strike);
    }
  }
  if (clips) {
    context.restore();
  }
}

const BULLETS: Readonly<Record<string, string>> = { circle: '◦', square: '▪' };
/** Space between a list marker and its item, in CSS pixels. */
const MARKER_GAP = 6;

/**
 * The marker of the item at `index` in a list, or null for none. An ordered
 * list counts from its `start` attribute. A bullet follows the browser's own
 * marker kind: the timeline itself is a list, so the nesting cannot be counted
 * from the ancestors.
 */
export function listMarker(
  ordered: boolean,
  start: string | null,
  index: number,
  styleType: string
): string | null {
  if (styleType === 'none') {
    return null;
  }
  if (ordered) {
    const first = Number.parseInt(start ?? '1', 10);
    return `${(Number.isFinite(first) ? first : 1) + index}.`;
  }
  return BULLETS[styleType] ?? '•';
}

/**
 * Where a marker is drawn: outside the item's inline start, which is its
 * right edge in right-to-left text. `left` and `width` are the item's box.
 */
export function markerPlace(
  direction: string,
  left: number,
  width: number,
  gap = MARKER_GAP
): { x: number; align: 'left' | 'right' } {
  return direction === 'rtl'
    ? { x: left + width + gap, align: 'left' }
    : { x: left - gap, align: 'right' };
}

/**
 * The baseline of a marker. The browser puts it on the item's first line: the line of the
 * item's first text, also when that text is in a nested list that starts the item. An item
 * with no text, such as an empty bullet, still has one line; its baseline is from the item's
 * top, the half-leading and the ascent.
 */
export function markerBaseline(
  textTop: number | null,
  itemTop: number,
  ascent: number,
  descent: number,
  lineHeight: number
): number {
  if (textTop !== null) {
    return textTop + ascent;
  }
  return itemTop + Math.max(0, (lineHeight - ascent - descent) / 2) + ascent;
}

// A list marker is a pseudo-element with no node, so it is drawn from the list itself.
function paintListMarker(
  context: CanvasRenderingContext2D,
  item: Element,
  style: CSSStyleDeclaration,
  box: { x: number; y: number; width: number },
  origin: Origin
): void {
  const list = item.parentElement;
  if (list === null) {
    return;
  }
  const index = Array.from(list.children).indexOf(item);
  const marker = listMarker(list.tagName === 'OL', list.getAttribute('start'), index, style.listStyleType);
  if (marker === null) {
    return;
  }
  context.font = font(style, origin.zoom);
  context.fillStyle = style.color;
  context.textBaseline = 'alphabetic';
  context.direction = style.direction === 'rtl' ? 'rtl' : 'ltr';
  const place = markerPlace(style.direction, box.x, box.width, MARKER_GAP * origin.zoom);
  context.textAlign = place.align;
  const metrics = context.measureText('Mg');
  const size = px(style.fontSize) * origin.zoom;
  const ascent = metrics.fontBoundingBoxAscent || size * 0.8;
  const descent = metrics.fontBoundingBoxDescent || size * 0.2;
  const first = firstTextRect(item);
  const baseline = markerBaseline(
    first === null ? null : first.top - origin.y,
    box.y,
    ascent,
    descent,
    px(style.lineHeight) * origin.zoom || size * 1.2
  );
  context.fillText(marker, place.x, baseline);
  context.textAlign = 'left';
}

function firstTextRect(node: Element): DOMRect | null {
  const walker = document.createTreeWalker(node, NodeFilter.SHOW_TEXT);
  const range = document.createRange();
  for (let current = walker.nextNode(); current !== null; current = walker.nextNode()) {
    const value = current.textContent ?? '';
    const at = value.search(/\S/);
    if (at !== -1) {
      range.setStart(current, at);
      range.setEnd(current, at + 1);
      return range.getClientRects()[0] ?? null;
    }
  }
  return null;
}

function font(style: CSSStyleDeclaration, zoom: number): string {
  return `${style.fontStyle} ${style.fontWeight} ${px(style.fontSize) * zoom}px ${style.fontFamily}`;
}

function px(value: string): number {
  const parsed = Number.parseFloat(value);
  return Number.isFinite(parsed) && parsed > 0 ? parsed : 0;
}

function paintBox(
  context: CanvasRenderingContext2D,
  style: CSSStyleDeclaration,
  box: DOMRectReadOnly,
  origin: Origin
): void {
  const x = box.left - origin.x;
  const y = box.top - origin.y;
  const radius = Math.min(px(style.borderTopLeftRadius) * origin.zoom, box.width / 2, box.height / 2);
  if (!isTransparent(style.backgroundColor)) {
    context.fillStyle = style.backgroundColor;
    roundedPath(context, x, y, box.width, box.height, radius);
    context.fill();
  }
  paintBorders(context, style, x, y, box.width, box.height, radius, origin.zoom);
}

function roundedPath(
  context: CanvasRenderingContext2D,
  x: number,
  y: number,
  width: number,
  height: number,
  radius: number
): void {
  context.beginPath();
  if (radius <= 0) {
    context.rect(x, y, width, height);
    return;
  }
  context.moveTo(x + radius, y);
  context.arcTo(x + width, y, x + width, y + height, radius);
  context.arcTo(x + width, y + height, x, y + height, radius);
  context.arcTo(x, y + height, x, y, radius);
  context.arcTo(x, y, x + width, y, radius);
  context.closePath();
}

interface Side {
  width: number;
  style: string;
  colour: string;
}

function paintBorders(
  context: CanvasRenderingContext2D,
  style: CSSStyleDeclaration,
  x: number,
  y: number,
  width: number,
  height: number,
  radius: number,
  zoom: number
): void {
  const top: Side = {
    width: px(style.borderTopWidth) * zoom,
    style: style.borderTopStyle,
    colour: style.borderTopColor
  };
  const right: Side = {
    width: px(style.borderRightWidth) * zoom,
    style: style.borderRightStyle,
    colour: style.borderRightColor
  };
  const bottom: Side = {
    width: px(style.borderBottomWidth) * zoom,
    style: style.borderBottomStyle,
    colour: style.borderBottomColor
  };
  const left: Side = {
    width: px(style.borderLeftWidth) * zoom,
    style: style.borderLeftStyle,
    colour: style.borderLeftColor
  };
  const sides = [top, right, bottom, left];
  const drawn = sides.map(
    (side) => side.width > 0 && side.style !== 'none' && !isTransparent(side.colour)
  );
  if (!drawn.some(Boolean)) {
    return;
  }
  const uniform =
    drawn.every(Boolean) &&
    sides.every(
      (side) => side.width === top.width && side.colour === top.colour && side.style === top.style
    );
  if (uniform) {
    const inset = top.width / 2;
    context.strokeStyle = top.colour;
    context.lineWidth = top.width;
    context.setLineDash(top.style === 'dashed' ? [4 * zoom, 3 * zoom] : []);
    roundedPath(
      context,
      x + inset,
      y + inset,
      width - top.width,
      height - top.width,
      Math.max(0, radius - inset)
    );
    context.stroke();
    context.setLineDash([]);
    return;
  }
  const strips: Array<[boolean, string, number, number, number, number]> = [
    [drawn[0] === true, top.colour, x, y, width, top.width],
    [drawn[1] === true, right.colour, x + width - right.width, y, right.width, height],
    [drawn[2] === true, bottom.colour, x, y + height - bottom.width, width, bottom.width],
    [drawn[3] === true, left.colour, x, y, left.width, height]
  ];
  for (const [draw, colour, sx, sy, sw, sh] of strips) {
    if (draw) {
      context.fillStyle = colour;
      context.fillRect(sx, sy, sw, sh);
    }
  }
}

const NON_SPACE = /\S+/g;
const SEGMENTER =
  typeof Intl === 'object' && typeof Intl.Segmenter === 'function'
    ? new Intl.Segmenter(undefined, { granularity: 'grapheme' })
    : null;

interface Piece {
  text: string;
  rect: { left: number; top: number; width: number; height: number };
}

function boxOf(range: Range, node: Text, at: number, length: number): DOMRect | undefined {
  range.setStart(node, at);
  range.setEnd(node, at + length);
  return range.getClientRects()[0];
}

// Pieces of a word that wraps inside itself: one run per line, so joined scripts keep their
// shaping. A run holds graphemes (code points without a segmenter) and takes the union of their
// boxes, so it starts at the leftmost box also in right-to-left text. A unit with no box stays in
// the run text. A box at least half a line below the run's first box starts the next run.
function wrappedPieces(node: Text, start: number, word: string, range: Range): Piece[] {
  const units =
    SEGMENTER !== null ? Array.from(SEGMENTER.segment(word), (part) => part.segment) : Array.from(word);
  const pieces: Piece[] = [];
  let text = '';
  let rect: Piece['rect'] | undefined;
  let offset = 0;
  for (const unit of units) {
    const box = boxOf(range, node, start + offset, unit.length);
    offset += unit.length;
    if (box !== undefined && rect !== undefined && box.top >= rect.top + rect.height / 2) {
      pieces.push({ text, rect });
      text = '';
      rect = undefined;
    }
    if (box !== undefined) {
      if (rect === undefined) {
        rect = { left: box.left, top: box.top, width: box.width, height: box.height };
      } else {
        const right = Math.max(rect.left + rect.width, box.left + box.width);
        rect.left = Math.min(rect.left, box.left);
        rect.width = right - rect.left;
      }
    }
    text += unit;
  }
  if (rect !== undefined && text !== '') {
    pieces.push({ text, rect });
  }
  return pieces;
}

function paintText(
  context: CanvasRenderingContext2D,
  node: Text,
  style: CSSStyleDeclaration,
  origin: Origin,
  budget: Budget,
  strike: boolean
): void {
  const value = node.data;
  if (value.trim() === '') {
    return;
  }
  context.font = font(style, origin.zoom);
  context.fillStyle = style.color;
  context.textBaseline = 'alphabetic';
  context.textAlign = 'left';
  context.direction = style.direction === 'rtl' ? 'rtl' : 'ltr';
  const ascent = context.measureText('Mg').fontBoundingBoxAscent || px(style.fontSize) * origin.zoom * 0.8;
  const range = document.createRange();
  for (const match of value.matchAll(NON_SPACE)) {
    const start = match.index;
    const word = match[0];
    range.setStart(node, start);
    range.setEnd(node, start + word.length);
    const rects = range.getClientRects();
    if (rects.length <= 1) {
      const rect = rects[0];
      if (rect !== undefined) {
        paintRun(context, word, rect, origin, ascent, strike, budget);
      }
      continue;
    }
    for (const piece of wrappedPieces(node, start, word, range)) {
      paintRun(context, piece.text, piece.rect, origin, ascent, strike, budget);
    }
  }
}

function paintRun(
  context: CanvasRenderingContext2D,
  run: string,
  rect: Piece['rect'],
  origin: Origin,
  ascent: number,
  strike: boolean,
  budget: Budget
): void {
  budget.runs -= 1;
  if (budget.runs < 0) {
    throw new Error('The message holds too much text to copy as an image.');
  }
  const x = rect.left - origin.x;
  const y = rect.top - origin.y;
  context.fillText(run, x, y + ascent);
  if (strike) {
    // One CSS pixel thick, as the padding and borders are.
    context.fillRect(x, y + rect.height * 0.55, rect.width, origin.zoom);
  }
}

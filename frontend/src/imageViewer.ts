// The full-size image viewer. It shows a drawn timeline image at its full
// size: one image pixel for each CSS pixel, as the timeline's canvas counts
// them. When that is larger than the viewer's area, the user can switch
// between full size and fit to the area. Fit only makes an image smaller.
// The pixels are never changed: CSS scales the canvas.

export type Size = { width: number; height: number };

/** `full`: one image pixel for each CSS pixel. `fit`: scaled down to fit the area. */
export type ViewerMode = 'full' | 'fit';

/** CSS pixels kept clear on each side of an image that is fitted to the area. */
export const FIT_MARGIN = 16;

const measured = (area: Size) =>
  Number.isFinite(area.width) && Number.isFinite(area.height) && area.width > 0 && area.height > 0;

/**
 * True when the image at full size is wider or taller than `area`, so fit
 * would change it. False while the area is not measured yet.
 */
export function zoomable(image: Size, area: Size): boolean {
  return measured(area) && (image.width > area.width || image.height > area.height);
}

/**
 * The CSS size of `image` in `mode`. An image that fits `area` at full size
 * is shown at full size in both modes. Fit keeps the aspect ratio and
 * `FIT_MARGIN` on each side, and never gives less than one pixel.
 */
export function shownSize(image: Size, area: Size, mode: ViewerMode): Size {
  if (mode === 'full' || !zoomable(image, area)) return { width: image.width, height: image.height };
  const width = Math.floor(area.width) - 2 * FIT_MARGIN;
  const height = Math.floor(area.height) - 2 * FIT_MARGIN;
  // Multiply before dividing, so the side that limits the scale gets its
  // whole length and the other side rounds down, never past the area.
  const byWidth = width * image.height <= height * image.width;
  const fitted = byWidth
    ? { width, height: Math.floor((image.height * width) / image.width) }
    : { width: Math.floor((image.width * height) / image.height), height };
  return { width: Math.max(1, fitted.width), height: Math.max(1, fitted.height) };
}

/** The shown size as a whole percentage of the full size, such as "50%". */
export function zoomText(image: Size, shown: Size): string {
  return `${Math.round((shown.width / image.width) * 100)}%`;
}

/**
 * The scroll offset on one axis that puts the point at `fraction` (0 to 1)
 * of the image under `pointer`. `offset` and `length` are the image's place
 * in the scrolled content; `pointer` is measured from the scroll box's
 * start edge. The browser limits the result to the scroll range.
 */
export function anchoredScroll(offset: number, length: number, fraction: number, pointer: number): number {
  const at = Math.min(1, Math.max(0, Number.isFinite(fraction) ? fraction : 0.5));
  return Math.max(0, Math.round(offset + at * length - pointer));
}

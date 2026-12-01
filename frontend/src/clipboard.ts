// Writes text and one PNG to the clipboard. Nothing here reads the clipboard.

function clipboard(): Clipboard {
  const value = globalThis.navigator?.clipboard;
  if (value === undefined || value === null) {
    throw new Error('The clipboard is not available.');
  }
  return value;
}

/** Writes text to the clipboard. Rejects when the clipboard is unavailable or refuses. */
export async function copyText(text: string): Promise<void> {
  await clipboard().writeText(text);
}

/**
 * Writes one PNG. Calls navigator.clipboard.write synchronously, passing the pending blob to
 * ClipboardItem, so the write starts inside the click as WebKit requires. Rejects on failure.
 */
export async function copyPng(png: Promise<Blob>): Promise<void> {
  // An async function runs its body at once, so write() starts before the first await.
  try {
    const target = clipboard();
    if (typeof globalThis.ClipboardItem !== 'function' || typeof target.write !== 'function') {
      throw new Error('The clipboard cannot hold an image here.');
    }
    await target.write([new globalThis.ClipboardItem({ 'image/png': png })]);
  } catch (reason) {
    // Settle the pending image so a failed paint is not also reported as unhandled.
    png.catch(() => undefined);
    throw reason;
  }
}

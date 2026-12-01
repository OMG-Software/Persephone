// The logic of the copy buttons on a message. No DOM access: the component
// passes in the painter and the clipboard writer.

export type CopyKind = 'text' | 'markdown' | 'image';

// What a copy did: `blocked` means screen capture is blocked in Settings.
export type CopyResult = 'copied' | 'failed' | 'blocked';

export const BLOCKED_TEXT = 'Copy failed: screen capture is blocked in Settings, Security.';
export const FAILED_TEXT = 'Copy failed.';

// Tooltips of the three buttons, and of a button after a copy.
export const COPY_LABELS: Readonly<Record<CopyKind, string>> = {
  text: 'Copy text',
  markdown: 'Copy as Markdown',
  image: 'Copy as image'
};
export const COPIED_LABEL = 'Copied';
export const FAILED_LABEL = 'Copy failed';

// How long each feedback shows, in milliseconds.
export const SUCCESS_MS = 1500;
export const FAILURE_MS = 4000;
export const BLOCKED_MS = 6000;

export type Feedback = {
  kind: CopyKind;
  result: CopyResult;
  // The visible message under the bar; null after a success.
  message: string | null;
  ms: number;
};

export function feedbackFor(kind: CopyKind, result: CopyResult): Feedback {
  if (result === 'copied') return { kind, result, message: null, ms: SUCCESS_MS };
  if (result === 'blocked') return { kind, result, message: BLOCKED_TEXT, ms: BLOCKED_MS };
  return { kind, result, message: FAILED_TEXT, ms: FAILURE_MS };
}

// The tooltip of a button: the feedback when it is the one clicked.
export function labelFor(kind: CopyKind, feedback: Feedback | null): string {
  if (feedback === null || feedback.kind !== kind) return COPY_LABELS[kind];
  return feedback.result === 'copied' ? COPIED_LABEL : FAILED_LABEL;
}

// The icons of the bar; each is a name in `Icon.svelte`.
export type CopyIcon = 'copy' | 'markdown' | 'image' | 'check' | 'close';

const COPY_ICONS: Readonly<Record<CopyKind, CopyIcon>> = {
  text: 'copy',
  markdown: 'markdown',
  image: 'image'
};

// The icon of a button: a tick or a cross when it is the one clicked.
export function iconFor(kind: CopyKind, feedback: Feedback | null): CopyIcon {
  if (feedback === null || feedback.kind !== kind) return COPY_ICONS[kind];
  return feedback.result === 'copied' ? 'check' : 'close';
}

// Copies the message as an image. When capture is blocked it neither paints
// nor writes. `write` runs in the same turn as the click, with the pending
// image from `paint`: WebKit needs the clipboard write to start there.
export function copyMessageImage<T, E>(options: {
  blocked: boolean;
  element: E | null | undefined;
  paint: (element: E) => Promise<T>;
  write: (image: Promise<T>) => Promise<void>;
}): Promise<CopyResult> {
  if (options.blocked) return Promise.resolve('blocked');
  if (options.element === null || options.element === undefined) return Promise.resolve('failed');
  let written: Promise<void>;
  try {
    written = options.write(options.paint(options.element));
  } catch {
    return Promise.resolve('failed');
  }
  return written.then(
    () => 'copied' as const,
    () => 'failed' as const
  );
}

// Copies text; any failure is `failed`.
export async function copyMessageText(text: string, write: (text: string) => Promise<void>): Promise<CopyResult> {
  try {
    await write(text);
    return 'copied';
  } catch {
    return 'failed';
  }
}

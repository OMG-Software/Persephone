// The themes. The choice is an account setting, kept by the core in the
// encrypted profile like the others; the page only shows it. A theme is one
// of three designs (Knob, Paper, Two-tone) in one of two modes (dark,
// light). Its colours are a set of tokens in style.css, chosen by
// `data-theme` on the root element; its layout rules are chosen by
// `data-design`, and `data-mode` says dark or light. Before an account's
// settings load (signed out, locked) the default theme shows.

import type { Theme } from '../../crates/contracts/generated/contracts';

export type Design = 'knob' | 'paper' | 'two_tone';
export type Mode = 'dark' | 'light';

/** The theme shown until an account's own choice loads. */
export const DEFAULT_THEME: Theme = 'knob_dark';

/** The designs offered, in the order the settings list them. */
export const DESIGNS: readonly { value: Design; label: string; description: string }[] = [
  {
    value: 'knob',
    label: 'Knob',
    description: 'A rail of actions, rounded rows and a pill-shaped message box with a round send button.'
  },
  {
    value: 'paper',
    label: 'Paper',
    description: 'The room list and the room as two cards, with messages in a centred reading column.'
  },
  {
    value: 'two_tone',
    label: 'Two-tone',
    description: 'A charcoal top bar and room list beside the room, with messages as bubbles.'
  }
];

/** The modes offered, in the order the settings list them. */
export const MODES: readonly { value: Mode; label: string }[] = [
  { value: 'dark', label: 'Dark' },
  { value: 'light', label: 'Light' }
];

/** Every theme, with its design and mode. */
export const THEMES: readonly { value: Theme; design: Design; mode: Mode }[] = [
  { value: 'knob_dark', design: 'knob', mode: 'dark' },
  { value: 'knob_light', design: 'knob', mode: 'light' },
  { value: 'paper_dark', design: 'paper', mode: 'dark' },
  { value: 'paper_light', design: 'paper', mode: 'light' },
  { value: 'two_tone_dark', design: 'two_tone', mode: 'dark' },
  { value: 'two_tone_light', design: 'two_tone', mode: 'light' }
];

const entryOf = (theme: Theme) => THEMES.find((entry) => entry.value === theme) ?? THEMES[0];

/** `value` when it names a theme this build has; otherwise the default. */
export function themeOf(value: unknown): Theme {
  return THEMES.some((theme) => theme.value === value) ? (value as Theme) : DEFAULT_THEME;
}

/** The design of a theme, or of the default theme for a value that names none. */
export function designOf(value: unknown): Design {
  return entryOf(themeOf(value)).design;
}

/** The mode of a theme, or of the default theme for a value that names none. */
export function modeOf(value: unknown): Mode {
  return entryOf(themeOf(value)).mode;
}

/** The theme of one design in one mode. */
export function themeFor(design: Design, mode: Mode): Theme {
  const found = THEMES.find((entry) => entry.design === design && entry.mode === mode);
  return found ? found.value : DEFAULT_THEME;
}

/**
 * Shows `value` on `root` (the document element), or the default theme when
 * `value` names no known theme, so a stray value never leaves the page
 * without colours. Sets the theme, its design and its mode. Returns the
 * theme shown.
 */
export function applyTheme(root: { dataset: Record<string, string | undefined> }, value: unknown): Theme {
  const theme = themeOf(value);
  const { design, mode } = entryOf(theme);
  if (root.dataset.theme !== theme) root.dataset.theme = theme;
  if (root.dataset.design !== design) root.dataset.design = design;
  if (root.dataset.mode !== mode) root.dataset.mode = mode;
  return theme;
}

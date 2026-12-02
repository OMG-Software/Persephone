import assert from 'node:assert/strict';
import { readdir, readFile } from 'node:fs/promises';
import { test } from 'node:test';
import {
  DEFAULT_THEME,
  DESIGNS,
  MODES,
  THEMES,
  applyTheme,
  designOf,
  modeOf,
  themeFor,
  themeOf
} from '../src/themes.ts';

const source = new URL('../src/', import.meta.url);
const css = (await readFile(new URL('style.css', source), 'utf8')).replace(/\/\*[^]*?\*\//g, '');

// Every rule of the stylesheet: its selectors and its declarations. The
// token blocks hold no nested rules, so one level is enough.
const rules = [...css.matchAll(/([^{}]+)\{([^{}]*)\}/g)].map(([, selector, body]) => ({
  selectors: selector.split(',').map((one) => one.trim()),
  declarations: [...body.matchAll(/([\w-]+)\s*:\s*([^;]+)/g)].map(([, name, value]) => [
    name,
    value.trim()
  ])
}));

// A token block: the shared `:root` block, a theme's block, or the block of
// a theme's chrome (Two-tone's charcoal top bar and room list). Only these
// may write colours; the layout rules of the designs, which also start with
// `:root`, may not.
const TOKEN_SELECTOR = /^:root(?:\[data-theme='[a-z_]+'\](?: \.chrome)?)?$/;
const tokenRule = (rule) => rule.selectors.every((selector) => TOKEN_SELECTOR.test(selector));
const tokensOf = (rule) =>
  Object.fromEntries(rule.declarations.filter(([name]) => name.startsWith('--')));

// The tokens one block sets, and the tokens every theme shares: the plain
// `:root` blocks, which include the default theme's block.
const block = (selector) => {
  const blocks = rules.filter((rule) => rule.selectors.includes(selector));
  assert.equal(blocks.length, 1, `one block for ${selector}`);
  return blocks[0];
};
const themeBlock = (theme) => tokensOf(block(`:root[data-theme='${theme}']`));
const chromeBlock = (theme) => tokensOf(block(`:root[data-theme='${theme}'] .chrome`));
const shared = Object.assign(
  {},
  ...rules.filter((rule) => rule.selectors.includes(':root')).map(tokensOf)
);
const resolved = (theme) => ({ ...shared, ...themeBlock(theme) });
// Inside a chrome element, its block's tokens win over the theme's.
const resolvedChrome = (theme) => ({ ...resolved(theme), ...chromeBlock(theme) });

// The themes whose chrome has colours of its own, and the tokens only a
// chrome block sets: the selected room's row, drawn as a tab in the room's
// colours.
const CHROME_THEMES = ['two_tone_dark', 'two_tone_light'];
const TAB_TOKENS = ['--tab', '--tab-ink', '--tab-ink3', '--tab-focus'];

function luminance(hex) {
  const match = /^#([0-9a-f]{6})$/i.exec(hex);
  assert.ok(match, `${hex} is a six-digit colour`);
  const [r, g, b] = [0, 2, 4].map((at) => {
    const channel = parseInt(match[1].slice(at, at + 2), 16) / 255;
    return channel <= 0.04045 ? channel / 12.92 : ((channel + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function contrast(a, b) {
  const [light, dark] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (light + 0.05) / (dark + 0.05);
}

const SURFACES = ['rail', 'bg', 'panel', 'card', 'hover', 'sel'];
const TEXT = ['ink', 'ink2', 'ink3', 'accent', 'accent-hover', 'danger-text', 'warn-ink', 'enc-fg'];

// [foreground, background, minimum]: WCAG 2.2 AA is 4.5:1 for text and 3:1
// for focus indicators, control borders and icons (1.4.3, 1.4.11).
const PAIRS = [
  ...TEXT.flatMap((text) => SURFACES.map((surface) => [text, surface, 4.5])),
  ['accent-ink', 'accent', 4.5],
  ['accent-ink', 'accent-hover', 4.5],
  // The brand orange as a fill (primary and send buttons), in every mode.
  ['brand-ink', 'brand', 4.5],
  ['brand-ink', 'brand-hover', 4.5],
  // Two-tone draws this account's own messages on --accent-soft, with every
  // text colour a message uses.
  ['ink', 'accent-soft', 4.5],
  ['ink2', 'accent-soft', 4.5],
  ['ink3', 'accent-soft', 4.5],
  ['accent', 'accent-soft', 4.5],
  ['warn-ink', 'warn-bg', 4.5],
  ['ink', 'line', 4.5],
  ['match-ink', 'match', 4.5],
  ...[0, 1, 2, 3, 4, 5].map((n) => ['on-solid', `avatar-${n}`, 4.5]),
  ...SURFACES.map((surface) => ['focus', surface, 3]),
  ['focus', 'accent-soft', 3],
  ...['rail', 'bg', 'panel', 'card', 'hover'].map((surface) => ['line-strong', surface, 3]),
  ...SURFACES.flatMap((surface) => [
    ['danger', surface, 3],
    ['secure', surface, 3]
  ]),
  ['on-solid', 'danger', 3],
  ['on-solid', 'secure', 3],
  ['ink3', 'line', 3]
];

// The selected room's tab: its name, its details and its icons on the tab,
// and its badge, which is drawn in reverse (tab on tab-ink).
const TAB_PAIRS = [
  ['tab-ink', 'tab', 4.5],
  ['tab-ink3', 'tab', 4.5],
  ['danger', 'tab', 3],
  ['secure', 'tab', 3],
  // The selected row's focus ring, on the tab and on the chrome around it.
  ...['tab', 'panel', 'hover', 'sel'].map((surface) => ['tab-focus', surface, 3])
];

const failuresOf = (tokens, pairs) =>
  pairs.flatMap(([fg, bg, minimum]) => {
    assert.ok(tokens[`--${fg}`] && tokens[`--${bg}`], `sets --${fg} and --${bg}`);
    const ratio = contrast(tokens[`--${fg}`], tokens[`--${bg}`]);
    return ratio >= minimum ? [] : [`--${fg} on --${bg}: ${ratio.toFixed(2)} < ${minimum}`];
  });

test('GIVEN the themes offered WHEN listed THEN there are six, each design in each mode', () => {
  assert.deepEqual(
    THEMES.map((theme) => theme.value),
    ['knob_dark', 'knob_light', 'paper_dark', 'paper_light', 'two_tone_dark', 'two_tone_light']
  );
  assert.deepEqual(
    DESIGNS.map((design) => design.value),
    ['knob', 'paper', 'two_tone']
  );
  assert.deepEqual(
    MODES.map((mode) => mode.value),
    ['dark', 'light']
  );
  assert.equal(new Set(DESIGNS.map((design) => design.label)).size, DESIGNS.length);
  for (const design of DESIGNS) {
    assert.ok(design.description.length > 20, design.value);
    for (const mode of MODES) {
      const theme = themeFor(design.value, mode.value);
      assert.equal(theme, `${design.value}_${mode.value}`);
      assert.equal(designOf(theme), design.value);
      assert.equal(modeOf(theme), mode.value);
    }
  }
  assert.equal(DEFAULT_THEME, 'knob_dark');
  // The default block also styles a root with no theme or an unknown one.
  assert.ok(
    rules.some(
      (rule) => rule.selectors.includes(':root') && rule.selectors.includes(":root[data-theme='knob_dark']")
    )
  );
});

test('GIVEN each theme WHEN its tokens are read THEN it sets every token the default theme sets, and no other', () => {
  const names = Object.keys(themeBlock(DEFAULT_THEME)).sort();
  assert.ok(names.length >= 25);
  for (const { value } of THEMES) {
    assert.deepEqual(Object.keys(themeBlock(value)).sort(), names, value);
  }
});

test('GIVEN the chrome blocks WHEN read THEN only Two-tone has them, each setting the theme tokens and the tab tokens', () => {
  const names = [...Object.keys(themeBlock(DEFAULT_THEME)), ...TAB_TOKENS].sort();
  for (const theme of CHROME_THEMES) {
    assert.deepEqual(Object.keys(chromeBlock(theme)).sort(), names, theme);
  }
  const chromes = rules.flatMap((rule) => rule.selectors.filter((selector) => selector.endsWith(' .chrome')));
  assert.deepEqual(
    chromes.sort(),
    CHROME_THEMES.map((theme) => `:root[data-theme='${theme}'] .chrome`)
  );
  // Inherited text keeps the colour the parent computed, so a chrome must
  // set its own, or text in it stays the room's ink (dark on charcoal).
  assert.ok(
    rules.some(
      (rule) =>
        rule.selectors.includes('.chrome') &&
        rule.declarations.some(([name, value]) => name === 'color' && value === 'var(--ink)')
    )
  );
});

for (const { value: theme, mode } of THEMES) {
  test(`GIVEN the ${theme} theme WHEN its colour pairs are measured THEN text and focus indicators meet WCAG AA`, () => {
    assert.deepEqual(failuresOf(resolved(theme), PAIRS), []);
  });

  test(`GIVEN the ${theme} theme WHEN its surfaces are compared THEN hover and selection stand apart, in its mode`, () => {
    const tokens = resolved(theme);
    const level = Object.fromEntries(SURFACES.map((surface) => [surface, luminance(tokens[`--${surface}`])]));
    if (mode === 'dark') {
      // Each layer is lighter than the one below.
      for (let i = 1; i < SURFACES.length; i += 1) {
        const [above, below] = [SURFACES[i], SURFACES[i - 1]];
        assert.ok(level[above] > level[below], `--${above} is lighter than --${below}`);
      }
    } else {
      // Hover and selection darken the resting surfaces under them.
      for (const surface of ['bg', 'panel', 'card']) {
        assert.ok(level.hover < level[surface], `--hover is darker than --${surface}`);
      }
      assert.ok(level.sel < level.hover, '--sel is darker than --hover');
      assert.ok(level.rail < level.panel, '--rail is darker than --panel');
    }
    // The page's own controls (scroll bars, inputs) draw in the theme's mode.
    const declared = block(`:root[data-theme='${theme}']`).declarations;
    assert.ok(declared.some(([name, value]) => name === 'color-scheme' && value === mode), theme);
  });
}

for (const theme of CHROME_THEMES) {
  test(`GIVEN the ${theme} theme's chrome WHEN its colour pairs are measured THEN they and the tab meet WCAG AA`, () => {
    assert.deepEqual(failuresOf(resolvedChrome(theme), [...PAIRS, ...TAB_PAIRS]), []);
    // The tab is the room's own colour, so the selected row joins the room.
    assert.equal(chromeBlock(theme)['--tab'], themeBlock(theme)['--bg']);
    assert.equal(chromeBlock(theme)['--tab-ink'], themeBlock(theme)['--ink']);
  });
}

test('GIVEN the selected room row in Two-tone WHEN it takes the tab colours THEN its focus ring takes the tab focus colour', () => {
  const selected = rules.filter((rule) =>
    rule.selectors.some((selector) => selector.includes(".room-item:has(> .room-row[aria-current='true'])"))
  );
  assert.equal(selected.length, 1);
  assert.deepEqual(
    selected[0].declarations.filter(([name]) => name.startsWith('--')),
    [
      ['--ink', 'var(--tab-ink)'],
      ['--ink2', 'var(--tab-ink3)'],
      ['--ink3', 'var(--tab-ink3)'],
      ['--focus', 'var(--tab-focus)']
    ]
  );
});

test('GIVEN the design layout rules WHEN read THEN each names a design this build has, and every design has rules', () => {
  const named = new Set(
    rules.flatMap((rule) =>
      rule.selectors.flatMap((selector) =>
        [...selector.matchAll(/data-design='([a-z_]+)'/g)].map(([, design]) => design)
      )
    )
  );
  assert.deepEqual(
    [...named].sort(),
    DESIGNS.map((design) => design.value).sort()
  );
});

// A colour written as a hex value, a colour function or a common name.
const COLOUR = /#[0-9a-f]{3,8}\b|\b(?:rgba?|hsla?|hwb|lab|lch|oklab|oklch|color)\(|(?<![\w-])(?:white|black|red|green|blue|orange|gr[ae]y|yellow|purple|pink|silver|navy|maroon)(?![\w-])/i;

test('GIVEN the stylesheet WHEN read outside the token blocks THEN every colour is a token', () => {
  const stray = rules
    .filter((rule) => !tokenRule(rule))
    .flatMap((rule) =>
      rule.declarations
        .filter(([, value]) => COLOUR.test(value))
        .map(([name, value]) => `${rule.selectors.join(', ')} { ${name}: ${value} }`)
    );
  assert.deepEqual(stray, []);
});

test('GIVEN the components WHEN read THEN none writes a colour of its own', async () => {
  const files = (await readdir(source, { recursive: true })).filter((name) => /\.(svelte|svg)$/.test(name));
  assert.ok(files.length > 10);
  for (const name of files) {
    const text = await readFile(new URL(name, source), 'utf8');
    assert.doesNotMatch(text, /#[0-9a-f]{6}\b|#[0-9a-f]{3}\b(?=["';\s])|\b(?:rgba?|hsla?)\(/i, name);
    assert.doesNotMatch(text, /<style[\s>]|\b(?:fill|stroke|color)=["'](?!none|currentColor)/i, name);
  }
});

test('GIVEN a stored theme WHEN it names a known theme THEN it is kept', () => {
  for (const { value } of THEMES) assert.equal(themeOf(value), value);
});

test("GIVEN a stored theme WHEN it is unknown, an older build's or not a theme name THEN the default theme is used", () => {
  const values = [
    'orange',
    'red',
    'blue',
    'green',
    'Knob_Dark',
    ' knob_dark',
    'knob',
    'two-tone_dark',
    '',
    'light',
    null,
    undefined,
    0,
    1,
    true,
    {},
    ['paper_light']
  ];
  for (const value of values) {
    const label = JSON.stringify(value) ?? 'undefined';
    assert.equal(themeOf(value), DEFAULT_THEME, label);
    assert.equal(designOf(value), 'knob', label);
    assert.equal(modeOf(value), 'dark', label);
  }
});

test('GIVEN the root element WHEN a theme is applied THEN it carries the theme, its design and its mode, or the default', () => {
  const root = { dataset: {} };
  assert.equal(applyTheme(root, 'paper_light'), 'paper_light');
  assert.deepEqual({ ...root.dataset }, { theme: 'paper_light', design: 'paper', mode: 'light' });
  assert.equal(applyTheme(root, 'two_tone_dark'), 'two_tone_dark');
  assert.deepEqual({ ...root.dataset }, { theme: 'two_tone_dark', design: 'two_tone', mode: 'dark' });
  assert.equal(applyTheme(root, 'sepia'), DEFAULT_THEME);
  assert.deepEqual({ ...root.dataset }, { theme: 'knob_dark', design: 'knob', mode: 'dark' });
  assert.equal(applyTheme(root, undefined), DEFAULT_THEME);
  assert.deepEqual({ ...root.dataset }, { theme: 'knob_dark', design: 'knob', mode: 'dark' });
});

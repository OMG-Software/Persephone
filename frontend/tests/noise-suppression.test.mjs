import assert from 'node:assert/strict';
import { after, before, test } from 'node:test';
import { createServer } from 'vite';
import { IDLE_CALL, NOISE_HELP, NOISE_LABEL, NOISE_OPTIONS, strongNoiseValue } from '../src/calls.ts';

let vite;
let render;
let CallDevices;

before(async () => {
  // Its own dependency cache, as in render.test.mjs: test files run in
  // parallel.
  vite = await createServer({
    configFile: './vite.config.js',
    cacheDir: 'node_modules/.vite-tests/noise-suppression',
    optimizeDeps: { noDiscovery: true },
    ssr: { optimizeDeps: { noDiscovery: true } },
    server: { middlewareMode: true, hmr: false, ws: false },
    appType: 'custom'
  });
  ({ default: CallDevices } = await vite.ssrLoadModule('/src/CallDevices.svelte'));
  ({ render } = await vite.ssrLoadModule('svelte/server'));
});

after(async () => {
  await vite?.close();
});

test('GIVEN the noise suppression menu values WHEN read THEN only "standard" turns strong noise suppression off', () => {
  assert.deepEqual(
    NOISE_OPTIONS.map((option) => option.value),
    ['strong', 'standard']
  );
  assert.equal(strongNoiseValue('strong'), true);
  assert.equal(strongNoiseValue('standard'), false);
  // A value the menu does not offer keeps the default, strong.
  assert.equal(strongNoiseValue(''), true);
  assert.equal(strongNoiseValue('off'), true);
  assert.equal(IDLE_CALL.strongNoise, true);
});

test('GIVEN the noise suppression help WHEN read THEN it says what strong adds, that it applies at once and that the device test does not use it', () => {
  assert.match(NOISE_HELP, /RNNoise/);
  assert.match(NOISE_HELP, /at once/);
  assert.match(NOISE_HELP, /microphone test below does not use it/);
});

test('GIVEN the call settings WHEN rendered before the devices are read THEN the noise menu shows Strong and both choices, waits disabled and has its help', () => {
  const body = render(CallDevices, { props: {} }).body;
  assert.ok(body.includes(`<label for="call-noise">${NOISE_LABEL}</label>`));
  const menu = body.match(/<select[^>]*id="call-noise"[^>]*>[\s\S]*?<\/select>/);
  assert.ok(menu, 'the menu is rendered');
  assert.match(menu[0], / disabled/);
  assert.match(menu[0], /aria-describedby="call-noise-help"/);
  assert.match(menu[0], /<option value="strong"[^>]*>Strong<\/option>/);
  assert.match(menu[0], /<option value="standard"[^>]*>Standard<\/option>/);
  assert.match(menu[0], /<option value="strong"[^>]* selected/);
  assert.ok(body.includes(`<p id="call-noise-help" class="note">${NOISE_HELP}</p>`));
});

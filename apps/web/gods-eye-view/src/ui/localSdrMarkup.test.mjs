/**
 * Copyright (c) 2026 VitruvianSoftware
 *
 * Permission is hereby granted, free of charge, to any person obtaining a copy
 * of this software and associated documentation files (the "Software"), to deal
 * in the Software without restriction, including without limitation the rights
 * to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
 * copies of the Software, and to permit persons to whom the Software is
 * furnished to do so, subject to the following conditions:
 *
 * The above copyright notice and this permission notice shall be included in
 * all copies or substantial portions of the Software.
 *
 * THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
 * IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
 * FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
 * AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
 * LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
 * OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
 * SOFTWARE.
 */

import '../testSupport/registerDom.mjs';
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

import { renderApplicationHtml } from '../testSupport/applicationHtml.mjs';
import { createBrowserViteConfig } from '../../build/vite.js';
import { R820T_GAIN_STEPS_DB } from '../sdr/gain.js';

const html = await renderApplicationHtml(
  readFileSync(new URL('../../index.html', import.meta.url), 'utf8'),
);

test('the Local SDR card lives in its own home, not Radio’s fold, with every control', () => {
  const markup = new DOMParser().parseFromString(html, 'text/html');
  const fold = markup.querySelector('details#radio-panel');
  const homes = markup.querySelectorAll('.sdr-card-home[hidden]');
  const cards = markup.querySelectorAll('#sdr-radio-card');
  assert.ok(fold, 'the Radio fold exists');
  assert.equal(homes.length, 1, 'the receiver has one hidden home');
  assert.equal(cards.length, 1, 'there is one receiver card');
  assert.ok(homes[0].contains(cards[0]), 'the hidden home contains the card');
  assert.equal(fold.contains(cards[0]), false, 'the fold does not contain it');
  for (const id of [
    'sdr-connection-state',
    'sdr-receiver-select',
    'sdr-connect-btn',
    'sdr-locate-btn',
    'sdr-change-device-btn',
    'sdr-mode-fm-btn',
    'sdr-mode-adsb-btn',
    'sdr-gain-select',
    'sdr-adsb-stats',
    'sdr-stat-rate',
    'sdr-stat-heard',
    'sdr-stat-positioned',
    'sdr-stat-iq',
    'sdr-frequency-input',
    'sdr-tune-btn',
    'sdr-seek-back-btn',
    'sdr-seek-forward-btn',
    'sdr-volume',
    'sdr-status',
    'sdr-feed-status',
  ]) {
    assert.match(html, new RegExp(`id="${id}"`), `${id} is missing`);
  }
  assert.match(
    html,
    /id="sdr-status"[^>]*>Connect an SDR receiver to begin\.</,
  );
});

test('the gain control offers AUTO plus every R820T step', () => {
  const start = html.indexOf('id="sdr-gain-select"');
  const select = html.slice(start, html.indexOf('</select>', start));
  const values = [...select.matchAll(/<option value="([^"]+)"/g)].map(
    (match) => match[1],
  );
  assert.deepEqual(values, [
    'auto',
    ...R820T_GAIN_STEPS_DB.map((step) => step.toFixed(1)),
  ]);
});

test('worker-reached SDR dependencies are pre-bundled and builds keep a separate cache', () => {
  const serve = createBrowserViteConfig();
  for (const dependency of [
    '@jtarrio/signals/demod/demodulator.js',
    '@jtarrio/signals/demod/modes.js',
    '@jtarrio/webrtlsdr/rtlsdr.js',
  ]) {
    assert.ok(serve.optimizeDeps.include.includes(dependency), dependency);
  }
  assert.equal(serve.cacheDir, undefined);
  assert.equal(
    createBrowserViteConfig({ command: 'build' }).cacheDir,
    'node_modules/.vite-build',
  );
});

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

import test from 'node:test';
import assert from 'node:assert/strict';
import {
  DETECTION_THEME_MAP,
  NATIVE_CARD_STYLE,
  NATIVE_CARD_THEME_PLATES,
  mixColorTowardWhite,
  nativeCardPlateForTheme,
  normalizeOverlayColor,
  resolveOverlayThemeKey,
} from './worldOverlayTokens.js';
import { TRANSIT_TIER_KEYS } from '../data/transitPresetStyle.js';

test('every detection theme carries a distinct bracket colour for every transit mode', () => {
  // The detection canvas composites above the post-FX chain, so these are
  // literal screen colours in every preset — the mode signal the sprites
  // lose under NVG and FLIR. A missing key would silently fall back to the
  // theme's line colour and every mode would bracket alike.
  for (const [name, theme] of Object.entries(DETECTION_THEME_MAP)) {
    const seen = new Set();
    for (const key of TRANSIT_TIER_KEYS) {
      const colour = theme.tiers?.[key];
      assert.match(colour || '', /^#[0-9a-f]{6}$/i, `${name} ${key}`);
      if (key !== 'transit_unknown') seen.add(colour.toLowerCase());
    }
    assert.equal(
      seen.size,
      TRANSIT_TIER_KEYS.length - 1,
      `${name}: the five real modes differ`,
    );
  }
});

test('native card tokens expose Cockpit Glass geometry and 0.84 themed plates across all presets', () => {
  assert.equal(NATIVE_CARD_STYLE.radius, 2);
  assert.equal(NATIVE_CARD_STYLE.plateAlpha, 0.84);
  assert.equal(NATIVE_CARD_STYLE.borderColor, '#e8f4ff');
  assert.equal(NATIVE_CARD_STYLE.borderAlpha, 0.18);
  assert.equal(NATIVE_CARD_STYLE.borderWidth, 0.85);
  assert.equal(NATIVE_CARD_STYLE.padX, 8);
  assert.equal(NATIVE_CARD_STYLE.padY, 6);
  assert.equal(NATIVE_CARD_STYLE.minWidth, 132);
  assert.equal(NATIVE_CARD_STYLE.maxWidth, 236);
  assert.equal(NATIVE_CARD_STYLE.lineHeight, 14);
  assert.equal(NATIVE_CARD_STYLE.tickGapPx, 10);
  assert.equal(NATIVE_CARD_STYLE.morphDurationMs, 160);
  assert.equal(NATIVE_CARD_STYLE.detailFadeStartMs, 80);
  assert.equal(NATIVE_CARD_STYLE.detailFadeEndMs, 200);

  for (const [alias, expectedKey] of [
    ['normal', '_default'],
    ['satellite', '_default'],
    ['crt', 'retro'],
    ['retro', 'retro'],
    ['nvg', 'surveillance'],
    ['surveillance', 'surveillance'],
    ['flir', 'thermal'],
    ['thermal', 'thermal'],
    ['noir', 'noir'],
  ]) {
    assert.equal(resolveOverlayThemeKey(alias), expectedKey, alias);
    const plate = nativeCardPlateForTheme(alias);
    assert.equal(plate, NATIVE_CARD_THEME_PLATES[expectedKey]);
    assert.match(plate, /^rgba\(\d+, \d+, \d+, 0\.84\)$/);
  }
});

test('normalizeOverlayColor and mixColorTowardWhite support hex, rgb triplets, and rgb()', () => {
  assert.equal(normalizeOverlayColor('224, 82, 82'), 'rgb(224, 82, 82)');
  assert.equal(normalizeOverlayColor('#39d0ff'), '#39d0ff');
  assert.equal(normalizeOverlayColor(''), '#6be8ff');

  assert.equal(mixColorTowardWhite('#000000', 0.5), 'rgb(128, 128, 128)');
  assert.equal(mixColorTowardWhite('224, 82, 82', 0.28), 'rgb(233, 130, 130)');
  assert.equal(mixColorTowardWhite('#39d0ff', 0.28), 'rgb(112, 221, 255)');
  assert.equal(
    mixColorTowardWhite('rgb(100, 150, 200)', 0),
    'rgb(100, 150, 200)',
  );
});

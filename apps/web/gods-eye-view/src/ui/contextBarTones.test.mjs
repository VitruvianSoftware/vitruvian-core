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

// The Context bar's part colours stay apart from a distress beacon's red, so
// a bar part never reads as an alarm, and are none of the vessel category
// chips' colours, so a part never reads as another category.
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { DISTRESS_BEACON_STYLE } from '../data/vesselLabels.js';
import { VESSEL_CATEGORY_SWATCH } from '../data/vesselCategoryLabels.js';

const hue = (css) => {
  const [r, g, b] = [1, 3, 5].map(
    (i) => parseInt(css.slice(i, i + 2), 16) / 255,
  );
  const max = Math.max(r, g, b);
  const d = max - Math.min(r, g, b);
  if (d === 0) return 0;
  const h =
    max === r
      ? ((g - b) / d) % 6
      : max === g
        ? (b - r) / d + 2
        : (r - g) / d + 4;
  return (h * 60 + 360) % 360;
};

test('no Context bar tone is a red near the distress beacon or a category chip colour', () => {
  const css = readFileSync(
    new URL('./styles/entity-card.css', import.meta.url),
    'utf8',
  );
  const tones = [
    ...css.matchAll(
      /\.view-context__bar \[data-tone='(\d)'\][^{]*\{\s*background: (#[0-9a-f]{6});/gi,
    ),
  ].map(([, tone, colour]) => [tone, colour]);
  assert.equal(tones.length, 7);
  const beacon = hue(DISTRESS_BEACON_STYLE.css);
  const swatches = Object.values(VESSEL_CATEGORY_SWATCH).map((css) =>
    css.toLowerCase(),
  );
  for (const [tone, colour] of tones) {
    const apart = Math.abs(hue(colour) - beacon);
    assert.ok(Math.min(apart, 360 - apart) >= 30, `tone ${tone} ${colour}`);
    assert.ok(
      !swatches.includes(colour.toLowerCase()),
      `tone ${tone} ${colour}`,
    );
  }
});

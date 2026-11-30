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

// The synthetic vessel fixtures of the QA harnesses use MMSIs whose category
// the map shows by default.
import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { fileURLToPath } from 'node:url';
import {
  vesselCategory,
  DEFAULT_VESSEL_CATEGORY_VISIBILITY,
} from './data/vesselTypes.js';

const read = (name) =>
  fs.readFileSync(fileURLToPath(new URL(name, import.meta.url)), 'utf8');

test('synthetic harbor visibility: QA fixture MMSIs are shown by default', () => {
  const cards = read('../scripts/qa-vessel-cards.mjs').match(
    /mmsiBase = portKey === 'rotterdam' \? (\d+) : (\d+)/,
  );
  const harbor = read('../scripts/qa-focus-evidence.mjs').match(
    /mmsi: String\((\d+) \+ i\)/,
  );
  for (const base of [cards[1], cards[2], harbor[1]]) {
    const category = vesselCategory({ mmsi: base, type: 'Cargo' });
    assert.equal(
      DEFAULT_VESSEL_CATEGORY_VISIBILITY[category],
      true,
      `${base} -> ${category}`,
    );
  }
});

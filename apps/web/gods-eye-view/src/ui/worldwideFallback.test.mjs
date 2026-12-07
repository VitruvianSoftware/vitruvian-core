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

import assert from 'node:assert/strict';
import test from 'node:test';
import { selectCountTiles } from './layerCounts.js';

test('off flights use saved loaded count when no worldwide total', () => {
  const now = Date.UTC(2026, 11, 3);
  const saved = { flights: { count: 17, at: now - 60_000 } };
  const rows = ['flights', 'satellites', 'cctv'].map((id) => ({
    id,
    enabled: false,
    name: id,
  }));
  const tiles = selectCountTiles(rows, {
    worldwide: {},
    recent: (id) => saved[id] ?? null,
    now,
    toneOf: () => 'nominal',
    kindOf: () => 'items',
  });
  const flights = tiles.find((tile) => tile.id === 'flights');
  assert.equal(
    flights?.count,
    17,
    `flights tile: ${JSON.stringify({ count: flights?.count, pending: flights?.pending })}`,
  );
  assert.equal(flights.worldwide, false);
});

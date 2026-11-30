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
import { perfBudgetTestOptions } from '../../scripts/run-perf-tests.mjs';
import { createAnalystEngine } from './analystEngine.js';

// What the scan answers, and that it yields, is checked in analystEngine.test.mjs.
test(
  'ranking 250k rows stays within a budget',
  perfBudgetTestOptions(),
  async () => {
    const rows = Array.from({ length: 250_000 }, (_, i) => ({
      id: `F${i}`,
      lat: (i % 170) - 85,
      lon: (i % 350) - 175,
      frp: (i * 7919) % 100_003,
    }));
    const engine = createAnalystEngine({
      getRecords: () => rows,
      getViewContext: () => ({ lat: 0, lon: 0, viewRadiusKm: 25 }),
    });
    const started = performance.now();
    const result = await engine.query({
      layers: ['local-firms'],
      scope: { kind: 'anywhere' },
      sortBy: 'frp',
      limit: 1,
    });
    const elapsed = performance.now() - started;
    assert.equal(result.count, 250_000);
    assert.equal(result.items[0].frp, 100_002);
    console.log(`[analyst] ranking 250,000 rows: ${elapsed.toFixed(1)} ms`);
    assert.ok(elapsed < 400, `took ${Math.round(elapsed)} ms`);
  },
);

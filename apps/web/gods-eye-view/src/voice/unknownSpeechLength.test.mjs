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

// The spoken analyst line keeps its <=25-word contract (speech.js header) and
// does not name one left-out flight twice when it lacks two filtered fields.
import test from 'node:test';
import assert from 'node:assert/strict';
import { attachVoiceResult } from './speech.js';
import { countWords } from './speechLint.js';

test('unknown values on two filtered fields keep the spoken line within 25 words', () => {
  const say = attachVoiceResult('analyst_query', {
    ok: true,
    action: 'analyst_query',
    count: 0,
    complete: true,
    scopeLabel: 'anywhere in the loaded data',
    coverage: { layersQueried: [{ layerKey: 'flights' }] },
    items: [],
    flightsFilterNote: 'Flights shows only airliners, so other flights are not counted.',
    unknownValues: [
      { field: 'routeOrigin', records: 1 },
      { field: 'routeDestination', records: 1 },
    ],
    summary: { count: 0, unknown: { routeOrigin: 1, routeDestination: 1 }, unknownRecords: 1 },
  }).say;
  assert.ok(countWords(say) <= 25, `too long (${countWords(say)} words): ${say}`);
  assert.match(say, / 1 not counted: origin or destination unknown\. /);
});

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
import { useUserTimingTimeline } from './userTiming.js';
import { PHASE_COLLECT, phaseBegin, phaseEnd } from './data/detectionPhases.js';
import { drainWildlifeWork } from './layers/wildlifeSightings/performance.js';

function* oneStage() {
  yield 'rank';
  return 0;
}

test('one switch turns the measures on and off, clearing them as it stops', (t) => {
  const measured = [];
  const cleared = [];
  const timeline = {
    now: () => 1,
    mark() {},
    measure: (name) => measured.push(name),
    clearMarks() {},
    clearMeasures: (name) => cleared.push(name),
  };
  const work = () => {
    phaseBegin(PHASE_COLLECT);
    phaseEnd(PHASE_COLLECT);
    drainWildlifeWork(oneStage());
  };
  work();
  assert.deepEqual(measured, []);
  useUserTimingTimeline(timeline);
  t.after(() => useUserTimingTimeline(null));
  work();
  assert.deepEqual(measured, [
    'detection:collect',
    'wildlife-sightings:bucket',
    'wildlife-sightings:rank',
  ]);
  cleared.length = 0;
  useUserTimingTimeline(null);
  assert.ok(cleared.includes('detection:collect'));
  assert.ok(cleared.includes('wildlife-sightings:rank'));
  measured.length = 0;
  work();
  assert.deepEqual(measured, []);
});

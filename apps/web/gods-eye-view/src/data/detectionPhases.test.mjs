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
  PHASE_CLEAR_MS,
  PHASE_NAMES,
  PHASE_SOLVE,
  PHASE_SWEEP,
  phaseBegin,
  phaseEnd,
  useDetectionPhaseTimeline,
} from './detectionPhases.js';

test('a phase is measured by its name from its start, with the same options every time, and cleared every PHASE_CLEAR_MS', (t) => {
  let now = 1_000;
  const measured = [];
  const cleared = [];
  const options = new Set();
  const before = useDetectionPhaseTimeline({
    now: () => now,
    measure(name, o) {
      options.add(o);
      measured.push([name, o.start, o.end]);
    },
    clearMeasures: (name) => cleared.push(name),
  });
  t.after(() => useDetectionPhaseTimeline(before));
  phaseBegin(PHASE_SWEEP);
  now += 4;
  phaseEnd(PHASE_SWEEP);
  phaseBegin(PHASE_SWEEP);
  now += 2;
  phaseEnd(PHASE_SWEEP);
  assert.deepEqual(measured, [
    [PHASE_NAMES[PHASE_SWEEP], 1_000, 1_004],
    [PHASE_NAMES[PHASE_SWEEP], 1_004, 1_006],
  ]);
  assert.equal(options.size, 1);
  assert.deepEqual(cleared, []);
  now += PHASE_CLEAR_MS;
  phaseBegin(PHASE_SOLVE);
  phaseEnd(PHASE_SOLVE);
  // Only what was measured since the last clear.
  assert.deepEqual(cleared, [PHASE_NAMES[PHASE_SWEEP]]);
});

test('a timeline without measure measures nothing', (t) => {
  const before = useDetectionPhaseTimeline({ now: () => 0 });
  t.after(() => useDetectionPhaseTimeline(before));
  phaseBegin(PHASE_SWEEP);
  phaseEnd(PHASE_SWEEP);
});

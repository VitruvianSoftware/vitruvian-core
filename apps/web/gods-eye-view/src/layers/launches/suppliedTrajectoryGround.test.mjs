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

// A pad on high ground lifts the start of the replay ascent; supplied
// trajectory fixes (drawn separately at their own altitude) must keep theirs.
import test from 'node:test';
import assert from 'node:assert/strict';
import { buildMissionPaths } from './paths.js';
import { fromDegrees, toCartographicRadians } from '../../geo/ellipsoid.js';

const pad = fromDegrees(100.29, 40.96, 0);
const fix5 = fromDegrees(100.3, 40.97, 5_000);
const fix10 = fromDegrees(100.32, 40.99, 10_000);
const orbit = Array.from({ length: 96 }, (_, i) => {
  const a = (i / 96) * 2 * Math.PI;
  return fromDegrees(100 + 60 * Math.cos(a), 40 * Math.sin(a), 400_000);
});
/** The 3D distance, metres, from a point to the nearest sample of a path. */
const nearestM = (path, target) =>
  Math.min(
    ...path.map((p) =>
      Math.hypot(p.x - target.x, p.y - target.y, p.z - target.z),
    ),
  );

test('supplied_trajectory_ground: supplied fixes keep their altitude when the pad is lifted', () => {
  const lifted = buildMissionPaths(
    pad,
    [fix5, fix10],
    orbit,
    null,
    1_000,
  ).ascentPath;
  const padH = toCartographicRadians(lifted[0]).height;
  assert.ok(Math.abs(padH - 1_000) < 1, `pad at ${padH}`);
  // The lift ends before the first fix and the blend starts after the last.
  for (const [name, fix] of [
    ['5 km', fix5],
    ['10 km', fix10],
  ]) {
    const missM = nearestM(lifted, fix);
    assert.ok(
      missM < 1,
      `the ${name} fix is ${missM.toFixed(1)} m off the path`,
    );
  }
});

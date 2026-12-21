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
import { createModel } from './model.js';
import { createCalibration } from './calibration.js';
import { DEFAULT_CAMERA_CALIBRATION } from './policy.js';

const parts = {};
parts.model = createModel({
  state: {},
  services: {
    focus: { focusPassIsNeeded: () => false, getFocusTarget: () => null },
  },
  parts,
  source: null,
});
parts.calibration = createCalibration({ state: {}, services: {}, parts });

test('cameras without a calibration of their own share one frozen default, the same values', () => {
  const a = { id: 'a', lat: 40.7, lon: -74, headingDeg: 90 };
  const b = {
    id: 'b',
    lat: 51.5,
    lon: -0.1,
    calibration: DEFAULT_CAMERA_CALIBRATION,
  };
  parts.model.ensureCameraPose(a);
  parts.model.ensureCameraPose(b);
  assert.equal(a.calibration, b.calibration);
  assert.ok(Object.isFrozen(a.calibration));
  assert.deepEqual(
    a.calibration,
    parts.calibration.normalizeCalibration(DEFAULT_CAMERA_CALIBRATION),
  );
  // Called again, it keeps the shared one.
  parts.model.ensureCameraPose(a);
  assert.equal(a.calibration, b.calibration);
  // A camera with its own keeps its own, normalised.
  const c = { id: 'c', lat: 1, lon: 1, calibration: { headingDeg: 12.34 } };
  parts.model.ensureCameraPose(c);
  assert.notEqual(c.calibration, a.calibration);
  assert.equal(c.calibration.headingDeg, 12.3);
});

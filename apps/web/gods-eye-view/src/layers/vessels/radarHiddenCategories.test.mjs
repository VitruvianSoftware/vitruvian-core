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

// Bridge radar must leave out hidden categories, as the map does.
import test from 'node:test';
import assert from 'node:assert/strict';
import { north, observation, setupVesselLayer } from './vesselLayerFixture.mjs';

test('bridge radar leaves out hidden categories before its cap', async () => {
  const { layer } = await setupVesselLayer([
    observation('366999004', {
      latitude: north(1),
      type: 'Manned VTS',
      speedMps: 0,
    }),
    observation('366000002', { latitude: north(2), type: '70' }),
    observation('366000003', { latitude: north(0.3), type: '80' }),
  ]);
  const ids = (cap) =>
    layer.getRadarContacts(54.5, 10.2, 6000, cap).map((c) => c.id);
  // With Other hidden, the VTS station is not drawn.
  layer.setParams({ other: false });
  assert.deepEqual(ids(3), ['366000003', '366000002']);
  layer.setParams({ tankers: false });
  // The hidden tanker must not take the only slot from the visible cargo ship.
  assert.deepEqual(ids(1), ['366000002']);
  layer.setParams({ tankers: true });
  assert.deepEqual(ids(1), ['366000003']);
});

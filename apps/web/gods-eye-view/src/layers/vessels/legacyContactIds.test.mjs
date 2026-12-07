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

// A contact keyed by its padded MMSI is still found by the 7- or 8-digit id an
// older link carries.
import test from 'node:test';
import assert from 'node:assert/strict';
import { observation, setupVesselLayer } from './vesselLayerFixture.mjs';

test('shortened ids find the padded contact', async () => {
  const { layer } = await setupVesselLayer([
    observation('002442234', { type: '' }),
    observation('023661234', { type: '70' }),
  ]);
  for (const [legacy, padded] of [
    ['2442234', '002442234'],
    ['23661234', '023661234'],
  ]) {
    assert.equal(layer.hasContact(padded), true, padded);
    assert.equal(layer.hasContact(legacy), true, legacy);
    assert.equal(layer.selectById(legacy), true, legacy);
    assert.equal(layer.getSelectedInfo()?.id, padded);
  }
});

test('an exact provider id still wins over a shortened one', async () => {
  const { layer } = await setupVesselLayer([
    observation('002442234', { type: '' }),
    observation('2442234', { type: '70', mmsi: '' }),
  ]);
  assert.equal(layer.selectById('2442234'), true);
  assert.equal(layer.getSelectedInfo()?.id, '2442234');
});

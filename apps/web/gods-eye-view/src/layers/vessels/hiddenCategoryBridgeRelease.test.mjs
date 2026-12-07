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

// Leaving the bridge of a ship whose category was hidden during the ride
// keeps it selected and drawn: the selected vessel stays when its category
// is hidden.
import test from 'node:test';
import assert from 'node:assert/strict';
import { observation, setupVesselLayer } from './vesselLayerFixture.mjs';

test('bridge release keeps a selected ship whose category was hidden during the ride', async () => {
  const { layer, icons, publishedCards } = await setupVesselLayer([
    observation('366000020', { type: '80' }),
  ]);
  layer.selectById('366000020');
  layer.setCockpitSubject('366000020');
  layer.setParams({ tankers: false });
  // Held while ridden, as intended.
  assert.equal(layer.getSelectedInfo()?.id, '366000020');
  layer.setCockpitSubject(null);
  assert.equal(icons.item('366000020').show, true);
  assert.equal(layer.getSelectedInfo()?.id, '366000020');
  assert.deepEqual(publishedCards(), ['vessel:366000020']);
  layer.clearSelection();
  assert.equal(icons.item('366000020').show, false);
  assert.deepEqual(publishedCards(), []);
});

test('bridge release of a visible ship keeps its selection', async () => {
  const { layer, publishedCards } = await setupVesselLayer([
    observation('366000021', { type: '80' }),
  ]);
  layer.selectById('366000021');
  layer.setCockpitSubject('366000021');
  layer.setCockpitSubject(null);
  assert.equal(layer.getSelectedInfo()?.id, '366000021');
  assert.deepEqual(publishedCards(), ['vessel:366000021']);
});

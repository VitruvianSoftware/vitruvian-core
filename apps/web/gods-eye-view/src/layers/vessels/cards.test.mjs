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

// The card and HUD text of what is not a vessel.
import test from 'node:test';
import assert from 'node:assert/strict';
import { observation, setupVesselLayer } from './vesselLayerFixture.mjs';

// The ambient card of a contact known only by its MMSI prefix names its kind,
// as its selected card does.
test('ambient cards of prefix-only contacts name their kind', async () => {
  const { layer, record } = await setupVesselLayer([
    observation('974123456', { type: '' }),
    observation('111244100', { type: '' }),
    observation('002442234', { type: '' }),
  ]);
  const ambient = (id) =>
    layer.testing.parts.cards.buildVesselCard(record(id)).details;
  assert.deepEqual(ambient('974123456'), ['DISTRESS BEACON · EPIRB']);
  assert.deepEqual(ambient('002442234'), ['COAST STATION']);
  assert.match(ambient('111244100')[0] ?? '', /^SAR AIRCRAFT · .*KT · 180°$/);
});

test('an explicit station type keeps its own text on its ambient card', async () => {
  const { layer, record } = await setupVesselLayer([
    observation('366999004', { type: 'Manned VTS', speedMps: 0 }),
  ]);
  assert.deepEqual(
    layer.testing.parts.cards.buildVesselCard(record('366999004')).details,
    ['MANNED VTS'],
  );
});

// A distress beacon whose type text says "Unknown" or names a ship still reads
// as a distress beacon on its card and HUD.
for (const type of ['Unknown', 'Cargo'])
  test(`a 974 beacon typed ${type} reads DISTRESS BEACON · EPIRB`, async () => {
    const { layer, log, record } = await setupVesselLayer([
      observation('974123457', { type }),
    ]);
    assert.equal(
      layer.testing.parts.cards.buildSelectedVesselCard(record('974123457'))
        .details[0],
      'DISTRESS BEACON · EPIRB',
    );
    assert.equal(layer.selectById('974123457'), true);
    assert.match(
      log.hud.filter(Boolean).at(-1).text,
      /DISTRESS BEACON · EPIRB/,
    );
  });

test('a beacon whose type text is EPIRB keeps it', async () => {
  const { layer, record } = await setupVesselLayer([
    observation('974123459', { type: 'EPIRB' }),
  ]);
  assert.equal(
    layer.testing.parts.cards.buildSelectedVesselCard(record('974123459'))
      .details[0],
    'EPIRB',
  );
});

// The HUD keeps the whole device name of an AIS-SART.
test('the HUD names an AIS-SART in full', async () => {
  const { layer, log, record } = await setupVesselLayer([
    observation('970123456', { type: '' }),
  ]);
  assert.equal(layer.selectById('970123456'), true);
  assert.match(
    layer.testing.parts.cards.buildSelectedVesselCard(record('970123456'))
      .details[0],
    /AIS-SART/,
  );
  assert.match(
    log.hud.filter(Boolean).at(-1).text,
    /DISTRESS BEACON · AIS-SART/,
  );
});

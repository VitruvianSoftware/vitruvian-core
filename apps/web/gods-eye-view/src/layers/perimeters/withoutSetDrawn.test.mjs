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

// On a renderer whose sets do not say `drawn` (no `setDrawn`), fills and edges
// change sets at once; with it, the sets a fire leaves keep it until a frame.
import assert from 'node:assert/strict';
import test from 'node:test';
import { CAPABILITIES } from '../../render/contract/index.js';
import {
  AT,
  LINE_MIN_VERTICES,
  SQUARE_VERTICES,
  fireAt,
  piece,
  snapshot,
  harness,
} from '../../testSupport/perimeterLayerHarness.mjs';

const WITHOUT = CAPABILITIES.filter((c) => c !== 'setDrawn');
const ours = (h, kind) =>
  h.renderer.testing
    .sets()
    .filter((id) => id.startsWith('fire-perimeters') && id.endsWith(kind));

for (const [name, capabilities, held] of [
  ['without setDrawn', WITHOUT, false],
  ['with setDrawn', undefined, true],
]) {
  test(`a merged fire releases its emptied fill set ${name}`, async () => {
    const most = 6000 / SQUARE_VERTICES;
    const fires = [fireAt('a', -120, 38)];
    let pieces = [
      piece('a', 'p1', AT, { count: most }),
      piece('a', 'p2', AT, { lon: -110 }),
    ];
    const h = harness(() => snapshot(fires, pieces), {}, { capabilities });
    await h.layer.update();
    const first = ours(h, ':fills');
    assert.equal(first.length, 2);
    pieces = [piece('a', 'p3', AT, { count: most })];
    await h.layer.update();
    assert.equal(ours(h, ':fills').length, held ? 2 : 1);
    h.renderer.frame.renderNow();
    assert.equal(ours(h, ':fills').length, 1);
    h.layer.destroy();
  });

  test(`a growing fire releases its edge in the old group ${name}`, async () => {
    const fires = [fireAt('a', -120, 38), fireAt('b', -119, 39)];
    let pieces = [
      piece('a', 'a1', AT),
      piece('b', 'b1', AT, { lon: -119, lat: 39 }),
    ];
    const h = harness(() => snapshot(fires, pieces), {}, { capabilities });
    await h.layer.update();
    const groupOfB = h.items('lines').get('fire-perimeter:b:b1:line:0').set;
    const count = Math.ceil(LINE_MIN_VERTICES / SQUARE_VERTICES);
    pieces = [piece('a', 'a2', AT, { count }), pieces[1]];
    await h.layer.update();
    const inB = () =>
      [...h.items('lines').values()]
        .filter((x) => x.set === groupOfB)
        .map((x) => x.id.split(':')[1])
        .sort();
    assert.deepEqual(inB(), held ? ['a', 'b'] : ['b']);
    h.renderer.frame.renderNow();
    assert.deepEqual(inB(), ['b']);
    h.layer.destroy();
  });
}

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

import assert from 'node:assert/strict';
import test from 'node:test';
import {
  AT,
  HOUR,
  fireAt,
  piece,
  snapshot,
  harness,
} from '../../testSupport/perimeterLayerHarness.mjs';
import { PERIMETER_LABEL_SOURCE_ID } from './index.js';

function withOverlay(read, host) {
  const published = host?.published ?? new Map();
  let onClick = null;
  let cardHit = null;
  const overlayHost = host?.overlayHost ?? {
    setEntries: (sourceId, list) => published.set(sourceId, list),
    setVisible() {},
    clearSource: (sourceId) => published.delete(sourceId),
  };
  const h = harness(read, {
    overlayHost,
    inputFor: () => ({
      onClick(handler) {
        onClick = handler;
        return () => {};
      },
    }),
    picking: {
      clickCard: () => cardHit,
      resolvePickId: (p) => p?.id ?? null,
      isOwnedByOtherLayer: () => false,
    },
  });
  return {
    ...h,
    published,
    labels: () => published.get(PERIMETER_LABEL_SOURCE_ID) ?? [],
    card: () => published.get('fire-perimeters')?.[0] ?? null,
    clickLabel(entryId) {
      cardHit = { sourceId: PERIMETER_LABEL_SOURCE_ID, entryId };
      onClick({ topHit: null, drawHit: null });
      cardHit = null;
    },
  };
}

test('a snapshot drawn whole drops the fill of a fire no longer listed, revision unchanged', async () => {
  const A = fireAt('A', -120, 38);
  const B = fireAt('B', -110, 38);
  const pieces = [
    piece('A', null, AT - HOUR),
    piece('B', null, AT - HOUR, { lon: -110 }),
  ];
  let fires = [A, B];
  const h = withOverlay(() => snapshot(fires, pieces, { revision: 'r1' }));
  const fireIds = (kind) =>
    new Set([...h.items(kind).values()].map((i) => i.meta?.fireId));
  await h.layer.update();
  assert.deepEqual([...fireIds('fills')].sort(), ['A', 'B']);
  fires = [B];
  await h.layer.update();
  for (const kind of ['fills', 'lines', 'halos'])
    assert.deepEqual([...fireIds(kind)], ['B'], kind);
  fires = [A, B];
  await h.layer.update();
  assert.deepEqual([...fireIds('fills')].sort(), ['A', 'B']);
  h.layer.destroy();
});

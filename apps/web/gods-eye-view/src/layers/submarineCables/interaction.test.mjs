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
import { createInteraction } from './interaction.js';
import * as picking from '../../data/pickRegistry.js';

/** The cable click handler, with its click and overlay seams faked. */
function harness({ overlayTop = null, info = null } = {}) {
  let onClick = null;
  const picked = [];
  const selected = [];
  let top = overlayTop;
  const interaction = createInteraction({
    state: { _enabled: true, _clickSubscription: null },
    parts: {
      rendering: {
        pickInfo: (hit) => {
          picked.push(hit);
          return info;
        },
        select: (record) => selected.push(record),
      },
    },
    inputFor: () => ({
      onClick: (fn) => {
        onClick = fn;
        return () => (onClick = null);
      },
    }),
    overlayHost: { hitTest: () => top },
    // The card on top at a click, as the registry answers from the host.
    picking: { clickCard: () => top },
  });
  interaction.beginInteraction({});
  return {
    picked,
    selected,
    setTop: (next) => {
      top = next;
    },
    click: (
      drawHit = { set: 'c', id: 'x' },
      windowHits = [],
      surface = !drawHit,
    ) =>
      onClick({
        screenPosition: { x: 5, y: 5 },
        drawHit,
        surface,
        windowHit: (width, height) => {
          windowHits.push([width, height]);
          return { drawHit: { set: 'c', id: 'beside' } };
        },
      }),
  };
}

// Cable labels are not interactive: an overlay entry under the pointer is
// another layer's card or label painted over the cable (a quake card), and
// that layer takes the click, so the cable does not also fly the camera.
test('a card painted over a cable keeps its click; with none the cable reads the pick', () => {
  const h = harness({
    overlayTop: { sourceId: 'earthquake-card', entryId: 'earthquake-card:ak1' },
  });
  h.click();
  assert.equal(h.picked.length, 0, 'the cable stands aside');
  h.setTop(null);
  h.click();
  assert.equal(
    h.picked.length,
    1,
    'with no card on top, the cable reads its pick',
  );
});

// A hit names its cable (and flies to it): the real-layer test in
// src/data/telegeographySubmarineCables.test.mjs covers it.
test('a click on nothing clears the name; a card on top leaves it as is', () => {
  const empty = harness();
  empty.click();
  assert.deepEqual(empty.selected, [null], 'a click on nothing clears it');

  const covered = harness({
    overlayTop: { sourceId: 'earthquake-card', entryId: 'earthquake-card:ak1' },
  });
  covered.click();
  assert.deepEqual(covered.selected, [], "another layer's card keeps it as is");
});

// Cable lines are thin: a click just beside one, over nothing drawn, finds it
// in a small window; a click on something else drawn is that thing's.
test('a click beside a thin cable line finds it in a small window', () => {
  const h = harness();
  const windows = [];
  h.click(null, windows);
  assert.deepEqual(windows, [[9, 9]]);
  assert.deepEqual(h.picked, [{ set: 'c', id: 'beside' }]);

  const onOther = harness();
  const none = [];
  onOther.click({ set: 'flights', id: 'abc' }, none);
  assert.deepEqual(
    none,
    [],
    'something drawn under the pointer is not passed over',
  );
  assert.deepEqual(onOther.picked, [{ set: 'flights', id: 'abc' }]);

  // A model or contact of another layer drawn outside the draw sets: no
  // draw-set item, but not bare ground either; the cable stays out of it.
  const onModel = harness();
  const model = [];
  onModel.click(null, model, false);
  assert.deepEqual(model, [], 'a click on something else is not passed over');
  assert.deepEqual(onModel.selected, [null]);
});

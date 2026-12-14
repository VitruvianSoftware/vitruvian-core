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

// After a pass's Image, Inspect shows over any open card, at Recent Imagery's
// days, once the layer's readout is there.
import '../testSupport/registerDom.mjs';
import test from 'node:test';
import assert from 'node:assert/strict';
import { nextTick } from 'vue';
import { imageryInInspect, showImageryInInspect } from './contextLists.js';
import { CONTEXT_SHOW_VIEW_EVENT } from './contextEvents.js';

function listener() {
  const target = new EventTarget();
  const seen = [];
  target.addEventListener(CONTEXT_SHOW_VIEW_EVENT, (event) =>
    seen.push(event.detail),
  );
  return { target, seen };
}

test('Inspect is asked for Recent Imagery’s section once the readout shows', async (t) => {
  t.after(() => {
    imageryInInspect.value = false;
  });
  imageryInInspect.value = false;
  const { target, seen } = listener();
  const shown = showImageryInInspect({ target });
  await nextTick();
  assert.deepEqual(seen, [], 'nothing while the readout is not there');
  imageryInInspect.value = true;
  assert.equal(await shown, true);
  assert.deepEqual(seen, [
    { inspect: true, overview: true, section: 'recent-imagery' },
  ]);
});

test('a readout that never shows asks for nothing', async () => {
  imageryInInspect.value = false;
  const { target, seen } = listener();
  assert.equal(await showImageryInInspect({ target, timeoutMs: 20 }), false);
  assert.deepEqual(seen, []);
});

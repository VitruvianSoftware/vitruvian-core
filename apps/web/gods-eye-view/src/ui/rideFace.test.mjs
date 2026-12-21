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

// src/ui/rideFace.test.mjs — a card's entry button speaks the page's
// language: the built-in faces are worded, a provider's own face is kept.
import test from 'node:test';
import assert from 'node:assert/strict';
import { rideFaceFor } from './rideFace.js';
import { setLocale } from '../i18n/index.js';

test('the built-in entry faces follow the page language', async (t) => {
  t.after(() => setLocale('en'));
  await setLocale('sv');
  assert.deepEqual(rideFaceFor({ layerId: 'flights' }, null), {
    icon: 'flight',
    label: 'Öppna cockpit',
  });
  assert.equal(rideFaceFor({ layerId: 'trains' }, null).label, 'Förarhyttsvy');
});

test("a provider's face is shown as it gave it", async (t) => {
  t.after(() => setLocale('en'));
  await setLocale('sv');
  const presence = {
    entryAvailable: true,
    entryLayerId: 'example-layer',
    entryId: 'a1',
    entryFace: { icon: 'tram', label: 'Cab view' },
  };
  const card = { layerId: 'example-layer', identity: { id: 'a1' } };
  assert.deepEqual(rideFaceFor(card, presence), { icon: 'tram', label: 'Cab view' });
});

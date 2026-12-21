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

// The Hebrew hints show the Omnibar command prefix ">" in RTL text. A bare
// U+003E there is mirrored by the bidi algorithm and drawn as "<", so it must
// be isolated with U+200E (LRM) on both sides, as the Arabic catalog does.
import assert from 'node:assert/strict';
import test from 'node:test';
import { setLocale, t } from './index.js';

const KEYS = [
  'Press / to search places, live flights, ships or > commands.',
  'Search places, layers, flights… or ask GEV  ·  > for commands',
];

for (const key of KEYS) {
  test(`he keeps the > command prefix left-to-right: ${key}`, () => {
    setLocale('he');
    const text = t(key);
    const at = text.indexOf('>');
    assert.notEqual(at, -1, text);
    assert.equal(text[at - 1], '‎', `no LRM before >: ${JSON.stringify(text)}`);
    assert.equal(text[at + 1], '‎', `no LRM after >: ${JSON.stringify(text)}`);
  });
}

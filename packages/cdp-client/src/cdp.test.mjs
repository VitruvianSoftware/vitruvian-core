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

import assert from "node:assert/strict";
import test from "node:test";
import { keyFields, waitFor } from "./cdp.mjs";

test("a printable key types its character", () => {
  assert.deepEqual(keyFields("]"), {
    key: "]",
    code: "BracketRight",
    windowsVirtualKeyCode: 221,
    modifiers: 0,
    text: "]",
  });
  assert.equal(keyFields("a", { shift: true }).text, "A");
});

test("a chord with Alt types nothing and carries its modifier bits", () => {
  const f = keyFields("d", { alt: true, shift: true });
  assert.equal(f.code, "KeyD");
  assert.equal(f.text, undefined);
  assert.equal(f.modifiers, 1 | 8);
});

test("named keys and unknown keys", () => {
  assert.equal(keyFields("Escape").windowsVirtualKeyCode, 27);
  assert.throws(() => keyFields("é"), /no key code/);
});

test("waitFor returns the first truthy value and gives up after the timeout", async () => {
  let n = 0;
  assert.equal(await waitFor(() => ++n === 3 && "done", { every: 1 }), "done");
  assert.equal(await waitFor(() => false, { timeout: 20, every: 5 }), false);
});

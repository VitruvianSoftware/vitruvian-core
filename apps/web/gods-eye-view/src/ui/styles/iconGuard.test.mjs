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
import { readFileSync } from 'node:fs';
import test from 'node:test';

const stylesheet = (name) =>
  readFileSync(new URL(name, import.meta.url), 'utf8').replace(
    /\/\*[\s\S]*?\*\//g,
    '',
  );
const kit = stylesheet('./kit.css');

test("an icon's glyph stays in its box under a page-wide jQuery UI .ui-icon rule", () => {
  const rule = kit.match(/\.ui-icon\.ui-icon\s*\{([^}]*)\}/);
  assert.ok(rule, 'a doubled class outranks a single-class .ui-icon rule');
  for (const declaration of [
    /margin-top:\s*0/,
    /text-indent:\s*0/,
    /overflow:\s*visible/,
    /background-image:\s*none/,
    /width:\s*auto/,
    /height:\s*auto/,
  ])
    assert.match(rule[1], declaration);
});

test("the close-up map's theme button keeps its glyph centred under a jQuery UI .ui-button rule", () => {
  const rule = stylesheet('./entity-card.css').match(
    /\.close-up-map__theme\s*\{([^}]*)\}/,
  );
  assert.ok(rule);
  assert.match(rule[1], /padding:\s*0/);
});

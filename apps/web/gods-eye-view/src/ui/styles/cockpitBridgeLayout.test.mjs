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

// src/ui/styles/cockpitBridgeLayout.test.mjs — where the bridge radar console
// sits, read from its stylesheet: physical left in every direction, and a
// Previous and Next row that stays when the scope does not fit.
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

const css = readFileSync(
  new URL('./cockpitBridge.css', import.meta.url),
  'utf8',
);

/** The declarations of the first rule whose selector ends with `selector`. */
function declarations(source, selector) {
  const at = source.indexOf(`${selector} {`);
  assert.notEqual(at, -1, `no rule for ${selector}`);
  return source.slice(at, source.indexOf('}', at));
}

/** The body of the `@media` block with this exact query. */
function mediaBlock(query) {
  const start = css.indexOf(`@media ${query} {`);
  assert.notEqual(start, -1, `no @media ${query}`);
  let depth = 0;
  for (let i = css.indexOf('{', start); i < css.length; i++) {
    if (css[i] === '{') depth++;
    else if (css[i] === '}' && --depth === 0) return css.slice(start, i);
  }
  throw new Error('unclosed @media block');
}

test('the radar console keeps physical left, so RTL leaves the right to the briefing', () => {
  const rule = declarations(
    css,
    "#cockpit-hud[data-subject='vessel'] .cockpit-radar-console",
  );
  assert.match(rule, /\n\s*left:/);
  assert.doesNotMatch(rule, /inset-inline-start/);
});

test('a window too small for the scope keeps the Previous and Next row', () => {
  const block = mediaBlock('(max-width: 760px), (max-height: 600px)');
  const console = declarations(
    block,
    "#cockpit-hud[data-subject='vessel'] .cockpit-radar-console",
  );
  assert.doesNotMatch(console, /display:\s*none/);
  assert.match(
    block,
    /:is\(\.cockpit-radar-scope, \.cockpit-radar-readout, \.cockpit-radar-beyond\) \{\s*display: none;/,
  );
  assert.doesNotMatch(
    block,
    /\.cockpit-radar-header[^{]*\{[^}]*display:\s*none/,
  );
});

test('a short wide window keeps the Previous and Next row at physical left', () => {
  const selector = "#cockpit-hud[data-subject='vessel'] .cockpit-radar-console";
  const compact = declarations(
    mediaBlock('(max-width: 760px), (max-height: 600px)'),
    selector,
  );
  assert.doesNotMatch(compact, /\bright:|left:\s*auto/);
  assert.match(
    declarations(mediaBlock('(max-width: 760px)'), selector),
    /right:\s*var\(--cockpit-bridge-edge\)/,
  );
});

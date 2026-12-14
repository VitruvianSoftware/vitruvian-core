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

// An open run reads like Inspect: its page sits straight on the panel, with
// no list card or imagery frame around it, and its sections are labelled.
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

const css = readFileSync(
  new URL('./styles/entity-card.css', import.meta.url),
  'utf8',
);
const block = (selector) => {
  const at = css.indexOf(`${selector} {`);
  assert.ok(at >= 0, `${selector} has a rule`);
  return css.slice(at, css.indexOf('}', at));
};

test("the Runs list card drops its frame while a run's page shows", () => {
  const rule = block('.workflow-runs.context-list-card--detail');
  assert.match(rule, /background: none/);
  assert.match(rule, /border: 0/);
  assert.match(rule, /padding-inline: 0/);
});

test("Recent Imagery's run has no frame of its own", () => {
  const rule = block('.view-context__imagery');
  assert.doesNotMatch(rule, /border: 1px/);
  assert.doesNotMatch(rule, /background: rgba/);
  assert.match(rule, /padding: 0/);
});

test('the list view stacks the days in one column', () => {
  const rule = block(
    ".view-context__imagery\n  .recent-imagery-readout[data-day-view='list']\n  .ri-strip\n  .nearby-lists__layer\n  ul",
  );
  assert.match(rule, /grid-template-columns: minmax\(0, 1fr\)/);
});

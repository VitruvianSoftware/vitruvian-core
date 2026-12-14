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

// A run's Steps row closes the card: a thin rule, STEPS at its left and an
// open box at its right that turns when it opens. It sits in the card's flow
// (not over the rows), so it needs no background of its own, and an open one
// scrolls with the card rather than inside itself.
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

const css = readFileSync(
  new URL('./styles/entity-card.css', import.meta.url),
  'utf8',
);
const block = (selector) => {
  const at = css.indexOf(`\n${selector} {`);
  assert.ok(at >= 0, `${selector} has a rule`);
  return css.slice(at, css.indexOf('}', at));
};

test('the Steps row sits at the foot of the card, under a thin rule, in the flow', () => {
  const row = block('.run-detail__steps-row');
  assert.match(row, /margin-top: auto;/);
  assert.match(row, /border-top: 1px solid/);
  assert.doesNotMatch(row, /position: sticky/);
  assert.equal(
    css.includes('.run-detail__about {'),
    false,
    'no About bar left',
  );
});

test('its summary spreads STEPS and the open box, which turns when the row opens', () => {
  const summary = block('.run-detail__steps-row > summary');
  assert.match(summary, /justify-content: space-between;/);
  assert.match(summary, /text-transform: uppercase;/);
  assert.match(block('.run-detail__steps-open'), /width: 22px;/);
  assert.match(
    block('.run-detail__steps-row[open] .run-detail__steps-open'),
    /transform: rotate\(90deg\);/,
  );
});

test('an open Steps row scrolls with the card, not inside itself', () => {
  assert.doesNotMatch(
    block('.run-detail__about-body'),
    /max-height:|overflow-y:/,
  );
});

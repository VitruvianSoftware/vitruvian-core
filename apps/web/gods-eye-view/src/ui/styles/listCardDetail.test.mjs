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

import '../../testSupport/registerDom.mjs';
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

test('a card action inside a list card’s detail keeps its own button style', () => {
  const style = document.createElement('style');
  style.textContent = readFileSync(
    new URL('./entity-card.css', import.meta.url),
    'utf8',
  );
  document.head.append(style);
  document.body.replaceChildren();
  const section = document.createElement('section');
  section.className = 'nearby-lists context-list-card';
  const detail = document.createElement('div');
  detail.className = 'context-list-card__detail';
  const action = document.createElement('button');
  action.className = 'entity-card__action';
  const row = document.createElement('button');
  detail.append(action);
  const layer = document.createElement('div');
  layer.className = 'nearby-lists__layer';
  const item = document.createElement('li');
  item.append(row);
  const list = document.createElement('ul');
  list.append(item);
  layer.append(list);
  section.append(detail, layer);
  document.body.append(section);

  const actionStyle = getComputedStyle(action);
  assert.equal(actionStyle.display, 'inline-flex');
  assert.notEqual(actionStyle.borderTopStyle, 'none');
  // List rows keep the row style.
  const rowStyle = getComputedStyle(row);
  assert.equal(rowStyle.display, 'flex');
  assert.equal(rowStyle.width, '100%');
});

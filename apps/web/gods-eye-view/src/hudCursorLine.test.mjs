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

// The Intel HUD's cursor line: the ground point under the mouse.
import './testSupport/stubMgrs.mjs';
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { hudReadouts } from './testSupport/hudReadouts.mjs';
import { fakeCameraPort } from './testSupport/fakeCameraPort.mjs';

const { IntelHUD } = await import('./hud.js');
const { CURSOR_LINE_BLANK } = await import('./hudCursor.js');

test('the cursor line shows the point under the mouse, and keeps its width without one', () => {
  const views = [];
  const { elements, publish } = hudReadouts();
  const hud = new IntelHUD(
    {},
    {
      publish: (view) => {
        views.push(view);
        publish(view);
      },
      camera: fakeCameraPort().port,
    },
  );
  const line = () => elements.get('hud-cursor').textContent;
  try {
    assert.equal(
      line(),
      CURSOR_LINE_BLANK,
      'before the mouse is over the ground',
    );
    assert.equal(views.at(-1).cursorOn, false);
    hud.setCursor({ lat: 30.262134, lon: -97.748006 });
    assert.equal(line(), 'CURSOR 30.26213, -97.74801\u00a0\u00a0');
    assert.equal(views.at(-1).cursorOn, true);
    assert.equal(line().length, CURSOR_LINE_BLANK.length);
    hud.setCursor(null);
    assert.equal(line(), CURSOR_LINE_BLANK);
    assert.equal(views.at(-1).cursorOn, false);
  } finally {
    hud.destroy();
  }
});

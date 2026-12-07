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

import { test } from 'node:test';
import assert from 'node:assert/strict';
import { pausedRoute } from '../../testSupport/pausedRoute.mjs';

test('reduced motion: tiles arriving after the route still are drawn', async () => {
  const { preview, widget } = await pausedRoute({ tilesLoaded: false });
  const before = widget.renders;
  // The imagery tiles finish loading after the still frame.
  widget.scene.globe.tilesLoaded = true;
  widget.scene.globe.tileLoadProgressEvent.raiseEvent(0);
  for (let i = 0; i < 5; i++) widget.tick();
  assert.ok(
    widget.renders > before,
    `no frame drawn after the tiles arrived (renders ${before} -> ${widget.renders})`,
  );
  preview.destroy();
});

test('once its tiles are in, a paused route stops rendering', async () => {
  const { preview, widget } = await pausedRoute({ tilesLoaded: false });
  assert.equal(widget.useDefaultRenderLoop, true);
  widget.scene.globe.tilesLoaded = true;
  widget.tick();
  assert.equal(widget.useDefaultRenderLoop, false);
  const before = widget.renders;
  widget.tick();
  assert.equal(widget.renders, before);
  preview.destroy();
});

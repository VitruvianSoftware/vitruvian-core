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
import test, { mock } from 'node:test';
import assert from 'node:assert/strict';
import { setLocale } from '../../i18n/index.js';
import { createFirmsHeatmapLayer } from '../../testSupport/firmsLayer.mjs';
import { LayerPanel } from '../../ui/layerPanel.js';

test('the panel updates the live fire age at the next minute', async () => {
  setLocale('en');
  const now = Date.UTC(2026, 10, 4, 12);
  mock.timers.enable({ apis: ['setTimeout', 'Date'], now });
  const id = 'local-firms';
  const firms = createFirmsHeatmapLayer({
    id,
    feed: {
      getSnapshot: async () => ({ fires: [], fetchedAt: now - 150_000 }),
    },
  });
  const layer = {
    id,
    name: 'Active Fires',
    icon: '*',
    source: 'Source',
    enabled: true,
    showInTogglePanel: true,
    get stats() {
      return firms.getStats();
    },
  };
  const panel = new LayerPanel({
    getLayers: () => [layer],
    isEnabled: () => true,
    setEnabled: () => {},
    setLayerParams: () => {},
    hasRowControls: () => true,
    getRowControls: () => firms.getRowControls(),
  });
  const row = () => JSON.stringify(panel._rowViews.get(id));
  try {
    await firms.enable(null);
    panel.mount(document.body.appendChild(document.createElement('div')));
    assert.match(row(), /updated 2m ago/);
    assert.ok(panel._agedRows.has(id));
    mock.timers.tick(31_000);
    panel.paintPending();
    assert.match(row(), /updated 3m ago/);
  } finally {
    panel.destroy();
    firms.destroy(null);
    mock.timers.reset();
    document.body.replaceChildren();
  }
});

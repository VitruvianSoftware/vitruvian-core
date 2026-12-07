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

import '../testSupport/registerDom.mjs';
import test from 'node:test';
import assert from 'node:assert/strict';
import { nextTick } from 'vue';

test('clearing the wind reading with the keyboard keeps focus in the Wind controls', async () => {
  const { LayerPanel } = await import('./layerPanel.js');
  const container = document.body.appendChild(document.createElement('div'));
  let result = {
    id: 'reading',
    label: 'WIND AT 10°N 20°E',
    lines: [{ id: 'wind', text: '12 km/h from NW' }],
    clear: { params: { inspect: false } },
  };
  const panel = new LayerPanel({
    getLayers: () => [
      {
        id: 'wind',
        name: 'Wind',
        enabled: true,
        showInTogglePanel: true,
        stats: {},
      },
    ],
    isEnabled: () => true,
    setLayerParams: () => {
      result = null;
    },
    hasRowControls: () => true,
    getRowControls: () => ({
      readout: true,
      summary: {
        actions: [
          { id: 'read-wind', label: 'Read wind', params: { inspect: true } },
        ],
        result,
      },
    }),
  });
  try {
    panel.mount(container);
    const row = container.querySelector('[data-layer-id="wind"]');
    const clear = row.querySelector('[data-chip-id="clear-result"]');
    clear.focus();
    assert.equal(document.activeElement, clear);
    clear.click();
    panel._refreshTogglePanel();
    await nextTick();
    await nextTick();
    assert.equal(row.querySelector('[data-chip-id="clear-result"]'), null);
    const active = document.activeElement;
    assert.ok(
      active && active !== document.body && row.contains(active),
      `focus left the Wind controls: ${active?.tagName} ${active?.getAttribute?.('data-chip-id') ?? ''}`,
    );
  } finally {
    panel.destroy();
    container.remove();
  }
});

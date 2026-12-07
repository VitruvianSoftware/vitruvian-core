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

test('a Units group appearing before Motion keeps focus on Read wind at map center', async () => {
  const { LayerPanel } = await import('./layerPanel.js');
  const container = document.body.appendChild(document.createElement('div'));
  let units = false;
  const chip = (id, label) => ({ id, label, params: { x: id } });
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
      units = true;
    },
    hasRowControls: () => true,
    getRowControls: () => ({
      readout: true,
      summary: {
        settings: [
          {
            id: 'model',
            label: 'MODEL',
            chips: [chip('model-gfs', 'GFS'), chip('model-ifs', 'ECMWF')],
          },
          {
            id: 'field',
            label: 'FIELD',
            chips: [
              chip('overlay-none', 'None'),
              chip('overlay-speed', 'Speed'),
            ],
          },
          ...(units
            ? [
                {
                  id: 'units',
                  label: 'UNITS',
                  chips: [chip('units-kmh', 'km/h'), chip('units-kn', 'kn')],
                },
              ]
            : []),
          { id: 'motion', label: 'MOTION', chips: [chip('motion', 'Pause')] },
        ],
        actions: [
          {
            id: 'read-wind',
            label: 'Read wind at map center',
            params: { inspect: true },
          },
        ],
      },
    }),
  });
  try {
    panel.mount(container);
    const row = container.querySelector('[data-layer-id="wind"]');
    const read = row.querySelector('[data-chip-id="read-wind"]');
    read.focus();
    assert.equal(document.activeElement, read);
    read.click();
    panel._refreshTogglePanel();
    await nextTick();
    await nextTick();
    assert.ok(
      row.querySelector('[data-chip-id="units-kmh"]'),
      'Units appeared',
    );
    assert.equal(read.isConnected, true, 'the Read wind button node survives');
    assert.equal(
      document.activeElement,
      read,
      `focus moved to ${document.activeElement?.tagName}`,
    );
  } finally {
    panel.destroy();
    container.remove();
  }
});

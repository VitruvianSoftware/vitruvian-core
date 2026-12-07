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

for (const text of [
  'OpenAQ: loading stations, 12 of 40',
  'OpenAQ: key rejected — check Provider Settings',
]) {
  test(`the Air Quality row in Data Layers shows its provider line: ${text}`, async () => {
    const { LayerPanel } = await import('./layerPanel.js');
    const container = document.body.appendChild(document.createElement('div'));
    const panel = new LayerPanel({
      getLayers: () => [
        {
          id: 'air-quality',
          name: 'Air Quality',
          enabled: true,
          showInTogglePanel: true,
          stats: {},
        },
      ],
      isEnabled: () => true,
      setLayerParams: () => {},
      hasRowControls: () => true,
      getRowControls: () => ({
        readout: true,
        summary: {
          status: '3 stations',
          compact: text,
          lines: [{ id: 'provider-openaq', muted: true, text }],
          toggles: [
            {
              id: 'stations',
              label: 'STATIONS',
              on: true,
              params: { stations: false },
            },
          ],
        },
      }),
    });
    try {
      panel.mount(container);
      const row = container.querySelector('[data-layer-id="air-quality"]');
      assert.ok(row, 'the Air Quality row renders');
      assert.ok(
        row.querySelector('[data-chip-id="stations"]'),
        'its controls render',
      );
      assert.ok(
        row.textContent.includes(text),
        `row text: ${row.textContent.replace(/\s+/g, ' ').trim()}`,
      );
    } finally {
      panel.destroy();
      container.remove();
    }
  });
}

test('an Air Quality provider line leaves the row once loading ends', async () => {
  const { nextTick } = await import('vue');
  const { LayerPanel } = await import('./layerPanel.js');
  const container = document.body.appendChild(document.createElement('div'));
  const text = 'OpenAQ: loading stations, 12 of 40';
  let lines = [{ id: 'provider-openaq', muted: true, text }];
  const panel = new LayerPanel({
    getLayers: () => [
      {
        id: 'air-quality',
        name: 'Air Quality',
        enabled: true,
        showInTogglePanel: true,
        stats: {},
      },
    ],
    isEnabled: () => true,
    setLayerParams: () => {},
    hasRowControls: () => true,
    getRowControls: () => ({
      readout: true,
      summary: {
        status: '3 stations',
        lines,
        toggles: [
          {
            id: 'stations',
            label: 'STATIONS',
            on: true,
            params: { stations: false },
          },
        ],
      },
    }),
  });
  try {
    panel.mount(container);
    const row = container.querySelector('[data-layer-id="air-quality"]');
    assert.ok(row.textContent.includes('OpenAQ:'));
    lines = [];
    panel._refreshTogglePanel();
    await nextTick();
    assert.ok(
      !row.textContent.includes('OpenAQ:'),
      `row text: ${row.textContent.replace(/\s+/g, ' ').trim()}`,
    );
  } finally {
    panel.destroy();
    container.remove();
  }
});

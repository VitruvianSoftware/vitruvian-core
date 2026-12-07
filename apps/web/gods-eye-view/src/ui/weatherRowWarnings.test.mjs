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

// Data Layers weather rows keep the cyclone geometry status and cone legend,
// and the Wind "does not follow history" warning, that the Weather panel
// showed.
import '../testSupport/registerDom.mjs';
import test from 'node:test';
import assert from 'node:assert/strict';

async function mountRow(id, controls) {
  const { LayerPanel } = await import('./layerPanel.js');
  const container = document.body.appendChild(document.createElement('div'));
  const panel = new LayerPanel({
    getLayers: () => [
      { id, name: id, enabled: true, showInTogglePanel: true, stats: {} },
    ],
    isEnabled: () => true,
    hasRowControls: () => true,
    getRowControls: () => controls,
  });
  panel.mount(container);
  const row = container.querySelector(`[data-layer-id="${id}"]`);
  return {
    text: row?.textContent ?? '',
    titles: [...(row?.querySelectorAll('[title]') ?? [])]
      .map((node) => node.getAttribute('title'))
      .join(' | '),
    done() {
      panel.destroy();
      container.remove();
    },
  };
}

test('a selected NHC storm row says why its cone is missing and what the cone means', async () => {
  const geometry = 'Track/cone awaiting advisory 12';
  const legend = 'Center-track uncertainty cone';
  const row = await mountRow('weather-cyclones', {
    readout: true,
    summary: {
      actions: [],
      lines: [
        { id: 'position', text: 'Position as of 06:00' },
        { id: 'geometry', text: geometry, muted: true },
      ],
      status: geometry,
    },
    legendCategorical: true,
    legend: [
      { label: 'Advisory center / forecast track', color: '#7fe6ed' },
      { label: legend, color: '#7fe6ed44' },
    ],
  });
  try {
    assert.ok(
      row.text.includes(geometry) || row.titles.includes(geometry),
      `geometry status missing from the row: ${JSON.stringify(row.text)}`,
    );
    assert.ok(
      row.text.includes(legend) || row.titles.includes(legend),
      `cone legend missing from the row: ${JSON.stringify(row.text)}`,
    );
  } finally {
    row.done();
  }
});

test('Wind on a historical clock keeps its does-not-follow-history warning', async () => {
  const warning = 'Forecast · does not follow history';
  const row = await mountRow('wind', {
    readout: true,
    summary: {
      settings: [],
      actions: [],
      lines: [{ id: 'history', text: warning }],
    },
  });
  try {
    assert.ok(
      row.text.includes(warning) || row.titles.includes(warning),
      `history warning missing from the Wind row: ${JSON.stringify(row.text)}`,
    );
  } finally {
    row.done();
  }
});

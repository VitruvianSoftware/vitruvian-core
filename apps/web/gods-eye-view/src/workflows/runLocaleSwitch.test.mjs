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

import assert from 'node:assert/strict';
import test from 'node:test';
import { setLocale } from '../i18n/index.js';
import { runText } from './runText.js';
import { CORE_WORKFLOWS } from './coreWorkflows.js';

const byId = (id) => CORE_WORKFLOWS.find((def) => def.workflowId === id);

test('a finished passes run follows a language switch', async () => {
  await setLocale('en');
  const all = byId('satellite_passes').collect(
    { data: { show: 'all', upcoming: { total: 5, rows: [] }, recent: { total: 21, rows: [] } } },
    { params: { hoursAhead: 24, hoursBack: 24 }, scope: null },
  );
  const none = byId('satellite_pass').collect(
    { data: { searched: 1, passes: [] } },
    { params: { hours: 24 }, scope: null },
  );
  await setLocale('ru');
  try {
    const summary = runText(all.summary);
    const noneSummary = runText(none.summary);
    const noneNote = runText(none.fallbacks.at(-1));
    assert.match(summary, /спутник/);
    assert.match(noneSummary, /пролёт/);
    assert.match(noneNote, /пролёт/);
  } finally {
    await setLocale('en');
  }
});

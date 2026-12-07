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

// A run's state in the page language: a failed run's reason too.
import assert from 'node:assert/strict';
import test from 'node:test';
import { setLocale } from '../i18n/index.js';
import { runStatusText } from './runText.js';

const failed = (code, message) => ({
  status: 'failed',
  error: { code, message },
});

test('a failed run gives the tool’s own reason in English and its kind in another language', (t) => {
  t.after(() => setLocale('en'));
  setLocale('en');
  assert.equal(
    runStatusText(failed('unavailable', 'The camera catalog did not answer.')),
    'The camera catalog did not answer.',
  );
  setLocale('de');
  assert.equal(
    runStatusText(failed('unavailable', 'The camera catalog did not answer.')),
    'Die Datenquelle ist gerade nicht verfügbar.',
  );
  assert.equal(
    runStatusText(failed('internal', 'The workflow stopped with an error.')),
    'Der Workflow wurde mit einem Fehler beendet.',
  );
  assert.equal(runStatusText(failed('mystery', 'Boom')), 'Fehlgeschlagen');
  assert.equal(runStatusText({ status: 'failed' }), 'Fehlgeschlagen');
});

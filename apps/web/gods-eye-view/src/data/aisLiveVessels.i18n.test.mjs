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

// The AIS degradation chip reads in the UI language.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { setLocale } from '../i18n/index.js';
import { translateFeedError } from '../ui/statusText.js';
import aisLiveVesselsLayer from './aisLiveVessels.js';

const { deriveAisFeedError } = aisLiveVesselsLayer.testing.parts.queries;

test('AIS degraded-feed reasons are localized in es', () => {
  setLocale('es');
  try {
    const cases = [
      [
        { status: 'down', reconnectAttempt: 3 },
        'fuente caída — reintentando despacio (intento 3)',
      ],
      [{ status: 'missing-key' }, 'AISSTREAM_API_KEY no está configurada'],
      [
        { status: 'stale', silentForMs: 90000 },
        'fuente en silencio 90 s — sin datos AIS',
      ],
      [
        { status: 'auth-failed' },
        'Clave de API rechazada — revisa AISSTREAM_API_KEY',
      ],
      [{ status: 'connecting' }, 'conectando con la fuente…'],
      [{ status: 'closed' }, 'fuente desconectada'],
    ];
    for (const [payload, spanish] of cases) {
      // The layer panel runs stats.error through translateFeedError(); do the same.
      const shown = translateFeedError(deriveAisFeedError(payload, 0));
      assert.equal(shown, spanish, `status ${payload.status}`);
    }
  } finally {
    setLocale('en');
  }
});

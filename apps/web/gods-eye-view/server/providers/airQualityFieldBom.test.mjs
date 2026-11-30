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
import {
  cpSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  statSync,
  utimesSync,
  writeFileSync,
} from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import test from 'node:test';
import { airQualityFieldProxy } from './airQualityField.js';
import { readFieldManifest } from '../../src/layers/airQuality/field.js';

const FIXTURE = fileURLToPath(
  new URL('../../src/layers/airQuality/fixtures/field/', import.meta.url),
);

function harness(dir) {
  let handler;
  const plugin = airQualityFieldProxy({ dir: () => dir });
  plugin.configureServer({
    middlewares: {
      use(_p, fn) {
        handler = fn;
      },
    },
  });
  return async (url, { method = 'GET', headers = {} } = {}) => {
    let status;
    let head = {};
    let body;
    await handler(
      { method, url, headers },
      {
        setHeader(n, v) {
          head[n] = v;
        },
        writeHead(code, fields = {}) {
          status = code;
          head = { ...head, ...fields };
        },
        end(chunk) {
          body = chunk;
        },
      },
      () => {},
    );
    return { status, head, body };
  };
}
const fresh = () => {
  const dir = mkdtempSync(path.join(os.tmpdir(), 'aq-field-'));
  // Bazel's runfiles are symlinks into a read-only tree: copy their contents, so
  // writes stay in the copy and the field's realpath check stays inside it.
  cpSync(FIXTURE, dir, { recursive: true, dereference: true });
  return dir;
};

test('manifest UTF8 BOM', async () => {
  const dir = fresh();
  try {
    const file = path.join(dir, 'manifest.json');
    const plain = readFileSync(file);
    const request = harness(dir);
    const a = JSON.parse(String((await request('/manifest')).body));
    writeFileSync(
      file,
      Buffer.concat([Buffer.from([0xef, 0xbb, 0xbf]), plain]),
    );
    const b = JSON.parse(String((await harness(dir)('/manifest')).body));
    assert.equal(
      b.unavailable,
      undefined,
      'BOM manifest must not be unavailable',
    );
    assert.equal(readFieldManifest(b).run, readFieldManifest(a).run);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

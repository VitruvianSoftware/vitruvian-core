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

import test from 'node:test';
import assert from 'node:assert/strict';
import { applyEnvFiles } from './vite.config.js';

test('a removed env-file key is unset on restart and a shell key is kept', () => {
  const key = Symbol.for('gev.standalone.envFileValues');
  const original = globalThis[key];
  delete globalThis[key];
  try {
    const env = { SHELL_ONLY: 'shell' };
    let files = { FILE_ONLY: '1', SHELL_ONLY: 'file' };
    const read = () => ({ ...files, ...env });
    applyEnvFiles(read, env);
    assert.deepEqual(env, { SHELL_ONLY: 'shell', FILE_ONLY: '1' });
    files = { SHELL_ONLY: 'file' };
    applyEnvFiles(read, env);
    assert.deepEqual(env, { SHELL_ONLY: 'shell' });
    files = { FILE_ONLY: '0' };
    applyEnvFiles(read, env);
    assert.equal(env.FILE_ONLY, '0');
  } finally {
    if (original === undefined) delete globalThis[key];
    else globalThis[key] = original;
  }
});

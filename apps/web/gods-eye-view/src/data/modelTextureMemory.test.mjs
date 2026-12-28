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
import fs from 'node:fs';
import { fileURLToPath } from 'node:url';
import { readGlb } from '../testSupport/fleetGlb.mjs';

const MODELS = fileURLToPath(new URL('../../public/models/', import.meta.url));

/** The most GPU memory one model's textures may take, MB. */
const LIMIT_MB = 25;

/** An image file's width and height in pixels: WebP, PNG or JPEG. */
function sizeOf(bytes) {
  const at = Buffer.from(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  if (at.toString('latin1', 8, 12) === 'WEBP') {
    const kind = at.toString('latin1', 12, 16);
    if (kind === 'VP8 ')
      return [at.readUInt16LE(26) & 0x3fff, at.readUInt16LE(28) & 0x3fff];
    if (kind === 'VP8L') {
      const bits = at.readUInt32LE(21);
      return [(bits & 0x3fff) + 1, ((bits >>> 14) & 0x3fff) + 1];
    }
    if (kind === 'VP8X')
      return [at.readUIntLE(24, 3) + 1, at.readUIntLE(27, 3) + 1];
  }
  if (at.readUInt32BE(0) === 0x89504e47)
    return [at.readUInt32BE(16), at.readUInt32BE(20)];
  if (at.readUInt16BE(0) === 0xffd8)
    for (let i = 2; i < at.length; i += 2 + at.readUInt16BE(i + 2))
      // A frame header: SOF0 to SOF15, but for the three other uses in there.
      if (
        at[i + 1] >= 0xc0 &&
        at[i + 1] <= 0xcf &&
        ![0xc4, 0xc8, 0xcc].includes(at[i + 1])
      )
        return [at.readUInt16BE(i + 7), at.readUInt16BE(i + 5)];
  throw new Error('a texture in a format this test cannot measure');
}

test('no bundled model takes more than 25 MB of GPU memory for its textures', () => {
  const files = fs
    .readdirSync(MODELS, { recursive: true })
    .filter((file) => file.endsWith('.glb'));
  assert.ok(files.length > 100);
  const megabytes = new Map();
  for (const file of files) {
    const { json, bin } = readGlb(MODELS + file);
    let bytes = 0;
    for (const image of json.images ?? []) {
      const view = json.bufferViews[image.bufferView];
      const start = view.byteOffset ?? 0;
      const [width, height] = sizeOf(
        bin.subarray(start, start + view.byteLength),
      );
      // Unpacked: 4 bytes a pixel, and a third more for the mipmaps.
      bytes += (width * height * 4 * 4) / 3;
    }
    megabytes.set(file, bytes / 2 ** 20);
  }
  const over = [...megabytes].filter(([, mb]) => mb > LIMIT_MB);
  assert.deepEqual(
    over,
    [],
    'shrink their textures (scripts/shrink-model-textures.py)',
  );
  assert.equal(Math.round(megabytes.get('iss.glb')), 25, 'what is measured');
  assert.equal(Math.round(megabytes.get('iss-far.glb')), 6);
});

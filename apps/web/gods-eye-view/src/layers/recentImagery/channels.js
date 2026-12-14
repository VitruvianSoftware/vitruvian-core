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

/**
 * A `channels` display recipe: a grey picture made from one colour channel
 * of a day's tile, or from the ratio of two. NASA's radar tile, for one,
 * holds VV in red and blue and VH in green, so `{ grey: 'r' }` is VV alone.
 */

const CHANNEL = Object.freeze({ r: 0, g: 1, b: 2 });

/**
 * Rewrite RGBA pixels in place. `{ grey: c }` copies channel c into all
 * three; `{ ratio: [a, b] }` draws 128 + 64·log2((a + 1) / (b + 1)), so equal
 * channels are mid-grey and each doubling is a quarter of the range.
 * Transparent pixels are left alone.
 * @param {{ grey?: 'r'|'g'|'b', ratio?: ['r'|'g'|'b', 'r'|'g'|'b'] }} expr
 * @param {Uint8ClampedArray} rgba
 */
export function channelPixels(expr, rgba) {
  const grey = expr?.grey ? CHANNEL[expr.grey] : null;
  const [a, b] = expr?.ratio ? expr.ratio.map((c) => CHANNEL[c]) : [];
  for (let o = 0; o < rgba.length; o += 4) {
    if (rgba[o + 3] === 0) continue;
    const value =
      grey !== null
        ? rgba[o + grey]
        : 128 + 64 * Math.log2((rgba[o + a] + 1) / (rgba[o + b] + 1));
    // The clamped array rounds and clamps.
    rgba[o] = value;
    rgba[o + 1] = value;
    rgba[o + 2] = value;
  }
}

/**
 * A picture (a thumbnail) redrawn by the recipe, as a PNG. Needs
 * OffscreenCanvas; throws without it.
 * @param {Blob} blob
 * @param {object} expr See channelPixels.
 * @returns {Promise<Blob>}
 */
export async function channelImage(blob, expr) {
  const image = await createImageBitmap(blob);
  try {
    const canvas = new OffscreenCanvas(image.width, image.height);
    const context = canvas.getContext('2d', { willReadFrequently: true });
    context.drawImage(image, 0, 0);
    const data = context.getImageData(0, 0, image.width, image.height);
    channelPixels(expr, data.data);
    context.putImageData(data, 0, 0);
    return await canvas.convertToBlob({ type: 'image/png' });
  } finally {
    image.close();
  }
}

/**
 * A renderer `tileTransform` (render/cesium/imagery.js) for the recipe.
 * @param {object} expr See channelPixels.
 * @returns {(tile: object, image: ImageBitmap) => Promise<ImageBitmap>}
 */
export function channelTransform(expr) {
  return async (_tile, image) => {
    const canvas = new OffscreenCanvas(image.width, image.height);
    const context = canvas.getContext('2d', { willReadFrequently: true });
    context.drawImage(image, 0, 0);
    const data = context.getImageData(0, 0, image.width, image.height);
    channelPixels(expr, data.data);
    context.putImageData(data, 0, 0);
    return canvas.transferToImageBitmap();
  };
}

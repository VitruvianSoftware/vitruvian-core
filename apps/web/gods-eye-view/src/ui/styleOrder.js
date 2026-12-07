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
 * @module ui/styleOrder
 * @description The visual modes in their one order: the Look panel's
 * buttons, the 1-6 keys and the Cockpit vision selector's < PREV | NEXT >
 * all follow it (Normal, FLIR, NVG, CRT, Noir, Anime). The ids are the
 * serialized ones (share links, voice, telemetry), so the order changes here
 * and nowhere else. No imports: the keyboard and Cockpit read it without
 * loading the shaders.
 */

/** The style ids in display order. */
export const STYLE_ORDER = Object.freeze([
  'normal',
  'thermal',
  'surveillance',
  'retro',
  'noir',
  'anime',
]);

/** The 1-6 key that selects each style. */
export const STYLE_KEYS = Object.freeze(
  Object.fromEntries(STYLE_ORDER.map((name, i) => [String(i + 1), name])),
);

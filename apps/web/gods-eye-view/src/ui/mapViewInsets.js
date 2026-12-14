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

/** The panels that sit over the map; each child is measured on its own. */
const MAP_PANEL_SELECTORS = Object.freeze([
  '#left-panel-stack > *',
  '#right-context-rail > *',
  '#command-dock > *',
]);

/**
 * The CSS pixels the open panels cover on each side of the map canvas, for
 * framing a place in the part they leave clear. Each panel counts against
 * the canvas edge it takes the smallest share of the canvas to keep clear
 * of: a side rail against its side, a bar or a phone sheet along the bottom
 * against the bottom.
 * @param {{ left: number, top: number, right: number, bottom: number }} canvas
 *   The canvas's client rect.
 * @param {Document} [doc]
 * @returns {{ left: number, right: number, top: number, bottom: number }}
 */
export function mapViewInsets(canvas, doc = globalThis.document) {
  const insets = { left: 0, right: 0, top: 0, bottom: 0 };
  if (!canvas || !doc?.querySelectorAll) return insets;
  const view = doc.defaultView;
  for (const element of doc.querySelectorAll(MAP_PANEL_SELECTORS.join(','))) {
    const style = view?.getComputedStyle?.(element);
    if (style && (style.display === 'none' || style.visibility === 'hidden'))
      continue;
    const rect = element.getBoundingClientRect?.();
    if (!rect || !(rect.width > 0) || !(rect.height > 0)) continue;
    if (
      rect.right <= canvas.left ||
      rect.left >= canvas.right ||
      rect.bottom <= canvas.top ||
      rect.top >= canvas.bottom
    )
      continue;
    const width = canvas.right - canvas.left;
    const height = canvas.bottom - canvas.top;
    const cost = {
      left: rect.right - canvas.left,
      right: canvas.right - rect.left,
      top: rect.bottom - canvas.top,
      bottom: canvas.bottom - rect.top,
    };
    const share = (key) =>
      cost[key] / (key === 'left' || key === 'right' ? width : height);
    const side = Object.keys(cost).reduce((a, b) =>
      share(b) < share(a) ? b : a,
    );
    insets[side] = Math.max(insets[side], cost[side]);
  }
  return insets;
}

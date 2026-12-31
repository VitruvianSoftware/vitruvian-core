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
 * Canonical tactical annotation palette shared by world geometry, screen
 * callouts, Draw swatches, and annotation engine validation.
 *
 * Pure dependency-free leaf so UI-only draw controls, world renderers, and
 * screen overlays share one source of truth without cross-layer imports.
 *
 * Key names (`primary`, `amber`, `cyan`, `green`, `red`) are preserved for
 * schema and voice-action compatibility; `primary` is Optical Ice so default
 * reference geometry never collides with cyan civil aircraft (`#22e0ff`) and
 * reads cleanly across photoreal 3D tiles, satellite, Thermal, NVG, and Noir.
 */

export const ANNOTATION_COLORS = Object.freeze([
  'primary',
  'amber',
  'cyan',
  'green',
  'red',
]);

export const ANNOTATION_COLOR_CSS = Object.freeze({
  primary: '#e6f1fa',
  amber: '#f59e0b',
  cyan: '#22d3ee',
  green: '#22c55e',
  red: '#ef4444',
});

/**
 * What GEV itself points at: the same green as a Spotlight match
 * (`SPOTLIGHT_MATCH_COLOR_CSS`, spotlight.js). Not a Draw swatch, so a shape
 * drawn by hand never looks like an answer.
 */
export const HIGHLIGHT_COLOR = 'highlight';

/** Every colour a mark can be drawn in: Draw's swatches and the highlight. */
export const MARK_COLOR_CSS = Object.freeze({
  ...ANNOTATION_COLOR_CSS,
  [HIGHLIGHT_COLOR]: '#3bff7a',
});

/** Dark optical casing laid beneath 3D perimeters, routes, and anchor dots. */
export const ANNOTATION_CASING_CSS = '#05080c';

/** Resolve an annotation colour key to its canonical CSS hex string. */
export function annotationColorCss(key) {
  return MARK_COLOR_CSS[key] || MARK_COLOR_CSS.primary;
}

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
 * Where focus returns when a Cockpit launcher (Display or Radio) closes: its
 * toggle while shown, else its rail item. The desktop cockpit hides the
 * toggles behind its rail.
 * @param {Document|null|undefined} doc
 * @param {'display'|'radio'} kind
 * @param {HTMLElement|null} [toggle] The launcher's toggle, when held.
 * @returns {HTMLElement|null}
 */
export function cockpitLauncherFocusTarget(doc, kind, toggle = null) {
  const button =
    toggle ?? doc?.getElementById?.(`cockpit-${kind}-toggle-btn`) ?? null;
  if (button?.getClientRects?.().length) return button;
  return (
    doc?.querySelector?.(`[data-cockpit-rail-item="${kind}"]`) ?? button ?? null
  );
}

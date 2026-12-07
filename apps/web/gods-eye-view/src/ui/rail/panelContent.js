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
 * Content a panel owes. A surface that skips repainting while its panel is
 * closed registers how to catch up. Whatever shows a panel calls in here
 * before anything lays the panel out, measures it or reads its rows, so a
 * shown panel never shows, measures or answers with old content:
 * - the panel chrome as it presents one panel open (`flushPanelContent`);
 * - a phone sheet for the panels of its rail, expanded ones included;
 * - a change of mode that shows panels by a class on the page (clean view,
 *   Cockpit, scene playback: `flushAllPanelContent`);
 * - every panel layout pass, for what is displayed by then
 *   (`flushDisplayedPanelContent`), so nothing a class showed is measured
 *   with old content. Content that is still not displayed stays owed, so the
 *   pass that a repaint itself starts never repaints hidden content.
 */
const flushers = new Map();

/**
 * Call `flush` whenever `panel` is shown.
 * @param {Element | null | undefined} panel The panel's root (`[data-panel-id]`).
 * @param {(options: { displayedOnly: boolean }) => void} flush Repaints what
 *   the surface owes inside `panel`, the panel being shown; with
 *   `displayedOnly` only what has a layout box now. Cheap when nothing is
 *   owed.
 * @returns {() => void} Stops calling it.
 */
export function onPanelOpening(panel, flush) {
  if (!panel || typeof flush !== 'function') return () => {};
  let set = flushers.get(panel);
  if (!set) flushers.set(panel, (set = new Set()));
  // Each registration is its own entry, so one owner's release never drops
  // another's.
  const entry = (options) => flush(options);
  set.add(entry);
  return () => {
    set.delete(entry);
    if (set.size === 0 && flushers.get(panel) === set) flushers.delete(panel);
  };
}

/**
 * Repaint now whatever `panel`'s surfaces owe.
 * @param {Element | null | undefined} panel
 * @param {{ displayedOnly?: boolean }} [options] Only what has a layout box now.
 */
export function flushPanelContent(panel, { displayedOnly = false } = {}) {
  const set = panel && flushers.get(panel);
  if (!set) return;
  for (const flush of [...set]) {
    try {
      flush({ displayedOnly });
    } catch (error) {
      console.warn('[Panels] content flush error:', error);
    }
  }
}

/**
 * Repaint now whatever every panel that is not collapsed owes: a change of
 * mode shows panels but never opens a collapsed one, which repaints when it
 * is opened.
 */
export function flushAllPanelContent() {
  for (const panel of [...flushers.keys()])
    if (!panel.classList?.contains('collapsed')) flushPanelContent(panel);
}

/** Repaint now what every panel's surfaces owe and have a layout box for. */
export function flushDisplayedPanelContent() {
  for (const panel of [...flushers.keys()])
    flushPanelContent(panel, { displayedOnly: true });
}

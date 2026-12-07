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

import { getLocale } from '../i18n/index.js';
import { contextListShown } from './contextLists.js';
import { watchDisplayed } from './displayWatch.js';
import { onPanelOpening } from './rail/panelContent.js';

/**
 * The body of Context's list `listId` is not repainted while it is not
 * displayed (Context folded, another tab or another list shown); it repaints
 * once when it is displayed again: at once when Context is presented open on
 * that list, otherwise when a ResizeObserver reports it displayed. `repaint`
 * gets `{ force: true }` in the first case and `{ force: false }` in the
 * second.
 *
 * `defer(force)` says whether a paint now is owed instead, because the body
 * is not displayed; a forced paint never is.
 * @param {Element} container
 * @param {string} listId
 * @param {(options: { force: boolean }) => void} repaint
 * @returns {{ defer: (force?: boolean) => boolean, disconnect: () => void }}
 */
export function watchContextListBody(container, listId, repaint) {
  let owed = false;
  const body = watchDisplayed(container, () => {
    if (owed) repaint({ force: false });
  });
  const offOpening = onPanelOpening(
    container.closest?.('[data-panel-id]'),
    ({ displayedOnly = false } = {}) => {
      if (!owed) return;
      if (
        displayedOnly
          ? !(container.getClientRects?.().length > 0)
          : !contextListShown(listId)
      )
        return;
      // The body is being shown: a later render paints it rather than owing it.
      body.assumeShown();
      repaint({ force: true });
    },
  );
  return {
    defer(force = false) {
      owed = !force && !body.shown();
      return owed;
    },
    disconnect() {
      body.disconnect();
      offOpening();
    },
  };
}

/**
 * What a render shows, to skip rendering an equal one again: its template
 * translates labels too, so the locale is part of it. Null for parts that
 * cannot be compared.
 */
export function renderKey(...parts) {
  try {
    return `${getLocale()}\u0000${JSON.stringify(parts)}`;
  } catch {
    return null;
  }
}

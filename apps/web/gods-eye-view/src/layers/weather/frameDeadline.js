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
 * The time a weather frame is given to load. A hidden page draws nothing, so
 * a frame can never be accepted there: the limit stops while the page is
 * hidden and starts afresh, with a redraw asked for (`onResume`), when it
 * shows again. It also starts afresh when it ends with `stillLoading()` true.
 *
 * Returns `stop`, which clears the timer and the listener.
 * @param {{ timeoutMs: number, onTimeout: () => void, onResume?: () => void,
 *   stillLoading?: () => boolean, documentRef?: Document }} options
 * @returns {() => void}
 */
export function startFrameDeadline({
  timeoutMs,
  onTimeout,
  onResume = () => {},
  stillLoading = () => false,
  documentRef = globalThis.document,
}) {
  let timer = null;
  const stop = () => {
    clearTimeout(timer);
    documentRef?.removeEventListener?.('visibilitychange', onVisibility);
  };
  const arm = () => {
    clearTimeout(timer);
    timer = documentRef?.hidden
      ? null
      : setTimeout(() => {
          if (stillLoading()) return arm();
          stop();
          onTimeout();
        }, timeoutMs);
  };
  function onVisibility() {
    arm();
    if (!documentRef.hidden) onResume();
  }
  documentRef?.addEventListener?.('visibilitychange', onVisibility);
  arm();
  return stop;
}

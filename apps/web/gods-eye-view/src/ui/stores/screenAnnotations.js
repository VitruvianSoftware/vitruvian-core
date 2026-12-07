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

import { defineStore } from 'pinia';
import { presented } from './presented.js';

/**
 * The screen-space annotation board as its view renders it. The screen
 * annotation renderer (src/annotations/screenAnnotationRenderer.js) presents
 * every mark's SVG parts after each rendered frame; the view hands back the
 * elements the renderer measures and reports when a draw-on stroke finishes.
 */
export const useScreenAnnotationsStore = defineStore(
  'gev-screen-annotations',
  () => {
    /**
     * `{owner, viewBox, markers, marks}`, or null while no renderer exists.
     * Each mark is `{key, className, opacity, display, drawn, children}`;
     * `owner` is passed back with each element and report.
     */
    const [board, publish] = presented();

    /**
     * The controls whose `attach(owner, key, kind, element)` and
     * `drawn(owner, key)` the view calls.
     */
    const [controls, connect] = presented();

    /**
     * Compact annotation board HUD state (`{ totalCount, keptCount,
     * transientMark, selectedMark, undoCount }`), or null when no board exists.
     */
    const [hud, publishHud] = presented();

    /**
     * Actions wired by the annotation controller (`keep`, `dismissTransient`,
     * `clearAll`, `undoClear`, `removeSelected`, `pauseUndoTimer`,
     * `resumeUndoTimer`).
     */
    const [hudActions, connectHudActions] = presented();

    return {
      board,
      publish,
      controls,
      connect,
      hud,
      publishHud,
      hudActions,
      connectHudActions,
    };
  },
);

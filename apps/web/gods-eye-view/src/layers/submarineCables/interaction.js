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

import { cockpitHoldsCamera } from '../../data/inputOwnership.js';
import {
  centerOnClick,
  yieldSelectionToOthers,
} from '../../data/clickSelect.js';
import { fromDegrees } from '../../geo/ellipsoid.js';
import { CABLE_CLICK_WINDOW_PX, CABLE_LAYER_ID } from './policy.js';

export function createInteraction({ state, parts, inputFor, picking }) {
  function beginInteraction(viewer) {
    if (state._clickSubscription) return;
    state._clickSubscription = inputFor(viewer).onClick((event) => {
      if (!state._enabled || cockpitHoldsCamera()) return;
      // Cable labels are not interactive, so any card or label painted on
      // top is another layer's, painted over the cable: its click (and its
      // selection, if it makes one, puts the name card away).
      if (picking?.clickCard?.(event)) return;
      // Nothing at all under the pointer (no item, contact or model of
      // another layer): a thin cable line beside it answers.
      const drawHit =
        event.drawHit ??
        (event.surface
          ? event.windowHit(CABLE_CLICK_WINDOW_PX, CABLE_CLICK_WINDOW_PX)
              .drawHit
          : null);
      const record = parts.rendering.pickInfo(drawHit);
      // A click on anything else puts the name card away.
      if (!record?.reference) {
        parts.rendering.select(null);
        return;
      }
      // The card stands where the click met a cable's line (or an area), and
      // at the reference of a pin, stem or reference dot, which stand above
      // the ground; the camera centres there once, as a click on any
      // selected thing does.
      const reference = fromDegrees(
        record.reference.lon,
        record.reference.lat,
        0,
      );
      const at = parts.rendering.onSurface(drawHit)
        ? (event.ground?.() ?? reference)
        : reference;
      parts.rendering.select(record, at);
      centerOnClick(viewer, () => at);
    });
    // Another layer selected something: the name card goes.
    state._selectionYield ??= yieldSelectionToOthers(
      CABLE_LAYER_ID,
      () => Boolean(state._selected),
      () => parts.rendering.select(null),
    );
  }

  return { beginInteraction };
}

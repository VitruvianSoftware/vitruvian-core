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
 * When aircraft heights are pressure altitudes, which are shown as flight
 * levels. A flight level is a pressure altitude, so while the rule says the
 * heights are measured another way (such as by GPS), the card leaves out its
 * flight level and every aircraft readout shows the height in feet. Without a
 * rule every height is taken as a pressure altitude.
 */

let rule = () => true;
let shown = true;
const listeners = new Set();

/**
 * Says when the aircraft heights shown are pressure altitudes.
 * @param {(() => boolean) | null} next Called each time a flight level would
 *   be shown; null restores the default (always).
 */
export function setFlightLevelRule(next) {
  rule = typeof next === 'function' ? next : () => true;
  noteFlightLevelRuleChange();
}

/** Whether the aircraft heights shown now are pressure altitudes. */
export function heightsArePressure() {
  return rule() === true;
}

/**
 * Asks the rule again, for a host whose answer may have changed (the time
 * shown moved, say): views that keep a flight level (the route profile) are
 * told only when the answer flips.
 */
export function noteFlightLevelRuleChange() {
  const now = heightsArePressure();
  if (now === shown) return;
  shown = now;
  for (const listener of listeners) listener(now);
}

/**
 * Calls `listener` each time the rule's answer flips.
 * @param {(pressure: boolean) => void} listener
 * @returns {() => void} Stops the calls.
 */
export function onFlightLevelRuleChange(listener) {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

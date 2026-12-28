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
 * A position rewritten from item to item as a read goes. `point` names the
 * item it is at. It has no `x`, `y`, `z`: a distance measure that finds them
 * takes them for the position's unit vector (`footprintGroundDistance`).
 */
class LightPoint {
  constructor() {
    this.lat = 0;
    this.lon = 0;
    this.point = null;
  }
}

/**
 * A layer's `getNearbyRecords` over records it already holds: a snapshot of
 * where each item is, read without building its record. Nearby measures all
 * of them whenever the open item moves and lists a few, so only those few
 * have their record built (`source.recordForPoint`).
 *
 * Every step of `points` gives the same object, `source.reused`, moved to the
 * next item: a reader copies the ones it keeps, and finishes one read before
 * it starts another. A read stops after `maxCount` items, as
 * `getAnalystRecords` does.
 * @param {object} reader
 * @param {() => Iterable<unknown>} reader.ids What names each item, in the
 *   order the layer lists them; empty while it lists none.
 * @param {(id: unknown, point: LightPoint) => boolean} reader.place Write
 *   an item's `lat` and `lon`; false leaves it out.
 * @param {(id: unknown) => object} reader.record An item's whole record, as
 *   the layer's `getAnalystRecords` gives it.
 * @returns {(maxCount?: number) => {source: {reused: LightPoint,
 *   recordForPoint: (point: LightPoint) => object},
 *   points: Iterable<LightPoint>}}
 */
export function createLightPoints({ ids, place, record }) {
  const reused = new LightPoint();
  const step = { done: false, value: reused };
  const end = { done: true, value: undefined };
  let walk = null;
  let limit = Infinity;
  let left = 0;
  const steps = {
    next() {
      if (left <= 0) return end;
      for (let at = walk.next(); !at.done; at = walk.next()) {
        if (!place(at.value, reused)) continue;
        reused.point = at.value;
        left--;
        return step;
      }
      return end;
    },
  };
  const snapshot = {
    source: { reused, recordForPoint: (point) => record(point.point) },
    points: {
      [Symbol.iterator]() {
        walk = ids()[Symbol.iterator]();
        left = limit;
        return steps;
      },
    },
  };
  return (maxCount = Infinity) => {
    limit = maxCount;
    return snapshot;
  };
}

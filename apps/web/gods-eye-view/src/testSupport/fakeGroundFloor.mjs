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
 * A ground floor (the application's `groundFloor` shape: `cachedGroundFloor`,
 * `resolveGroundFloorCells`) for tests of pins standing on it. Its cells are
 * warm once `warm` holds; its floor at a place is 1,000 m plus the latitude,
 * so each pin's height says where it was read. `resolveGroundFloorCells`
 * records the points asked for in `resolves` and waits for `release()`, then
 * warms them, unless made to fail (`fails`: the terrain service down).
 * @param {{warm?: boolean, fails?: boolean}} [options]
 */
export function fakeGroundFloor({ warm = true, fails = false } = {}) {
  let release = () => {};
  const floor = {
    warm,
    resolves: [],
    heightAt: (lat) => 1_000 + lat,
    cachedGroundFloor: (lat) => (floor.warm ? floor.heightAt(lat) : null),
    resolveGroundFloorCells: (points) => {
      floor.resolves.push(points);
      return new Promise((resolve) => {
        release = () => {
          if (!fails) floor.warm = true;
          resolve();
        };
      });
    },
    release: () => release(),
  };
  return floor;
}

/** Let promise chains run: a floor read's answer and the redraw after it. */
export async function settleFloors() {
  for (let i = 0; i < 20; i++) await Promise.resolve();
}

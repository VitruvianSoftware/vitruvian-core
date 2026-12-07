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

// The sources Context's hazards near a spot are read through
// (`hazardReadNear`, ./spotConditions.js): each running application's, set
// by its catalog. Kept apart from the reader so the catalog sets them
// without importing the panel's feeds.

// Every application's sources still in use, newest last: the newest is read.
const sourceSets = [];
let version = 0;

/**
 * Read hazards through an application's own sources, the ones its layers
 * draw, instead of each feed's default: a source it was not given reads as
 * unavailable. While several applications have set theirs, the newest still
 * set is read; with none set, the defaults are.
 * @param {{earthquakes?: object, cyclones?: object, perimeters?: object,
 *   fires?: object}} sources Each with `getSnapshot({signal})`.
 * @returns {() => void} Stops reading these.
 */
export function useHazardSources(sources) {
  const these = Object.freeze({ ...sources });
  sourceSets.push(these);
  version += 1;
  return () => {
    const at = sourceSets.indexOf(these);
    if (at < 0) return;
    sourceSets.splice(at, 1);
    if (at === sourceSets.length) version += 1;
  };
}

/**
 * The sources read now, and a number that changes whenever they do.
 * @returns {{sources: object|null, version: number}}
 */
export function hazardSourcesNow() {
  return { sources: sourceSets.at(-1) ?? null, version };
}

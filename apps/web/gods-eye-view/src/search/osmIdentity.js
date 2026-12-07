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

/** The OpenStreetMap element a place search answer is. */
const OSM_TYPES = Object.freeze({ N: 'node', W: 'way', R: 'relation' });

/**
 * The OpenStreetMap element a result IS, as `{type, id}`, or null.
 *
 * Accepts Photon's one-letter `osm_type` ("R") and the spelled-out form
 * ("relation") a forwarding geocoder may send.
 * @param {*} type - OSM element type.
 * @param {*} id - OSM element id.
 * @returns {?{type:'node'|'way'|'relation', id:number}}
 */
export function osmIdentity(type, id) {
  const name =
    OSM_TYPES[type] || (Object.values(OSM_TYPES).includes(type) ? type : null);
  const number = Number(id);
  if (!name || !Number.isSafeInteger(number) || number <= 0) return null;
  return { type: name, id: number };
}

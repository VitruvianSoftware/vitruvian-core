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
 * Google's encoded polyline at Valhalla's precision (1e6), for route fixtures:
 * `[lon, lat]` points in, the `shape` string a Valhalla leg carries out.
 * @param {Array<[number, number]>} points
 * @returns {string}
 */
export function encodePolyline6(points) {
  let out = '';
  let lastLat = 0;
  let lastLon = 0;
  const encode = (value) => {
    let v = value < 0 ? ~(value << 1) : value << 1;
    while (v >= 0x20) {
      out += String.fromCharCode((0x20 | (v & 0x1f)) + 63);
      v >>= 5;
    }
    out += String.fromCharCode(v + 63);
  };
  for (const [lon, lat] of points) {
    const la = Math.round(lat * 1e6);
    const lo = Math.round(lon * 1e6);
    encode(la - lastLat);
    encode(lo - lastLon);
    lastLat = la;
    lastLon = lo;
  }
  return out;
}

/**
 * A Valhalla `/route` answer: one leg along `points`, `length` km and `time`
 * s, with `maneuvers` (each `{type, street_names?, length, time,
 * begin_shape_index}`).
 */
export function valhallaAnswer(
  points,
  { length = 0.1236, time = 80.2, maneuvers = [] } = {},
) {
  return {
    trip: {
      status: 0,
      status_message: 'Found route between points',
      units: 'kilometers',
      summary: { length, time },
      legs: [
        {
          shape: encodePolyline6(points),
          summary: { length, time },
          maneuvers,
        },
      ],
    },
  };
}

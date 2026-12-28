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

// The layers whose labels and cards the world overlay draws, which the
// Visual panel's Dense settings (density, allocation, fade, outside) govern.

export const LABEL_LAYERS = new Set([
  'satellites',
  'ais-live-vessels',
  'rocket-launches',
  'cctv',
  'transit',
  'bikeshare',
  'radio',
  'local-adsb',
  'earthquakes',
  'local-firms',
  'fire-perimeters',
  'weather-cyclones',
  'air-quality',
  'alpr-cameras',
  'drone-airspace',
  'us-tfr',
  'military-installations',
  'telegeography-submarine-cables',
  'osm-places',
  's2-ghostmaps',
  'directions',
]);

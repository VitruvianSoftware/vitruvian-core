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

import { applicationServices } from '../services/application.js';
export * from './regionalModel.js';
/** Fetch a bounded regional brief through the same-origin dev/preview proxy. */
export async function fetchRegionalBrief(
  latitude,
  longitude,
  { signal, language } = {},
) {
  if (![latitude, longitude].every(Number.isFinite))
    throw new Error('Valid coordinates are required');
  return applicationServices.regional.getBrief(latitude, longitude, {
    signal,
    language,
  });
}

/**
 * Fetch the weather service's {status, retrievedAt, coordinates, weather}
 * response for a spot. It contains the regional brief's normalized weather
 * and time zone without the reverse geocode and news search.
 */
export async function fetchSpotWeather(latitude, longitude, options) {
  if (![latitude, longitude].every(Number.isFinite))
    throw new Error('Valid coordinates are required');
  return applicationServices.weather.getConditions(
    latitude,
    longitude,
    options,
  );
}

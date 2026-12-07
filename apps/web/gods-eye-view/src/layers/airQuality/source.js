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
 * The portable air-quality source (package.json `./layers/air-quality/source`):
 * the provider composition, without importing Cesium or the layer UI. Every
 * provider is a station network; the layer rates each station from its
 * concentrations (the US AQI it computes, or a pollutant's bands). The rows
 * a provider returns, and what each needs to be rated on the US AQI (its
 * averaging period, a PM NowCast's hourly rows), are described at
 * `createAirQualitySource`.
 *
 * The rating rules are exported too, for a server that answers the OpenAQ
 * route from its own copy of the readings: `aqiStations` folds a station's
 * rows into one reading for the US AQI view, as the bundled server does, and
 * `interpretHourly` rates one hourly reading on its pollutant's bands.
 * `openAqUnits` gives the unit a sensor's values (or one value) are really
 * in, where OpenAQ labels a network's unit wrongly.
 */
export {
  createAirQualitySource,
  createAirQualitySnapshotSource,
  createDefaultAirQualityProviders,
} from './providers.js';
export { aqiStations } from './usAqi.js';
export { interpretHourly } from './interpretation.js';
export { openAqUnits } from './openAq.js';

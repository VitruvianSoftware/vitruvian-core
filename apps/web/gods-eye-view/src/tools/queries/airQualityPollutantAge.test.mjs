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

import assert from 'node:assert/strict';
import test from 'node:test';
import { composeCatalog, coreTools } from '../index.js';
import {
  createAirQualitySource,
  createAirQualitySnapshotSource,
} from '../../layers/airQuality/providers.js';
import { aqiStations } from '../../layers/airQuality/usAqi.js';

// get_air_quality must leave out a pollutant value older than six hours, as
// the Air quality layer does (currentValuesOf), even when the station's
// newest value is recent enough to pass the source's station-level filter.
test('a pollutant value older than six hours does not set the MCP index', async () => {
  const now = Date.now();
  const place = { lat: -33.92, lon: 18.42 };
  const [station] = aqiStations([
    {
      id: 'host:cape:NO2',
      provider: 'openaq',
      stationId: 'cape',
      name: 'Cape Town',
      ...place,
      parameter: 'NO2',
      units: 'µg/m³',
      value: 20,
      kind: 'observation',
      averagingMinutes: 60,
      observedMs: now - 4 * 3600_000,
      monitor: true,
    },
  ]);
  // A grouped AQI-view station (as the OpenAQ route answers mode=aqi) whose
  // PM2.5 is 6.5 hours old while NO2 is 4 hours old.
  station.values.pm25 = 60;
  station.valueTimes.pm25 = now - 6.5 * 3600_000;
  station.valueAveraging.pm25 = null;
  station.valueMethods.pm25 = 'nowcast';
  station.observedMs = now - 4 * 3600_000;
  const fetchImpl = async () =>
    new Response(JSON.stringify({ schemaVersion: 1, readings: [station] }));
  const airQuality = createAirQualitySource({
    providers: [
      {
        id: 'openaq',
        title: 'openaq',
        label: 'openaq',
        network: 'OpenAQ',
        parameters: ['PM2.5', 'NO2'],
        source: createAirQualitySnapshotSource({ endpoint: '/aq', fetchImpl }),
      },
    ],
  });
  const { data } = await composeCatalog({
    tools: coreTools,
    services: { airQuality },
  }).call('get_air_quality', {
    area: { ...place, radius_km: 5 },
  });
  const [row] = data.rows;
  // Without the per-pollutant age rule, the 6.5-hour-old PM2.5 led at 154.
  // The layer and the tool leave it out; NO2 alone reads 9, and a station
  // that measures PM is not rated 100 or below on its gases alone.
  assert.equal(row.us_aqi, null);
  assert.equal(row.leading_pollutant, null);
  assert.equal(row.excluded['PM2.5'], 'too-old');
  assert.equal(row.observed_at, new Date(now - 4 * 3600_000).toISOString());
});

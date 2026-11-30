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

import test from 'node:test';
import assert from 'node:assert/strict';
import { createOpenAqAcquisition } from './openAq.js';
import { start, HOUR, iso, loc, fake } from './openAq.fixture.mjs';

test('replacement pollutant sensor: a second matching sensor with a current hour supplies the station', async () => {
  let clock = start;
  const sensors = [
    { id: 100, parameter: { name: 'pm25', units: 'µg/m³' } },
    { id: 101, parameter: { name: 'pm25', units: 'µg/m³' } },
  ];
  const asked = [];
  const { fetchImpl } = fake({
    clock: () => clock,
    stations: () => [loc(1, 20, 0, clock, sensors)],
    hours: (id) => {
      asked.push(id);
      if (id === 100) return Response.json({ results: [] });
      return Response.json({
        results: [
          {
            value: 12,
            parameter: { name: 'pm25', units: 'µg/m³' },
            flagInfo: { hasFlags: false },
            coverage: { percentCoverage: 100 },
            period: {
              interval: '01:00:00',
              datetimeFrom: { utc: iso(clock - HOUR) },
              datetimeTo: { utc: iso(clock) },
            },
          },
        ],
      });
    },
  });
  const source = createOpenAqAcquisition({
    getKey: () => 'fixture',
    now: () => clock,
    fetchImpl,
  });
  const view = [10, -10, 30, 10, 20, 0];
  let snap;
  for (let i = 0; i < 3; i++) {
    snap = await source.getSnapshot({ view, parameter: 'PM2.5' });
    clock += 21 * 60_000;
  }
  assert.equal(
    snap.readings.length,
    1,
    `sensors asked: ${asked.join(',')}; checked ${snap.checked}/${snap.eligible}`,
  );
});

test('the AQI view moves on from a sensor whose hours stopped to one that still reports', async () => {
  const clock = start;
  const sensors = [
    { id: 100, parameter: { name: 'pm25', units: 'µg/m³' } },
    { id: 101, parameter: { name: 'pm25', units: 'µg/m³' } },
  ];
  // Sensor 100 stopped seven hours ago, within the hours a NowCast keeps;
  // sensor 101 reports to the current hour.
  const hourRows = (end, value) =>
    Array.from({ length: 3 }, (_, i) => ({
      value,
      parameter: { name: 'pm25', units: 'µg/m³' },
      flagInfo: { hasFlags: false },
      coverage: { percentCoverage: 100 },
      period: {
        interval: '01:00:00',
        datetimeFrom: { utc: iso(end - (3 - i) * HOUR) },
        datetimeTo: { utc: iso(end - (2 - i) * HOUR) },
      },
    }));
  const asked = [];
  const { fetchImpl } = fake({
    clock: () => clock,
    stations: () => [{ ...loc(1, 20, 0, clock, sensors), isMonitor: true }],
    hours: (id) => {
      asked.push(id);
      return Response.json({
        results:
          id === 100 ? hourRows(clock - 7 * HOUR, 40) : hourRows(clock, 12),
      });
    },
  });
  const source = createOpenAqAcquisition({
    getKey: () => 'fixture',
    now: () => clock,
    fetchImpl,
  });
  const answer = await source.getSnapshot({
    view: [10, -10, 30, 10, 20, 0],
    mode: 'aqi',
  });
  assert.deepEqual(asked, [100, 101]);
  const [station] = answer.readings;
  assert.equal(station.values.pm25, 12);
  assert.equal(station.observedMs, clock);
});

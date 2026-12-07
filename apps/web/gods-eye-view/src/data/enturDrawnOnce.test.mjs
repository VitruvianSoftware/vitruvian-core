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

// Every Entur vehicle is drawn by exactly one layer: Rail (classifyTrain) or
// Transit (transitKeepsVehicle), Vy's replacement buses and trains on lines
// Rail does not list included.
import test from 'node:test';
import assert from 'node:assert/strict';
import { TRANSIT_FEED_REGISTRY, transitKeepsVehicle } from './transitFeeds.js';
import { getRegisteredRailFeed, classifyTrain } from './railFeeds.js';

const entur = TRANSIT_FEED_REGISTRY.find((f) => f.id === 'entur-norway');
const vy = getRegisteredRailFeed('entur-vy');

function drawnBy(routeId, tripId) {
  // Transit sees the trip id too.
  const transit = transitKeepsVehicle(entur, routeId, 'v1', tripId);
  const rail = classifyTrain(vy, routeId, { tripId }) !== null;
  return { transit, rail };
}

test('a Vy replacement bus on a train line is drawn by one layer', () => {
  const d = drawnBy('VYG:Line:RE11', 'VYG:ServiceJourney:BUS-812_123');
  assert.ok(d.transit !== d.rail, `drawn by ${JSON.stringify(d)}`);
});

test('a Vy train on a line Rail does not list is drawn by one layer', () => {
  const d = drawnBy('VYG:Line:R10', 'VYG:ServiceJourney:R10-1');
  assert.ok(d.transit !== d.rail, `drawn by ${JSON.stringify(d)}`);
});

test('a listed Vy train is drawn by Rail only (control, passes now)', () => {
  const d = drawnBy('VYG:Line:RE11', 'VYG:ServiceJourney:RE11-1');
  assert.deepEqual(d, { transit: false, rail: true });
});

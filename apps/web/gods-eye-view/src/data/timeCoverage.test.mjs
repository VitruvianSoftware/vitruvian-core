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
import {
  coverageNoteOf,
  outsideCoverageEntry,
  readTimeCoverage,
  timeOutsideCoverage,
} from './timeCoverage.js';

const START = Date.parse('2026-06-17T00:00:00Z');
const END = Date.parse('2026-12-01T00:00:00Z');

test('a time coverage needs a finite start; an end before it is no coverage', () => {
  assert.deepEqual(readTimeCoverage({ start: START, end: END }), {
    start: START,
    end: END,
  });
  assert.deepEqual(readTimeCoverage({ start: START }), {
    start: START,
    end: null,
  });
  for (const value of [
    null,
    undefined,
    {},
    { start: Number.NaN },
    { start: '2026-06-17' },
    { start: END, end: START },
  ])
    assert.equal(readTimeCoverage(value), null, JSON.stringify(value));
});

test('only a known time outside a known coverage is outside it', () => {
  const stats = { timeCoverage: { start: START, end: END } };
  const coverage = { start: START, end: END };
  assert.deepEqual(timeOutsideCoverage(stats, START - 1), coverage);
  assert.deepEqual(timeOutsideCoverage(stats, END + 1), coverage);
  assert.equal(timeOutsideCoverage(stats, START), null);
  assert.equal(timeOutsideCoverage(stats, END), null);
  // Live (no time), or a layer that does not say its coverage: not outside.
  assert.equal(timeOutsideCoverage(stats, null), null);
  assert.equal(timeOutsideCoverage({}, START - 1), null);
  assert.equal(timeOutsideCoverage(null, START - 1), null);
  // Data running on to now has no end to be after.
  assert.equal(
    timeOutsideCoverage({ timeCoverage: { start: START } }, END + 1),
    null,
  );
});

test('the words say where the data is and which side of it the clock is', () => {
  const before = outsideCoverageEntry(
    'flights',
    { start: START, end: null },
    Date.parse('2026-06-12T08:30:00Z'),
    'Flights',
  );
  assert.deepEqual(before, {
    layerKey: 'flights',
    dataFrom: '2026-06-17T00:00:00.000Z',
    dataTo: null,
    note: 'Flights has data from 2026-06-17T00:00Z; the world clock (2026-06-12T08:30Z) is before that, so it has no records at this time.',
  });
  const after = outsideCoverageEntry(
    'vessels',
    { start: START, end: END },
    END + 3_600_000,
  );
  assert.equal(after.dataTo, '2026-12-01T00:00:00.000Z');
  assert.equal(
    after.note,
    'vessels has data from 2026-06-17T00:00Z to 2026-12-01T00:00Z; the world clock (2026-12-01T01:00Z) is after that, so it has no records at this time.',
  );
  assert.equal(coverageNoteOf([before, after]), `${before.note} ${after.note}`);
});

test('a clock time in the same minute as the edge of the data is told to the second', () => {
  const { note } = outsideCoverageEntry(
    'flights',
    { start: START + 30_000, end: null },
    START + 10_000,
  );
  assert.equal(
    note,
    'flights has data from 2026-06-17T00:00:30Z; the world clock (2026-06-17T00:00:10Z) is before that, so it has no records at this time.',
  );
  const close = outsideCoverageEntry(
    'flights',
    { start: START + 500, end: null },
    START + 100,
  );
  assert.match(close.note, /from 2026-06-17T00:00:00\.500Z; the world clock \(2026-06-17T00:00:00\.100Z\)/);
});

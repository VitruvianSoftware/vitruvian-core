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

// A growth ring that runs along part of an older piece's side (or along
// all of it through an extra vertex) hides that part of the older line.
import assert from 'node:assert/strict';
import test from 'node:test';
import { outerEdges } from './edges.js';

const rect = (w, s, e, n) => [
  [w, s],
  [e, s],
  [e, n],
  [w, n],
  [w, s],
];
/** Does a returned run cover the point (x, y) on the vertical line x? */
const covers = (runs, x, y) =>
  runs.flat().some((run) => {
    for (let i = 1; i < run.length; i++) {
      const [a, b] = [run[i - 1], run[i]];
      if (
        a[0] === x &&
        b[0] === x &&
        Math.min(a[1], b[1]) < y &&
        y < Math.max(a[1], b[1])
      )
        return true;
    }
    return false;
  });

test('growth along the whole old side, through an extra vertex', () => {
  const old = rect(0, 0, 1, 2);
  const grow = [
    [1, 0],
    [2, 0],
    [2, 2],
    [1, 2],
    [1, 1],
    [1, 0],
  ];
  const [oldRuns] = outerEdges([
    { polygons: [[old]], outline: [old] },
    {
      polygons: [[grow]],
      outline: [
        [
          [1, 0],
          [2, 0],
          [2, 2],
          [1, 2],
        ],
      ],
    },
  ]);
  assert.ok(!covers([oldRuns], 1, 0.5) && !covers([oldRuns], 1, 1.5));
});

test('growth along half the old side', () => {
  const old = rect(0, 0, 1, 2);
  const grow = [
    [1, 0],
    [2, 0],
    [2, 1],
    [1, 1],
    [1, 0],
  ];
  const [oldRuns] = outerEdges([
    { polygons: [[old]], outline: [old] },
    {
      polygons: [[grow]],
      outline: [
        [
          [1, 0],
          [2, 0],
          [2, 1],
          [1, 1],
        ],
      ],
    },
  ]);
  assert.ok(!covers([oldRuns], 1, 0.5), 'the shared half is hidden');
  assert.ok(covers([oldRuns], 1, 1.5), 'the open half stays');
});

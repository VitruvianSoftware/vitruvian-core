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
 * @module trailFloorPolicy
 * @description How much floor work a poll does for a tracked aircraft's
 * trail history (see `trailFloor`).
 */

/** @constant {number} Most floor cells of the tracked history a poll offers
 *  the rendered-mesh sampler, and most cold ones it asks the DEM for, newest
 *  first: one sampler call's budget. */

export const TRAIL_FLOOR_MAX_CELLS = 40;

/** @constant {number} Mesh probes a poll keeps for the tracked history, ahead
 *  of the contacts, while it has cells to offer. */

export const TRAIL_FLOOR_PROBE_SHARE = 8;

/** @constant {number} Polls a tracked-history cell waits after a probe that
 *  kept no reading before it is offered again. */

export const TRAIL_FLOOR_RETRY_POLLS = 4;

/** @constant {number} Probes the mesh gate may refuse in a tracked-history
 *  cell before the history stops offering that cell while the flight stays
 *  selected. */

export const TRAIL_FLOOR_MAX_REFUSALS = 3;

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

/** Default rows on a page of a Context list. */
export const LIST_PAGE_SIZE = 5;

/**
 * Whether an item layer preserves its full load in `gevLastLoadedCounts.v2`,
 * records only complete counts anchored at `countLoadedAt`, prefers that load
 * over the worldwide summary while off, and bumps `entityCard` revisions on
 * completed loads.
 */
export const keepsFullLoad = (id) => id === 'satellites';

/** Whether the current snapshot describes a complete count. */
export function hasCompleteLoadedCount(stats) {
  return (
    (Number.isFinite(stats?.lastUpdate) || Number.isFinite(stats?.loadedAt)) &&
    !stats.countPending &&
    !stats.error &&
    !stats.stale &&
    !stats.partial &&
    !stats.sourceUnavailable
  );
}

/**
 * Read a complete, non-degraded full-load snapshot (`keepsFullLoad` layers),
 * or null when the load is partial, degraded, or lacks a finite count.
 */
export function completeFullLoadStats(stats) {
  if (
    !hasCompleteLoadedCount(stats) ||
    stats.degraded ||
    !Number.isFinite(stats?.count)
  )
    return null;
  const at = Number.isFinite(stats.lastUpdate)
    ? stats.lastUpdate
    : stats.loadedAt;
  const completedAt = Number.isFinite(stats.countCompletedAt)
    ? stats.countCompletedAt
    : at;
  return { count: stats.count, at, completedAt };
}

/**
 * Layers whose snapshot is worldwide when it reports no loadedCountArea.
 * Flights' regional ADS-B fallback is checked before this set (nearbyCountCoverage).
 */
export const WORLDWIDE_COUNT_LAYERS = new Set([
  'flights',
  'military',
  'satellites',
  'earthquakes',
  'weather-cyclones',
  'local-firms',
]);

/** Layers whose loaded data can certify a count around a place. */
export const countsNear = (id) =>
  WORLDWIDE_COUNT_LAYERS.has(id) || id === 'ais-live-vessels';

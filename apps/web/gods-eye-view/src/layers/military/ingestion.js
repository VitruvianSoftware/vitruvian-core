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

import { createIngestion as createAircraftIngestion } from '../flights/ingestion.js';
import { timedReadFailures } from '../../time/timedReads.js';

/** The reason the source gives for a snapshot (never only its age). */
function snapshotReason(snapshot) {
  return snapshot.reason || null;
}

/** The aircraft ingestion under the Military label, with the reason the
 *  source gives for a snapshot as its error unless a `snapshotError` is
 *  given. Every other option (`applyLive`, `countWorldwide`, ...) is the
 *  aircraft ingestion's. */
export function createIngestion(options) {
  return createAircraftIngestion({
    ...options,
    // i18n-ignore: names the feed in console lines and the abort error
    label: 'Military',
    snapshotError: options.snapshotError ?? snapshotReason,
  });
}

/** Construct an independent military source lifetime and status. */
export function createMilitaryFeed(source) {
  const feed = {};
  feed._source = source;
  feed._count = 0;
  feed._lastUpdate = null;
  feed._backoff = false;
  feed._retryAt = 0;
  feed._lastError = null;
  feed._activeUpdateControllers = new Set();
  feed._lastStatus = null;
  // Whether its reads at the world clock's time failed (timedReadFailures).
  feed._timedReads = timedReadFailures();
  feed._lastSource = source?.label || 'Aircraft';
  feed._trackingRefreshEpoch = 0;
  // Live polls in the order they started, and the latest one applied.
  feed._acquireSeq = 0;
  feed._appliedSeq = 0;
  feed._lastTrackingRefreshOutcome = {
    epoch: 0,
    status: 'unavailable',
    ids: new Set(),
    source: feed._lastSource,
  };
  return feed;
}

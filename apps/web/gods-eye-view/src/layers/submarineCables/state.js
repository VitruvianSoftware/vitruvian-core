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

import {
  createCableReferenceSweepGate,
  createCableOverlayPublisher,
} from './overlay.js';

export function createState({ sweepClock, overlayHost }) {
  return {
    _viewer: null,
    _enabled: false,
    _loading: false,
    _loaded: false,
    _count: 0,
    _error: null,
    _lastUpdate: null,
    _loadingLabel: '',
    _abort: null,
    /** Monotonic load-ownership token; every load() start claims a new one. */
    _loadGeneration: 0,
    /**
     * The layer's draw sets, made at init: cable and landing lines (over the surface),
     * pins (landing points), fills (polygons), stems and reference points.
     */
    _sets: null,
    /** Set ids this layer made, for matching picks. */
    _setIds: new Set(),
    /** What each drawn item is, by set id then item id (picks fly to it). */
    _picks: new Map(),
    /** Drawn areas, culled by their feature's reference each sweep. */
    _surfaceItems: [],
    /** Unraised coastal landing pins eligible for close-up async terrain anchoring. */
    _landingPins: [],
    /** Generation token invalidating in-flight terrain reads across redraw/disable/destroy. */
    _groundGeneration: 0,
    /** Active AbortControllers for close-up terrain height requests. */
    _groundControllers: new Set(),
    /** Clock used for terrain fallback cooldowns (shared with sweep gate). */
    _sweepClock: sweepClock,
    /** Fetched JSON kept across disable/enable (see releaseDrawing). */
    _cachedCableJson: null,
    _cachedLandingJson: null,
    _referenceRecords: [],
    /** The cable or landing point a click named, `{ kind, featureId }`, or null:
     * its name card shows until a click lands elsewhere. */
    _selected: null,
    _clickSubscription: null,
    /** Off for the name card's side of the one map selection. */
    _selectionYield: null,
    _preRenderRemover: null,
    _moveEndRemover: null,
    _referenceLabelCount: 0,
    _referenceSweepGate: createCableReferenceSweepGate({ now: sweepClock }),
    _overlayPublisher: createCableOverlayPublisher({ host: overlayHost }),
    /** Reused winner→entry scratch so a 2 Hz sweep allocates no arrays. */
    _publishScratch: [],
    /**
     * Last published cohort signature (ids + quantized priorities). A parked
     * camera reproduces the same winners every sweep; skipping the identical
     * republish keeps the host from requesting a render per publish. Tip
     * positions need no republish either: the host reprojects the same
     * mutable Cartesians on every painted frame.
     */
    _lastPublishedIds: [],
    _lastPublishedPriorities: [],
    _lastPublishedCount: -1,
  };
}

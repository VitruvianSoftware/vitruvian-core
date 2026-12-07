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

import { DEFAULT_FIRE_FILTER } from '../../data/firmsIntensity.js';

export function createFirmsState({ services, config }) {
  return {
    glowSpriteCache: new Map(),
    _viewer: null,
    /** Set by `init`; `destroy` clears it. */
    _initialized: false,
    /** Hidden with the layer: the context store reads its `show`. */
    _visibility: { show: false },
    /** The detection glows' icon draw set (made with the first render). */
    _icons: null,
    _enabled: false,
    _destroyed: false,
    _loading: false,
    /** True when the proxy answered 503 {error:'no_key'} — FIRMS_MAP_KEY unset. */
    _keyRequired: false,
    /** True when the proxy served a cached payload past TTL (upstream failing). */
    _stale: false,
    /** Surfaced error string when the live fetch failed outright. */
    _error: null,
    /** Every adapted detection in the current payload, before the filter. */
    _allFires: [],
    _allFiresPayload: null,
    _allFiresByFrp: [],
    /**
     * The detections that pass the intensity filter — the ONLY set rendering,
     * selection, cells, the top-fires query and the analyst records ever walk.
     */
    _fires: [],
    _firesByFrp: [],
    _count: 0,
    /** Loaded detection count before the filter ("N of M shown"). */
    _totalCount: 0,
    /** Minimum FRP (MW) and confidence mode; see firmsIntensity.js. */
    _filter: { ...DEFAULT_FIRE_FILTER },
    /** @type {{ invalidate: () => void } | null} the panels' handle, from init */
    _panel: null,
    _cellCount: 0,
    _lastUpdate: null,
    _at: null,
    _currentLodIndex: -1,
    _lastViewRect: null,
    _preRenderRemover: null,
    _moveEndSettleRemover: null,
    _lastLodCheck: 0,
    _contextIds: new Set(),
    _clickSubscription: null,
    _moveEndRemover: null,
    _spotlightUnsub: null,
    _selectedFire: null,
    // A fire kept drawn past the filter (picked from Context's outside list).
    _revealedKey: null,
    // Fires drawn past the filter and the band's cap.
    _heldFires: [],
    /**
     * What an application draws in place of the markers (`setMarkerStandIn`):
     * while set, the glows, heatmap and ambient cards are hidden and clicks
     * resolve through its `hitTest`.
     */
    _standIn: null,
    /** Priority-ordered label candidates from the last rebuild (detections or cells). */
    _labelCandidates: [],
    _labelLodDistance: 0,
    /** pick id string -> fire record, for the currently rendered sprites. */
    _pickIndexById: new Map(),
    /** Actionable card id -> current detection record painted for that id. */
    _fireByCardId: new Map(),
    /**
     * gridDegrees -> heat-sorted full cell list. The full-grid aggregation is
     * viewport-independent but walks every detection (~200k live), so it is
     * computed once per grid size per data refresh; renders only clip + cap.
     * @type {Map<number, Array<Object>>}
     */
    _cellCacheByGrid: new Map(),
    /**
     * Heat raster for the far bands (firmsHeatRaster.js); null = stale, rebuilt
     * on the next far render. Cleared with the cell cache on every new shown set.
     */
    _heatRaster: null,
    /** Pending debounced heat rebuild (see HEAT_REBUILD_MS). */
    _heatRebuildTimer: null,
    /** Last applied hand-off fade (0 markers … 1 heatmap); -1 forces a reapply. */
    _handoffHeat: -1,
    /** Imagery adapter (heatImagery.js), created on the first far render. */
    _heatImagery: null,
    /** Shell-provided imagery host resolver; without one, the globe. */
    _imageryHost: null,
    /** Camera idle snapshot so the throttled LOD check is ~free when parked. */
    _camSnapValid: false,
    _camPos: { x: 0, y: 0, z: 0 },
    _camDir: { x: 0, y: 0, z: 0 },
    request: null,
  };
}

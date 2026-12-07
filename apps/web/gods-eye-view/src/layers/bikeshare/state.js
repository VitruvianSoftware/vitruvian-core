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

export function createState() {
  return {
    /** @type {object|null} The viewer the layer draws on. */
    _viewer: null,
    /** @type {{ invalidate: () => void } | null} the panels' handle, from init */
    _panel: null,
    /** Draw set of the station dots (`drawOf(viewer).points`), or null. */
    _stationSet: null,
    /** Covered cities' markers, shown above the activation height, or null. */
    _coverageSet: null,
    /** The shell's camera action for a marker's flight (`attachShellServices`), or null. */
    _runNavigation: null,
    /** Draw set of the selected station's highlight dot, or null. */
    _selectedSet: null,
    _enabled: false,
    _cameraDebounceTimer: null,
    /** @type {(() => void)|null} */
    _cameraChangedOff: null,
    /** Hysteresis flag for altitude-based activation. */
    _altitudeGateEnabled: false,
    /** @type {Promise<void>|null} The proximity check the last enable() started. */
    _enabling: null,
    /** Incremented on each proximity check so stale async work can bail out. */
    _proximityGeneration: 0,
    /** @type {Set<string>} */
    _activeCityIds: new Set(),
    /** @type {Map<string, { stationKeys: Set<string> }>} Rendered station keys per city. */
    _cityRuntime: new Map(),
    /** @type {Map<string, Map<string, Object>>} cityId -> stationId -> StationInfo. */
    _stationInfoCache: new Map(),
    /** @type {Map<string, { timestamp: number, statusMap: Map<string, Object> }>} */
    _statusCache: new Map(),
    /** @type {Map<string, { promise: Promise, controller: AbortController }>} */
    _inFlightInfo: new Map(),
    /** @type {Map<string, { promise: Promise, controller: AbortController }>} */
    _inFlightStatus: new Map(),
    /** @type {Map<string, Object>} Render records keyed by "cityId:stationId". */
    _stationRenderMap: new Map(),
    /** @type {(() => void)|null} */
    _clickSubscription: null,
    /** @type {string|null} */
    _selectedKey: null,
    _count: 0,
    /** Timestamp (ms) of the last successful status update. */
    _lastUpdate: null,
    _loadingOps: 0,
    /**
     * @type {Set<string>} Per city: one retired feed must not fail the
     * layer; getStats() (controls.js) reports failed only when nothing is left
     * to draw.
     */
    _failedCityIds: new Set(),
    _limitWarned: false,
  };
}

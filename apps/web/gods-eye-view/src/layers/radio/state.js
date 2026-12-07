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
  EMPTY_ACCEPTED_CATALOG_SNAPSHOT,
  DEFAULT_RADIO_FILTER,
  DEFAULT_RADIO_VOLUME,
} from './policy.js';

export function createState({ services }) {
  return {
    // Scratch results the Earth-disc projection writes into.
    _radioEarthScreenCenter: { x: 0, y: 0 },
    _radioEarthToCenter: { x: 0, y: 0, z: 0 },
    _viewer: null,
    _enabled: false,
    _managerLifecyclePresentation: null,
    _loading: false,
    _stale: false,
    _degraded: false,
    _rejectedStationCount: 0,
    _error: null,
    _updatedAt: null,
    _acceptedCatalogSnapshot: EMPTY_ACCEPTED_CATALOG_SNAPSHOT,
    _stations: [],
    _stationById: new Map(),
    _categories: [],
    _categoriesLocale: null,
    _renderById: new Map(),
    _filter: DEFAULT_RADIO_FILTER,
    /**
     * What Radio plays: 'internet' (the station directory, its markers and
     * Context's station list) or 'local' (a USB receiver; no stations are
     * fetched or drawn, and Context shows the receiver instead).
     */
    _source: 'internet',
    _selectedId: null,
    _selectionGeneration: 0,
    _selectionTimer: null,
    _radioCameraNavigationGeneration: 0,
    _radioCameraFlightSequence: 0,
    _activeRadioCameraFlight: null,
    _audio: null,
    _audioStationId: null,
    _audioState: 'stopped',
    _audioError: null,
    _userVolume: DEFAULT_RADIO_VOLUME,
    _tuningActive: false,
    _tuningStatic: false,
    _tuningAwaitingStationId: null,
    _tuningPreviewId: null,
    _tuningStartStationId: null,
    _tuningResumesPlayback: false,
    _tuningResolutionSnapshot: EMPTY_ACCEPTED_CATALOG_SNAPSHOT,
    _tuningStationById: new Map(),
    _tuningUnavailableStationId: null,
    _cancelledTuningPresentationStation: null,
    _tuningCameraNavigation: null,
    _tuningNoiseContext: null,
    _tuningNoiseSource: null,
    _tuningNoiseFilter: null,
    _tuningNoiseGain: null,
    _voiceDucked: false,
    _voiceRestoring: false,
    _voiceRestoreTimer: null,
    _volumeFadeFrame: null,
    _volumeTransitionGeneration: 0,
    _playGeneration: 0,
    _playAttemptSequence: 0,
    _activePlaybackAttempt: null,
    _playFallbackId: null,
    _playFallbackFocus: null,
    _playFallbackOrigin: 'programmatic',
    _playFallbackAttemptId: null,
    _clickSubscription: null,
    _horizonTimer: null,
    _lastHorizonCameraPosition: null,
    _horizonScanCount: 0,
    _abortController: null,
    _requestGeneration: 0,
    _sessionGeneration: 0,
    _overlayPublishTimer: null,
    _clusterOverlayIdentitySequence: 0,
    _clusterOverlayIdentities: [],
    _overlayDiagnostics: {
      entryCount: 0,
      selectedCount: 0,
      singletonTexts: [],
      singletonIds: [],
      clusterTexts: [],
      clusterIds: [],
      clusterMemberships: [],
    },
    _listeners: new Set(),
    /** `(stationId) => boolean`: a stream that plays on with the layer off. */
    _keepStreamWhenOff: null,
    _playbackControlListeners: new Set(),
  };
}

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

/** Compose UI controls with the application's existing engines and layer instances. */
import { StyleManager as ApplicationShell } from './applicationShell.js';
import { createChartTileSources } from './cockpitChartSources.js';
import { LocationSearch } from './location.js';
import { CITY_POIS } from '../cityPois.js';
import {
  GLOBE_VIEW,
  flyToGlobeView,
  flyToPresetLocation,
  flyToLandmark,
  flyToPOI,
  searchAndFlyTo,
} from '../locations.js';
import {
  interruptCameraMotion,
  interruptGlobeRotation,
  manualCameraInputCount,
} from '../cameraVerbs.js';
import { IntelHUD } from '../hud.js';
import { trackHudCursor } from '../hudCursor.js';
import { ShareLinkManager } from '../sharelink.js';
import { OrbitController } from '../orbit.js';
import {
  CelestialRing,
  getKeyholeFadeTuning,
  isCelestialRingStyleSupported,
  setKeyholeFadeTuning,
} from '../celestialRing.js';
import {
  destroyTrackedReadout,
  initTrackedReadout,
  setTrackedReadoutActivation,
} from '../data/trackedReadout.js';
import {
  activateWorldOverlayAction,
  destroyWorldOverlay,
  hitTestWorldOverlay,
  initWorldOverlay,
  subscribeWorldOverlayActions,
} from '../overlays/worldOverlay.js';
import {
  destroyDetection,
  initDetection,
  registerDetectionLayers,
  markDetectionSourcesChanged,
  cycleMode as cycleDetectionMode,
  getDetectionDiagnostics as readDetectionDiagnostics,
  getDetectionTuning,
  getMode as getDetectionMode,
  setMode as setDetectionModeByLabel,
  suspendDetection,
  resumeDetection,
  setDetectionStyle,
  setDetectionTuning,
} from '../data/detection.js';
import { isTr3b, toggleTr3b } from '../data/tr3bRegistry.js';
import { isMilitaryIcao } from '../data/militaryRegistry.js';
import {
  holdContinuousRender,
  releaseContinuousRender,
  governorRequestRender,
} from '../renderGovernor.js';
import {
  setScopeMaskEnabled,
  isScopeMaskEnabled,
  setScopeMaskFeather,
  getScopeMaskFeather,
  setScopeMaskOpacity,
  getScopeMaskOpacity,
  setScopeTerminusOverride,
  getScopeTerminusOverride,
  clampScopeTerminusPct,
} from '../scopeMask.js';
import {
  fetchRegionalBrief,
  fetchSpotWeather,
  regionalDistanceM,
  weatherCodeLabel,
} from '../data/regionalBrief.js';

export class StyleManager extends ApplicationShell {
  constructor(viewer, options = {}) {
    const weather = options.requestServices?.weather;
    // When a host replaces the brief, its view centre should only reach a
    // weather service that the host explicitly supplied.
    const hasRegionalOverride =
      typeof options.services?.fetchRegionalBrief === 'function';
    super(viewer, {
      ...options,
      services: {
        hitTestWorldOverlay,
        CITY_POIS,
        GLOBE_VIEW,
        flyToGlobeView,
        flyToPresetLocation,
        flyToPOI,
        flyToLandmark,
        searchAndFlyTo,
        interruptCameraMotion,
        manualCameraInputCount,
        interruptGlobeRotation,
        IntelHUD,
        trackHudCursor,
        ShareLinkManager,
        OrbitController,
        CelestialRing,
        getKeyholeFadeTuning,
        isCelestialRingStyleSupported,
        setKeyholeFadeTuning,
        destroyTrackedReadout,
        initTrackedReadout,
        setTrackedReadoutActivation,
        destroyWorldOverlay,
        initWorldOverlay,
        subscribeWorldOverlayActions,
        activateWorldOverlayAction,
        destroyDetection,
        initDetection,
        registerDetectionLayers,
        markDetectionSourcesChanged,
        cycleDetectionMode,
        readDetectionDiagnostics,
        getDetectionTuning,
        getDetectionMode,
        setDetectionModeByLabel,
        suspendDetection,
        resumeDetection,
        setDetectionStyle,
        setDetectionTuning,
        isTr3b,
        isMilitaryIcao,
        toggleTr3b,
        holdContinuousRender,
        releaseContinuousRender,
        governorRequestRender,
        setScopeMaskEnabled,
        isScopeMaskEnabled,
        setScopeMaskFeather,
        getScopeMaskFeather,
        setScopeMaskOpacity,
        getScopeMaskOpacity,
        setScopeTerminusOverride,
        getScopeTerminusOverride,
        clampScopeTerminusPct,
        fetchRegionalBrief,
        regionalDistanceM,
        weatherCodeLabel,
        LocationSearch,
        // The bridge radar chart's tile fetchers; nothing is fetched until a
        // bridge asks for a tile.
        bridgeChartSources: createChartTileSources(),
        fetchSpotWeather:
          weather?.getConditions?.bind(weather) ??
          (hasRegionalOverride ? undefined : fetchSpotWeather),
        ...options.services,
      },
    });
  }
}

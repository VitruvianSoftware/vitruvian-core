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

import { hypot3 } from '../../geo/vector.js';

const unit = (v) => {
  const n = Math.hypot(...v);
  return v.map((c) => c / n);
};

/** Where "Zoom to the ISS" stops: the whole 109 m station fills the view. */
export const ISS_COMMAND_ZOOM_RANGE_M = 260;

/** Beyond this the camera counts as far, and the zoom button is offered. */
export const ISS_COMMAND_FAR_M = 1000;

/**
 * Whether "Zoom to the ISS" is offered: only from far away, so it goes once
 * the camera is in close (by the button or by hand) and returns on zooming
 * back out.
 * @param {number} distance Meters from the camera to the station.
 * @returns {boolean}
 */
export function issCommandOffersZoom(distance) {
  return distance > ISS_COMMAND_FAR_M;
}

/**
 * One step of the zoom: how far to move in from `distance`, easing out as
 * the target range nears, never past it.
 * @param {number} distance Meters from the camera to the station.
 * @returns {number} Meters to move in; 0 once close enough.
 */
export function issCommandZoomStep(distance) {
  const left = distance - ISS_COMMAND_ZOOM_RANGE_M;
  if (!(left > ISS_COMMAND_ZOOM_RANGE_M * 0.02)) return 0;
  return left * 0.14;
}

/**
 * The follow camera's range after one step of the zoom: the step nearer,
 * never past the target range, and unchanged once there. The camera is moved
 * by scaling its follow offset from the station (the camera port's
 * `followOffset`, the eye in the follow's frame) by
 * `issCommandZoomRange(range) / range`, which can only bring it in; a move
 * along the view direction is not used, since it ran away when the camera
 * was not looking at the station.
 * @param {number} range Meters from the camera to the station.
 * @returns {number} The range to set; `range` itself when there is no step.
 */
export function issCommandZoomRange(range) {
  if (!(range > 0) || !Number.isFinite(range)) return range;
  const step = issCommandZoomStep(range);
  return step > 0 ? Math.max(ISS_COMMAND_ZOOM_RANGE_M, range - step) : range;
}

/**
 * One step of the zoom on the follow offset: the same offset, shortened to
 * `issCommandZoomRange` of its length, so the eye keeps its bearing on the
 * station and only comes in.
 * @param {{x: number, y: number, z: number}|null|undefined} offset The
 *   eye's offset from the station, metres in the follow's frame.
 * @returns {{x: number, y: number, z: number}|null} The offset to set; null
 *   when there is no step (close enough, or no offset to shorten).
 */
export function issCommandZoomOffset(offset) {
  if (!offset) return null;
  const range = hypot3(offset.x, offset.y, offset.z);
  const next = issCommandZoomRange(range);
  if (!(next < range)) return null;
  const k = next / range;
  return { x: offset.x * k, y: offset.y * k, z: offset.z * k };
}

/**
 * Whether the zoom may run: only while the camera follows the station's
 * follow target and has framed it, so that its follow offset is the eye's
 * offset from the station and shortening it brings the camera in. From any
 * other camera (still flying to the station, following something else, or
 * a follow not yet framed) there is no such offset to shorten.
 * @param {{followed?: object|null, followFramed?: boolean}|null|undefined}
 *   camera What the camera port reports (`cameraOf(viewer)`).
 * @param {object|null|undefined} target The layer's follow target for the
 *   station (`layerState._followTarget`).
 * @returns {boolean}
 */
export function issCommandCameraOnStation(camera, target) {
  return (
    Boolean(target) &&
    camera?.followed === target &&
    camera.followFramed === true
  );
}

/** How long one lap of the "fast orbit" takes, and its share in shadow. */
const FAST_ORBIT_MS = 40_000;

/**
 * The Sun over one accelerated orbit: it circles the truss, a third of the
 * lap in the Earth's shadow.
 * @param {number} elapsedMs
 * @returns {{sun: number[], sunlit: boolean}}
 */
export function issCommandFastOrbit(elapsedMs) {
  const angle = (elapsedMs / FAST_ORBIT_MS) * 2 * Math.PI;
  return {
    sun: unit([0.35, Math.cos(angle), Math.sin(angle)]),
    sunlit: Math.cos(angle) > -0.5,
  };
}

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
 * Sent on the document when someone picks a camera (a click on the globe,
 * next/previous on the Data Layers row, voice or Context's own lists):
 * Context opens that camera's card. `detail: {cameraId, explicitReselection?: boolean}`.
 * Voice explicitly announces a re-selection when the active camera stays the same.
 */
export const CCTV_SELECTED_EVENT = 'gev:cctv-selected';

export function announceCameraReselection(cameraId, previousId) {
  if (!cameraId || cameraId !== previousId) return false;
  globalThis.document?.dispatchEvent?.(
    new CustomEvent(CCTV_SELECTED_EVENT, {
      detail: { cameraId, explicitReselection: true },
    }),
  );
  return true;
}

/**
 * Sent on the document when a camera card moves the live video canvas into
 * its top image or back to its hidden home, so the video starts or stops.
 */
export const CCTV_VIDEO_HOST_EVENT = 'gev:cctv-video-host';

/** The visible Québec camera card mounted, changed camera, or closed. */
export const QUEBEC_CAMERA_HOST_EVENT = 'gev:quebec-camera-host';

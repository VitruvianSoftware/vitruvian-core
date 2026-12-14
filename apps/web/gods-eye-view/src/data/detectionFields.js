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
 * @module data/detectionFields
 * @description The fields detection (`detection.js`) writes on a layer's
 * detection objects as it paints them, for a layer to declare when it makes
 * one.
 *
 * Detection adds these as it first needs each one, so the objects of one
 * layer came to differ in which they had and in what order: many shapes.
 * A property store into objects of more than four shapes boxes every number
 * it writes into a new heap number (an object's `lon` and `lat` a pass, its
 * bracket size), where objects of one shape are written in place. A layer
 * that makes its objects with the same fields in the same order, then these,
 * keeps them one shape.
 */

/**
 * Declare detection's fields on a newly made detection object, each
 * undefined (as unwritten) until detection writes it.
 * @param {object} object
 */
export function declareDetectionFields(object) {
  // Which layer gave it (detection.js `_layerId`).
  object._layerId = undefined;
  // Its box's paint state, or null when its box is cached away.
  object._boxState = undefined;
  // The paint frame it was last protected in.
  object._protectedPaintStamp = undefined;
  // Its detection key, and the layer and source it was made for.
  object._detKey = undefined;
  object._detKeyLayer = undefined;
  object._detKeySource = undefined;
  // Its admission band (0 to 8) in the cohort pass.
  object._cohortBand = undefined;
  // Its cohort hash, and the layer and source it was made for.
  object._cohortHash = undefined;
  object._cohortHashLayer = undefined;
  object._cohortHashSource = undefined;
  // The label grid cell it was last placed in, and when.
  object._labelCellX = undefined;
  object._labelCellY = undefined;
  object._labelCellStamp = undefined;
}

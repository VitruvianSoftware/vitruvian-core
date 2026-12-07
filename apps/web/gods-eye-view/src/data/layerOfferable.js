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
 * Whether a data-manager layer row is eligible to be offered automatically
 * (by empty-view suggestions or Smart Layers).
 *
 * `ais-live-vessels` and `local-firms` rely on server-side provider keys:
 * before a successful update the open-source browser cannot tell a keyless
 * server from an unused feed, unless the host explicitly vouches for them.
 *
 * @param {object|null|undefined} row Layer row from `dataManager.getAll()`.
 * @param {{ vouched?: boolean }} [options]
 * @returns {boolean}
 */
export function layerOfferable(row, { vouched = false } = {}) {
  if (!row || row.showInTogglePanel === false) return false;
  if (row.stats?.keyRequired === true) return false;
  if (row.stats?.sourceUnavailable === true) return false;
  if (row.stats?.transportStatus === 'auth-failed') return false;
  // Core BYOK: a server that explicitly reports `keyRequired: false` or
  // `keyConfigured: true` has confirmed credentials even before first update.
  const keyConfirmed =
    vouched ||
    row.stats?.keyRequired === false ||
    row.stats?.keyConfigured === true;
  if (
    !keyConfirmed &&
    (row.id === 'ais-live-vessels' || row.id === 'local-firms') &&
    !row.stats?.lastUpdate
  )
    return false;
  return true;
}

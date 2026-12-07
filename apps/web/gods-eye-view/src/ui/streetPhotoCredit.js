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

import { t, translateKnown } from '../i18n/index.js';

export function streetPhotoAttribution({ creator, via, license } = {}) {
  const attribution = [];
  if (creator) attribution.push(t('Image by {creator}', { creator }));
  else if (via) attribution.push(t('via {source}', { source: via }));
  if (license) attribution.push(license);
  return attribution;
}

/** The credit fields that belong to one saved picture, independent of the layer's photo history. */
export function savedPhotoCredit(module, id, record) {
  if (record === undefined) record = module?.photo?.(id);
  const providerId = record?.providerId || String(id ?? '').split(':', 1)[0];
  const source = providerId && module?.providerCredit?.(providerId);
  if (!source && !record) return null;
  return {
    source,
    provider: record?.provider,
    creator: record?.creator,
    via: record?.via,
    license: record?.license,
  };
}

export function streetPhotoCredit(module, id, saved) {
  const record = saved || savedPhotoCredit(module, id);
  if (!record) return '';
  const provider = record.source || translateKnown(record.provider || '');
  return [provider, ...streetPhotoAttribution(record)]
    .filter(Boolean)
    .join(' · ');
}

/**
 * Whether a saved street still can show without asking its provider again:
 * any still while Street Level is on, only a local copy (data:, blob:) while it is off.
 */
export const savedStillShown = (still, layerOff) =>
  Boolean(still) && (!layerOff || /^(data:image\/|blob:)/i.test(still));

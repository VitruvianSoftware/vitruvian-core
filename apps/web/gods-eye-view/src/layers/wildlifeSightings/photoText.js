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

import { t } from '../../i18n/index.js';

export function reportingProviderCredit(provider) {
  if (!provider?.name) return '';
  const { name, entity } = provider;
  return entity
    ? t('Reported by {name} ({entity})', { name, entity })
    : t('Reported by {name}', { name });
}

/** Use the creator portion of the supplied attribution, never a guessed
 * observer/login. iNaturalist appends rights and licence text after it. */
export function photoCreator(photo) {
  if (typeof photo?.attribution !== 'string') return null;
  const creator = photo.attribution
    .replace(/^\s*(?:\(c\)|©|copyright)\s*/i, '')
    .replace(/,\s*(?:some|no|all)\s+rights\s+reserved\b.*$/i, '')
    .replace(
      /(?:,\s*|\s*\()(?:CC[\s-]+BY(?:[\s-]+(?:NC|SA|ND))*|CC0|public\s+domain)(?:\s+\d(?:\.\d)?)?\)?\s*$/i,
      '',
    )
    .trim();
  if (
    !creator ||
    /^(?:(?:some|no|all)\s+rights\s+reserved\b|CC(?:0|[\s-]+BY)\b)/i.test(
      creator,
    )
  )
    return null;
  return creator;
}

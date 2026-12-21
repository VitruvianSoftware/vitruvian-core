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

// The tracked aircraft card's cues, worded once per count and language: a
// card redrawn every frame reuses the same cue until its count changes.
import { formatNumber, getLocale, t } from '../../i18n/index.js';
import { unitLabel } from '../../ui/unitLabels.js';
import { ageChipText, ageChipWidestText } from '../../ui/dataAge.js';
import { ageCode } from '../../time/ageUnit.js';

const NO_GROUPING = Object.freeze({ useGrouping: false });
const MAX_CUES = 512;
const cues = new Map();
let cuesLocale = '';

/** The cue cached under `key` in the page's language, made by `make`. */
function cached(key, make) {
  const locale = getLocale();
  if (locale !== cuesLocale) {
    cues.clear();
    cuesLocale = locale;
  }
  let cue = cues.get(key);
  if (cue === undefined) {
    if (cues.size >= MAX_CUES) cues.clear();
    cue = Object.freeze(make());
    cues.set(key, cue);
  }
  return cue;
}

/**
 * SIGNAL LOST, with how long there has been no report: seconds under a
 * minute, then minutes.
 * @param {number} sec Whole seconds since the last report.
 */
export function lostSignalCue(sec) {
  const minutes = sec >= 60;
  const count = minutes ? Math.floor(sec / 60) : sec;
  return cached(`lost|${minutes ? 'm' : 's'}|${count}`, () => {
    const time = `${formatNumber(count, NO_GROUPING)} ${unitLabel(minutes ? 'min' : 's')}`;
    return {
      text: t('SIGNAL LOST · {time}', { time }),
      dimmed: true,
      chip: t('SIGNAL LOST'),
      line: t('No report for {time}', { time }),
      widest: '',
    };
  });
}

/**
 * The age of the newest report as the chip says it ("3M AGO"), with the
 * widest chip of its unit to size the card by.
 * @param {number} ageMs
 */
export function reportAgeCue(ageMs) {
  const code = ageCode(ageMs);
  return cached(`age|${code}`, () => {
    const age = ageChipText(ageMs);
    return {
      text: age,
      dimmed: true,
      chip: age,
      line: '',
      widest: ageChipWidestText(ageMs),
    };
  });
}

/** CACHED: no newer position, and no time known for the last one. */
export function cachedCue() {
  return cached('cached', () => {
    const text = t('CACHED');
    return { text, dimmed: true, chip: text, line: '', widest: '' };
  });
}

/** POSITION UNCONFIRMED, on its own line; no chip. */
export function unconfirmedCue() {
  return cached('unconfirmed', () => {
    const text = t('POSITION UNCONFIRMED');
    return { text, dimmed: true, chip: '', line: text, widest: '' };
  });
}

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

import { ref } from 'vue';
import { formatNumber, t } from '../../i18n/index.js';

// Days as pictures or as a list, as a file browser's views; remembered. The
// live readout and a kept run's panel share the choice: one value for the
// page, so the live readout, mounted for the page's whole life, follows a
// choice made in a kept run. Both also word their Days heading here.
const DAY_VIEW_KEY = 'gev.recentImagery.dayView';

/** The stored choice: 'list', or 'pictures' when none or storage is off. */
function storedDayView() {
  try {
    return globalThis.localStorage?.getItem(DAY_VIEW_KEY) === 'list'
      ? 'list'
      : 'pictures';
  } catch {
    return 'pictures';
  }
}

/** The choice both readouts show: 'pictures' or 'list'. */
export const dayView = ref(storedDayView());

/** Choose and remember; with storage off it lasts as long as the page. */
export function setDayView(value) {
  dayView.value = value;
  try {
    globalThis.localStorage?.setItem(DAY_VIEW_KEY, value);
  } catch {
    // Storage off.
  }
}

/** The switch's options, as UiSegmented takes them. */
export function dayViewOptions() {
  return [
    {
      value: 'pictures',
      label: t('Pictures'),
      icon: 'grid_view',
      attrs: { 'data-view': 'pictures' },
    },
    {
      value: 'list',
      label: t('List'),
      icon: 'view_list',
      attrs: { 'data-view': 'list' },
    },
  ];
}

/**
 * The page of days, after the count in the Days heading: '1–6' when every
 * picture is its own day, '1–6 of 15' when two satellites share a day and
 * the totals differ.
 * @param {{ from: number, to: number, total: number }} pager
 * @param {number} days Calendar days listed.
 * @returns {string}
 */
export function pageWords({ from, to, total }, days) {
  const words = { from: formatNumber(from), to: formatNumber(to) };
  return total === days
    ? t('{from}–{to}', words)
    : t('{from}–{to} of {total}', { ...words, total: formatNumber(total) });
}

/**
 * While Max cloud hides whole days, the line under the Days heading: how
 * many of how many, then the limit, each part kept whole. Null otherwise.
 * @param {{ days: number, cloudHiddenDays: number, maxCloud: ?number }} strip
 * @returns {?Array<string>}
 */
export function cloudHiddenWords({ days, cloudHiddenDays, maxCloud }) {
  if (maxCloud == null || !(cloudHiddenDays > 0)) return null;
  return [
    t('{shown} of {total} shown', {
      shown: formatNumber(days),
      total: formatNumber(days + cloudHiddenDays),
    }),
    t('Max cloud {max}%', { max: formatNumber(Number(maxCloud)) }),
  ];
}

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
 * What the Transit and Rail cockpit snapshots share: part reuse, the ground
 * lift, and the feed and motion fields both describe the same way.
 */

import { displayMotion } from './transitMovement.js';

/**
 * `previous` when it holds each of `next`'s values, else a frozen copy of
 * `next`: a part of a snapshot that did not change is the one read before.
 * `next` is a draft, filled again on every read.
 */
export function reuseSnapshot(previous, next) {
  if (!previous) return Object.freeze({ ...next });
  for (const name in next)
    if (!Object.is(previous[name], next[name]))
      return Object.freeze({ ...next });
  return previous;
}

/** `value` when it is a finite number, else null. */
export function finiteOrNull(value) {
  return Number.isFinite(value) ? value : null;
}

/** Fill the draft `next` with a feed's names and licence; returns `next`. */
export function fillFeedView(next, feed) {
  next.id = feed.id;
  next.name = feed.name ?? null;
  next.operator = feed.operator ?? null;
  next.region = feed.region ?? null;
  next.attribution = feed.attribution ?? null;
  next.license = feed.license ?? null;
  next.licenseUrl = feed.licenseUrl ?? null;
  return next;
}

/**
 * Fill the draft `motion` with how fast the vehicle moves and how that is
 * known, what the screen shows it doing, and how old its report is; returns
 * `motion`.
 */
export function fillMotionView(motion, entry, status) {
  const sample = entry.sample ?? null;
  const reported = finiteOrNull(entry.record.speedMps);
  const derived = finiteOrNull(sample?.segmentSpeedMps);
  motion.reportedSpeedMps = reported;
  motion.derivedSpeedMps = derived;
  motion.speedSource =
    reported !== null ? 'reported' : derived !== null ? 'derived' : null;
  motion.courseDeg = finiteOrNull(entry.courseDeg);
  motion.phase = sample?.phase ?? null;
  motion.word = displayMotion(entry, Date.now()).word;
  motion.reportAgeMs = finiteOrNull(sample?.latestReportAgeMs);
  motion.shownBehindMs = finiteOrNull(sample?.actualDelayMs);
  motion.feedStale = status?.stale === true;
  return motion;
}

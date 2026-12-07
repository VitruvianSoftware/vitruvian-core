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

const SCHEDULED = new Set([
  'go',
  'go for launch',
  'hold',
  'launch on hold',
  'tbd',
  'to be determined',
  'tbc',
  'to be confirmed',
  'scrubbed',
  'launch scrubbed',
  'launch was scrubbed',
]);
const COMPLETED = new Set([
  'success',
  'launch successful',
  'failure',
  'launch failure',
  'partial failure',
  'launch partial failure',
  'in flight',
  'launch in flight',
  'payload deployed',
]);

export function missionIsUpcoming(entry, now) {
  if (!Number.isFinite(entry.launchAt)) return false;
  const status = String(entry.status ?? '')
    .trim()
    .toLowerCase();
  return (
    SCHEDULED.has(status) || (entry.launchAt >= now && !COMPLETED.has(status))
  );
}

/**
 * Space Missions roster entries in time order, as Inspect lists them: those
 * still scheduled first, including delayed launches whose advertised time
 * passed. Within that group, precise dates sort first and then coarse ones.
 * Past launches are newest first, followed by any without a time.
 * @param {{launchAt: ?number, status?: string, launchPrecision?: string}[]} entries Roster entries.
 * @param {number} now The time in ms.
 * @param {number} [limit] How many to return; all of them by default.
 * @returns {{entry: object, upcoming: boolean}[]}
 */
export function missionsByTime(entries, now, limit = Infinity) {
  const upcoming = [];
  const past = [];
  const undated = [];
  for (const entry of entries || []) {
    if (!Number.isFinite(entry.launchAt)) undated.push(entry);
    else if (missionIsUpcoming(entry, now)) upcoming.push(entry);
    else past.push(entry);
  }
  upcoming.sort(
    (a, b) =>
      Number(Boolean(a.launchPrecision)) - Number(Boolean(b.launchPrecision)) ||
      a.launchAt - b.launchAt,
  );
  past.sort((a, b) => b.launchAt - a.launchAt);
  return [
    ...upcoming.map((entry) => ({ entry, upcoming: true })),
    ...[...past, ...undated].map((entry) => ({ entry, upcoming: false })),
  ].slice(0, limit);
}

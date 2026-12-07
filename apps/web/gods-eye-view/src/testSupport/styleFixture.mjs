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

import { readFileSync } from 'node:fs';

// Happy DOM needs a single line for selectors and calc() values split across lines.
export function styleFixture(t, sheets, html) {
  const style = document.createElement('style');
  style.textContent = sheets
    .map((name) =>
      readFileSync(
        new URL(`../ui/styles/${name}.css`, import.meta.url),
        'utf8',
      ).replace(/\s*\n\s*/g, ' '),
    )
    .join('\n');
  const host = document.createElement('div');
  host.innerHTML = html;
  document.head.append(style);
  document.body.append(host);
  t.after(() => {
    host.remove();
    style.remove();
  });
  return (selector) => getComputedStyle(host.querySelector(selector));
}

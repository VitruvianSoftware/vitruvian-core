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
 * The reporter predictableV8.mjs runs its child with: one JSON line for each
 * top-level test's result, read from the runner's structured events. A
 * test's own output arrives as events of its own, which are not written, so
 * nothing a test prints or asserts can add a line.
 */
export default async function* predictableV8Reporter(source) {
  for await (const event of source) {
    if (event.type !== 'test:pass' && event.type !== 'test:fail') continue;
    const { name, nesting, skip, todo, file } = event.data;
    if (nesting !== 0) continue;
    const passed =
      event.type === 'test:pass' &&
      skip === undefined &&
      todo === undefined &&
      event.data.expectFailure === undefined;
    const err = event.data.details?.error;
    const error = err ? String(err.cause?.message ?? err.message ?? err) : undefined;
    yield `${JSON.stringify({ name, file, passed, ...(error ? { error } : {}) })}\n`;
  }
}

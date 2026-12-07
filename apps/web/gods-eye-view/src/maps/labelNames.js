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
 * The name fields to read for a language, in order: `name:<locale>`, then
 * its base language (Chinese by script), then `name`, then `name:latin`.
 * @param {string} locale
 * @returns {string[]}
 */
export function nameKeys(locale = 'en') {
  const tag = String(locale || 'en');
  const base = tag.split('-')[0];
  const keys = [`name:${tag}`];
  if (base === 'zh')
    keys.push(/Hant|TW|HK|MO/i.test(tag) ? 'name:zh-Hant' : 'name:zh-Hans');
  keys.push(`name:${base}`, 'name', 'name:latin');
  return [...new Set(keys)];
}

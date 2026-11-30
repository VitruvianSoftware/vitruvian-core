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

// The first-run launcher's owner-chosen copy, shared by the launcher and the
// welcome view that renders it.
import { msg } from './i18n/index.js';

/** The fires/quakes mission's tile title (translate with t()). */
export const ENVIRONMENTAL_TITLE = msg('ENVIRONMENTAL');

/**
 * The outbound links the first-run card offers.
 * @type {Readonly<Record<string, string>>}
 */
export const FIRST_RUN_LINKS = Object.freeze({
  /** The open-source repository. */
  source: 'https://github.com/bilawalsidhu/gods-eye-view',
  youtube: 'https://www.youtube.com/@bilawalsidhu',
  x: 'https://x.com/bilawalsidhu',
  instagram: 'https://www.instagram.com/bilawal.ai',
  linkedin: 'https://www.linkedin.com/in/bilawalsidhu',
  website: 'https://bilawal.ai',
  halfpixel: 'https://halfpixel.ai',
});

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
 * A host that asks before third-party media loads, for
 * `configureExternalMedia`: `allowed` answers from the providers it allows,
 * `allowAlways` remembers one and allows it, and `change(provider, on)`
 * allows or refuses one and calls the listeners, as the host's settings do.
 * @param {{allowed?: string[]}} [options] The providers allowed at first.
 */
export function fakeExternalMediaHost({ allowed = [] } = {}) {
  const granted = new Set(allowed);
  const listeners = new Set();
  const remembered = [];
  return {
    remembered,
    policy: {
      allowed: (provider) => granted.has(provider),
      allowAlways: (provider) => {
        remembered.push(provider);
        granted.add(provider);
      },
      subscribe: (listener) => {
        listeners.add(listener);
        return () => listeners.delete(listener);
      },
    },
    change(provider, on) {
      if (on) granted.add(provider);
      else granted.delete(provider);
      for (const listener of [...listeners]) listener();
    },
    listening: () => listeners.size,
  };
}

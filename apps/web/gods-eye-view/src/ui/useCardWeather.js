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

import { hasInjectionContext, inject, ref, unref, watch } from 'vue';
import { sharedPointWeather, weatherPoint } from './viewWeather.js';

export function useCardWeather(location, store) {
  const weather = ref(null);
  const zone = ref(null);
  const pending = ref(false);
  const shown = hasInjectionContext() ? inject('contextViewShown', true) : true;
  watch(
    [() => weatherPoint(location()), () => unref(shown)],
    ([point, visible], [previousPoint], onCleanup) => {
      if (point !== previousPoint) {
        weather.value = zone.value = null;
        pending.value = Boolean(point);
      }
      if (!point || !visible) return;
      const { lat, lon } = location();
      const controller = new AbortController();
      let reading = false;
      async function read() {
        if (reading || globalThis.document?.visibilityState === 'hidden')
          return;
        reading = true;
        const result = await sharedPointWeather(
          store,
          point,
          (signal) => store.readWeather(lat, lon, { exactPoint: true, signal }),
          controller.signal,
        );
        if (controller.signal.aborted) return;
        reading = false;
        pending.value = false;
        weather.value = result.reading;
        zone.value = result.zone;
      }
      const stop = watch(() => store.tick, read, { immediate: true });
      onCleanup(() => {
        controller.abort();
        stop();
      });
    },
    { immediate: true },
  );
  return { weather, zone, pending };
}

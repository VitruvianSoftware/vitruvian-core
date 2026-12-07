<!--
 Copyright (c) 2026 VitruvianSoftware

 Permission is hereby granted, free of charge, to any person obtaining a copy
 of this software and associated documentation files (the "Software"), to deal
 in the Software without restriction, including without limitation the rights
 to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
 copies of the Software, and to permit persons to whom the Software is
 furnished to do so, subject to the following conditions:

 The above copyright notice and this permission notice shall be included in
 all copies or substantial portions of the Software.

 THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
 IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
 FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
 AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
 LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
 OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
 SOFTWARE.
-->

<script>
import { computed, ref, watch } from 'vue';
import { getLocale } from '../../../i18n/index.js';
import { ownerMark, preloadOwnerFlags, shownOwnerMark } from '../../ownerFlag.js';

export function useShownOwnerMark(owner, subject = () => '') {
  const mark = computed(() => ownerMark(owner(), { locale: getLocale() }));
  const flagsReady = ref(null);
  watch(
    () => mark.value?.kind === 'flag' ? `${mark.value.code}:${subject()}` : null,
    async (key) => {
      if (key && !flagsReady.value) flagsReady.value = await preloadOwnerFlags();
    },
    { immediate: true },
  );
  return computed(() => shownOwnerMark(mark.value, {
    ready: flagsReady.value === true,
    failed: flagsReady.value === false,
  }));
}
</script>

<script setup>
defineProps({
  mark: { type: Object, default: null },
  pictureClass: { type: String, default: '' },
  badgeClass: { type: String, default: '' },
  badgeAsImage: { type: Boolean, default: true },
});
</script>

<template>
  <span v-if="mark" :class="mark.kind === 'flag' ? pictureClass : badgeClass"
    :style="mark.style" :role="mark.kind === 'flag' || badgeAsImage ? 'img' : undefined"
    :aria-label="mark.kind === 'flag' || badgeAsImage ? mark.title || mark.label : undefined"
    :title="mark.title || mark.label">{{ mark.kind === 'badge' ? mark.label : '' }}</span>
</template>

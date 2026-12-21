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

<script setup>
import { storeToRefs } from 'pinia';
import { computed } from 'vue';
import { t, tn } from '../../../i18n/index.js';
import { useGlobeActionsStore } from '../../stores/globeActions.js';
import UiButton from '../../kit/UiButton.vue';
import UiIcon from '../../kit/UiIcon.vue';

// The north-up / north-lock compass button: its needle, lock state and label
// follow the published camera, which changes on every frame a rotating camera
// draws. Before the camera controls first publish, it shows no heading or lock.
defineEmits(['click']);
const { camera } = storeToRefs(useGlobeActionsStore());
const heading = computed(() => camera.value?.heading);
const northLocked = computed(() =>
  typeof camera.value?.northLocked === 'boolean'
    ? camera.value.northLocked
    : undefined,
);
const blockedPulse = computed(() => Boolean(camera.value?.blockedPulse));
const isNorthUp = computed(() => heading.value === 0);
const label = computed(() => {
  if (northLocked.value !== undefined) {
    return heading.value == null || heading.value === 0
      ? t('North lock')
      : tn(heading.value, 'North lock. Current heading {heading} degree', 'North lock. Current heading {heading} degrees', {
          heading: heading.value,
        });
  }
  return heading.value == null
    ? t('Reset map to north up')
    : tn(heading.value, 'Reset map to north up. Current heading {heading} degree', 'Reset map to north up. Current heading {heading} degrees', {
        heading: heading.value,
      });
});
const tooltip = computed(() => {
  if (northLocked.value === true) return t('North locked · click to unlock');
  if (northLocked.value === false) {
    return isNorthUp.value ? t('Lock north-up') : t('Reset to north');
  }
  return t('Reset map bearing to north');
});
</script>

<template>
<UiButton id="north-up-view" :class="{ 'is-blocked-pulse': blockedPulse }" :aria-label="label" :pressed="northLocked" :data-north-locked="northLocked === undefined ? undefined : String(northLocked)" :data-north-up="heading == null ? undefined : String(isNorthUp)" :data-blocked-pulse="blockedPulse ? 'true' : undefined" :style="heading == null ? undefined : { '--camera-heading': `${heading}deg` }" :title="tooltip" @click="$emit('click')">
  <span class="camera-compass-n" aria-hidden="true">N</span>
  <UiIcon class="camera-compass-needle" name="navigation" :size="null" />
  <svg v-if="northLocked !== undefined" class="camera-compass-lock" viewBox="0 0 8 9" aria-hidden="true">
    <path d="M2.5 4V2.75a1.5 1.5 0 0 1 3 0V4" fill="none" stroke="currentColor" stroke-width="1.1" />
    <rect x="1" y="4" width="6" height="4.5" rx="1" fill="currentColor" />
  </svg>
</UiButton>
</template>

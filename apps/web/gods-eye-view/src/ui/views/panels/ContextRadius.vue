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
import { computed } from 'vue';
import { formatNumber, t } from '../../../i18n/index.js';
import { CONTEXT_RADIUS_STEPS, contextRadiusKm, contextRadiusVisible, overheadRangeKm, setContextRadiusKm, setOverheadRangeKm, toggleContextRadiusVisible } from '../../contextRadius.js';
import UiButton from '../../kit/UiButton.vue';
import UiIcon from '../../kit/UiIcon.vue';
import UiSlider from '../../kit/UiSlider.js';

const props = defineProps({
  label: { type: String, required: true },
  overhead: Boolean,
  swathKm: { type: Number, default: null },
});
const distance = computed(() => props.overhead ? overheadRangeKm.value : contextRadiusKm.value);

const radiusText = computed(() => t('{n} km', { n: formatNumber(distance.value) }));
const radiusIndex = computed(() => CONTEXT_RADIUS_STEPS.indexOf(distance.value));
const pickRadius = (index) => (props.overhead ? setOverheadRangeKm : setContextRadiusKm)(CONTEXT_RADIUS_STEPS[index]);
</script>

<template>
  <div class="view-context__radius">
    <div class="view-context__radius-head">
      <span class="view-context__radius-label">{{ swathKm ? t('Inside the swath · {width} wide', { width: t('{n} km', { n: formatNumber(Math.round(swathKm)) }) }) : label }}</span>
      <output v-if="!swathKm" class="view-context__radius-value">{{ radiusText }}</output>
      <UiButton v-if="!overhead" class="view-context__radius-toggle" :label="t('Show range on map')" :title="t('Show range on map')" :pressed="contextRadiusVisible" pressed-class="is-on" @click="toggleContextRadiusVisible"><UiIcon :name="contextRadiusVisible ? 'radio_button_checked' : 'radio_button_unchecked'" :size="null" /></UiButton>
    </div>
    <UiSlider v-if="!swathKm" class="view-context__radius-slider" min="0" :max="CONTEXT_RADIUS_STEPS.length - 1" step="1" :model-value="radiusIndex" :aria-label="label" :aria-valuetext="radiusText" :title="label" @update:model-value="pickRadius" />
    <div v-if="!swathKm" class="view-context__radius-steps" aria-hidden="true">
      <span v-for="step in CONTEXT_RADIUS_STEPS" :key="step" :class="{ 'is-on': step === distance }">{{ formatNumber(step) }}</span>
    </div>
  </div>
</template>

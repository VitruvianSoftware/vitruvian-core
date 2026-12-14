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
// Draw's settings, in Context (Inspect ▸ Drawn shapes) while Draw is on: the
// shape to draw, the colour of the next shape (one circle; its colours pop
// up from it), and the hint for the next
// click. TOOLS ▸ Draw keeps its toggle and the shapes' rows. The draw tool
// publishes what they show and answers them through the display store.
import { storeToRefs } from 'pinia';
import { computed } from 'vue';
import { t } from '../../../i18n/index.js';
import UiSegmented from '../../kit/UiSegmented.vue';
import { useDisplayStore } from '../../stores/display.js';
import ColorBubble from './ColorBubble.vue';

const display = useDisplayStore();
const { draw } = storeToRefs(display);
const act = (name, ...args) => display.act(name, ...args);
const drawShape = computed(() => draw.value?.shape ?? 'area');

// Icons, named for screen readers and tooltips.
const shapeOptions = computed(() => [
  { value: 'area', label: t('Area'), icon: 'pentagon', attrs: { 'data-shape': 'area' } },
  { value: 'rect', label: t('Box'), icon: 'crop_square', attrs: { 'data-shape': 'rect' } },
  { value: 'free', label: t('Freehand'), icon: 'gesture', attrs: { 'data-shape': 'free' } },
  { value: 'line', label: t('Line'), icon: 'timeline', attrs: { 'data-shape': 'line' } },
  { value: 'pin', label: t('Point'), icon: 'location_on', attrs: { 'data-shape': 'pin' } },
]);
</script>

<template>
  <div id="draw-mode-row" class="draw-settings">
    <UiSegmented class="pp-mode-seg draw-shape-seg" item-class="pp-mode-btn" keyboard="none" :label="t('Shape to draw')" :options="shapeOptions" :model-value="drawShape" @update:model-value="act('setDrawShape', $event)" />
    <ColorBubble id="draw-colors" data-control="draw-color" :label="t('Colour of the next shape')" :model-value="draw?.color ?? 'primary'" @update:model-value="act('setDrawColor', $event)" />
    <p id="draw-hint" class="draw-hint" aria-live="polite">{{ draw?.hint ?? '' }}</p>
  </div>
</template>

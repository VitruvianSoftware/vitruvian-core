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
import { t } from '../../../i18n/index.js';
import UiButton from '../../kit/UiButton.vue';
import UiIcon from '../../kit/UiIcon.vue';

// Suggested layers: their names, then one Open that shows
// them in Data Layers picked out. Display only: a name switches nothing on.
defineProps({
  /** `[{id, name, icon}]`, from suggestLayers. */
  layers: { type: Array, required: true },
});
defineEmits(['open']);
</script>

<template>
  <div v-if="layers.length" class="view-context__suggest">
    <h4 class="view-context__label">{{ t('Suggested layers') }}</h4>
    <p class="view-context__suggest-row">
      <span v-for="layer in layers" :key="layer.id" class="view-context__suggest-item" :data-layer="layer.id">
        <UiIcon :name="layer.icon" :size="null" />{{ layer.name }}
      </span>
    </p>
    <UiButton class="view-context__pointer view-context__suggest-open" @click="$emit('open')">
      <UiIcon name="layers" :size="null" />
      <span class="view-context__pointer-text">{{ t('See them in Data Layers') }}</span>
      <span class="view-context__pointer-go">{{ t('Open') }} ›</span>
    </UiButton>
  </div>
</template>

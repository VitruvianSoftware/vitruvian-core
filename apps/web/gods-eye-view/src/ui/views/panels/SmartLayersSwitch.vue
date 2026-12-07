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
import { storeToRefs } from 'pinia';
import { t } from '../../../i18n/index.js';
import UiIcon from '../../kit/UiIcon.vue';
import UiSwitch from '../../kit/UiSwitch.vue';
import { useSmartLayersStore } from '../../stores/smartLayers.js';

const store = useSmartLayersStore();
const { available, enabled } = storeToRefs(store);

const label = computed(() => t('Smart layers'));
const hint = computed(() =>
  t('Turns layers on and off to suit the view. Your own choices always stay.'),
);
</script>

<template>
  <div v-if="available" id="smart-layers-row" :title="hint">
    <UiIcon name="auto_awesome" :size="null" />
    <label for="smart-layers-switch">{{ label }}</label>
    <UiSwitch
      id="smart-layers-switch"
      :checked="enabled"
      :label="label"
      @change="store.setEnabled($event)"
    />
  </div>
</template>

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
import { t } from '../../../i18n/index.js';

// A view's feed state as one dot, the same on the docked view, the radio
// mini player and pinned tiles: green and gently pulsing while live (steady
// with reduced motion), a hollow green ring while it plays the past (replay), an
// amber ring while loading, amber while paused, red with no feed. Its state is also said, not only shown in colour.
const props = defineProps({
  /** 'live', 'replay', 'loading', 'paused' or 'lost'. */
  state: { type: String, default: 'live' },
  /** What it says instead of the state's own word, already translated ("Docked · stalled"). */
  label: { type: String, default: '' },
});
const LABELS = { live: () => t('Live'), replay: () => t('Docked · replay'), loading: () => t('Loading'), paused: () => t('Paused'), lost: () => t('No feed') };
const label = computed(() => props.label || (LABELS[props.state] || LABELS.lost)());
</script>

<template>
  <span class="feed-dot" :data-state="state" role="img" :aria-label="label" :title="label"></span>
</template>

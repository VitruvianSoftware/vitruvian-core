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
import FeedDot from './FeedDot.vue';

// A paused view's chip, one line, top left of its picture: an amber dot and
// "Paused", the reason ("Cameras off · last frame") in its tooltip and label.
// As an image, the chip is read by its label, so the reason is announced.
// The same chip on pinned tiles, the docked view and a card's top image.
defineProps({
  /** Why it is paused. */
  reason: { type: String, default: '' },
});
</script>

<template>
  <span class="paused-chip" role="img" :title="reason || undefined" :aria-label="reason ? t('Paused: {reason}', { reason }) : t('Paused')">
    <FeedDot state="paused" aria-hidden="true" />{{ t('Paused') }}
  </span>
</template>

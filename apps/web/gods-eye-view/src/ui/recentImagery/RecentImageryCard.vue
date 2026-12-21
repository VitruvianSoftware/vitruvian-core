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
import { t } from '../../i18n/index.js';
import UiButton from '../kit/UiButton.vue';

// One imagery day, a row of the readout's list: the day (a click previews
// it) with its cloud figure and bar, then its SHOW or A / B chips. The owner
// computes every value; clicks reach it through the readout's delegated
// listener.
defineProps({
  card: { type: Object, required: true },
  /** Days as a list: a row has room for full names and for '· on the map'. */
  list: Boolean,
  /**
   * Nothing to do on the day (a kept run): a plain element with the same
   * words, so no tab stop leads to a button that does nothing.
   */
  readOnly: Boolean,
});
</script>

<template>
  <div
    :class="[
      'ri-card',
      {
        focused: card.focused,
        pinned: card.pinned,
        preview: card.preview,
      },
    ]"
    :data-key="card.key"
    ><component
      :is="readOnly ? 'div' : UiButton"
      class="ri-card-open"
      :role="readOnly ? 'group' : undefined"
      :data-list-primary="readOnly ? undefined : ''"
      :aria-label="card.ariaLabel"
      ><span class="ri-thumb" :data-status="card.status"
        ><img
          v-if="card.image"
          class="ri-thumb-img"
          alt=""
          decoding="async"
          :src="card.image.src"
          :hidden="card.image.hidden"
        /><span
          class="ri-thumb-text"
          :hidden="Boolean(card.image && !card.image.hidden)"
          >{{ card.placeholder }}</span
        ><span class="ri-card-flag" :hidden="!card.flag">{{ card.flag }}</span
        ><span
          class="ri-card-start"
          :hidden="!card.start"
          :title="card.start || undefined"
          >{{ t('START HERE') }}</span
        ></span
      ><span class="ri-card-date">{{
        list && card.onMap
          ? t('{day} · on the map', { day: card.date })
          : list && card.shownLastVisit
            ? t('{day} · shown last visit', { day: card.date })
            : card.date
      }}</span
      ><span
        class="ri-card-sensor"
        :title="list ? undefined : card.sensorFull"
        >{{ list ? card.sensorFull : card.sensor }}</span
      ><span class="ri-card-cloud">{{ card.cloud }}</span
      ><span
        class="ri-card-cloudpct"
        :hidden="card.cloudFigure === null"
        :title="card.cloud"
        >{{ card.cloudFigure ?? '' }}</span
      ><span
        class="ri-card-cloudbar"
        aria-hidden="true"
        :hidden="card.cloudPct === null"
        ><span
          class="ri-card-cloudbar-fill"
          :style="{ width: `${card.cloudPct ?? 0}%` }"
        ></span></span></component
    ><span class="ri-card-chips"
      ><UiButton
        v-for="chip in card.chips"
        :key="chip.slot"
        :class="['data-toggle-chip ri-chip', { 'is-reserved': chip.reserved }]"
        :data-slot="chip.slot"
        :disabled="Boolean(chip.disabled)"
        :pressed="Boolean(chip.active)"
        pressed-class="active"
        :aria-hidden="String(chip.reserved)"
        :aria-label="chip.ariaLabel"
        >{{ chip.label }}</UiButton
      ></span
    ></div
  >
</template>

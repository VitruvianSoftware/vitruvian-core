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
import { sayWords, useEntityCardStore } from '../../stores/entityCard.js';
import { focusInCard, focusInMission } from '../../cardFocus.js';
import { useSpaceMissionsStore } from '../../stores/spaceMissions.js';
import UiButton from '../../kit/UiButton.vue';
import UiIcon from '../../kit/UiIcon.vue';

// Back on a card opened from another card: it names the card it returns to,
// and focus returns to the control that opened this card there (an airport
// link, a Nearby row), else that card's title.
const props = defineProps({ card: { type: Object, required: true } });
const store = useEntityCardStore();
const missions = useSpaceMissionsStore();

const name = computed(() => {
  const to = store.backTo;
  if (!to || to.key !== props.card.key) return '';
  return sayWords(to.titleWords, to.title) || t('Picked spot');
});

function goBack() {
  const to = store.backTo;
  const leaving = props.card;
  const selectors = [];
  const ident = leaving.place?.airport?.ident || '';
  if (ident) {
    const origin = to?.fromNear ? '.place-line__near' : '.airport-link';
    const row = to?.viaKey ? `[data-via-key="${CSS.escape(to.viaKey)}"]` : '';
    selectors.push(`${origin}[data-airport="${CSS.escape(ident)}"]${row}`);
  } else if (to?.viaKey) selectors.push(`[data-row-key="${CSS.escape(to.viaKey)}"]`);
  selectors.push(`[data-row-key="${CSS.escape(leaving.key)}"]`);
  // Back to a mission leaves no card: focus lands in the mission's panel.
  if (to?.mission) {
    const id = String(to.identity.id);
    if (store.back()) void focusInMission(selectors, id, missions);
    return;
  }
  if (store.back()) void focusInCard(selectors, store);
}
</script>

<template>
  <UiButton v-if="name" class="entity-card__back" :label="t('Back to {name}', { name })" :title="t('Back to {name}', { name })" @click="goBack">
    <UiIcon name="chevron_left" :size="null" /><span class="entity-card__back-name">{{ name }}</span>
  </UiButton>
</template>

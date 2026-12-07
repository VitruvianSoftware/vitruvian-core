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
import { computed, ref, watch } from 'vue';
import { t } from '../../../i18n/index.js';
import OwnerFlag, { useShownOwnerMark } from './OwnerFlag.vue';
import { airportCode, findAirportByCode } from '../../../data/airports.js';
import { useEntityCardStore } from '../../stores/entityCard.js';
import UiButton from '../../kit/UiButton.vue';
import { focusInCard } from '../../cardFocus.js';

// An airport named by its code ("SDF", "KSDF") wherever Context shows one: a
// button that opens the airport's card (as a search for the code does) once
// the bundled airports pack knows the code; plain text while it is looked up
// and when the pack does not know it. The slot is what shows; the code by
// default.
const props = defineProps({
  code: { type: String, required: true },
  /** Lead with the airport country's flag (route ends). */
  flag: Boolean,
});

const store = useEntityCardStore();

const airport = ref(null);
watch(
  () => props.code,
  async (code) => {
    airport.value = null;
    const found = await findAirportByCode(String(code || '').trim()).catch(() => null);
    if (code === props.code) airport.value = found;
  },
  { immediate: true },
);

// The name says the code as shown: an ICAO alias ("KSDF") stays itself rather
// than the pack's preferred code ("SDF").
const label = computed(() => {
  const found = airport.value;
  if (!found) return '';
  const code = String(props.code || '').trim() || airportCode(found);
  return found.city ? t('Open {city} airport ({code})', { city: found.city, code }) : t('Open {name} ({code})', { name: found.name, code });
});

const shownFlag = useShownOwnerMark(() => props.flag ? { countryCode: airport.value?.country } : null);

// The link goes with the card it was on: focus moves to the airport card's
// Back, else its title.
function open(event) {
  if (store.openAirport(airport.value, { viaKey: event.currentTarget?.dataset.viaKey })) void focusInCard(['.entity-card__back'], store);
}
</script>

<template>
  <UiButton v-if="airport" class="airport-link" :data-airport="airport.ident" :label="label" @click="open">
    <OwnerFlag :mark="shownFlag" class="entity-card__flag airport-link__flag" picture-class="entity-card__flag--picture" /><slot>{{ code }}</slot>
  </UiButton>
  <span v-else class="airport-link airport-link--plain">
    <slot>{{ code }}</slot>
  </span>
</template>

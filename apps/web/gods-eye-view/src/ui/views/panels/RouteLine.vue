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
import AirportLink from './AirportLink.vue';
import UiIcon from '../../kit/UiIcon.vue';

// A route as one line: where it starts, where it ends, and the craft on the
// line at the share of the way it has gone. The craft shows only when that
// share is known, so it never stands somewhere it may not be. Drawn left to
// right in every language, as the route chart (RouteProfile.vue) is.
const props = defineProps({
  from: { type: String, required: true },
  to: { type: String, required: true },
  /** Each end's city, when known. */
  fromPlace: { type: String, default: '' },
  toPlace: { type: String, default: '' },
  /** Share of the route covered, 0 to 1; null when not known. */
  share: { type: Number, default: null },
  /** What the share says in words; without it the line is decoration. */
  label: { type: String, default: '' },
  /** The craft's glyph. */
  icon: { type: String, default: 'flight' },
});

const at = computed(() =>
  Number.isFinite(props.share) ? Math.max(0, Math.min(1, props.share)) : null,
);
</script>

<template>
  <div class="entity-card__route">
    <AirportLink :code="from" flag class="entity-card__route-end"><strong>{{ from }}</strong><small v-if="fromPlace">{{ fromPlace }}</small></AirportLink>
    <span v-if="at === null" class="entity-card__route-line" aria-hidden="true"></span>
    <span v-else class="entity-card__route-line" :role="label ? 'img' : undefined" :aria-label="label || undefined" :aria-hidden="label ? undefined : 'true'" :style="{ '--route-share': at }">
      <i class="entity-card__route-done"></i>
      <!-- The aircraft glyph points up: turned to fly along the line. -->
      <UiIcon class="entity-card__route-craft" :class="{ 'entity-card__route-craft--turned': icon === 'flight' }" :name="icon" :size="null" />
    </span>
    <AirportLink :code="to" flag class="entity-card__route-end"><strong>{{ to }}</strong><small v-if="toPlace">{{ toPlace }}</small></AirportLink>
  </div>
</template>

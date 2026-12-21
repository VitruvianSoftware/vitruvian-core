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
// A Directions run in Context ▸ Runs: its numbered turns (a turn shows its
// dot on the route) and FLY, presented from the Directions layer
// (directionsRunView) while the run holds the map. The run's head line says
// the distance, time and travel mode; Setup holds From, To and Travel.
import { storeToRefs } from 'pinia';
import { computed, onMounted, onUpdated, ref } from 'vue';
import { t } from '../../../i18n/index.js';
import { directionsStepList } from '../../../layers/directions/index.js';
import UiButton from '../../kit/UiButton.vue';
import { useDisplayStore } from '../../stores/display.js';

const props = defineProps({
  run: { type: Object, required: true },
  place: { type: Object, default: null },
});

const display = useDisplayStore();
const { directions: view } = storeToRefs(display);
const set = (params) => display.act('setDirectionsParams', params);
// The layer's route is this run's only while the run holds the map.
const holds = computed(() => props.run.liveOn && Boolean(view.value?.summary));

// A kept run (restored after a reload, or one that has let go of the map) lists the turns
// it kept, read-only: no FLY, and nothing asks the router or the layer.
const kept = computed(() =>
  !props.run.liveOn && props.run.kept && props.run.keptView?.turns
    ? props.run.keptView
    : null,
);
const keptSteps = computed(() =>
  kept.value
    ? directionsStepList({
        route: {
          steps: kept.value.turns,
          stepsTruncated: kept.value.stepsTruncated === true,
        },
      })
    : null,
);

// The turns scroll in their own box and follow the flight, but only when
// the current turn changes, so a scroll the reader makes stays.
const steps = ref(null);
function followCurrent() {
  const list = steps.value;
  const index = view.value?.steps?.items.findIndex((step) => step.current) ?? -1;
  if (!list || index < 0) {
    if (list) delete list.dataset.currentStep;
    return;
  }
  if (list.dataset.currentStep === String(index)) return;
  list.dataset.currentStep = String(index);
  list.children[index]?.firstElementChild?.scrollIntoView?.({ block: 'nearest' });
}
onMounted(followCurrent);
onUpdated(followCurrent);
</script>

<template>
  <section v-if="holds" class="directions-card directions-run" data-directions-run data-context-section="directions" tabindex="-1" :aria-label="t('Directions')">
    <ol v-if="view.steps" ref="steps" class="directions-card__steps ui-scroll" :aria-label="view.steps.ariaLabel">
      <li v-for="step in view.steps.items" :key="step.id" :class="{ 'is-active': step.active, 'is-current': step.current }">
        <UiButton v-if="!step.disabled" class="directions-card__step" :pressed="step.active" :aria-current="step.current ? 'step' : undefined" @click="set(step.params)">{{ step.text }}</UiButton>
        <span v-else class="directions-card__step is-note">{{ step.text }}</span>
      </li>
    </ol>
    <div class="directions-card__actions">
      <UiButton variant="action" size="compact" data-directions-fly :title="view.fly.title" :disabled="view.fly.disabled" :pressed="view.fly.busy" pressed-class="active" @click="set(view.fly.params)">{{ view.fly.label }}</UiButton>
    </div>
  </section>
  <section v-else-if="keptSteps" class="directions-card directions-run directions-run--kept" data-directions-run data-context-section="directions" tabindex="-1" :aria-label="t('Directions')">
    <ol class="directions-card__steps ui-scroll" :aria-label="keptSteps.ariaLabel">
      <li v-for="step in keptSteps.items" :key="step.id">
        <span class="directions-card__step is-note">{{ step.text }}</span>
      </li>
    </ol>
  </section>
</template>

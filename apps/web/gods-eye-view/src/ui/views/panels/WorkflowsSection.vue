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
// TOOLS ▸ workflows: the registered analysis workflows, one row each. A
// press shows the workflow's Setup in Context ▸ Runs (where it runs, its
// options and Run) and keeps the row pressed while it shows, as Draw's row
// stays pressed while drawing; its › says it opens something. A host without
// workflows shows nothing here.
// With `section` (a TOOLS section such as Imagery) it lists only the
// workflows that name that section: under `heading` when it is given, else
// under the heading the section already has. A workflow that nothing here can
// start (`inTools: false`) has no row.
import { computed } from 'vue';
import { storeToRefs } from 'pinia';
import { t, translateKnown } from '../../../i18n/index.js';
import { useRunsStore } from '../../stores/runs.js';
import UiButton from '../../kit/UiButton.vue';
import UiIcon from '../../kit/UiIcon.vue';

const props = defineProps({
  section: { type: String, default: '' },
  heading: { type: String, default: '' },
});
const store = useRunsStore();
const { workflows, runs, setupWorkflowId } = storeToRefs(store);
const listed = computed(() => workflows.value.filter((def) => def.inTools !== false && (def.section ?? '') === props.section));
const title = computed(() => props.heading || (props.section ? '' : t('Workflows')));
const running = (def) => runs.value.some((run) => run.workflowId === def.workflowId && (run.status === 'queued' || run.status === 'running'));
</script>

<template>
  <!-- A section with its heading; in a TOOLS section that has one, its rows only. -->
  <component
    :is="title ? 'section' : 'div'"
    v-if="listed.length"
    class="workflow-section"
    :id="section ? undefined : 'workflow-group'"
    :data-section="section || undefined"
    :aria-label="title || undefined"
  >
    <h3 v-if="title" class="data-layer-group-heading tools-heading" :data-group="section || 'workflows'">{{ title }}</h3>
    <div class="utilities-tools workflow-list">
      <UiButton
        v-for="def in listed"
        :key="def.workflowId"
        class="pp-toggle-btn workflow-row"
        :data-workflow="def.workflowId"
        :pressed="setupWorkflowId === def.workflowId"
        pressed-class="active"
        :title="def.summary ? translateKnown(def.summary) : translateKnown(def.title)"
        @click="store.toggleSetup(def.workflowId)"
      >
        <UiIcon class="pp-icon" :name="def.icon ?? 'play_circle'" :size="null" />
        <span class="pp-label">{{ translateKnown(def.title) }}</span>
        <span v-if="running(def)" class="workflow-row__state">{{ t('Running') }}</span>
        <UiIcon class="workflow-row__open" name="chevron_right" :size="null" />
      </UiButton>
    </div>
  </component>
</template>

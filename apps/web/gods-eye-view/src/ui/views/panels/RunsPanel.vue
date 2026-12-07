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
// Context ▸ Runs: the session's analysis runs, newest first, and one run's
// detail (src/workflows/runs.js).
import { computed } from 'vue';
import { storeToRefs } from 'pinia';
import { t, translateKnown } from '../../../i18n/index.js';
import { formatRunTime, runStatusText, runText, scopeLabel } from '../../../workflows/runText.js';
import { useRunsStore } from '../../stores/runs.js';
import ContextListCard from '../../kit/ContextListCard.vue';
import UiIcon from '../../kit/UiIcon.vue';
import RunDetail from './RunDetail.vue';

const store = useRunsStore();
const { runs, selectedRunId } = storeToRefs(store);

const STATUS_ICONS = {
  queued: 'hourglass_empty',
  running: 'progress_activity',
  succeeded: 'check_circle',
  failed: 'error',
  cancelled: 'cancel',
};
const statusIcon = (status) => STATUS_ICONS[status];
const active = computed(() => runs.value.some((run) => run.status === 'queued' || run.status === 'running'));
const failedCount = computed(() => runs.value.filter((run) => run.status === 'failed').length);
const tone = computed(() => (active.value ? 'loading' : failedCount.value ? 'stale' : 'nominal'));
const toneText = computed(() => (active.value ? t('Running') : failedCount.value ? t('Some runs failed') : t('Done')));
</script>

<template>
  <ContextListCard
    id="workflow-runs"
    class="workflow-runs"
    :title="t('Runs')"
    icon="play_circle"
    header-close
    :tone="tone"
    :tone-text="toneText"
    :items="runs"
    :item-key="(run) => run.runId"
    :selected="selectedRunId"
    :back-title="t('Show all runs')"
    @select="(run) => store.select(run.runId)"
    @back="store.select(null)"
  >
    <template #row="{ item }">
      <UiIcon class="workflow-runs__status" :name="statusIcon(item.status)" :size="16" />
      <span class="nearby-lists__name" :title="runText(runStatusText(item))">{{ translateKnown(item.title) }}</span>
      <span class="nearby-lists__meta">{{ scopeLabel(item.resolvedInput.scope) }}</span>
      <span class="nearby-lists__meta" dir="ltr">{{ formatRunTime(new Date(item.createdAt).toISOString()) }}</span>
    </template>
    <template #detail="{ item, close }"><RunDetail v-if="item" :run="item" @close="close" /></template>
    <template #empty>{{ t('No runs yet.') }}</template>
  </ContextListCard>
</template>

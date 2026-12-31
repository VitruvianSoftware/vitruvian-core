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
import { answerSlots } from '../../answerSlots.js';
import UiChip from '../../kit/UiChip.vue';
import VoiceResultRows from './VoiceResultRows.vue';

// One tool result under the chat reply it belongs to, as the turn's tool
// gave it (formatResultCardView in src/voice/voiceCardPresentation.js): the
// counted title, its chips, lines and ranked rows. Kept with the message, so
// an older reply's rows still open the items they listed.
// An application's body for the result's `kind` (answerSlots) replaces the
// title, chips, lines and notes; the numbered rows stay.
const props = defineProps({ result: { type: Object, required: true } });
const Body = computed(() => answerSlots.cardBodies[props.result.kind] ?? null);
</script>

<template>
  <section class="gev-chat-result" :data-coverage="result.coverageStatus || undefined" :data-tool="result.tool || undefined">
    <component :is="Body" v-if="Body" :card="result" surface="chat" />
    <template v-else>
    <div class="gev-chat-result-title">{{ result.title }}</div>
    <div class="gev-chat-result-chips" :hidden="!result.chips?.length"><UiChip v-for="(chip, index) in result.chips" :key="index" class="gev-voice-card-chip" :data-tone="chip">{{ chip }}</UiChip></div>
    <ul class="gev-chat-result-lines" :hidden="!result.lines?.length"><li v-for="(line, index) in result.lines" :key="index">{{ line }}</li></ul>
    </template>
    <VoiceResultRows :result="result" />
    <details v-if="!Body" class="gev-chat-result-notes" :hidden="!result.notes?.length">
      <summary>{{ t('NOTES & SOURCES') }}</summary>
      <ul class="gev-chat-result-lines"><li v-for="(note, index) in result.notes" :key="index">{{ note }}</li></ul>
    </details>
  </section>
</template>

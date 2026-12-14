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
import { t } from '../../i18n/index.js';
import {
  allowExternalMedia,
  externalMediaProviderName,
  externalMediaRemembers,
} from '../../privacy/externalMedia.js';
import UiButton from '../kit/UiButton.vue';

// Shown in an embed's place while its provider waits
// (src/privacy/externalMedia.js). Load allows the provider on this page;
// Always allow, offered when the host can remember it, asks the host to
// remember it.
const props = defineProps({
  /** `youtube`, `facebook`, `x` or `google` (Street View). */
  provider: { type: String, required: true },
  /** Prefix for the buttons' ids, unique on the page; none gives no ids. */
  idPrefix: { type: String, default: '' },
});

const text = computed(() => {
  const provider = externalMediaProviderName(props.provider);
  if (props.provider === 'google')
    return t(
      'Street View is from {provider}. Loading it lets {provider} set cookies.',
      { provider },
    );
  if (props.provider === 'x')
    return t(
      'This post is from {provider}. Loading it lets {provider} set cookies.',
      { provider },
    );
  return t(
    'This video is from {provider}. Loading it lets {provider} set cookies.',
    { provider },
  );
});
const remembers = externalMediaRemembers();
const allow = (always) => void allowExternalMedia(props.provider, { always });
</script>

<template>
  <div class="external-media-notice" :data-provider="provider">
    <p class="external-media-notice__text">{{ text }}</p>
    <div class="external-media-notice__actions">
      <UiButton
        :id="idPrefix ? `${idPrefix}-load` : undefined"
        variant="primary"
        class="external-media-notice__load"
        @click="allow(false)"
        >{{ t('Load') }}</UiButton
      >
      <UiButton
        v-if="remembers"
        :id="idPrefix ? `${idPrefix}-always` : undefined"
        variant="action"
        class="external-media-notice__always"
        @click="allow(true)"
        >{{ t('Always allow') }}</UiButton
      >
    </div>
  </div>
</template>

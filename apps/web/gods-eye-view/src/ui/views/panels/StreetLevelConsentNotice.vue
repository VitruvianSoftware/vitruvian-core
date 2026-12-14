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
import { storeToRefs } from 'pinia';
import ExternalMediaNotice from '../../privacy/ExternalMediaNotice.vue';
import { useStreetLevelStore } from '../../stores/streetLevel.js';

// A Street Level source waiting for the viewer's permission, as the Data
// Layers row presents it (`consent`). An embedded page hides that row, so
// embed.css shows this notice over the globe there, and only there.
const { view } = storeToRefs(useStreetLevelStore());
const consent = computed(() => view.value?.consent ?? null);
</script>

<template>
  <div v-if="consent" class="sl-embed-consent">
    <ExternalMediaNotice :provider="consent.provider" id-prefix="sl-embed-consent" />
  </div>
</template>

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
import { t } from '../../../i18n/index.js';

// The credit for Open-Meteo's CAMS air-quality model: its source link, then
// its licence link. `separator` goes between them where no gap does.
defineProps({
  linkClass: { type: String, default: '' },
  separator: { type: String, default: '' },
});
</script>

<template>
  <a :class="linkClass" href="https://open-meteo.com/" target="_blank" rel="noopener" title="CC BY 4.0" :aria-label="t('Air quality data by Open-Meteo.com')" translate="no">Open-Meteo (CAMS)</a>{{ separator }}<a :class="linkClass" href="https://open-meteo.com/en/licence" target="_blank" rel="noopener" translate="no">CC BY 4.0</a>
</template>

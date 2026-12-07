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
import { LEGEND_COLOR } from '../../fieldReading.js';
// A reading in its legend band: the band's colour as a dot beside its words,
// as Conditions here shows it. Without a band, the words alone.
defineProps({
  text: { type: String, default: '' },
  level: { type: String, default: '' },
  color: { type: String, default: '' },
  tag: { type: String, default: 'strong' },
});
</script>

<template>
  <!-- Whitespace is preserved in templates: the pill's children touch so no
       space renders before the swatch or the words. -->
  <component :is="tag" class="field-pill" :data-level="(level && LEGEND_COLOR.test(color) && level) || undefined" :style="LEGEND_COLOR.test(color) ? { '--field-band': color } : undefined"><i v-if="LEGEND_COLOR.test(color)" class="spot-conditions__field-swatch" aria-hidden="true"></i><span class="field-pill__text">{{ text }}</span></component>
</template>

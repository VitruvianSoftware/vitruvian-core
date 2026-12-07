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
import { onBeforeUnmount, onMounted, ref } from 'vue';
import { lendRowPanel, returnRowPanel } from './rowPanelPlacement.js';

// A part of the page lent to a layer's row while the row shows it: Radio's
// local receiver card (its RTL-SDR controls, read once at start-up by id) is
// one element that lives in Radio's fold and moves here, the same element,
// so its controls keep working. It goes back before this slot leaves.
const props = defineProps({
  /** The id of the element the row borrows. */
  elementId: { type: String, required: true },
});
const slot = ref(null);
onMounted(() => lendRowPanel(props.elementId, slot.value));
onBeforeUnmount(() => returnRowPanel(props.elementId, slot.value));
</script>

<template>
  <div ref="slot" class="data-toggle-panel" :data-row-panel="elementId"></div>
</template>

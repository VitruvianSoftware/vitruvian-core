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
defineProps({
  /** The model or cockpit preview. */
  variant: { type: String, default: 'model' },
  running: { type: Boolean, default: true },
});
</script>

<template>
  <div class="preview-hud" :class="[`preview-hud--${variant}`, { 'is-paused': !running }]" aria-hidden="true">
    <i class="preview-hud__corner preview-hud__corner--tl"></i>
    <i class="preview-hud__corner preview-hud__corner--tr"></i>
    <i class="preview-hud__corner preview-hud__corner--bl"></i>
    <i class="preview-hud__corner preview-hud__corner--br"></i>
    <span class="preview-hud__ruler"><i></i></span>
    <span class="preview-hud__scale"></span>
    <span class="preview-hud__meter"><i></i><i></i><i></i><i></i><b></b></span>
    <svg class="preview-hud__ring" viewBox="-100 -100 200 200">
      <circle r="92" class="preview-hud__dash" />
      <path d="M0 -100 V-90 M0 90 V100 M-100 0 H-90 M90 0 H100" class="preview-hud__ticks" />
    </svg>
  </div>
</template>

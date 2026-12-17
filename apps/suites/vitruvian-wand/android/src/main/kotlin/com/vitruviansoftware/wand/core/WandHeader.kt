// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

package com.vitruviansoftware.wand.core

/**
 * The window width, dp, below which the top bar uses its short form.
 *
 * 600 dp is Android's line between a phone-sized ("compact") window and a wider one. A folded Pixel
 * Fold is about 443 dp and a Pixel 7 about 411 dp, so both get the short form; the unfolded inner
 * screen and every TV get the full one.
 */
const val WAND_COMPACT_WIDTH_DP: Int = 600

/** What the top bar shows: its [title], and whether the PHONE MODE / TV MODE tag fits beside it. */
data class WandHeader(val title: String, val showModeTag: Boolean)

/**
 * The top bar for a window [windowWidthDp] wide.
 *
 * The design-system top bar gives the title its width first and squeezes whatever sits on its
 * right, so on a phone the full title ("VITRUVIAN WAND // AIR MOUSE") left the connection chip
 * reading "DISCONNE…" and pushed the mode tag off the screen. A narrow window gets the short title
 * and no mode tag, which leaves the chip room for its longest word, "disconnected", down to a 360
 * dp phone. Nothing is lost: on a phone the mode is the one you are holding.
 */
fun wandHeader(isTv: Boolean, windowWidthDp: Int): WandHeader {
  if (windowWidthDp < WAND_COMPACT_WIDTH_DP) {
    return WandHeader(title = "VITRUVIAN WAND", showModeTag = false)
  }
  return WandHeader(
      title = if (isTv) "VITRUVIAN WAND // ANDROID TV" else "VITRUVIAN WAND // AIR MOUSE",
      showModeTag = true,
  )
}

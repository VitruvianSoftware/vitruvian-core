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

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class WandHeaderTest {

  @Test
  fun aFoldedFoldGetsTheShortTitleAndNoModeTag() {
    // vitruvian_fold folded: 1080 px at 390 dpi is 443 dp. The long title cut the chip to
    // "DISCONNE…" here and pushed PHONE MODE off the screen.
    val header = wandHeader(isTv = false, windowWidthDp = 443)
    assertEquals("VITRUVIAN WAND", header.title)
    assertFalse(header.showModeTag)
  }

  @Test
  fun commonPhoneWidthsGetTheShortForm() {
    for (width in listOf(320, 360, 393, 411, 430)) {
      val header = wandHeader(isTv = false, windowWidthDp = width)
      assertEquals("width $width", "VITRUVIAN WAND", header.title)
      assertFalse("width $width", header.showModeTag)
    }
  }

  @Test
  fun anUnfoldedFoldKeepsTheFullTitleAndTag() {
    // vitruvian_fold unfolded: 2076 px at 390 dpi is 851 dp.
    val header = wandHeader(isTv = false, windowWidthDp = 851)
    assertEquals("VITRUVIAN WAND // AIR MOUSE", header.title)
    assertTrue(header.showModeTag)
  }

  @Test
  fun aTvKeepsTheFullTitleAndTag() {
    val header = wandHeader(isTv = true, windowWidthDp = 960)
    assertEquals("VITRUVIAN WAND // ANDROID TV", header.title)
    assertTrue(header.showModeTag)
  }

  @Test
  fun theBreakpointItselfIsWide() {
    assertTrue(wandHeader(isTv = false, windowWidthDp = WAND_COMPACT_WIDTH_DP).showModeTag)
    assertFalse(wandHeader(isTv = false, windowWidthDp = WAND_COMPACT_WIDTH_DP - 1).showModeTag)
  }
}

// Copyright (c) 2026 VitruvianSoftware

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

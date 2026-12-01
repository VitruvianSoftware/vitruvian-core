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

package dev.vitruvian.design

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class BannerLayoutTest {
  // A Pixel 7 is 411 dp wide at 2.625 px/dp. The screen pads 13 dp a side and the banner pads 13 dp
  // again, so the content is 359 dp = 942 px, and the gap is 8 dp = 21 px.
  private val pixel7Content = 942
  private val gap = 21

  @Test
  fun twoButtonsOnAPixel7StackUnderTheText() {
    // Wand's "Enable Accessibility" + "ADB Permission Setup": about 300 dp = 788 px of buttons,
    // which left the text 133 px (14%) and one letter a line.
    assertTrue(bannerStacksActions(pixel7Content, actionsWidth = 788, gap = gap))
  }

  @Test
  fun remotesWakeOnLanAndRetryStackOnAPixel7() {
    // Two buttons of about 140 dp and 90 dp plus the 8 dp between them: 238 dp = 625 px.
    assertTrue(bannerStacksActions(pixel7Content, actionsWidth = 625, gap = gap))
  }

  @Test
  fun oneSmallButtonStaysBesideTheText() {
    // "Retry" alone: about 90 dp = 236 px, leaving the text 685 px (73%).
    assertFalse(bannerStacksActions(pixel7Content, actionsWidth = 236, gap = gap))
  }

  @Test
  fun aBannerWithNoActionsNeverStacks() {
    assertFalse(bannerStacksActions(pixel7Content, actionsWidth = 0, gap = gap))
  }

  @Test
  fun exactlySixtyPercentForTheTextStillFitsBeside() {
    // 1000 px of content, 20 px gap, 380 px of actions: the text keeps exactly 600 px.
    assertFalse(bannerStacksActions(contentWidth = 1000, actionsWidth = 380, gap = 20))
  }

  @Test
  fun onePixelUnderSixtyPercentStacks() {
    assertTrue(bannerStacksActions(contentWidth = 1000, actionsWidth = 381, gap = 20))
  }

  @Test
  fun actionsWiderThanTheBannerStack() {
    assertTrue(bannerStacksActions(contentWidth = 500, actionsWidth = 800, gap = 20))
  }
}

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

/**
 * The share of a banner's content width its text must keep to stay beside the actions, percent.
 *
 * Below this the text is a narrow sliver, a few letters a line, so the actions drop under it.
 */
public const val BANNER_MIN_TEXT_PERCENT: Int = 60

/**
 * Whether a banner puts its actions under the text rather than beside it.
 *
 * Beside is the default: the text keeps what is left of [contentWidth] after the actions and the
 * [gap] between them. The actions go underneath only when that leaves the text less than
 * [BANNER_MIN_TEXT_PERCENT] percent of [contentWidth]. Exactly that share still fits beside. With
 * no actions ([actionsWidth] of zero or less) there is nothing to move.
 *
 * Plain Kotlin on whole px so a JVM test can pin it; `Banner` in States.kt measures and calls it.
 *
 * @param contentWidth the banner's width inside its padding, px
 * @param actionsWidth the actions' natural (max intrinsic) width, px
 * @param gap the space between the text and the actions when beside, px
 */
public fun bannerStacksActions(contentWidth: Int, actionsWidth: Int, gap: Int): Boolean {
  if (actionsWidth <= 0) return false
  val textWidth = contentWidth - actionsWidth - gap
  // Cross-multiplied so the boundary is exact: no rounding on a share of a pixel count.
  return textWidth.toLong() * 100 < contentWidth.toLong() * BANNER_MIN_TEXT_PERCENT
}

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

package dev.vitruvian.remote.mirror

/**
 * One launchable app on the phone, as the mirror's app grid lists it.
 *
 * Plain data with no Android types, so the ordering and search below run in a JVM test.
 */
public data class MirrorApp(
    val label: String,
    val packageName: String,
    val activityName: String,
)

/**
 * What the app grid shows, and in what order.
 *
 * The grid runs on the hidden second screen a Mac opens for phone mirroring (see
 * docs/phone-mirror.md); the Pixel launcher shows no apps there, so this is the phone's home screen
 * for the session.
 */
public object MirrorApps {
  /**
   * The apps to show for [query]: alphabetical by label (case-insensitive, then by package so the
   * order is stable), one entry per activity, without the grid itself.
   *
   * A blank query shows everything; otherwise an app matches when its label or package contains the
   * query, ignoring case, so "maps" finds Google Maps and "com.spotify" finds Spotify.
   */
  public fun visible(apps: List<MirrorApp>, query: String, gridActivity: String): List<MirrorApp> {
    val q = query.trim()
    return apps
        .asSequence()
        .filter { it.activityName != gridActivity }
        .distinctBy { it.packageName to it.activityName }
        .filter {
          q.isEmpty() ||
              it.label.contains(q, ignoreCase = true) ||
              it.packageName.contains(q, ignoreCase = true)
        }
        .sortedWith(compareBy<MirrorApp>({ it.label.lowercase() }, { it.packageName }))
        .toList()
  }

  /** The phone's own screen. The grid never belongs there: it is the mirror's home. */
  public const val PHONE_DISPLAY: Int = 0

  /**
   * Whether the grid should close itself because it is on the phone's own screen: when a mirror
   * session ends, Android hands the hidden screen's apps to the phone's screen, the grid included,
   * and a later session's grid could then open there instead of on its hidden screen.
   */
  public fun leavesScreen(displayId: Int?): Boolean = displayId == PHONE_DISPLAY

  /** What a tile that failed to open shows, instead of nothing. */
  public fun launchFailure(label: String, error: Throwable): String {
    val why =
        if (error is SecurityException) "Android didn't allow it on the mirror screen"
        else error.message?.takeIf { it.isNotBlank() } ?: error.javaClass.simpleName
    return "Couldn't open $label: $why."
  }
}

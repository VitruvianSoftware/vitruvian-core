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

import org.junit.Assert.assertEquals
import org.junit.Test

/** Pins what the mirror's app grid shows and in what order. */
public class MirrorAppsTest {
  private val grid = "dev.vitruvian.remote.mirror.MirrorHomeActivity"
  private val maps = MirrorApp("Maps", "com.google.android.apps.maps", "com.google.MapsActivity")
  private val spotify = MirrorApp("Spotify", "com.spotify.music", "com.spotify.Main")
  private val camera = MirrorApp("camera", "com.android.camera", "com.android.Camera")
  private val gridEntry = MirrorApp("Phone apps", "dev.vitruvian.remote", grid)

  @Test
  public fun sortsByLabelIgnoringCase() {
    val shown = MirrorApps.visible(listOf(spotify, maps, camera), "", grid)
    assertEquals(listOf(camera, maps, spotify), shown)
  }

  @Test
  public fun leavesOutTheGridItself() {
    assertEquals(listOf(maps), MirrorApps.visible(listOf(gridEntry, maps), "", grid))
  }

  @Test
  public fun dropsDuplicateActivities() {
    assertEquals(listOf(maps), MirrorApps.visible(listOf(maps, maps.copy()), "", grid))
  }

  @Test
  public fun matchesLabelOrPackageIgnoringCase() {
    val all = listOf(maps, spotify, camera)
    assertEquals(listOf(maps), MirrorApps.visible(all, "MAP", grid))
    assertEquals(listOf(spotify), MirrorApps.visible(all, "com.spotify", grid))
    assertEquals(listOf(camera, maps, spotify), MirrorApps.visible(all, "  ", grid))
    assertEquals(emptyList<MirrorApp>(), MirrorApps.visible(all, "nothing", grid))
  }

  @Test
  public fun sameLabelOrdersByPackage() {
    val a = MirrorApp("Mail", "com.a.mail", "A")
    val b = MirrorApp("Mail", "com.b.mail", "B")
    assertEquals(listOf(a, b), MirrorApps.visible(listOf(b, a), "", grid))
  }

  @Test
  public fun theGridLeavesOnlyThePhonesOwnScreen() {
    assertEquals(true, MirrorApps.leavesScreen(0))
    assertEquals(false, MirrorApps.leavesScreen(36))
    assertEquals(false, MirrorApps.leavesScreen(null))
  }

  @Test
  public fun aRefusedTileSaysSo() {
    assertEquals(
        "Couldn't open Calculator: Android didn't allow it on the mirror screen.",
        MirrorApps.launchFailure("Calculator", SecurityException("Permission Denial")))
    assertEquals(
        "Couldn't open Maps: gone.",
        MirrorApps.launchFailure("Maps", IllegalStateException("gone")))
  }
}

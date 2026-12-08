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

package dev.vitruvian.remote

import android.app.Activity
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.ui.platform.LocalView
import androidx.core.view.WindowCompat
import dev.vitruvian.design.VitruvianTheme
import dev.vitruvian.remote.bridge.BridgeHub
import dev.vitruvian.remote.overlays.BridgeBanner
import dev.vitruvian.remote.overlays.ConfirmDialog
import dev.vitruvian.remote.overlays.MacroEditor
import dev.vitruvian.remote.overlays.OfflineBanner
import dev.vitruvian.remote.overlays.PairingBanner
import dev.vitruvian.remote.overlays.UnpairedState
import dev.vitruvian.remote.screens.AboutScreen
import dev.vitruvian.remote.screens.AppsScreen
import dev.vitruvian.remote.screens.ConsoleScreen
import dev.vitruvian.remote.screens.FallbackUrlDialog
import dev.vitruvian.remote.screens.HomeScreen
import dev.vitruvian.remote.screens.HostsScreen
import dev.vitruvian.remote.screens.HubScreen
import dev.vitruvian.remote.screens.MacScreen
import dev.vitruvian.remote.screens.PhoneBridgeScreen
import dev.vitruvian.remote.screens.RemoteScreen
import dev.vitruvian.remote.shell.RemoteShell
import dev.vitruvian.remote.shell.rememberDeviceLayout
import dev.vitruvian.remote.state.Derive
import dev.vitruvian.remote.state.RemoteState
import dev.vitruvian.remote.state.Screen

/**
 * The whole app.
 *
 * One theme, one shell, one state holder, and the screens as content inside it - the shell decides
 * posture and the screens do not know about it.
 */
@Composable
public fun RemoteApp(state: RemoteState) {
  BackHandler(enabled = state.canGoBack) { state.navigateBack() }
  LaunchedEffect(state) { state.runMetrics() }
  // Its own loop: Claude prompts need a two-second cadence whatever the
  // Hosts screen's refresh setting says.
  LaunchedEffect(state) { state.runClaudePermissions() }
  val dark = Derive.isDarkTheme(state.themeMode, isSystemInDarkTheme())
  val hubActive = state.effectiveScreen == Screen.Hub
  SideEffect { BridgeHub.isHubForeground = state.foreground && hubActive }
  VitruvianTheme(dark = dark) {
    SystemBarsFollowTheme(dark = dark)
    val layout = rememberDeviceLayout()
    if (hubActive) {
      HubScreen(state = state, layout = layout)
    } else {
      RemoteShell(state = state, layout = layout) { screen ->
        OfflineBanner(state)
        PairingBanner(state)
        BridgeBanner(state)
        if (Derive.showsUnpairedEmptyState(screen, state.isUnpaired)) {
          UnpairedState(state)
        } else {
          ScreenContent(state = state, screen = screen)
        }
      }
    }
    ConfirmDialog(state)
    MacroEditor(state)
    FallbackUrlDialog(state)
  }
}

/**
 * The screen switch.
 *
 * Mac-backed tabs (`Home`, `Mac`, `Modules`, `Console`) show [UnpairedState] in-page while
 * unpaired; `Remote` remains live over Bluetooth HID, and `Settings`, `Phone Bridge`, and `About`
 * render directly.
 */
@Composable
private fun ColumnScope.ScreenContent(state: RemoteState, screen: Screen) {
  when (screen) {
    Screen.Home -> HomeScreen(state)
    Screen.Remote -> RemoteScreen(state)
    Screen.Mac -> MacScreen(state)
    Screen.Apps -> AppsScreen(state)
    Screen.Console -> ConsoleScreen(state)
    Screen.Hosts -> HostsScreen(state)
    Screen.PhoneBridge -> PhoneBridgeScreen(state)
    Screen.About -> AboutScreen(state)
    Screen.Hub -> Unit
  }
}

/**
 * Keeps the status and navigation bar icons legible in both themes.
 *
 * Edge-to-edge means the app paints under the system bars, and Android decides the icon colour --
 * not from what is painted, but from a flag the app must set. Left alone it stays "light content",
 * which is right on the dark theme and invisible on parchment: white clock, white battery, white
 * signal bars on a cream background. The flag is set in a SideEffect so it follows every theme
 * change, not just the first composition.
 */
@Composable
private fun SystemBarsFollowTheme(dark: Boolean) {
  val view = LocalView.current
  if (view.isInEditMode) return
  SideEffect {
    val window = (view.context as? Activity)?.window ?: return@SideEffect
    val controller = WindowCompat.getInsetsController(window, view)
    controller.isAppearanceLightStatusBars = !dark
    controller.isAppearanceLightNavigationBars = !dark
  }
}

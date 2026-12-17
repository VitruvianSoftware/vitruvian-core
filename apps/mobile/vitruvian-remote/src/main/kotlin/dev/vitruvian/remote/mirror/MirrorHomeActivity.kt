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

import android.app.ActivityOptions
import android.content.ComponentName
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.drawable.Drawable
import android.hardware.display.DisplayManager
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import dev.vitruvian.design.Hit
import dev.vitruvian.design.Space
import dev.vitruvian.design.VInput
import dev.vitruvian.design.VText
import dev.vitruvian.design.Vitruvian
import dev.vitruvian.design.VitruvianTheme
import dev.vitruvian.design.VitruvianType
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * The home screen for phone mirroring: a grid of the phone's apps, shown on the hidden second
 * screen a Mac opens with scrcpy (docs/phone-mirror.md).
 *
 * The Mac starts it there with `am start --display <id>`, which is why it is exported: ADB's shell
 * user can only start exported activities. It lists and opens launchable apps and nothing else, so
 * another app starting it gains nothing. It has no LAUNCHER entry of its own.
 *
 * An app tapped here opens on the display this activity is on, so it stays on the hidden screen
 * instead of appearing on the locked phone.
 */
public class MirrorHomeActivity : ComponentActivity() {
  private var displayListener: DisplayManager.DisplayListener? = null

  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
    if (leaveThePhonesScreen()) return
    watchHiddenScreen()
    setContent {
      VitruvianTheme(dark = isSystemInDarkTheme()) {
        MirrorHome(load = ::loadApps, icon = ::iconFor, open = ::open)
      }
    }
  }

  private fun loadApps(): List<MirrorApp> {
    val main = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER)
    val found =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
          packageManager.queryIntentActivities(main, PackageManager.ResolveInfoFlags.of(0L))
        } else {
          @Suppress("DEPRECATION") packageManager.queryIntentActivities(main, 0)
        }
    return found.map {
      MirrorApp(
          label = it.loadLabel(packageManager).toString(),
          packageName = it.activityInfo.packageName,
          activityName = it.activityInfo.name,
      )
    }
  }

  private fun iconFor(app: MirrorApp, sizePx: Int): ImageBitmap? =
      runCatching {
            packageManager
                .getActivityIcon(ComponentName(app.packageName, app.activityName))
                .toBitmap(sizePx)
                .asImageBitmap()
          }
          .getOrNull()

  private fun open(app: MirrorApp) {
    val intent =
        Intent(Intent.ACTION_MAIN)
            .addCategory(Intent.CATEGORY_LAUNCHER)
            .setComponent(ComponentName(app.packageName, app.activityName))
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_RESET_TASK_IF_NEEDED)
    val options = ActivityOptions.makeBasic()
    // Activity.getDisplay is API 30; before that a phone has no hidden screen to keep it on.
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
      display?.let { options.setLaunchDisplayId(it.displayId) }
    }
    runCatching { startActivity(intent, options.toBundle()) }
        .onFailure {
          Toast.makeText(this, MirrorApps.launchFailure(app.label, it), Toast.LENGTH_LONG).show()
        }
  }

  override fun onResume() {
    super.onResume()
    leaveThePhonesScreen()
  }

  override fun onDestroy() {
    displayListener?.let {
      getSystemService(DisplayManager::class.java)?.unregisterDisplayListener(it)
    }
    super.onDestroy()
  }

  private fun currentDisplayId(): Int? =
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) display?.displayId
      else @Suppress("DEPRECATION") windowManager.defaultDisplay.displayId

  /** Closes the grid when it is on the phone's own screen. True when it did. */
  private fun leaveThePhonesScreen(): Boolean {
    if (!MirrorApps.leavesScreen(currentDisplayId())) return false
    finishAndRemoveTask()
    return true
  }

  /**
   * When a session ends Android moves the hidden screen's apps to the phone's own screen. The grid
   * is stopped there (behind the lock, same size, so no resume or configuration change), so it
   * watches for its screen going away and closes then.
   */
  private fun watchHiddenScreen() {
    val dm = getSystemService(DisplayManager::class.java) ?: return
    val home = currentDisplayId() ?: return
    val listener =
        object : DisplayManager.DisplayListener {
          override fun onDisplayAdded(displayId: Int) {}

          override fun onDisplayChanged(displayId: Int) {}

          override fun onDisplayRemoved(displayId: Int) {
            if (displayId == home) finishAndRemoveTask()
          }
        }
    dm.registerDisplayListener(listener, Handler(Looper.getMainLooper()))
    displayListener = listener
  }

  public companion object {
    /** The name the Mac passes to `am start -n`; pinned by the Mac side's tests. */
    public const val COMPONENT: String = "dev.vitruvian.remote/.mirror.MirrorHomeActivity"
  }
}

private fun Drawable.toBitmap(sizePx: Int): Bitmap {
  val bitmap = Bitmap.createBitmap(sizePx, sizePx, Bitmap.Config.ARGB_8888)
  val canvas = Canvas(bitmap)
  setBounds(0, 0, sizePx, sizePx)
  draw(canvas)
  return bitmap
}

@Composable
private fun MirrorHome(
    load: () -> List<MirrorApp>,
    icon: (MirrorApp, Int) -> ImageBitmap?,
    open: (MirrorApp) -> Unit,
) {
  val colors = Vitruvian
  var apps by remember { mutableStateOf<List<MirrorApp>?>(null) }
  var query by remember { mutableStateOf("") }
  LaunchedEffect(Unit) { apps = withContext(Dispatchers.IO) { load() } }

  Column(
      modifier =
          Modifier.fillMaxSize().background(colors.bg).safeDrawingPadding().padding(Space.s4),
      verticalArrangement = Arrangement.spacedBy(Space.s4),
  ) {
    VInput(
        value = query,
        onValueChange = { query = it },
        modifier = Modifier.fillMaxWidth(),
        placeholder = "Search apps",
    )
    val loaded = apps
    if (loaded == null) {
      VText(text = "Loading apps…", style = VitruvianType.body, color = colors.textDim)
    } else {
      val shown = MirrorApps.visible(loaded, query, MirrorHomeActivity::class.java.name)
      if (shown.isEmpty()) {
        VText(
            text = "No apps match \"$query\".", style = VitruvianType.body, color = colors.textDim)
      }
      LazyVerticalGrid(
          columns = GridCells.Adaptive(Space.s8),
          verticalArrangement = Arrangement.spacedBy(Space.s4),
          horizontalArrangement = Arrangement.spacedBy(Space.s3),
      ) {
        items(shown, key = { it.packageName + "/" + it.activityName }) { app ->
          AppTile(app = app, icon = icon, onClick = { open(app) })
        }
      }
    }
  }
}

@Composable
private fun AppTile(app: MirrorApp, icon: (MirrorApp, Int) -> ImageBitmap?, onClick: () -> Unit) {
  val colors = Vitruvian
  val sizePx = with(LocalDensity.current) { Hit.h2.roundToPx() }
  var bitmap by remember(app) { mutableStateOf<ImageBitmap?>(null) }
  LaunchedEffect(app) { bitmap = withContext(Dispatchers.IO) { icon(app, sizePx) } }

  Column(
      modifier = Modifier.clickable(onClick = onClick).padding(Space.s2),
      horizontalAlignment = Alignment.CenterHorizontally,
      verticalArrangement = Arrangement.spacedBy(Space.s2),
  ) {
    val image = bitmap
    if (image != null) {
      Image(bitmap = image, contentDescription = null, modifier = Modifier.size(Hit.h2))
    } else {
      Column(modifier = Modifier.size(Hit.h2).background(colors.surface)) {}
    }
    VText(
        text = app.label,
        style = VitruvianType.listSub.copy(textAlign = TextAlign.Center),
        color = colors.text,
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
        modifier = Modifier.fillMaxWidth(),
    )
  }
}

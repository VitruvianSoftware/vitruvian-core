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

package dev.vitruvian.remote.continuity

import android.app.KeyguardManager
import android.content.Context
import android.os.Build
import android.os.Bundle
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.background
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import dev.vitruvian.design.ButtonVariant
import dev.vitruvian.design.Plate
import dev.vitruvian.design.Space
import dev.vitruvian.design.Tag
import dev.vitruvian.design.TagTone
import dev.vitruvian.design.VButton
import dev.vitruvian.design.VText
import dev.vitruvian.design.Vitruvian
import dev.vitruvian.design.VitruvianTheme
import dev.vitruvian.design.VitruvianType
import dev.vitruvian.remote.shell.Posture
import dev.vitruvian.remote.shell.rememberDeviceLayout

/**
 * Full-screen alarm UI shown when the paired Mac triggers Find My Phone (`phone.ring`). Displays
 * over the lock screen across folded, unfolded, tabletop, and book postures with a prominent Stop
 * button.
 */
public class RingActivity : ComponentActivity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    configureLockscreenVisibility()
    super.onCreate(savedInstanceState)

    val reason =
        intent?.getStringExtra(EXTRA_REASON)?.ifBlank { null }
            ?: "Your paired Mac triggered Find My Phone."

    setContent {
      val ringing by RingManager.isRinging.collectAsState()
      LaunchedEffect(ringing) { if (!ringing) finish() }
      VitruvianTheme(dark = isSystemInDarkTheme()) {
        RingScreen(
            reason = reason,
            onStop = {
              RingManager.stop(this)
              finish()
            },
        )
      }
    }
  }

  @Suppress("DEPRECATION")
  private fun configureLockscreenVisibility() {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O_MR1) {
      setShowWhenLocked(true)
      setTurnScreenOn(true)
      val keyguard = getSystemService(Context.KEYGUARD_SERVICE) as? KeyguardManager
      keyguard?.requestDismissKeyguard(this, null)
    } else {
      window.addFlags(
          WindowManager.LayoutParams.FLAG_SHOW_WHEN_LOCKED or
              WindowManager.LayoutParams.FLAG_TURN_SCREEN_ON or
              WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
    }
  }

  public companion object {
    internal const val EXTRA_REASON = "reason"
  }
}

@Composable
private fun RingScreen(reason: String, onStop: () -> Unit) {
  val colors = Vitruvian
  val layout = rememberDeviceLayout()
  val isSplit = layout.posture == Posture.Book || layout.posture == Posture.Tabletop

  Box(
      modifier =
          Modifier.fillMaxSize().background(colors.bg).safeDrawingPadding().padding(Space.s4),
      contentAlignment = Alignment.Center,
  ) {
    Plate(modifier = Modifier.fillMaxWidth()) {
      if (isSplit) {
        Row(
            modifier = Modifier.fillMaxWidth().padding(Space.s4),
            horizontalArrangement = Arrangement.spacedBy(Space.s4),
            verticalAlignment = Alignment.CenterVertically,
        ) {
          Column(
              modifier = Modifier.weight(1f),
              verticalArrangement = Arrangement.spacedBy(Space.s2),
          ) {
            Tag(text = "Finding this phone", tone = TagTone.Warn)
            VText(text = "Alarm active", style = VitruvianType.h2, color = colors.text)
            VText(text = reason, style = VitruvianType.body, color = colors.textDim)
          }
          VButton(
              "Stop ringing",
              onStop,
              variant = ButtonVariant.Danger,
          )
        }
      } else {
        Column(
            modifier = Modifier.fillMaxWidth().padding(Space.s4),
            verticalArrangement = Arrangement.spacedBy(Space.s3),
        ) {
          Tag(text = "Finding this phone", tone = TagTone.Warn)
          VText(text = "Alarm active", style = VitruvianType.h2, color = colors.text)
          VText(text = reason, style = VitruvianType.body, color = colors.textDim)
          VButton(
              "Stop ringing",
              onStop,
              modifier = Modifier.fillMaxWidth(),
              variant = ButtonVariant.Danger,
          )
        }
      }
    }
  }
}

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

package com.vitruviansoftware.watch.code

import android.app.Activity
import android.content.Intent
import android.os.Bundle
import android.speech.RecognizerIntent
import android.view.HapticFeedbackConstants
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.focusable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.rotary.onRotaryScrollEvent
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.vitruviansoftware.watch.common.ApprovalDecision
import com.vitruviansoftware.watch.common.PendingApprovalItem
import com.vitruviansoftware.watch.common.SpecialistAgent
import com.vitruviansoftware.watch.common.VoiceAgentRouter
import com.vitruviansoftware.watch.common.VoiceDispatchRequest
import com.vitruviansoftware.watch.common.WatchA2uiApprovalCards
import com.vitruviansoftware.watch.common.WatchSentry
import dev.vitruvian.design.Tag
import dev.vitruvian.design.TagTone
import dev.vitruvian.design.VText
import dev.vitruvian.design.Vitruvian
import dev.vitruvian.design.VitruvianTheme
import dev.vitruvian.design.VitruvianType

public class MainActivity : ComponentActivity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    WatchSentry.init(this, "vitruvian-watch-code")
    super.onCreate(savedInstanceState)
    setContent { VitruvianTheme { CodeWristScreen() } }
  }
}

@Composable
private fun CodeWristScreen() {
  val view = LocalView.current
  val focusRequester = remember { FocusRequester() }
  val scrollState = rememberScrollState()

  val approvalQueue = remember {
    listOf(
        PendingApprovalItem(
            id = "pr-3839",
            title = "PR #3839",
            subtitle = "Daytona Platinum 126506",
            agent = SpecialistAgent.SCOUT,
            prNumber = 3839,
        ),
        PendingApprovalItem(
            id = "k3s-audit",
            title = "Homelab Audit",
            subtitle = "3/3 nodes · 0 alerts",
            agent = SpecialistAgent.RIDGE,
            prNumber = null,
        ),
    )
  }

  var itemIndex by remember { mutableIntStateOf(0) }
  var pendingVoiceRequest by remember { mutableStateOf<VoiceDispatchRequest?>(null) }
  var dispatchStatus by remember { mutableStateOf("Crown scrolls cards · Tap Speak") }

  val currentItem = approvalQueue[itemIndex % approvalQueue.size]
  val activeSurface =
      remember(currentItem, pendingVoiceRequest) {
        val voiceReq = pendingVoiceRequest
        if (voiceReq != null) {
          WatchA2uiApprovalCards.forVoiceDispatch(voiceReq)
        } else {
          WatchA2uiApprovalCards.forPendingApproval(currentItem)
        }
      }

  val speechLauncher =
      rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) { result
        ->
        if (result.resultCode == Activity.RESULT_OK) {
          val matches = result.data?.getStringArrayListExtra(RecognizerIntent.EXTRA_RESULTS)
          val spoken = matches?.firstOrNull().orEmpty()
          if (spoken.isNotBlank()) {
            val req = VoiceAgentRouter.route(spoken)
            pendingVoiceRequest = req
            dispatchStatus = "Tap Dispatch twice to send to @${req.routedAgent.id}"
            view.performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK)
          }
        }
      }

  LaunchedEffect(Unit) { focusRequester.requestFocus() }

  Box(
      modifier =
          Modifier.fillMaxSize()
              .background(Vitruvian.bg)
              .onRotaryScrollEvent { event ->
                if (kotlin.math.abs(event.verticalScrollPixels) > 12f) {
                  val step = if (event.verticalScrollPixels > 0f) 1 else -1
                  pendingVoiceRequest = null
                  itemIndex = (itemIndex + step + approvalQueue.size) % approvalQueue.size
                  view.performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK)
                }
                true
              }
              .focusRequester(focusRequester)
              .focusable()
              .verticalScroll(scrollState)
              .padding(horizontal = 14.dp, vertical = 18.dp),
      contentAlignment = Alignment.TopCenter,
  ) {
    Column(
        modifier = Modifier.fillMaxWidth(),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
      Tag(
          text =
              if (pendingVoiceRequest != null) {
                "A2UI · VOICE"
              } else {
                "A2UI · ${itemIndex + 1}/${approvalQueue.size}"
              },
          tone = TagTone.Accent,
      )

      Box(
          modifier =
              Modifier.clip(CircleShape)
                  .background(Color(0xFF2B4C62))
                  .clickable {
                    val intent =
                        Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH).apply {
                          putExtra(
                              RecognizerIntent.EXTRA_LANGUAGE_MODEL,
                              RecognizerIntent.LANGUAGE_MODEL_FREE_FORM,
                          )
                          putExtra(RecognizerIntent.EXTRA_PROMPT, "Speak to Vitruvian Agent")
                        }
                    runCatching { speechLauncher.launch(intent) }
                        .onFailure {
                          val fallback = VoiceAgentRouter.route("Check homelab k3s cluster health")
                          pendingVoiceRequest = fallback
                          dispatchStatus = "Arm Dispatch for @${fallback.routedAgent.id}"
                        }
                    view.performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK)
                  }
                  .padding(horizontal = 14.dp, vertical = 6.dp),
      ) {
        VText(
            text = "Speak to Agent",
            style = VitruvianType.listSub,
            color = Vitruvian.text,
        )
      }

      WearVitruvianA2uiSurface(
          surface = activeSurface,
          modifier = Modifier.fillMaxWidth(),
          onActionArmed = { _, label -> dispatchStatus = "Tap again within 4s: $label" },
          onAction = { event ->
            when (event.action) {
              "dispatch_agent" -> {
                pendingVoiceRequest?.let { req ->
                  req.toJsonPayload()
                  dispatchStatus = "Dispatched @${req.routedAgent.id}"
                }
                pendingVoiceRequest = null
              }
              "cancel_dispatch" -> {
                pendingVoiceRequest = null
                dispatchStatus = "Cancelled voice dispatch"
              }
              else -> {
                val decision =
                    ApprovalDecision.entries.firstOrNull { it.wireValue == event.action }
                        ?: ApprovalDecision.ACK_ALERT
                VoiceAgentRouter.encodeApproval(currentItem, decision)
                dispatchStatus = "${decision.label}: ${currentItem.title}"
              }
            }
          },
      )

      Spacer(modifier = Modifier.height(2.dp))
      VText(
          text = dispatchStatus,
          style = VitruvianType.listSub.copy(fontSize = 10.sp),
          color = Vitruvian.textDim,
      )
    }
  }
}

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
package dev.vitruvian.remote.a2ui

import android.content.Context
import androidx.a2ui.compose.runtime.A2uiComponentState
import androidx.a2ui.compose.runtime.A2uiMessageParser
import androidx.a2ui.compose.runtime.A2uiMessageProcessor
import androidx.a2ui.compose.runtime.observeA2uiComponentState
import androidx.a2ui.compose.ui.A2uiComponent
import androidx.a2ui.model.processor.A2uiMessageProcessor as Processor
import androidx.a2ui.model.processor.processInput
import androidx.a2ui.model.protocol.A2uiClientErrorMessage
import androidx.a2ui.model.protocol.A2uiClientEventMessage
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextOverflow
import dev.vitruvian.design.Space
import dev.vitruvian.design.Spinner
import dev.vitruvian.design.Status
import dev.vitruvian.design.StatusTone
import dev.vitruvian.design.Tag
import dev.vitruvian.design.TagTone
import dev.vitruvian.design.VText
import dev.vitruvian.design.Vitruvian
import dev.vitruvian.design.VitruvianType
import dev.vitruvian.design.a2ui.VitruvianA2uiCatalog
import dev.vitruvian.design.bottomHairline
import dev.vitruvian.remote.state.ClaudeQuestion
import dev.vitruvian.remote.state.ClaudeQuestionsWire
import dev.vitruvian.remote.state.Derive
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch

/**
 * One Claude question, drawn from the screen the Mac sent: what kind it is, where, how long is
 * left, then the screen itself. The only composable that touches androidx.a2ui, so swapping the
 * library for a hand-written renderer is contained here and in [VitruvianA2ui].
 *
 * [onAnswer] gets the tapped button's action name and its context, resolved from what was filled
 * in; the Mac checks it. [error] is the Mac's reason for refusing the last answer.
 */
@Composable
internal fun ClaudeQuestionCard(
    question: ClaudeQuestion,
    now: Long,
    error: String?,
    sending: Boolean,
    onAnswer: (action: String, context: Map<String, Any?>) -> Unit,
    onProblem: (String) -> Unit,
) {
  val context = LocalContext.current
  val entry = ClaudeSurfaces.get(context, question)
  val processor = entry.processor
  val answer by rememberUpdatedState(onAnswer)
  val problem by rememberUpdatedState(onProblem)
  val busy by rememberUpdatedState(sending)
  // A screen the library could not read: logged once, and the card shows the summary.
  LaunchedEffect(entry) { entry.loadProblem?.let { problem(it) } }
  // Taps are only possible while the card is on screen, so this is where they are collected.
  LaunchedEffect(processor) {
    processor.outboundEvents.collect { message ->
      when (message) {
        is A2uiClientEventMessage -> if (!busy) answer(message.type, message.context)
        is A2uiClientErrorMessage -> problem("${message.code}: ${message.message}")
      }
    }
  }

  val left = if (question.expiresAtMs > 0) Derive.timeLeft(question.expiresAtMs, now) else null
  val expired = left == "expired"
  Column(
      modifier = Modifier.fillMaxWidth().bottomHairline(Vitruvian.line).padding(bottom = Space.s3),
      verticalArrangement = Arrangement.spacedBy(Space.s2),
  ) {
    // The screen's own title says what kind of question it is and where it is from; this row
    // only adds what the screen cannot know: how long is left, and that an answer is on its way.
    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Space.s3),
    ) {
      Status(tone = if (expired) StatusTone.Neutral else StatusTone.Warn)
      VText(
          text = ClaudeQuestionsWire.kindLabel(question.kind),
          style = VitruvianType.listSub,
          color = Vitruvian.textDim,
          modifier = Modifier.weight(1f),
          maxLines = 1,
          overflow = TextOverflow.Ellipsis,
      )
      if (sending) Spinner()
      if (left != null) Tag(text = left, tone = if (expired) TagTone.Neutral else TagTone.Warn)
    }
    val surfaces by processor.activeSurfaces.collectAsState()
    val surface = surfaces.firstOrNull { it.id == question.id } ?: surfaces.firstOrNull()
    if (surface == null) {
      VText(
          text = question.summary.ifBlank { "Loading the question…" },
          style = VitruvianType.listSub,
          color = Vitruvian.textDim,
      )
    } else {
      when (val state = observeA2uiComponentState(surface)) {
        is A2uiComponentState.Success -> A2uiComponent(state.component, Modifier.fillMaxWidth())
        is A2uiComponentState.Error ->
            VText(
                text = "This question could not be drawn here; answer it on the Mac.",
                style = VitruvianType.listSub,
                color = Vitruvian.sanguineText,
            )
        A2uiComponentState.Loading ->
            VText(
                text = question.summary.ifBlank { "Loading the question…" },
                style = VitruvianType.listSub,
                color = Vitruvian.textDim,
            )
      }
    }
    if (!error.isNullOrBlank()) {
      VText(text = error, style = VitruvianType.listSub, color = Vitruvian.sanguineText)
    }
  }
}

/**
 * One processor per question, kept for as long as the Mac holds it. [retain] drops the rest.
 *
 * Each processor's message loop runs here, not in the card: androidx.a2ui disposes of every screen
 * a processor holds when its loop stops, so a loop tied to the card lost the screen whenever the
 * card left the composition -- leaving the Claude section, or a fold or tabletop change rebuilding
 * the activity -- and the card fell back to its one-line summary. Kept here, the screen and what
 * was typed into it survive both.
 */
internal object ClaudeSurfaces {
  /**
   * One question's processor. [screen] is the messages it was built from: a question with the same
   * id but a different screen gets a new processor, never the old one (the Mac issues ids that are
   * unique across restarts; this does not rely on it). [loadProblem] is why a message could not be
   * read, if one could not.
   */
  internal class Entry(
      val processor: Processor,
      val screen: List<String>,
      val loop: Job,
      val loadProblem: String?,
  )

  private val byId = mutableMapOf<String, Entry>()
  private val parser = A2uiMessageParser()
  private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

  fun get(context: Context, question: ClaudeQuestion): Entry =
      synchronized(byId) {
        val cached = byId[question.id]
        if (cached != null && cached.screen == question.a2ui) return cached
        cached?.loop?.cancel()
        val p =
            A2uiMessageProcessor(
                catalogs =
                    listOf(
                        VitruvianA2ui.catalog(context.applicationContext),
                        VitruvianA2uiCatalog.catalog(),
                    ))
        // processInput turns what the library rejects into an error event; anything else it
        // threw would crash the composition that asked for the card.
        val problem =
            runCatching { question.a2ui.forEach { p.processInput(parser, it) } }
                .exceptionOrNull()
                ?.let { "could not read the screen: ${it.message ?: it::class.java.simpleName}" }
        Entry(p, question.a2ui, scope.launch { p.collectMessages() }, problem).also {
          byId[question.id] = it
        }
      }

  fun retain(ids: Set<String>) {
    synchronized(byId) {
      val gone = byId.keys - ids
      gone.forEach { byId.remove(it)?.loop?.cancel() }
    }
  }
}

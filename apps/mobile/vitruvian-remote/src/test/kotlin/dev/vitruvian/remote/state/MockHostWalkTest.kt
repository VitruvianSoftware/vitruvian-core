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

package dev.vitruvian.remote.state

import com.sun.net.httpserver.HttpServer
import dev.vitruvian.design.TerminalLine
import java.io.ByteArrayOutputStream
import java.net.InetSocketAddress
import java.net.ServerSocket
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test

/**
 * Walks derived Home, Mac, Remote, and Modules state for offline saved Macs against the actual
 * runtime fields on [MockHost], ensuring demo values never leak when a real Mac cannot answer.
 */
public class MockHostWalkTest {

  private class InMemoryKeyValueStore : PrefsStore {
    private val data = linkedMapOf<String, Any?>()

    override fun contains(key: String): Boolean = data.containsKey(key)

    override fun getString(key: String, defValue: String?): String? =
        (data[key] as? String) ?: defValue

    @Suppress("UNCHECKED_CAST")
    override fun getStringSet(key: String, defValues: Set<String>?): Set<String>? =
        (data[key] as? Set<String>)?.toSet() ?: defValues

    override fun getInt(key: String, defValue: Int): Int = (data[key] as? Int) ?: defValue

    override fun getLong(key: String, defValue: Long): Long = (data[key] as? Long) ?: defValue

    override fun getBoolean(key: String, defValue: Boolean): Boolean =
        (data[key] as? Boolean) ?: defValue

    override fun edit(): PrefsStore.Editor = InMemoryEditor()

    private inner class InMemoryEditor : PrefsStore.Editor {
      private val pending = linkedMapOf<String, Any?>()
      private val removals = linkedSetOf<String>()

      override fun putString(key: String, value: String?): PrefsStore.Editor = apply {
        if (value == null) removals.add(key) else pending[key] = value
      }

      override fun putStringSet(key: String, values: Set<String>?): PrefsStore.Editor = apply {
        if (values == null) removals.add(key) else pending[key] = values.toSet()
      }

      override fun putInt(key: String, value: Int): PrefsStore.Editor = apply {
        pending[key] = value
      }

      override fun putLong(key: String, value: Long): PrefsStore.Editor = apply {
        pending[key] = value
      }

      override fun putBoolean(key: String, value: Boolean): PrefsStore.Editor = apply {
        pending[key] = value
      }

      override fun remove(key: String): PrefsStore.Editor = apply { removals.add(key) }

      override fun apply() {
        removals.forEach { data.remove(it) }
        pending.forEach { (k, v) -> data[k] = v }
      }
    }
  }

  private fun newSavedMacState(): RemoteState {
    val prefs = InMemoryKeyValueStore()
    val savedHost =
        AgentHostEntry(
            id = "host-studio-1",
            alias = "studio-mbp",
            url = "http://100.64.9.50:7411",
            token = "tok-real-1",
            mac = "10:20:30:40:50:60",
        )
    prefs
        .edit()
        .putString("hosts", HostCodec.encode(listOf(savedHost)))
        .putString("selectedHostId", savedHost.id)
        .apply()
    val persistence = Persistence(prefs)
    return RemoteState(
        persistence = persistence,
        scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined),
    )
  }

  private data class DerivedScreenWalk(
      val screen: String,
      val values: Map<String, Any?>,
  )

  private fun deriveAllScreens(state: RemoteState): List<DerivedScreenWalk> {
    val home =
        DerivedScreenWalk(
            screen = "Home",
            values =
                linkedMapOf(
                    "hostShortName" to state.hostShortName,
                    "hostSubline" to state.hostSubline,
                    "hostChipText" to state.hostChipText,
                    "connectionWord" to state.connectionWord,
                    "metricsTagLabel" to state.metricsTagLabel,
                    "hostRows" to state.hostRows,
                    "widgets" to state.widgets,
                    "runningNow" to state.runningNow,
                    "runningNowEmpty" to state.runningNowEmpty,
                    "macros" to state.macros,
                    "logs" to state.logs.toList(),
                ),
        )
    val mac =
        DerivedScreenWalk(
            screen = "Mac",
            values =
                linkedMapOf(
                    "computeSubline" to state.computeSubline,
                    "cpuBreakdown" to state.cpuBreakdown,
                    "gpuPlate" to state.gpuPlate,
                    "anePlate" to state.anePlate,
                    "memoryPlate" to state.memoryPlate,
                    "memoryBreakdown" to state.memoryBreakdown,
                    "thermalPlate" to state.thermalPlate,
                    "batteryPlate" to state.batteryPlate,
                    "diskPlate" to state.diskPlate,
                    "networkSubline" to state.networkSubline,
                    "processes" to state.processes,
                    "processesNotice" to state.processesNotice,
                    "vms" to state.vms,
                    "vmsNotice" to state.vmsNotice,
                    "containers" to state.containers,
                    "containersNotice" to state.containersNotice,
                    "containersLabel" to state.containersLabel,
                    "nodes" to state.nodes,
                    "nodesNotice" to state.nodesNotice,
                    "promqlPanelRows" to state.promqlPanelRows,
                ),
        )
    val remote =
        DerivedScreenWalk(
            screen = "Remote",
            values =
                linkedMapOf(
                    "pointerLabel" to state.pointerLabel,
                    "mediaTitle" to state.mediaTitle,
                    "mediaSub" to state.mediaSub,
                    "volumeValue" to state.volumeValue,
                    "volumeFraction" to state.volumeFraction,
                    "brightnessValue" to state.brightnessValue,
                    "brightnessFraction" to state.brightnessFraction,
                    "macros" to state.macros,
                    "clipboard" to state.clipboard,
                    "terminal" to state.terminal.toList(),
                    "agentTranscript" to state.agentTranscript.toList(),
                    "recentCommands" to state.recentCommands,
                ),
        )
    val moduleMap = linkedMapOf<String, ModuleDashboard>()
    for (entry in MockHost.gallery) {
      state.openModule(entry.id)
      moduleMap[entry.id] = state.currentModule
    }
    val modules =
        DerivedScreenWalk(
            screen = "Modules",
            values =
                linkedMapOf(
                    "effectiveInstalled" to state.effectiveInstalled,
                    "moduleChipIds" to state.moduleChips.map { it.id }.toSet(),
                    "dashboards" to moduleMap,
                ),
        )
    return listOf(home, mac, remote, modules)
  }

  /**
   * Collects actual runtime [MockHost] objects, collections, and distinctive field values directly
   * from [MockHost]'s live fields for comparison against walked derived values.
   */
  private fun mockHostValues(): Map<Any, String> {
    val entries = linkedMapOf<Any, String>()
    fun record(label: String, value: Any?) {
      if (value == null) return
      if (value is Collection<*> && value.isEmpty()) return
      if (value is Map<*, *> && value.isEmpty()) return
      if (value is String && value.isBlank()) return
      entries.putIfAbsent(value, label)
    }

    record("MockHost.hosts", MockHost.hosts)
    MockHost.hosts.forEachIndexed { idx, h ->
      record("MockHost.hosts[$idx]", h)
      record("MockHost.hosts[$idx].id", h.id)
      record("MockHost.hosts[$idx].name", h.name)
      record("MockHost.hosts[$idx].subtitle", h.subtitle)
    }

    record("MockHost.builtInMacros", MockHost.builtInMacros)
    MockHost.builtInMacros.forEachIndexed { idx, m ->
      record("MockHost.builtInMacros[$idx]", m)
      record("MockHost.builtInMacros[$idx].id", m.id)
      record("MockHost.builtInMacros[$idx].label", m.label)
      record("MockHost.builtInMacros[$idx].command", m.command)
    }

    record("MockHost.runningNow", MockHost.runningNow)
    MockHost.runningNow.forEachIndexed { idx, r ->
      record("MockHost.runningNow[$idx]", r)
      record("MockHost.runningNow[$idx].subtitle", r.subtitle)
    }

    record("MockHost.demoInstalled", MockHost.demoInstalled)

    record("MockHost.processes", MockHost.processes)
    MockHost.processes.forEachIndexed { idx, p ->
      record("MockHost.processes[$idx]", p)
      record("MockHost.processes[$idx].memory", p.memory)
    }

    record("MockHost.vms", MockHost.vms)
    MockHost.vms.forEachIndexed { idx, vm ->
      record("MockHost.vms[$idx]", vm)
      record("MockHost.vms[$idx].name", vm.name)
      record("MockHost.vms[$idx].subtitle", vm.subtitle)
    }

    record("MockHost.containers", MockHost.containers)
    MockHost.containers.forEachIndexed { idx, c ->
      record("MockHost.containers[$idx]", c)
      record("MockHost.containers[$idx].subtitle", c.subtitle)
    }

    record("MockHost.initialTerminal", MockHost.initialTerminal)
    MockHost.initialTerminal.forEachIndexed { idx, line ->
      record("MockHost.initialTerminal[$idx]", line)
    }

    record("MockHost.initialAgentTranscript", MockHost.initialAgentTranscript)
    MockHost.initialAgentTranscript.forEachIndexed { idx, line ->
      record("MockHost.initialAgentTranscript[$idx]", line)
      record("MockHost.initialAgentTranscript[$idx].text", line.text)
    }

    record("MockHost.recentCommands", MockHost.recentCommands)

    val variants =
        listOf(
            "running" to MockHost.dashboards(MockHost.initialAgentTranscript, agentRunning = true),
            "idle" to MockHost.dashboards(emptyList(), agentRunning = false),
        )
    for ((variant, dashboards) in variants) {
      for ((id, dash) in dashboards) {
        val prefix = "MockHost.dashboards($variant)[$id]"
        record(prefix, dash)
        record("$prefix.meta", dash.meta)
        record("$prefix.metrics", dash.metrics)
        dash.metrics.forEachIndexed { idx, metric -> record("$prefix.metrics[$idx]", metric) }
        record("$prefix.lines", dash.lines)
        dash.lines.forEachIndexed { idx, line -> record("$prefix.lines[$idx]", line) }
        record("$prefix.rows", dash.rows)
        dash.rows.forEachIndexed { idx, row ->
          record("$prefix.rows[$idx]", row)
          record("$prefix.rows[$idx].title", row.title)
          record("$prefix.rows[$idx].subtitle", row.subtitle)
        }
      }
    }
    return entries
  }

  private fun walkAndFindMockMatch(
      walks: List<DerivedScreenWalk>,
      mockValues: Map<Any, String>,
  ): String? {
    fun visit(path: String, value: Any?): String? {
      if (value == null) return null
      if (value is Collection<*> && value.isEmpty()) return null
      if (value is Map<*, *> && value.isEmpty()) return null

      mockValues[value]?.let { matchedField ->
        return "$path matched $matchedField (value=$value)"
      }

      if (path.endsWith(".recentCommands") && value is Collection<*>) {
        for ((idx, item) in value.withIndex()) {
          if (item is String && item in MockHost.recentCommands) {
            return "$path[$idx] matched MockHost.recentCommands (value=$item)"
          }
        }
      }

      return when (value) {
        is DerivedScreenWalk -> visit("${value.screen}", value.values)
        is Map<*, *> -> {
          for ((k, v) in value) {
            visit("$path.$k", v)?.let {
              return it
            }
          }
          null
        }
        is Collection<*> -> {
          for ((idx, item) in value.withIndex()) {
            visit("$path[$idx]", item)?.let {
              return it
            }
          }
          null
        }
        is Host ->
            visit("$path.id", value.id)
                ?: visit("$path.name", value.name)
                ?: visit("$path.subtitle", value.subtitle)
                ?: visit("$path.tag", value.tag)
        is Macro ->
            visit("$path.id", value.id)
                ?: visit("$path.label", value.label)
                ?: visit("$path.command", value.command)
        is RunningItem ->
            visit("$path.moduleId", value.moduleId)
                ?: visit("$path.title", value.title)
                ?: visit("$path.subtitle", value.subtitle)
                ?: visit("$path.tag", value.tag)
        is Widget ->
            visit("$path.id", value.id)
                ?: visit("$path.label", value.label)
                ?: visit("$path.value", value.value)
                ?: visit("$path.sub", value.sub)
        is HonestMetric ->
            visit("$path.label", value.label)
                ?: visit("$path.value", value.value)
                ?: visit("$path.sub", value.sub)
        is Process -> visit("$path.name", value.name) ?: visit("$path.memory", value.memory)
        is Vm ->
            visit("$path.name", value.name)
                ?: visit("$path.subtitle", value.subtitle)
                ?: visit("$path.tag", value.tag)
        is Container ->
            visit("$path.name", value.name)
                ?: visit("$path.subtitle", value.subtitle)
                ?: visit("$path.trailing", value.trailing)
        is Notice -> visit("$path.title", value.title) ?: visit("$path.detail", value.detail)
        is PanelRow -> visit("$path.name", value.name) ?: visit("$path.value", value.value)
        is TerminalLine -> visit("$path.text", value.text)
        is ModuleMetric ->
            visit("$path.label", value.label)
                ?: visit("$path.value", value.value)
                ?: visit("$path.sub", value.sub)
        is ModuleRow ->
            visit("$path.title", value.title)
                ?: visit("$path.subtitle", value.subtitle)
                ?: visit("$path.trailing", value.trailing)
                ?: visit("$path.tag", value.tag)
        is ModuleList -> visit("$path.label", value.label) ?: visit("$path.rows", value.rows)
        is ModuleDashboard ->
            visit("$path.name", value.name)
                ?: visit("$path.meta", value.meta)
                ?: visit("$path.status", value.status)
                ?: visit("$path.metrics", value.metrics)
                ?: visit("$path.streamLabel", value.streamLabel)
                ?: visit("$path.lines", value.lines)
                ?: visit("$path.listLabel", value.listLabel)
                ?: visit("$path.rows", value.rows)
                ?: visit("$path.extraLists", value.extraLists)
        else -> null
      }
    }

    for (walk in walks) {
      visit(walk.screen, walk.values)?.let {
        return it
      }
    }
    return null
  }

  @Test
  public fun `offline saved Mac never answered leaks zero MockHost fields`() {
    val state = newSavedMacState()
    state.applyPollFailure("connect timed out")

    assertFalse(state.isDemoMode)
    assertFalse(state.hostResponded)
    assertTrue(state.isOffline)
    assertTrue(state.isStaleReading)
    assertEquals(Derive.HostPhase.Offline, state.hostPhase)
    assertNull(state.agentMetrics)
    assertNull(state.agentHost)
    assertTrue(state.widgets.isEmpty())

    val walks = deriveAllScreens(state)
    val match = walkAndFindMockMatch(walks, mockHostValues())
    assertNull("Unexpected MockHost value when saved Mac never answered: $match", match)
  }

  @Test
  public fun `offline saved Mac with old reading freezes reading and leaks zero MockHost fields`() {
    val state = newSavedMacState()
    val realHost =
        AgentHost(
            hostname = "studio-mbp.local",
            model = "MacBook Pro (14-inch, Nov 2023)",
            chip = "Apple M3 Pro",
            cores = 12,
            memoryBytes = 36_000_000_000L,
            osVersion = "15.4",
            agentVersion = "1.12.0",
            macAddress = "10:20:30:40:50:60",
            wakeOnLan = true,
        )
    val realMetrics =
        AgentMetrics(
            cpuReady = true,
            cpuBusyPercent = 19.4,
            load1 = 1.72,
            memoryUsedBytes = 14_500_000_000L,
            memoryTotalBytes = 36_000_000_000L,
            memoryFreePercent = 58,
            batteryPresent = true,
            batteryPercent = 91,
            onAc = true,
            charging = false,
            batteryTemperatureC = 32.5,
            drawWatts = 0.0,
            systemWatts = 14.2,
            diskUsedPercent = 47.0,
            diskUsedBytes = 470_000_000_000L,
            diskAvailableBytes = 530_000_000_000L,
            diskTotalBytes = 1_000_000_000_000L,
            rxBytesPerSec = 250_000.0,
            txBytesPerSec = 80_000.0,
            throttled = false,
            cpuSpeedLimitPercent = 100,
            uptimeSeconds = 432_000L,
            unavailable = emptySet(),
            sampledAt = "2026-11-15T00:00:00Z",
        )
    state.applyPollSuccess(realHost, realMetrics)
    state.applyEndpointReadings(
        processes = listOf(AgentProcess("swift-frontend", 11.2, 640_000_000L)),
        vms =
            AgentList(
                available = true,
                reason = "",
                items =
                    listOf(
                        AgentVm(
                            name = "dev-box",
                            status = "Running",
                            vmType = "vz",
                            cpus = 6,
                            memoryBytes = 12_000_000_000L,
                            diskBytes = 80_000_000_000L,
                            arch = "arm64",
                        )),
            ),
        containers =
            AgentList(
                available = true,
                reason = "",
                items = listOf(AgentContainer("pg-dev", "postgres:16", "Up 2 hours")),
                detail = "docker",
            ),
        k8s =
            AgentList(
                available = true,
                reason = "",
                items = listOf(AgentNode("lab-1", true, "v1.31.1", listOf("control-plane"))),
                detail = "studio-k3s",
            ),
        claudeSessions =
            listOf(
                AgentClaudeSession(
                    sessionId = "sess-real-1",
                    project = "payments-api",
                    cwd = "/Users/dev/payments-api",
                    path = "/Users/dev/.claude/projects/payments-api/sess-real-1.jsonl",
                    lastActive = "2026-11-15T00:00:00Z",
                    state = "waiting",
                    lastRole = "assistant",
                    lastText = "All payments unit tests pass",
                    lastTool = "",
                )),
        sessions = AgentSessions(sessions = emptyList(), runningProcesses = 1),
        prs =
            AgentList(
                available = true,
                reason = "",
                items =
                    listOf(
                        AgentPr(
                            repo = "acme/payments",
                            number = 42,
                            title = "Tighten webhook signature check",
                            url = "https://github.com/acme/payments/pull/42",
                            author = "dev",
                            isDraft = false,
                            headRef = "fix/webhook",
                            baseRef = "main",
                            mergeState = "CLEAN",
                            reviewDecision = "APPROVED",
                            checksSuccess = 4,
                            checksFailure = 0,
                            checksPending = 0,
                            checksSkipped = 0,
                            autoMerge = false,
                            updatedAt = "2026-11-15T00:00:00Z",
                        )),
            ),
        argo =
            AgentList(
                available = true,
                reason = "",
                items =
                    listOf(
                        AgentArgoApp(
                            name = "payments-api",
                            namespace = "payments",
                            project = "default",
                            sync = "Synced",
                            health = "Healthy",
                            revision = "abc1234",
                            lastSynced = "2026-11-15T00:00:00Z",
                            message = "",
                        )),
            ),
        ollama =
            AgentOllama(
                available = true,
                reason = "",
                models = listOf(AgentOllamaModel("qwen2.5-coder:7b", 4_700_000_000L, "today")),
                running = emptyList(),
            ),
        omlx =
            AgentOmlx(
                available = true,
                reason = "",
                endpoint = "http://127.0.0.1:8000",
                models =
                    listOf(
                        AgentOmlxModel(
                            "mlx-community--parakeet-tdt-0.6b-v3",
                            "audio_stt",
                            131_072L,
                        )),
                stats =
                    AgentOmlxStats(
                        requests = 9L,
                        promptTokens = 1_200L,
                        completionTokens = 300L,
                        cacheHitRate = 0.5,
                    ),
            ),
        antigravity =
            AgentAntigravity(
                available = true,
                reason = "",
                version = "2.1.0",
                models = listOf("gemini-2.5-pro" to "Gemini 2.5 Pro"),
                agents = listOf("reviewer"),
            ),
        audio = AgentAudio(volumePercent = 45, muted = false),
        tools =
            AgentTools(
                mapOf(
                    "limactl" to AgentTool(true, "/opt/homebrew/bin/limactl"),
                    "gh" to AgentTool(true, "/opt/homebrew/bin/gh"),
                )),
        gpuPowerWatts = 4.2,
        anePowerWatts = 0.8,
    )

    state.applyPollFailure("connection reset by peer")

    assertFalse(state.isDemoMode)
    assertTrue(state.hostResponded)
    assertTrue(state.isOffline)
    assertTrue(state.isStaleReading)
    assertEquals(Derive.HostPhase.Offline, state.hostPhase)
    assertNotNull(state.agentMetrics)
    assertNotNull(state.agentHost)
    assertEquals("unreachable", state.metricsTagLabel)
    assertTrue(state.widgets.all { it.stale })

    val walks = deriveAllScreens(state)
    val match = walkAndFindMockMatch(walks, mockHostValues())
    assertNull(
        "Unexpected MockHost value when saved Mac is offline with an old reading: $match",
        match,
    )
  }

  @Test
  public fun `positive control detects MockHost values when demo mode is entered`() {
    val state =
        RemoteState(
            persistence = Persistence(InMemoryKeyValueStore()),
            scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined),
        )
    state.enterDemo()
    val match = walkAndFindMockMatch(deriveAllScreens(state), mockHostValues())
    if (match == null) {
      fail("Positive control failed: demo mode did not expose any MockHost value to walker")
    }
  }

  @Test
  public fun `unpaired tabs open their own screen and Settings About navigation returns step by step`() {
    val state =
        RemoteState(
            persistence = Persistence(InMemoryKeyValueStore()),
            appVersion = "0.1.40",
            scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined),
        )
    assertTrue(state.isUnpaired)
    assertEquals(Screen.Home, state.effectiveScreen)

    for (tab in listOf(Screen.Remote, Screen.Mac, Screen.Apps, Screen.Console, Screen.Home)) {
      state.go(tab)
      assertEquals(tab, state.effectiveScreen)
      assertFalse(state.canGoBack)
    }

    state.go(Screen.Mac)
    state.go(Screen.Hosts)
    assertEquals(Screen.Hosts, state.effectiveScreen)
    assertTrue(state.canGoBack)

    state.openAbout()
    assertEquals(Screen.About, state.effectiveScreen)
    assertEquals(AboutPage.Main, state.aboutPage)

    state.openAboutPage(AboutPage.Privacy)
    assertEquals(Screen.About, state.effectiveScreen)
    assertEquals(AboutPage.Privacy, state.aboutPage)

    state.backFromAbout()
    assertEquals(Screen.About, state.effectiveScreen)
    assertEquals(AboutPage.Main, state.aboutPage)

    state.backFromAbout()
    assertEquals(Screen.Hosts, state.effectiveScreen)
    assertEquals(AboutPage.Main, state.aboutPage)

    assertTrue(state.navigateBack())
    assertEquals(Screen.Mac, state.effectiveScreen)
    assertFalse(state.canGoBack)
  }

  @Test
  public fun `send crash reports defaults true persists across restart and notifies callback`() {
    val store = InMemoryKeyValueStore()
    val events = mutableListOf<Boolean>()
    val first =
        RemoteState(
            persistence = Persistence(store),
            onCrashReportsChanged = { events.add(it) },
            scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined),
        )
    assertTrue(first.sendCrashReports)

    first.updateSendCrashReports(false)
    assertFalse(first.sendCrashReports)
    assertEquals(listOf(false), events)

    val restarted =
        RemoteState(
            persistence = Persistence(store),
            scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined),
        )
    assertFalse(restarted.sendCrashReports)

    restarted.updateSendCrashReports(true)
    assertTrue(restarted.sendCrashReports)
    assertTrue(Persistence(store).sendCrashReports)
  }

  @Test
  public fun `wakeOnLan confirmDestructive and refreshInterval round-trip across RemoteState restart`() {
    assertFalse(Persistence(InMemoryKeyValueStore()).wakeOnLan)
    val store = InMemoryKeyValueStore()
    val first =
        RemoteState(
            persistence = Persistence(store),
            scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined),
        )
    assertFalse(first.wakeOnLan)
    assertTrue(first.confirmDestructive)
    assertEquals(Derive.DEFAULT_REFRESH_INTERVAL, first.refreshInterval)

    first.updateWakeOnLan(true)
    first.updateConfirmDestructive(false)
    first.updateRefreshInterval("30 s")
    assertTrue(first.wakeOnLan)
    assertFalse(first.confirmDestructive)
    assertEquals("30 s", first.refreshInterval)

    val restarted =
        RemoteState(
            persistence = Persistence(store),
            scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined),
        )
    assertTrue(restarted.wakeOnLan)
    assertFalse(restarted.confirmDestructive)
    assertEquals("30 s", restarted.refreshInterval)

    restarted.updateWakeOnLan(false)
    restarted.updateConfirmDestructive(true)
    restarted.updateRefreshInterval("5 s")
    val third =
        RemoteState(
            persistence = Persistence(store),
            scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined),
        )
    assertFalse(third.wakeOnLan)
    assertTrue(third.confirmDestructive)
    assertEquals("5 s", third.refreshInterval)

    third.updateRefreshInterval("invalid")
    val fourth =
        RemoteState(
            persistence = Persistence(store),
            scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined),
        )
    assertEquals(Derive.DEFAULT_REFRESH_INTERVAL, fourth.refreshInterval)
  }

  @Test
  public fun `openExternalUrl populates fallback URL dialog when no browser handles intent`() {
    val written = mutableListOf<String>()
    val clipboard =
        object : PhoneClipboard {
          override fun read(): String = written.lastOrNull().orEmpty()

          override fun write(text: String) {
            written.add(text)
          }
        }
    val noBrowserState =
        RemoteState(
            persistence = Persistence(InMemoryKeyValueStore()),
            phoneClipboard = clipboard,
            openUrl = { false },
            scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined),
        )
    assertNull(noBrowserState.fallbackUrl)
    assertFalse(noBrowserState.openExternalUrl(AppInfo.donateURL))
    assertEquals(AppInfo.donateURL, noBrowserState.fallbackUrl)

    noBrowserState.copyFallbackUrl()
    assertEquals(listOf(AppInfo.donateURL), written)

    noBrowserState.dismissFallbackUrl()
    assertNull(noBrowserState.fallbackUrl)

    val withBrowserState =
        RemoteState(
            persistence = Persistence(InMemoryKeyValueStore()),
            openUrl = { true },
            scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined),
        )
    assertTrue(withBrowserState.openExternalUrl(AppInfo.donateURL))
    assertNull(withBrowserState.fallbackUrl)
  }

  @Test
  public fun `copyVersionInfo writes Android device summary to clipboard and sets confirmation`() {
    val written = mutableListOf<String>()
    val clipboard =
        object : PhoneClipboard {
          override fun read(): String = written.lastOrNull().orEmpty()

          override fun write(text: String) {
            written.add(text)
          }
        }
    val state =
        RemoteState(
            persistence = Persistence(InMemoryKeyValueStore()),
            phoneClipboard = clipboard,
            appVersion = "0.1.40",
            androidRelease = "15",
            deviceModel = "Pixel Fold",
            scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined),
        )
    assertFalse(state.versionCopied)
    state.copyVersionInfo()
    assertTrue(state.versionCopied)
    assertEquals(listOf("Vitruvian Remote 0.1.40 (Android 15, Pixel Fold)"), written)

    state.clearVersionCopied()
    assertFalse(state.versionCopied)
  }

  @Test
  public fun `requestForgetAgent opens non-typed danger confirmation and deletes host on confirm`() {
    val state =
        RemoteState(
            persistence = Persistence(InMemoryKeyValueStore()),
            scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined),
        )
    state.addHost("100.64.0.9")
    state.updateHostAliasDraft("atlas")
    state.saveHostAlias()
    assertEquals(1, state.hosts.size)

    state.requestForgetAgent()
    val kind = state.dialog as? DialogKind.ForgetHost
    assertNotNull(kind)
    val spec = state.dialogSpec!!
    assertEquals("Forget atlas?", spec.title)
    assertEquals("You'll need to pair again from the Mac.", spec.body)
    assertEquals("Forget", spec.action)
    assertTrue(spec.destructive)
    assertNull(spec.word)

    state.confirmDialog()
    assertTrue(state.hosts.isEmpty())
    assertNull(state.dialog)
  }

  @Test
  public fun `secondary navigation stack returns PhoneBridge, About sub-pages and Settings to Home`() {
    val state =
        RemoteState(
            persistence = Persistence(InMemoryKeyValueStore()),
            scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined),
        )
    state.enterDemo()
    assertEquals(Screen.Home, state.effectiveScreen)
    assertFalse(state.canGoBack)

    state.go(Screen.Hosts)
    assertEquals(Screen.Hosts, state.effectiveScreen)
    assertTrue(state.canGoBack)

    state.openPhoneBridge()
    assertEquals(Screen.PhoneBridge, state.effectiveScreen)
    assertTrue(state.navigateBack())
    assertEquals(Screen.Hosts, state.effectiveScreen)

    state.openAboutPage(AboutPage.Privacy)
    assertEquals(Screen.About, state.effectiveScreen)
    assertEquals(AboutPage.Privacy, state.aboutPage)

    assertTrue(state.navigateBack())
    assertEquals(Screen.About, state.effectiveScreen)
    assertEquals(AboutPage.Main, state.aboutPage)

    assertTrue(state.navigateBack())
    assertEquals(Screen.Hosts, state.effectiveScreen)

    assertTrue(state.navigateBack())
    assertEquals(Screen.Home, state.effectiveScreen)
    assertFalse(state.canGoBack)
    assertFalse(state.navigateBack())
  }

  @Test
  public fun `hideWidget populates hiddenWidgetOptions and showWidget restores one widget`() {
    val state =
        RemoteState(
            persistence = Persistence(InMemoryKeyValueStore()),
            scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined),
        )
    state.enterDemo()
    assertTrue(state.hiddenWidgetOptions.isEmpty())

    state.hideWidget("cpu")
    state.hideWidget("bat")
    assertEquals(listOf("cpu", "bat"), state.hiddenWidgetOptions.map { it.id })
    assertFalse(state.widgets.any { it.id == "cpu" })
    assertFalse(state.widgets.any { it.id == "bat" })

    state.showWidget("cpu")
    assertTrue(state.widgets.any { it.id == "cpu" })
    assertFalse(state.widgets.any { it.id == "bat" })
    assertEquals(listOf("bat"), state.hiddenWidgetOptions.map { it.id })
  }

  @Test
  public fun `consoleSubtitle and sleep dialog copy use plain wording without SSH or Tailscale`() {
    val unpaired =
        RemoteState(
            persistence = Persistence(InMemoryKeyValueStore()),
            scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined),
        )
    assertEquals("No Mac connected", unpaired.consoleSubtitle)

    val saved = newSavedMacState()
    assertEquals("Runs on your Mac", saved.consoleSubtitle)
    assertFalse(saved.consoleSubtitle.contains("zsh", ignoreCase = true))
    assertFalse(saved.consoleSubtitle.contains("agent", ignoreCase = true))

    val sleepWolOn =
        DialogSpec.of(
            DialogKind.Sleep,
            wakeOnLan = true,
            confirmDestructive = true,
            host = "atlas",
        )
    assertEquals("Sleep atlas?", sleepWolOn.title)
    assertFalse(sleepWolOn.body.contains("SSH", ignoreCase = true))
    assertFalse(sleepWolOn.body.contains("Tailscale", ignoreCase = true))
    assertTrue(sleepWolOn.body.contains("Wake on LAN to wake it"))

    val sleepWolOff =
        DialogSpec.of(
            DialogKind.Sleep,
            wakeOnLan = false,
            confirmDestructive = true,
            host = "atlas",
        )
    assertFalse(sleepWolOff.body.contains("SSH", ignoreCase = true))
    assertFalse(sleepWolOff.body.contains("Tailscale", ignoreCase = true))
    assertTrue(sleepWolOff.body.contains("Wake on LAN is off"))
  }

  @Test
  public fun `fresh install does not auto-show tv homelab or lima while saved user choices stay intact`() {
    val fresh = newSavedMacState()
    fresh.applyEndpointReadings(
        tools =
            AgentTools(
                mapOf(
                    "adb" to AgentTool(true, "/opt/homebrew/bin/adb"),
                    "kubectl" to AgentTool(true, "/opt/homebrew/bin/kubectl"),
                    "limactl" to AgentTool(true, "/opt/homebrew/bin/limactl"),
                    "docker" to AgentTool(true, "/opt/homebrew/bin/docker"),
                    "gh" to AgentTool(true, "/opt/homebrew/bin/gh"),
                ),
            ),
    )
    assertFalse("tv" in fresh.effectiveInstalled)
    assertFalse("homelab" in fresh.effectiveInstalled)
    assertFalse("lima" in fresh.effectiveInstalled)
    assertFalse("docker" in fresh.effectiveInstalled)
    assertTrue("claude" in fresh.effectiveInstalled)
    assertTrue("prs" in fresh.effectiveInstalled)

    fresh.toggleModule("lima")
    assertTrue("lima" in fresh.effectiveInstalled)

    val prefs = InMemoryKeyValueStore()
    val savedHost =
        AgentHostEntry(
            id = "host-1",
            alias = "studio-mbp",
            url = "http://100.64.9.50:7411",
            token = "tok-real-1",
            mac = "10:20:30:40:50:60",
        )
    prefs
        .edit()
        .putString("hosts", HostCodec.encode(listOf(savedHost)))
        .putString("selectedHostId", savedHost.id)
        .apply()
    val savedPersistence = Persistence(prefs)
    savedPersistence.installed = listOf("claude", "homelab", "tv")
    val existingUser =
        RemoteState(
            persistence = savedPersistence,
            scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined),
        )
    existingUser.applyEndpointReadings(
        tools =
            AgentTools(
                mapOf(
                    "adb" to AgentTool(true, "/opt/homebrew/bin/adb"),
                    "kubectl" to AgentTool(true, "/opt/homebrew/bin/kubectl"),
                    "limactl" to AgentTool(true, "/opt/homebrew/bin/limactl"),
                    "gh" to AgentTool(true, "/opt/homebrew/bin/gh"),
                ),
            ),
    )
    assertEquals(setOf("claude", "homelab", "tv"), existingUser.effectiveInstalled)
  }

  @Test
  public fun `new macro editor opens empty while editing an existing macro prefills its values`() {
    val state = newSavedMacState()
    state.openMacroEditor()
    assertTrue(state.macroEditorOpen)
    assertNull(state.editingMacroId)
    assertEquals("", state.macroName)
    assertEquals("", state.macroCommand)
    assertEquals(MacroKind.Ssh, state.macroKind)
    assertFalse(state.macroConfirm)
    assertTrue(state.macroSaveBlocked)

    state.updateMacroName("Run tests")
    state.updateMacroCommand("npm test")
    state.updateMacroKind(MacroKind.AppleScript)
    state.updateMacroConfirm(true)
    assertFalse(state.macroSaveBlocked)
    state.saveMacro()
    assertFalse(state.macroEditorOpen)

    val saved = state.userMacros.first()
    state.editMacro(saved.id)
    assertTrue(state.macroEditorOpen)
    assertEquals(saved.id, state.editingMacroId)
    assertEquals("Run tests", state.macroName)
    assertEquals("npm test", state.macroCommand)
    assertEquals(MacroKind.AppleScript, state.macroKind)
    assertTrue(state.macroConfirm)
    assertFalse(state.macroSaveBlocked)

    // Opening a new macro while editing or after dismissing must still start empty.
    state.openMacroEditor()
    assertNull(state.editingMacroId)
    assertEquals("", state.macroName)
    assertEquals("", state.macroCommand)
    assertEquals(MacroKind.Ssh, state.macroKind)
    assertFalse(state.macroConfirm)
    assertTrue(state.macroSaveBlocked)

    state.updateMacroName("Draft")
    state.updateMacroCommand("echo hi")
    state.closeMacroEditor()
    assertFalse(state.macroEditorOpen)
    assertEquals("", state.macroName)
    assertEquals("", state.macroCommand)

    state.openMacroEditor()
    assertEquals("", state.macroName)
    assertEquals("", state.macroCommand)
    assertTrue(state.macroSaveBlocked)
  }

  @Test
  public fun `Containers in Developer tools follow docker podman colima availability and demo mode`() {
    val saved = newSavedMacState()
    saved.applyEndpointReadings(
        tools =
            AgentTools(
                mapOf(
                    "claude" to AgentTool(true, "/usr/local/bin/claude"),
                    "gh" to AgentTool(true, "/opt/homebrew/bin/gh"),
                ),
            ),
    )
    assertFalse(saved.macDeveloperTools.showContainers)
    assertFalse(saved.macDeveloperTools.anyVisible)

    listOf("docker", "podman", "colima").forEach { tool ->
      val runtimeState = newSavedMacState()
      runtimeState.applyEndpointReadings(
          tools = AgentTools(mapOf(tool to AgentTool(true, "/opt/homebrew/bin/$tool"))),
      )
      assertTrue(
          "Expected $tool to show Containers inside Developer tools",
          runtimeState.macDeveloperTools.showContainers,
      )
      assertTrue(runtimeState.macDeveloperTools.anyVisible)
    }

    val demoState =
        RemoteState(
            persistence = Persistence(InMemoryKeyValueStore()),
            scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined),
        )
    demoState.enterDemo()
    assertTrue(demoState.macDeveloperTools.showContainers)
    assertTrue(demoState.macDeveloperTools.anyVisible)
  }

  @Test
  public fun `enterDemo populates neutral clipboard macros terminal and logs`() {
    val forbidden =
        listOf(
            "bazel",
            "//tools",
            "gitops",
            "staging",
            "homelab status",
            "my-homelab",
            "vitruvian-core",
        )
    val demoState =
        RemoteState(
            persistence = Persistence(InMemoryKeyValueStore()),
            scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined),
        )
    demoState.enterDemo()
    val stateStrings =
        listOf(demoState.clipboard) +
            demoState.macros.flatMap { listOf(it.label, it.command) } +
            demoState.terminal.map { it.text } +
            demoState.agentTranscript.map { it.text } +
            demoState.recentCommands +
            demoState.logs.map { it.message }
    forbidden.forEach { token ->
      val hit = stateStrings.firstOrNull { it.contains(token, ignoreCase = true) }
      assertNull("Found owner-specific demo token '$token' in '$hit'", hit)
    }
  }

  @Test
  public fun `clipboardSyncEnabled defaults false, persists, and syncClipboardOnForeground gates echoes`() {
    val store = InMemoryKeyValueStore()
    val persistence = Persistence(store)
    persistence.hosts =
        listOf(
            AgentHostEntry(
                id = "mac1",
                alias = "Studio",
                url = "http://127.0.0.1:1",
                token = "tok-1",
                mac = "",
            ))
    persistence.selectedHostId = "mac1"

    var clipValue = ""
    val clip =
        object : PhoneClipboard {
          override fun read(): String = clipValue

          override fun write(text: String) {
            clipValue = text
          }
        }
    val state =
        RemoteState(
            persistence = persistence,
            phoneClipboard = clip,
            scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined),
        )
    assertFalse(state.clipboardSyncEnabled)

    // Default OFF: syncClipboardOnForeground returns early before touching echo suppressor.
    val unpushedClip = "default-off-${System.nanoTime()}"
    clipValue = unpushedClip
    state.syncClipboardOnForeground()
    assertTrue(SharedClipboardEchoSuppressor.instance.shouldPushForeground(unpushedClip))

    // Enable & reload Persistence to prove durability.
    state.updateClipboardSyncEnabled(true)
    val reloaded =
        RemoteState(
            persistence = Persistence(store),
            phoneClipboard = clip,
            scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined),
        )
    assertTrue(reloaded.clipboardSyncEnabled)

    // When enabled, syncClipboardOnForeground consumes the fresh foreground text once so repeats
    // are suppressed.
    val uniqueClip = "unique-clipboard-${System.nanoTime()}"
    clipValue = uniqueClip
    reloaded.syncClipboardOnForeground()
    assertFalse(SharedClipboardEchoSuppressor.instance.shouldPushForeground(uniqueClip))

    // Echo received from Mac must never be pushed back on foreground focus.
    val macClip = "from-mac-${System.nanoTime()}"
    SharedClipboardEchoSuppressor.instance.recordReceivedFromMac(macClip)
    clipValue = macClip
    reloaded.syncClipboardOnForeground()
    assertFalse(SharedClipboardEchoSuppressor.instance.shouldPushForeground(macClip))
  }

  @Test
  public fun `AgentClient downloadStagedShare streams bytes, computes sha256, and enforces size cap`() {
    val stagedPayload = "hello staged continuity bytes".toByteArray()
    val stagedSha = ContinuityPolicy.sha256Hex(stagedPayload)
    val server = HttpServer.create(InetSocketAddress("127.0.0.1", 0), 0)
    server.createContext("/v1/share/staged/abc123") { ex ->
      assertEquals("GET", ex.requestMethod)
      assertEquals("Bearer tok-test", ex.requestHeaders.getFirst("Authorization"))
      ex.responseHeaders.add("X-Share-Sha256", stagedSha)
      ex.sendResponseHeaders(200, stagedPayload.size.toLong())
      ex.responseBody.use { it.write(stagedPayload) }
    }
    server.start()
    try {
      val client = AgentClient("http://127.0.0.1:${server.address.port}", "tok-test")
      runBlocking {
        val out = ByteArrayOutputStream()
        val downloaded = client.downloadStagedShare("/v1/share/staged/abc123", out)
        assertEquals(stagedSha, downloaded.sha256)
        assertEquals(stagedSha, downloaded.expectedSha256)
        assertEquals(stagedPayload.toList(), out.toByteArray().toList())

        // Enforce maxBytes cap on incoming stream.
        var rejected = false
        try {
          client.downloadStagedShare(
              "/v1/share/staged/abc123", ByteArrayOutputStream(), maxBytes = 8L)
        } catch (_: IllegalArgumentException) {
          rejected = true
        }
        assertTrue(rejected)
      }
    } finally {
      server.stop(0)
    }
  }

  @Test
  public fun `Persistence generates stable deviceId UUID and stores hub preferences`() {
    val store = InMemoryKeyValueStore()
    val first = Persistence(store)
    val id1 = first.deviceId
    assertTrue(id1.length >= 32)
    val second = Persistence(store)
    assertEquals(id1, second.deviceId)

    assertTrue(first.hubKeepScreenOn)
    assertTrue(first.hubDimOnSleep)
    first.hubKeepScreenOn = false
    first.hubDimOnSleep = false
    first.hubSelectedShow = "profile:desk"
    first.deviceName = "Pixel Desk"
    assertFalse(second.hubKeepScreenOn)
    assertFalse(second.hubDimOnSleep)
    assertEquals("profile:desk", second.hubSelectedShow)
    assertEquals("Pixel Desk", second.deviceName)
  }

  @Test
  public fun `AgentClient sends bearer token on reads and writes and falls back to LAN URL`() {
    val authHeaders = mutableListOf<String>()
    val server = HttpServer.create(InetSocketAddress("127.0.0.1", 0), 0)
    server.createContext("/v1/hub/status") { exchange ->
      authHeaders += exchange.requestHeaders.getFirst("Authorization").orEmpty()
      val body =
          """{"available":true,"reason":"","profiles":[{"id":"desk","label":"Desk"}],"pages":[]}"""
              .toByteArray()
      exchange.sendResponseHeaders(200, body.size.toLong())
      exchange.responseBody.use { it.write(body) }
    }
    server.createContext("/v1/hub/session") { exchange ->
      authHeaders += exchange.requestHeaders.getFirst("Authorization").orEmpty()
      val body =
          """{"session_token":"t-123","bootstrap_url":"/hub?_vhub_session=t-123"}""".toByteArray()
      exchange.sendResponseHeaders(200, body.size.toLong())
      exchange.responseBody.use { it.write(body) }
    }
    server.start()
    val closedPort = ServerSocket(0).use { it.localPort }
    try {
      val primaryUrl = "http://127.0.0.1:$closedPort"
      val lanUrl = "http://127.0.0.1:${server.address.port}"
      val client = AgentClient(primaryUrl, token = "secret-tok", lanBaseUrl = lanUrl)
      assertEquals(primaryUrl, client.activeBaseUrl())

      val status = runBlocking { client.hubStatus() }
      assertTrue(status.available)
      assertEquals(lanUrl, client.activeBaseUrl())

      val session = runBlocking { client.hubSession() }
      assertEquals("t-123", session.sessionToken)
      assertEquals(listOf("Bearer secret-tok", "Bearer secret-tok"), authHeaders)
    } finally {
      server.stop(0)
    }
  }

  @Test
  public fun `Hub signs in again once when the helper forgets its session, then stops`() {
    var minted = 0
    val server = HttpServer.create(InetSocketAddress("127.0.0.1", 0), 0)
    server.createContext("/v1/hub/status") { exchange ->
      val body = """{"available":true,"reason":"","profiles":[],"pages":[]}""".toByteArray()
      exchange.sendResponseHeaders(200, body.size.toLong())
      exchange.responseBody.use { it.write(body) }
    }
    server.createContext("/v1/hub/session") { exchange ->
      minted += 1
      val tok = "t-$minted"
      val body =
          """{"session_token":"$tok","bootstrap_url":"/hub?_vhub_session=$tok"}""".toByteArray()
      exchange.sendResponseHeaders(200, body.size.toLong())
      exchange.responseBody.use { it.write(body) }
    }
    server.start()
    try {
      val origin = "http://127.0.0.1:${server.address.port}"
      val prefs = InMemoryKeyValueStore()
      val host = AgentHostEntry(id = "h1", alias = "studio", url = origin, token = "tok", mac = "")
      prefs
          .edit()
          .putString("hosts", HostCodec.encode(listOf(host)))
          .putString("selectedHostId", host.id)
          .apply()
      val state =
          RemoteState(
              persistence = Persistence(prefs),
              scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined),
          )
      fun awaitLoaded() {
        val deadline = System.currentTimeMillis() + 5_000
        while (state.hubLoading && System.currentTimeMillis() < deadline) Thread.sleep(10)
        assertFalse("Hub session request did not finish", state.hubLoading)
      }

      state.openHub()
      awaitLoaded()
      assertEquals("$origin/hub?_vhub_session=t-1", state.hubSessionUrl)

      // The helper restarted: the page got 403. It signs in again with a fresh session.
      assertTrue(state.renewExpiredHubSession(nowMs = 100_000L))
      assertNull(state.hubSessionUrl)
      // The same failure reported again (another request of the dead page) changes nothing.
      assertFalse(state.renewExpiredHubSession(nowMs = 100_001L))
      awaitLoaded()
      assertEquals("$origin/hub?_vhub_session=t-2", state.hubSessionUrl)
      assertNull(state.hubError)
      assertEquals(2, minted)

      // The new session fails again inside the cooldown: not a restart, so it stops and says so
      // rather than minting in a loop.
      assertFalse(
          state.renewExpiredHubSession(nowMs = 100_000L + HubWire.AUTO_RENEW_COOLDOWN_MS - 1))
      assertNull(state.hubSessionUrl)
      assertNotNull(state.hubError)
      assertEquals(2, minted)

      // Retry from the card works, and after the cooldown it renews by itself again.
      state.loadHubSession()
      awaitLoaded()
      assertEquals("$origin/hub?_vhub_session=t-3", state.hubSessionUrl)
      assertTrue(
          state.renewExpiredHubSession(nowMs = 100_000L + 2 * HubWire.AUTO_RENEW_COOLDOWN_MS))
      awaitLoaded()
      assertEquals("$origin/hub?_vhub_session=t-4", state.hubSessionUrl)
      assertEquals(4, minted)
    } finally {
      server.stop(0)
    }
  }

  @Test
  public fun `Connect on the unchanged address keeps the pairing a QR scan made`() {
    // A QR scan saves the host as "http://100.64.0.13:7411"; the field then shows it without
    // the scheme. Tapping Connect on that field used to read as a new Mac and wipe the token.
    val prefs = InMemoryKeyValueStore()
    val host =
        AgentHostEntry(
            id = "h1", alias = "mac", url = "http://100.64.0.13:7411", token = "tok", mac = "")
    prefs
        .edit()
        .putString("hosts", HostCodec.encode(listOf(host)))
        .putString("selectedHostId", host.id)
        .apply()
    val state =
        RemoteState(
            persistence = Persistence(prefs),
            scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined),
        )
    state.updateAgentUrlDraft("100.64.0.13:7411")
    state.applyAgentUrl()
    assertTrue("Connect on the same Mac dropped the pairing", state.paired)
    assertEquals("tok", state.agentToken)

    // A genuinely different address still starts over.
    state.updateAgentUrlDraft("100.64.0.99:7411")
    state.applyAgentUrl()
    assertFalse(state.paired)
  }

  @Test
  public fun `RemoteState persists LAN URL from QR and promotes manual LAN IP without Tailscale`() {
    val state =
        RemoteState(
            persistence = Persistence(InMemoryKeyValueStore()),
            scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined),
        )
    state.updateAgentLanUrlDraft("192.168.1.42:8765")
    state.applyAgentUrl()
    assertEquals("192.168.1.42:8765", state.selectedHost?.url)
    assertNull(state.selectedHost?.lanBaseUrl)

    state.pairFromQr(
        PairLink(
            code = "654321",
            name = "Studio",
            url = "https://studio.ts.net:8765",
            lanBaseUrl = "http://192.168.1.50:8765",
        ),
    )
    assertEquals("https://studio.ts.net:8765", state.selectedHost?.url)
    assertEquals("http://192.168.1.50:8765", state.selectedHost?.lanBaseUrl)

    state.openHub("profile:desk")
    assertEquals(Screen.Hub, state.effectiveScreen)
    assertEquals("profile:desk", state.hubShow)
    state.closeHub()
    assertEquals(Screen.Hosts, state.effectiveScreen)
  }

  @Test
  public fun `RemoteState persists Slice 2 comms opt-ins and notification filters safely`() {
    val store = InMemoryKeyValueStore()
    val state =
        RemoteState(
            persistence = Persistence(store),
            scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined),
        )
    assertFalse(state.notificationMirrorEnabled)
    assertFalse(state.telephonyMirrorEnabled)
    assertFalse(state.smsMirrorEnabled)
    assertEquals(NotificationFilterMode.All, state.notificationFilterMode)
    assertTrue(state.notificationFilterPackages.isEmpty())

    state.updateNotificationMirrorEnabled(true)
    state.updateNotificationFilterMode(NotificationFilterMode.Allowlist)
    state.updateNotificationFilterPackageDraft(" Com.Slack ")
    state.addNotificationFilterPackage()
    state.updateTelephonyMirrorEnabled(true)
    state.updateSmsMirrorEnabled(true)

    assertEquals(setOf("com.slack"), state.notificationFilterPackages)
    assertEquals("", state.notificationFilterPackageDraft)

    val reloaded = Persistence(store)
    assertTrue(reloaded.notificationMirrorEnabled)
    assertEquals(NotificationFilterMode.Allowlist, reloaded.notificationFilterMode)
    assertEquals(setOf("com.slack"), reloaded.notificationFilterPackages)
    assertTrue(reloaded.telephonyMirrorEnabled)
    assertTrue(reloaded.smsMirrorEnabled)

    state.removeNotificationFilterPackage("com.slack")
    assertTrue(Persistence(store).notificationFilterPackages.isEmpty())
  }

  @Test
  public fun `AgentClient parses Slice 3 and pausemusic payloads and sends exact POST bodies`() {
    val recordedBodies = linkedMapOf<String, String>()
    val server = HttpServer.create(InetSocketAddress("127.0.0.1", 0), 0)
    val mediaJson =
        """{"available":true,"reason":"","active_player":"spotify","players":[{"id":"spotify","name":"Spotify","playing":true,"title":"Everything In Its Right Place","artist":"Radiohead","album":"Kid A","duration_ms":251000,"position_ms":42000,"can_seek":true,"artwork_base64":"AAAA","artwork_mime":"image/jpeg"}]}"""
    val audioJson =
        """{"volume_percent":64,"muted":false,"devices":[{"id":"68","name":"Studio Display Speakers","uid":"AudioDevice-1","is_default":true,"volume_percent":64,"muted":false,"supports_volume":true},{"id":"72","name":"External HDMI","uid":"HDMI-1","is_default":false,"volume_percent":null,"muted":null,"supports_volume":false}]}"""
    val inhibitJson =
        """{"active":true,"reasons":["vitruvian-remote"],"expires_at":"2026-12-08T02:30:00Z"}"""
    val pauseMusicJson =
        """{"enabled":true,"resume_after_call":true,"paused_by_call":true,"paused_players":["Spotify"],"last_call_state":"offhook"}"""

    fun parseObj(raw: String): Map<*, *> = JsonReader(raw).readValue() as Map<*, *>

    fun respond(exchange: com.sun.net.httpserver.HttpExchange, code: Int, body: String) {
      val bytes = body.toByteArray()
      exchange.sendResponseHeaders(code, bytes.size.toLong())
      exchange.responseBody.use { it.write(bytes) }
    }

    server.createContext("/v1/media/control") { ex ->
      recordedBodies["POST /v1/media/control"] = ex.requestBody.readBytes().decodeToString()
      respond(ex, 200, mediaJson)
    }
    server.createContext("/v1/media") { ex -> respond(ex, 200, mediaJson) }
    server.createContext("/v1/audio/device") { ex ->
      recordedBodies["POST /v1/audio/device"] = ex.requestBody.readBytes().decodeToString()
      respond(ex, 200, audioJson)
    }
    server.createContext("/v1/audio") { ex ->
      if (ex.requestMethod == "POST") {
        recordedBodies["POST /v1/audio"] = ex.requestBody.readBytes().decodeToString()
      }
      respond(ex, 200, audioJson)
    }
    server.createContext("/v1/inhibit") { ex ->
      if (ex.requestMethod == "POST") {
        recordedBodies["POST /v1/inhibit"] = ex.requestBody.readBytes().decodeToString()
      }
      respond(ex, 200, inhibitJson)
    }
    server.createContext("/v1/presenter") { ex ->
      recordedBodies["POST /v1/presenter"] = ex.requestBody.readBytes().decodeToString()
      respond(
          ex,
          200,
          """{"ok":true,"action":"pointer_move","active":true,"pointer_visible":true,"x":0.62,"y":0.38}""")
    }
    server.createContext("/v1/pausemusic") { ex ->
      if (ex.requestMethod == "POST") {
        val raw = ex.requestBody.readBytes().decodeToString()
        recordedBodies["POST /v1/pausemusic"] = raw
        val parsed = parseObj(raw)
        if (!parsed.containsKey("enabled") && !parsed.containsKey("resume_after_call")) {
          respond(ex, 400, """{"error":"enabled or resume_after_call is required"}""")
          return@createContext
        }
      }
      respond(ex, 200, pauseMusicJson)
    }
    server.start()
    try {
      val client = AgentClient("http://127.0.0.1:${server.address.port}", token = "tok")
      runBlocking {
        val m = client.media()
        assertTrue(m.available)
        assertEquals("spotify", m.activePlayer)
        assertEquals(1, m.players.size)
        assertTrue(m.players[0].canSeek)
        assertEquals(251_000L, m.players[0].durationMs)
        assertEquals("AAAA", m.players[0].artworkBase64)
        assertEquals("image/jpeg", m.players[0].artworkMime)

        client.mediaControl(action = "seek", player = "spotify", positionMs = 90_000L)
        val mcReq = parseObj(recordedBodies.getValue("POST /v1/media/control"))
        assertEquals("seek", mcReq["action"])
        assertEquals("spotify", mcReq["player"])
        assertEquals(90_000L, (mcReq["position_ms"] as Number).toLong())

        val a = client.audio()
        assertEquals(64, a.volumePercent)
        assertEquals(2, a.devices.size)
        assertTrue(a.devices[0].isDefault)
        assertNull(a.devices[1].volumePercent)
        assertFalse(a.devices[1].supportsVolume)

        client.setAudio(muted = true)
        assertEquals(true, parseObj(recordedBodies.getValue("POST /v1/audio"))["muted"])

        client.setAudioDevice("68")
        assertEquals("68", parseObj(recordedBodies.getValue("POST /v1/audio/device"))["id"])

        val inh = client.setInhibit(enabled = true, reason = "presenter", ttlSeconds = 3600)
        assertTrue(inh.active)
        assertEquals(listOf("vitruvian-remote"), inh.reasons)
        val inhReq = parseObj(recordedBodies.getValue("POST /v1/inhibit"))
        assertEquals(true, inhReq["enabled"])
        assertEquals(3600, (inhReq["ttl_seconds"] as Number).toInt())

        val pres = client.presenter(action = "pointer_move", dx = 0.12f, dy = -0.12f)
        assertTrue(pres.ok)
        assertTrue(pres.pointerVisible)
        assertEquals(0.62f, pres.x, 0.001f)

        val pmGet = client.pauseMusic()
        assertTrue(pmGet.enabled)
        assertTrue(pmGet.resumeAfterCall)
        assertTrue(pmGet.pausedByCall)
        assertEquals(listOf("Spotify"), pmGet.pausedPlayers)
        assertEquals("offhook", pmGet.lastCallState)

        val pmSet = client.setPauseMusic(enabled = false)
        assertTrue(pmSet.enabled)
        val pmReq = parseObj(recordedBodies.getValue("POST /v1/pausemusic"))
        assertFalse(pmReq.containsKey("pause_on_call"))
        assertEquals(false, pmReq["enabled"])
      }
    } finally {
      server.stop(0)
    }
  }

  @Test
  public fun `AgentClient Slice 4 endpoints round-trip input fallback, commands, and kdeconnect LAN`() {
    val recorded = linkedMapOf<String, String>()
    val server = HttpServer.create(InetSocketAddress("127.0.0.1", 0), 0)

    fun parseObj(raw: String): Map<*, *> = JsonReader(raw).readValue() as Map<*, *>

    fun respond(exchange: com.sun.net.httpserver.HttpExchange, code: Int, body: String) {
      val bytes = body.toByteArray()
      exchange.sendResponseHeaders(code, bytes.size.toLong())
      exchange.responseBody.use { it.write(bytes) }
    }

    server.createContext("/v1/input/pointer") { ex ->
      recorded["POST /v1/input/pointer"] = ex.requestBody.readBytes().decodeToString()
      respond(ex, 200, """{"ok":true}""")
    }
    server.createContext("/v1/input/text") { ex ->
      recorded["POST /v1/input/text"] = ex.requestBody.readBytes().decodeToString()
      respond(ex, 200, """{"ok":true,"bytes":5}""")
    }
    server.createContext("/v1/input/key") { ex ->
      recorded["POST /v1/input/key"] = ex.requestBody.readBytes().decodeToString()
      respond(ex, 200, """{"ok":true,"key":"space"}""")
    }
    server.createContext("/v1/commands/run") { ex ->
      recorded["POST /v1/commands/run"] = ex.requestBody.readBytes().decodeToString()
      respond(
          ex,
          200,
          """{"id":"c1","name":"Say hi","exit_code":0,"stdout":"hi\n","stderr":"","timed_out":false,"duration_ms":9}""")
    }
    server.createContext("/v1/commands") { ex ->
      respond(
          ex,
          200,
          """{"allowlist_only":true,"config_path":"/Users/test/.config/vitruvian-remote-agent/commands.json","commands":[{"id":"c1","name":"Say hi","description":"Echoes hi","kind":"shell"}]}""")
    }
    server.createContext("/v1/kdeconnect/peers") { ex ->
      respond(
          ex,
          200,
          """{"enabled":true,"reason":"","local_device_id":"mac1","local_device_name":"Mac","tcp_port":1716,"peers":[{"device_id":"p1","name":"Pixel","type":"phone","address":"192.168.1.20","tcp_port":1716,"state":"paired","verification_key":"0011 2233 4455 6677 8899 aabb ccdd eeff","trusted":true,"last_seen_epoch_secs":1765161000}]}""")
    }
    server.createContext("/v1/kdeconnect/pair") { ex ->
      recorded["POST /v1/kdeconnect/pair"] = ex.requestBody.readBytes().decodeToString()
      respond(
          ex,
          200,
          """{"ok":true,"peer":{"device_id":"p1","name":"Pixel","type":"phone","address":"192.168.1.20","tcp_port":1716,"state":"paired","verification_key":"0011 2233 4455 6677 8899 aabb ccdd eeff","trusted":true,"last_seen_epoch_secs":1765161000}}""")
    }

    server.start()
    try {
      val client = AgentClient("http://127.0.0.1:${server.address.port}", token = "tok")
      runBlocking {
        client.inputPointer(dx = 8f, dy = -2f, button = "left", action = "click")
        assertEquals("click", parseObj(recorded.getValue("POST /v1/input/pointer"))["action"])

        client.inputText("café ☕")
        assertEquals("café ☕", parseObj(recorded.getValue("POST /v1/input/text"))["text"])

        client.inputKey("space", listOf("cmd"))
        assertEquals("space", parseObj(recorded.getValue("POST /v1/input/key"))["key"])

        val cmds = client.commands()
        assertTrue(cmds.allowlistOnly)
        assertEquals("c1", cmds.commands[0].id)

        val runRes = client.runConfiguredCommand("c1")
        assertEquals("c1", parseObj(recorded.getValue("POST /v1/commands/run"))["id"])
        assertEquals("hi\n", runRes.stdout)

        val kde = client.kdePeers()
        assertTrue(kde.enabled)
        assertEquals(1, kde.peers.size)

        val paired = client.kdePair("p1", "accept")
        assertEquals("accept", parseObj(recorded.getValue("POST /v1/kdeconnect/pair"))["action"])
        assertEquals(true, paired?.trusted)
      }
    } finally {
      server.stop(0)
    }
  }

  // --- per-kind push switches (API v1.27) ---------------------------------

  @Test
  public fun `parseNotifyStatus keeps the Mac's kind order and reads an older helper as no kinds`() {
    // Deliberately not alphabetical, so a parser that sorts or hashes the keys fails here.
    val healthz =
        """{"ok":true,"notify":{"configured":true,"enabled":true,"topic":"t",""" +
            """"kinds":{"questions":true,"waiting":false,"turns":false,"prs":false,""" +
            """"antigravity":false,"mac":true}}}"""
    val status = AgentClient.parseNotifyStatus(healthz)
    assertTrue(status.configured)
    assertTrue(status.enabled)
    assertEquals("t", status.topic)
    assertEquals(
        listOf("questions", "waiting", "turns", "prs", "antigravity", "mac"),
        status.kinds.keys.toList(),
    )
    assertEquals(listOf(true, false, false, false, false, true), status.kinds.values.toList())

    // An older helper sends notify without kinds: no switches, everything else unchanged.
    val old =
        AgentClient.parseNotifyStatus(
            """{"notify":{"configured":true,"enabled":false,"topic":"t"}}""")
    assertTrue(old.configured)
    assertFalse(old.enabled)
    assertTrue(old.kinds.isEmpty())

    // A v1.1 agent sends no notify at all.
    assertTrue(AgentClient.parseNotifyStatus("""{"ok":true}""").kinds.isEmpty())

    // A value that is not a boolean is dropped, not guessed at.
    val odd =
        AgentClient.parseNotifyStatus(
            """{"notify":{"configured":true,"kinds":{"turns":"yes","prs":true}}}""")
    assertEquals(mapOf("prs" to true), odd.kinds)
  }

  @Test
  public fun `notifyKindLabel gives every kind the Mac sends a plain label and falls back to the raw name`() {
    assertEquals(
        listOf("questions", "waiting", "turns", "prs", "antigravity", "mac"),
        AgentClient.NOTIFY_KIND_LABELS.keys.toList(),
    )
    assertEquals("Claude questions and screen pairing", AgentClient.notifyKindLabel("questions"))
    assertEquals("A session may be stuck waiting", AgentClient.notifyKindLabel("waiting"))
    assertEquals("A session finished a turn", AgentClient.notifyKindLabel("turns"))
    assertEquals("Pull request checks passed or failed", AgentClient.notifyKindLabel("prs"))
    assertEquals(
        "Antigravity runs from the phone finished", AgentClient.notifyKindLabel("antigravity"))
    assertEquals("Mac events (helper online, file received)", AgentClient.notifyKindLabel("mac"))
    assertEquals("calendar", AgentClient.notifyKindLabel("calendar"))
  }

  @Test
  public fun `notifySettingsBody writes enabled, partial kinds, or both, and escapes kind names`() {
    assertEquals("""{"enabled":false}""", AgentClient.notifySettingsBody(enabled = false))
    assertEquals(
        """{"kinds":{"turns":true}}""",
        AgentClient.notifySettingsBody(kinds = mapOf("turns" to true)))
    assertEquals(
        """{"enabled":true,"kinds":{"prs":false,"mac":true}}""",
        AgentClient.notifySettingsBody(
            enabled = true, kinds = linkedMapOf("prs" to false, "mac" to true)),
    )
    // A hostile name still produces valid JSON that reads back as the same name.
    val odd = "a\"b\\c\n"
    val parsed =
        JsonReader(AgentClient.notifySettingsBody(kinds = mapOf(odd to true))).readValue()
            as Map<*, *>
    assertEquals(mapOf(odd to true), parsed["kinds"])
  }

  @Test
  public fun `AgentClient setNotifyKind posts only the one kind and setNotifications only enabled`() {
    val recorded = mutableListOf<String>()
    val server = HttpServer.create(InetSocketAddress("127.0.0.1", 0), 0)

    fun parseObj(raw: String): Map<*, *> = JsonReader(raw).readValue() as Map<*, *>

    server.createContext("/v1/notify/settings") { ex ->
      assertEquals("POST", ex.requestMethod)
      assertEquals("Bearer tok", ex.requestHeaders.getFirst("Authorization"))
      val raw = ex.requestBody.readBytes().decodeToString()
      recorded += raw
      val req = parseObj(raw)
      val turns = (req["kinds"] as? Map<*, *>)?.get("turns") as? Boolean ?: false
      val enabled = req["enabled"] as? Boolean ?: true
      val reply =
          """{"configured":true,"enabled":$enabled,"topic":"t",""" +
              """"kinds":{"questions":true,"waiting":false,"turns":$turns,"prs":false,""" +
              """"antigravity":false,"mac":false}}"""
      val bytes = reply.toByteArray()
      ex.sendResponseHeaders(200, bytes.size.toLong())
      ex.responseBody.use { it.write(bytes) }
    }
    server.start()
    try {
      val client = AgentClient("http://127.0.0.1:${server.address.port}", token = "tok")
      runBlocking {
        val after = client.setNotifyKind("turns", true)
        assertEquals(mapOf("kinds" to mapOf("turns" to true)), parseObj(recorded[0]))
        assertEquals(true, after.kinds["turns"])
        assertTrue(after.enabled)
        assertEquals(
            listOf("questions", "waiting", "turns", "prs", "antigravity", "mac"),
            after.kinds.keys.toList(),
        )

        val muted = client.setNotifications(false)
        assertEquals(mapOf("enabled" to false), parseObj(recorded[1]))
        assertFalse(muted.enabled)
        // The kinds in the mute reply are parsed too, so the screen keeps them.
        assertEquals(6, muted.kinds.size)
      }
    } finally {
      server.stop(0)
    }
  }

  @Test
  public fun `RemoteState reflects ImeControl status and dispatches settings and picker actions`() {
    var currentStatus = ImeStatus(enabled = false, selected = false)
    var openedSettings = 0
    var showedPicker = 0
    val fakeIme =
        object : ImeControl {
          override fun status(): ImeStatus = currentStatus

          override fun openSettings() {
            openedSettings++
          }

          override fun showPicker() {
            showedPicker++
          }
        }
    val state =
        RemoteState(
            persistence = Persistence(InMemoryKeyValueStore()),
            scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined),
            ime = fakeIme,
        )
    assertEquals(ImeStatus(enabled = false, selected = false), state.imeStatus)

    state.openImeSettings()
    assertEquals(1, openedSettings)

    currentStatus = ImeStatus(enabled = true, selected = false)
    state.refreshImeStatus()
    assertEquals(ImeStatus(enabled = true, selected = false), state.imeStatus)

    state.showImePicker()
    assertEquals(1, showedPicker)

    currentStatus = ImeStatus(enabled = true, selected = true)
    state.refreshBridgePermissions()
    assertEquals(ImeStatus(enabled = true, selected = true), state.imeStatus)
  }

  @Test
  public fun `oMLX dashboard and AgentClient render live models stats and honest unavailable states`() {
    val server = HttpServer.create(InetSocketAddress("127.0.0.1", 0), 0)
    server.createContext("/v1/omlx") { exchange ->
      val body =
          """
          {
            "available": true,
            "reason": "",
            "endpoint": "http://127.0.0.1:8000",
            "models": [
              {"id": "mlx-community--Qwen3-32B-4bit", "model_type": "chat", "max_model_len": 65536},
              {"id": "mlx-community--Qwen3-TTS-12Hz-1.7B-Base-4bit", "model_type": "audio_tts", "max_model_len": 131072}
            ],
            "stats": {
              "requests": 18,
              "prompt_tokens": 4000,
              "completion_tokens": 1200,
              "cache_hit_rate": 0.65
            }
          }
          """
              .trimIndent()
              .toByteArray()
      exchange.sendResponseHeaders(200, body.size.toLong())
      exchange.responseBody.use { it.write(body) }
    }
    server.start()
    try {
      val client = AgentClient("http://127.0.0.1:${server.address.port}", token = "tok")
      val fetched = runBlocking { client.omlx() }
      assertTrue(fetched.available)
      assertEquals("http://127.0.0.1:8000", fetched.endpoint)
      assertEquals(2, fetched.models.size)
      assertEquals(18L, fetched.stats?.requests)

      val state = newSavedMacState()
      state.applyPollSuccess(
          AgentHost(
              hostname = "studio-mbp.local",
              model = "MacBook Pro",
              chip = "Apple M4 Max",
              cores = 16,
              memoryBytes = 64_000_000_000L,
              osVersion = "15.4",
              agentVersion = "1.31.0",
              macAddress = "10:20:30:40:50:60",
              wakeOnLan = true,
          ),
          AgentMetrics(
              cpuReady = true,
              cpuBusyPercent = 12.0,
              load1 = 1.2,
              memoryUsedBytes = 20_000_000_000L,
              memoryTotalBytes = 64_000_000_000L,
              memoryFreePercent = 68,
              batteryPresent = true,
              batteryPercent = 95,
              onAc = true,
              charging = false,
              batteryTemperatureC = 31.0,
              drawWatts = 0.0,
              systemWatts = 12.0,
              diskUsedPercent = 40.0,
              diskUsedBytes = 400_000_000_000L,
              diskAvailableBytes = 600_000_000_000L,
              diskTotalBytes = 1_000_000_000_000L,
              rxBytesPerSec = 100_000.0,
              txBytesPerSec = 50_000.0,
              throttled = false,
              cpuSpeedLimitPercent = 100,
              uptimeSeconds = 86_400L,
              unavailable = emptySet(),
              sampledAt = "2026-12-16T00:00:00Z",
          ),
      )
      state.applyEndpointReadings(
          omlx = fetched,
          tools = AgentTools(mapOf("omlx" to AgentTool(true, "/Users/dev/.omlx/bin/omlx"))),
      )
      state.openModule("omlx")
      val liveDash = state.currentModule
      assertEquals("omlx", liveDash.id)
      assertEquals("oMLX", liveDash.name)
      assertEquals("http://127.0.0.1:8000", liveDash.meta)
      assertEquals("2 models", liveDash.status)
      assertEquals("2", liveDash.metrics[0].value)
      assertEquals("1 chat · 1 audio", liveDash.metrics[0].sub)
      assertEquals("18", liveDash.metrics[1].value)
      assertEquals("5.2k tokens", liveDash.metrics[1].sub)
      assertEquals("65%", liveDash.metrics[2].value)
      assertEquals(2, liveDash.rows.size)
      assertEquals("mlx-community--Qwen3-32B-4bit", liveDash.rows[0].title)
      assertEquals("chat", liveDash.rows[0].trailing)
      assertEquals("tts", liveDash.rows[1].trailing)
      val runningRow = state.runningNow.firstOrNull { it.moduleId == "omlx" }
      assertNotNull(runningRow)
      assertEquals("oMLX", runningRow!!.title)
      assertEquals("2 models", runningRow.tag)

      // When stats.json is absent, stats tiles honestly report n/a.
      state.applyEndpointReadings(omlx = fetched.copy(stats = null))
      val noStatsDash = state.currentModule
      assertEquals("2", noStatsDash.metrics[0].value)
      assertEquals("n/a", noStatsDash.metrics[1].value)
      assertEquals("stats unavailable", noStatsDash.metrics[1].sub)
      assertEquals("n/a", noStatsDash.metrics[2].value)

      // When oMLX is unreachable, dashboard shows no source and honest reason.
      state.applyEndpointReadings(
          omlx =
              AgentOmlx(
                  available = false,
                  reason = "oMLX unreachable at http://127.0.0.1:8000",
                  endpoint = "http://127.0.0.1:8000",
                  models = emptyList(),
                  stats = null,
              ))
      val downDash = state.currentModule
      assertEquals("no source", downDash.status)
      assertEquals("n/a", downDash.metrics[0].value)
      assertTrue(downDash.lines.any { it.text.contains("oMLX unreachable") })
      assertTrue(downDash.rows.isEmpty())
    } finally {
      server.stop(0)
    }
  }

  // --- /v1/metrics: the contract with the Mac helper ----------------------
  //
  // The reply below is produced by the helper's own parsers (macagent:golden_metrics), not typed
  // in by hand. When the helper was ported to Rust it renamed or dropped half the fields the phone
  // reads, nothing failed, and the phone showed 100% memory pressure, load 0.00 and "no battery"
  // on a MacBook for seven weeks. If either side renames a field again, these fail.

  private val goldenMetrics: AgentMetrics by lazy {
    AgentClient.parseMetrics(
        readMetricsRunfile("apps/mobile/vitruvian-remote/macagent/golden_metrics.json"))
  }

  @Test
  public fun `every figure the Mac screen shows arrives under the name the helper sends`() {
    val m = goldenMetrics
    assertTrue(m.cpuReady)
    assertEquals(43.8, m.cpuBusyPercent, 0.001)
    assertEquals("load average", 9.15, m.load1, 0.001)
    assertEquals(137_438_953_472L, m.memoryTotalBytes)
    assertTrue(m.memoryUsedBytes > 0)
    assertEquals("the kernel's free figure, not 0", 89, m.memoryFreePercent)
    assertEquals(7894.38 * 1024 * 1024, m.swapUsedBytes!!.toDouble(), 1.0)
    assertTrue("a MacBook has a battery", m.batteryPresent)
    assertEquals(95, m.batteryPercent)
    assertTrue(m.onAc)
    assertFalse(m.charging)
    assertEquals(30.48, m.batteryTemperatureC!!, 0.001)
    assertEquals(0.0, m.drawWatts, 0.0)
    assertEquals(32.14, m.systemWatts!!, 0.001)
    assertEquals(87.6, m.diskUsedPercent, 0.1)
    assertEquals(118_254_776_320L, m.diskAvailableBytes)
    assertEquals(994_662_584_320L, m.diskTotalBytes)
    assertEquals("en9", m.networkInterface)
    assertEquals(73_035.5, m.rxBytesPerSec, 0.01)
    assertTrue("a 72% speed limit is throttling", m.throttled)
    assertEquals(72, m.cpuSpeedLimitPercent)
    assertEquals(276_437L, m.uptimeSeconds)
    assertTrue(m.unavailable.contains("soc_temperature_c"))
  }

  @Test
  public fun `a helper that predates the fix reads as unknown pressure, not as full`() {
    // The shape helpers up to 0.1.93 sent, captured from a MacBook on 2026-12-18.
    val old =
        """{"sampled_at":"2026-12-18T22:30:12Z","hostname":"","uptime_seconds":276437,""" +
            """"cpu":{"ready":true,"busy_percent":31.61,"load_avg_1":9.6},""" +
            """"memory":{"total_bytes":137438953472,"used_bytes":57438470144,"swap_used_bytes":0},""" +
            """"battery":{"present":false,"percent":0,"temperature_c":null},""" +
            """"disk":{"used_percent":87.6,"total_bytes":994662584320,"used_bytes":838807302144,""" +
            """"avail_bytes":118254194688},""" +
            """"network":{"interface":"en9","rx_bytes_per_sec":73035.5,"tx_bytes_per_sec":18831.7},""" +
            """"thermal":{"ready":true,"pressure":"nominal"}}"""
    val m = AgentClient.parseMetrics(old)
    assertEquals("the old spelling of the load average still reads", 9.6, m.load1, 0.001)
    assertNull("no free figure means unknown, not 0% free", m.memoryFreePercent)
    assertEquals(118_254_194_688L, m.diskAvailableBytes)
    assertEquals("en9", m.networkInterface)
    assertFalse(m.throttled)
  }

  @Test
  public fun `the power figure is this Mac's, not whichever Mac Prometheus lists first`() {
    fun series(instance: String?, value: Double) =
        AgentSeries(if (instance == null) emptyMap() else mapOf("instance" to instance), value)
    val three =
        AgentPromql(
            available = true,
            reason = "",
            resultType = "vector",
            seriesCount = 3,
            firstValue = 0.0,
            series =
                listOf(
                    series("james-mbp16", 0.0),
                    series("james-macbook-pro", 0.615),
                    series("james-mbp32", 0.042),
                ),
        )
    assertEquals(0.615, three.valueForHost("James-MacBook-Pro")!!, 0.0)
    assertEquals(0.615, three.valueForHost("james-macbook-pro.local")!!, 0.0)
    assertNull("another Mac's figure is not this one's", three.valueForHost("Studio"))
    val single = AgentPromql(true, "", "vector", 1, 1.5, listOf(series(null, 1.5)))
    assertEquals(1.5, single.valueForHost("anything")!!, 0.0)
    val otherOnly = AgentPromql(true, "", "vector", 1, 1.5, listOf(series("james-mbp32", 1.5)))
    assertNull(otherOnly.valueForHost("James-MacBook-Pro"))
  }

  private fun readMetricsRunfile(relPath: String): String {
    val direct = java.io.File(relPath)
    if (direct.exists()) return direct.readText()
    val testSrcDir = System.getenv("TEST_SRCDIR")
    if (!testSrcDir.isNullOrBlank()) {
      for (workspace in listOf("_main", "vitruvian_core", "")) {
        val candidate =
            if (workspace.isEmpty()) java.io.File(testSrcDir, relPath)
            else java.io.File(java.io.File(testSrcDir, workspace), relPath)
        if (candidate.exists()) return candidate.readText()
      }
    }
    error("Runfile not found: $relPath")
  }
}

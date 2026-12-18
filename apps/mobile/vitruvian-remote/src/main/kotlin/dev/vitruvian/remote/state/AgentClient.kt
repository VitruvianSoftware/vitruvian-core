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

import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder
import java.time.Instant
import java.time.OffsetDateTime
import java.util.Locale
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject

/**
 * One reading from the Mac agent's `GET /v1/metrics`.
 *
 * Mirrors the agent's JSON, including its honesty markers: [cpuReady] is false for the first few
 * seconds while `top` samples, and [unavailable] names every figure the agent cannot read without
 * root. A dashboard that ignores either will show a zero as if it were a measurement.
 */
public data class AgentMetrics(
    val cpuReady: Boolean,
    val cpuBusyPercent: Double,
    val load1: Double,
    val memoryUsedBytes: Long,
    val memoryTotalBytes: Long,
    /**
     * The kernel's free-memory figure (`kern.memorystatus_level`), which pressure is read from.
     * Null when the Mac helper did not send it: helpers 0.1.x before this field returned left it
     * out, and reading that as 0% free showed every Mac at 100% memory pressure.
     */
    val memoryFreePercent: Int?,
    val batteryPresent: Boolean,
    val batteryPercent: Int,
    val onAc: Boolean,
    val charging: Boolean,
    /**
     * The battery's own sensor, in Celsius. Null when macOS does not report one (API v1.5.1): the
     * agent used to send 0 for that, and the phone printed it as "battery 0°".
     */
    val batteryTemperatureC: Double?,
    /** The battery's own discharge. 0 on AC by definition, so never the headline there. */
    val drawWatts: Double,
    /** The whole Mac's draw from the adapter (v1.5.1). Null when macOS does not say. */
    val systemWatts: Double?,
    val diskUsedPercent: Double,
    val diskUsedBytes: Long,
    val diskAvailableBytes: Long,
    /** The data volume's size. 0 from an agent older than v1.5.1, which did not send it. */
    val diskTotalBytes: Long,
    val rxBytesPerSec: Double,
    val txBytesPerSec: Double,
    val throttled: Boolean,
    val cpuSpeedLimitPercent: Int,
    val uptimeSeconds: Long,
    val unavailable: Set<String>,
    val sampledAt: String = "",
    /** Swap in use. Null from a helper that does not send it, rather than a made-up 0. */
    val swapUsedBytes: Long? = null,
    /** The interface the rates are for, e.g. `en9`. Empty from a helper that does not say. */
    val networkInterface: String = "",
)

/** `GET /v1/host`: the slow-changing identity of the machine. */
public data class AgentHost(
    val hostname: String,
    val model: String,
    val chip: String,
    val cores: Int,
    val memoryBytes: Long,
    val osVersion: String,
    val agentVersion: String,
    /** en0's, so the phone can aim a Wake-on-LAN packet at a machine that is asleep. */
    val macAddress: String,
    /** `pmset womp`: whether the Mac would actually answer that packet. */
    val wakeOnLan: Boolean,
)

/** One row of `GET /v1/processes` - the top 8 by CPU. */
public data class AgentProcess(val name: String, val cpuPercent: Double, val memoryBytes: Long)

/**
 * A list the agent may not have been able to produce.
 *
 * The contract's rule carried into the type system: `available:false` arrives with a [reason], and
 * the phone must show that reason IN PLACE OF the list. An empty list rendered as an empty list
 * reads as "nothing running", which is a different claim entirely.
 */
public data class AgentList<T>(
    val available: Boolean,
    val reason: String,
    val items: List<T>,
    /** The extra word the endpoint carries: the container runtime, the kube context. */
    val detail: String = "",
)

/** One `limactl list` instance. */
/** `GET /v1/ollama`: installed models and the ones loaded right now. */
public data class AgentOllama(
    val available: Boolean,
    val reason: String,
    val models: List<AgentOllamaModel>,
    val running: List<AgentOllamaLoaded>,
)

public data class AgentOllamaModel(val name: String, val sizeBytes: Long, val modified: String)

public data class AgentOllamaLoaded(
    val name: String,
    val sizeBytes: Long,
    val processor: String,
    val context: Int,
    val until: String,
)

public data class AgentVm(
    val name: String,
    val status: String,
    val vmType: String,
    val cpus: Int,
    val memoryBytes: Long,
    val diskBytes: Long,
    val arch: String,
)

/** One `docker ps` / `podman ps` container. */
public data class AgentContainer(val name: String, val image: String, val status: String)

/** One `kubectl get nodes` node. */
public data class AgentNode(
    val name: String,
    val ready: Boolean,
    val version: String,
    val roles: List<String>,
)

/** One Claude Code session, as the agent infers it from `~/.claude/projects`. */
public data class AgentSession(val project: String, val lastActive: String, val path: String)

/** `GET /v1/sessions` - the sessions, plus the count of live `claude` processes. */
public data class AgentSessions(val sessions: List<AgentSession>, val runningProcesses: Int)

/**
 * `GET /v1/promql`, flattened.
 *
 * Deliberately not the whole Prometheus document: the panel shows what kind of result came back,
 * how many series it has and the first value, and there is nothing on this screen that could render
 * more. [available] false carries the agent's own reason, normally "not configured".
 */
public data class AgentPromql(
    val available: Boolean,
    val reason: String,
    val resultType: String,
    val seriesCount: Int,
    val firstValue: Double?,
    /** Every series in an instant-vector reply: its labels and newest value. */
    val series: List<AgentSeries> = emptyList(),
)

public data class AgentSeries(val labels: Map<String, String>, val value: Double?)

/**
 * The value of the series that belongs to the Mac named [hostname], matched on its `instance` label
 * the way `tools/ops/macos-power-agent` writes it (lower case, no `.local`).
 *
 * One Prometheus holds every Mac's power figures, so "the first series" is whichever Mac sorts
 * first, not the one on screen. Null when several Macs report and none is this one. A single series
 * with no `instance` label is taken as this Mac's: that is a Prometheus only it writes to.
 */
public fun AgentPromql.valueForHost(hostname: String): Double? {
  fun norm(name: String): String = name.trim().lowercase().removeSuffix(".local")
  val want = norm(hostname)
  if (want.isNotEmpty()) {
    series
        .firstOrNull { norm(it.labels["instance"].orEmpty()) == want }
        ?.let {
          return it.value
        }
  }
  val only = series.singleOrNull() ?: return null
  return if (only.labels["instance"].isNullOrBlank()) only.value else null
}

/** `GET /v1/tools`: which programs the Mac has. */
public data class AgentTools(val tools: Map<String, AgentTool>)

public data class AgentTool(val available: Boolean, val path: String)

/** `GET /v1/antigravity`. */
public data class AgentAntigravity(
    val available: Boolean,
    val reason: String,
    val version: String,
    val models: List<Pair<String, String>>,
    val agents: List<String>,
)

/** `POST /v1/exec`. A non-zero [exitCode] is an ordinary 200, not an error. */
public data class AgentExec(
    val exitCode: Int,
    val stdout: String,
    val stderr: String,
    val durationMs: Int,
    val truncated: Boolean,
)

/** What `POST /v1/exec` should run it as - the contract's four `kind` values. */
public enum class ExecKind(public val wire: String) {
  Shell("shell"),
  AppleScript("applescript"),
  Shortcut("shortcut"),
  Claude("claude"),
}

/**
 * 401 or 403 from an act endpoint: this phone is not paired, or its token is wrong.
 *
 * Its own type because it is the one failure with a remedy the user can act on. Every other network
 * error means "the Mac is not answering"; this one means "pair, and it will".
 */
public class AgentAuthException(message: String) : RuntimeException(message)

/**
 * 503 from an endpoint the Mac itself cannot serve, with the Mac's own reason.
 *
 * `/v1/screen` without Screen Recording is the case that motivated it: the agent is healthy, the
 * phone is paired, and the answer is still no. The remedy is a macOS privacy setting, and the only
 * way the user can learn that is for [reason] to reach the screen verbatim.
 */
public class AgentUnavailableException(public val reason: String) : RuntimeException(reason)

/**
 * 404 from an endpoint.
 *
 * Its own type because two different answers share the code and both matter: an agent older than
 * the endpoint (the feature is not there, so hide it and say "update the agent"), and an id the
 * agent no longer holds (a Claude prompt already answered on the Mac, or expired). Either is a fact
 * about the Mac, not a network failure, and an `IllegalStateException` could not be told apart from
 * one.
 */
public class AgentNotFoundException(message: String) : RuntimeException(message)

/**
 * Any other non-200, with the agent's own `error` text kept apart in [detail].
 *
 * An `IllegalStateException` as before, so nothing that caught one changes; the difference is that
 * a caller who needs the Mac's words verbatim -- the Claude hook toggle, whose 500 says what is
 * wrong with `settings.json` -- no longer has to peel "agent: " off the message.
 */
public class AgentRequestException(
    public val status: Int,
    public val detail: String,
    message: String
) : IllegalStateException(message)

// --- v1.2 ---------------------------------------------------------------

/** One streamed line: which pipe it came from, and the text. */
public data class ExecLine(val stream: String, val text: String)

/** How a streamed exec ended. Lines were delivered as they arrived, so none are repeated here. */
public data class ExecResult(
    val exitCode: Int,
    val durationMs: Int,
    /** True when the phone hung up: the agent killed the process, and there is no exit code. */
    val cancelled: Boolean = false,
)

/**
 * The phone's end of a streaming exec, held so it can be hung up.
 *
 * Cancellation IS closing the connection -- the agent kills the process group when the client
 * disconnects -- so Stop has to reach the socket from the main thread while an IO thread is blocked
 * reading it. `disconnect()` is the one call that unblocks that read.
 */
public class ExecStreamHandle {
  @Volatile private var connection: HttpURLConnection? = null

  @Volatile
  public var cancelled: Boolean = false
    private set

  internal fun attach(conn: HttpURLConnection) {
    connection = conn
    // Stop pressed between the request being built and the socket opening:
    // without this the command would run to completion unattended.
    if (cancelled) runCatching { conn.disconnect() }
  }

  /** Hangs up. Safe from any thread, and safe to call twice. */
  public fun cancel() {
    cancelled = true
    runCatching { connection?.disconnect() }
  }
}

/** One Claude Code session as `/v1/claude/sessions` infers it. [state] is the agent's heuristic. */
public data class AgentClaudeSession(
    val sessionId: String,
    val project: String,
    val cwd: String,
    val path: String,
    val lastActive: String,
    val state: String,
    val lastRole: String,
    val lastText: String,
    val lastTool: String,
)

/** `POST /v1/claude/permissions/enabled`: the hook's state after the change, and the file. */
public data class AgentClaudeHook(val enabled: Boolean, val settingsPath: String)

/** One Antigravity conversation from `/v1/antigravity/sessions` (API v1.7), newest first. */
public data class AgentAntigravitySession(
    val id: String,
    val title: String,
    val preview: String,
    /** The basename of the conversation's first workspace. */
    val project: String,
    val steps: Int,
    val updatedAt: String,
    /** `working`, `idle` or `killed` -- the agent's reading. */
    val state: String,
)

/** `GET /v1/antigravity/sessions`: [available] false carries the agent's reason. */
public data class AgentAntigravitySessions(
    val available: Boolean,
    val reason: String,
    val sessions: List<AgentAntigravitySession>,
)

/** One open pull request from `/v1/prs`, with its check counts already summed by the agent. */
public data class AgentPr(
    val repo: String,
    val number: Int,
    val title: String,
    val url: String,
    val author: String,
    val isDraft: Boolean,
    val headRef: String,
    val baseRef: String,
    val mergeState: String,
    val reviewDecision: String,
    val checksSuccess: Int,
    val checksFailure: Int,
    val checksPending: Int,
    val checksSkipped: Int,
    val autoMerge: Boolean,
    val updatedAt: String,
)

/** One ArgoCD Application from `/v1/argocd`. */
public data class AgentArgoApp(
    val name: String,
    val namespace: String,
    val project: String,
    val sync: String,
    val health: String,
    val revision: String,
    val lastSynced: String,
    val message: String,
)

/** `{ok, output}` -- what the PR and ArgoCD act endpoints reply with. */
public data class AgentActionResult(val ok: Boolean, val output: String)

/** `/v1/speaker`: what the Mac's Vitruvian Speaker app is doing, from its own config file. */
public data class AgentVitruvianSpeaker(
    val available: Boolean,
    val reason: String,
    val installed: Boolean,
    val appRunning: Boolean,
    val signedIn: Boolean,
    val enabled: Boolean,
    val defaultTarget: String,
    /** `headline`, `summary` or `full`. */
    val speechLength: String,
    /** Vitruvian Speaker pauses what the Mac is playing while it announces. */
    val pauseMedia: Boolean,
    /** Seconds after the estimated end of an announcement before resuming. */
    val pauseMediaExtraSeconds: Double,
    /** Set the speaker to [announceVolume] % for each announcement, then put it back. */
    val announceVolumeEnabled: Boolean,
    val announceVolume: Int,
    /**
     * The two outputs (agent v1.8): the Google Home speaker and this Mac. Null from an older agent,
     * which cannot switch them -- the dashboard then hides the switches rather than guessing.
     */
    val speakHome: Boolean?,
    val speakLocal: Boolean?,
    /** The Mac's voice, chosen on the Mac: its identifier and a name for people ("Aaron"). */
    val localVoice: String,
    val localVoiceName: String,
    val structureName: String,
    val quietHoursEnabled: Boolean,
    val quietHoursStart: String = VitruvianSpeakerWire.DEFAULT_QUIET_START,
    val quietHoursEnd: String = VitruvianSpeakerWire.DEFAULT_QUIET_END,
    val snoozeUntil: String? = null,
    val targets: List<AgentSpeakerTarget>,
    val last: AgentLastBroadcast?,
    /**
     * Which senders are spoken (agent v1.10, Vitruvian Speaker 1.23), each under [enabled]: the two
     * coding agents, then the chat apps Vitruvian Speaker watches. Null from an older agent, which
     * cannot switch them -- the dashboard then hides the switches rather than guessing.
     */
    val announceClaudeCode: Boolean? = null,
    val announceAntigravity: Boolean? = null,
    val announceOpenCode: Boolean? = null,
    val announceCodex: Boolean? = null,
    val slackEnabled: Boolean? = null,
    val googleChatEnabled: Boolean? = null,
    val beeperEnabled: Boolean? = null,
    /** The newest few broadcasts, newest first (agent v1.10); empty from an older agent. */
    val recent: List<AgentLastBroadcast> = emptyList(),
    /** Local voice engine (`apple` or `gemini`, agent v1.11+). */
    val localEngine: String = "apple",
    /** Prebuilt Gemini voice name (`Kore`, `Puck`, ..., agent v1.11+). */
    val geminiVoice: String = "Kore",
    /** Whether a Gemini API key is saved in `secrets.json` on the Mac (agent v1.11+). */
    val hasGeminiKey: Boolean = false,
    /** Announcement rewrite style (`verbatim`, `plain`, `briefing`, `casual`, agent v1.11+). */
    val announcementStyle: String = "verbatim",
    /** Model used for announcement style rewriting (`apple` or `gemini`, agent v1.11+). */
    val styleModel: String = "apple",
    /**
     * Which Vitruvian Speaker distribution is active on the Mac (`app` or `extension`, agent
     * v1.11+).
     */
    val activeDoor: String = "app",
    /** Whether `Vitruvian Speaker.app` is installed on the Mac; null from an older agent. */
    val appInstalled: Boolean? = null,
    /** Whether a Vitruvian Speaker extension that runs alone is installed on the Mac. */
    val extensionInstalled: Boolean = false,
    /**
     * Whether the active Vitruvian Speaker owner process is currently running; null from an older
     * agent.
     */
    val ownerRunning: Boolean? = null,
    /**
     * Whether Vitruvian Speaker's `--state` carried a non-empty `settings[]` catalog for generic
     * `settings` updates; false on older agents or empty catalogs.
     */
    val genericSettings: Boolean = false,
    /** Which Beeper messages are spoken (`direct_and_mentions` or `all`, agent v1.11+). */
    val beeperAnnounce: String = "direct_and_mentions",
    /** Whether messages sent by the user's own account are skipped (agent v1.11+). */
    val muteOwnMessages: Boolean? = null,
    /** Discovered Beeper networks merged with `beeper_muted_networks` (agent v1.11+). */
    val beeperNetworks: List<AgentBeeperNetwork> = emptyList(),
    /** Whether announcements are spoken on this phone over the phone bridge (agent v1.12+). */
    val speakPhone: Boolean? = null,
    /** Whether phone announcements pause media playing on the phone (agent v1.12+). */
    val phonePauseMedia: Boolean = false,
    /** Whether phone announcements only play when headphones are connected (agent v1.12+). */
    val phoneHeadphonesOnly: Boolean = false,
    /** Whether the Mac agent currently sees an active phone bridge link (agent v1.12+). */
    val phoneConnected: Boolean = false,
    /** Google Home plays the selected Gemini voice cast to it, not its own cloud voice. */
    val homeCastVoice: Boolean = false,
    /** Cloned voices on the Mac; each id is a valid [geminiVoice]. */
    val customVoices: List<AgentCustomVoice> = emptyList(),
    /** The instruction used when [announcementStyle] is `custom`; set on the Mac. */
    val customStylePrompt: String = "",
    val quietHoursActive: Boolean = false,
    val availableVoices: List<AgentVoice> = emptyList(),
    val structureId: String = "",
    val homes: List<AgentHome> = emptyList(),
    val accountEmail: String = "",
    val hasOAuthClient: Boolean = false,
    val hasAntigravityTokens: Boolean = false,
    val monitorRunning: Boolean = false,
    val lastPollAt: String = "",
    val slackIdentity: String = "",
    val activeGoogleChatBackend: String = "",
    val chatRuntimeError: String = "",
    val hasSlackToken: Boolean = false,
    val hasBeeperToken: Boolean = false,
    val hasChatAccess: Boolean = false,
    val hasGoogleChatToken: Boolean = hasChatAccess,
    val gwsInstalled: Boolean = false,
    val gwsAccount: String = "",
    val googleChatSource: String = "auto",
    val pollInterval: Int = VitruvianSpeakerWire.DEFAULT_POLL_INTERVAL,
    val agents: List<AgentHookStatus> = emptyList(),
    val legacyLaunchAgent: Boolean = false,
    val customOAuthClientId: String = "",
    val hasCustomOAuthSecret: Boolean = false,
    val vitruvianSpeakerVersion: String = "",
    /** Courier's switch, as Beeper's; null from an older agent, which does not know Courier. */
    val courierEnabled: Boolean? = null,
    /** Whether announcements say who they are from: `off`, `app` or `app_and_session`. */
    val announceSource: String = "off",
    /** Which Courier messages are spoken (`direct_and_mentions` or `all`). */
    val courierAnnounce: String = "direct_and_mentions",
    /** Courier's networks merged with `courier_muted_networks` and `courier_read_anyway`. */
    val courierNetworks: List<AgentBeeperNetwork> = emptyList(),
    /** Whether a Courier token is saved on the Mac; the token never comes to the phone. */
    val hasCourierToken: Boolean = false,
    /** The running monitor has listed Beeper's (Courier's) networks; null from an older agent. */
    val beeperNetworksListed: Boolean? = null,
    val courierNetworksListed: Boolean? = null,
    val catalog: VitruvianSpeakerCatalog = VitruvianSpeakerCatalog(),
    val outputsLabel: String? = null,
    val outputsFooter: String? = null,
)

/**
 * `/v1/speaker/volume`: the default speaker's volume as Vitruvian Speaker reads it from Google.
 * [online] false means [percent] is only the last level the speaker had.
 */
public data class AgentSpeakerVolume(
    val available: Boolean,
    val reason: String,
    val speaker: String,
    val percent: Int,
    val muted: Boolean,
    val online: Boolean,
)

public data class AgentSpeakerTarget(
    val key: String,
    val name: String,
    val room: String,
    val type: String,
    val selected: Boolean,
    val displayLine: String = "",
)

/** Whether the agent has somewhere to publish notifications, from `/healthz`. */
public data class AgentNotifyStatus(
    val configured: Boolean,
    val topic: String,
    /**
     * The mute switch. Separate from [configured] because the two answer different questions:
     * [configured] is "could the Mac ever push", [enabled] is "is it wanted right now". Muting must
     * not read on screen as an agent with missing flags.
     */
    val enabled: Boolean = true,
    /**
     * The per-kind switches (API v1.27), kind name to on/off, in the order the Mac sent them --
     * which is the order its settings list them in, so the phone shows them the same way. Empty
     * from an older helper, which has no per-kind switches to show.
     */
    val kinds: Map<String, Boolean> = emptyMap(),
)

/**
 * `GET /v1/phone`: what the Mac agent believes about the phone bridge.
 *
 * [trustUntil] is null when the phone last reported a closed window, which is also what an agent
 * that has never heard from a phone reports -- the two are the same claim from the Mac's side.
 */
public data class AgentPhoneLink(
    val connected: Boolean,
    val since: String,
    val model: String,
    val tools: List<String>,
    val trustUntil: String?,
)

/**
 * The phone's side of the read-only agent.
 *
 * Deliberately the platform's own `HttpURLConnection` and `org.json`: two GETs returning small
 * documents do not justify a client library, and this app has no network dependency today.
 * Everything runs on the IO dispatcher; the timeouts are short because a stalled read must show up
 * as "unreachable" within a couple of seconds, not hang a dashboard.
 */
public class AgentClient(
    baseUrl: String,
    private val token: String = "",
    lanBaseUrl: String? = null,
) {
  private val primaryBase = normalize(baseUrl)
  private val lanBase =
      lanBaseUrl?.trim()?.takeIf { it.isNotBlank() }?.let(::normalize)?.takeIf { it != primaryBase }

  // --- read: no auth, the tailnet is the boundary -----------------------

  public suspend fun metrics(): AgentMetrics =
      withContext(Dispatchers.IO) { parseMetrics(get("/v1/metrics")) }

  public suspend fun host(): AgentHost = withContext(Dispatchers.IO) { parseHost(get("/v1/host")) }

  public suspend fun processes(): List<AgentProcess> =
      withContext(Dispatchers.IO) { parseProcesses(get("/v1/processes")) }

  public suspend fun tools(): AgentTools =
      withContext(Dispatchers.IO) { parseTools(get("/v1/tools")) }

  public suspend fun antigravity(): AgentAntigravity =
      withContext(Dispatchers.IO) { parseAntigravity(get("/v1/antigravity")) }

  public suspend fun ollama(): AgentOllama =
      withContext(Dispatchers.IO) { parseOllama(get("/v1/ollama")) }

  public suspend fun omlx(): AgentOmlx = withContext(Dispatchers.IO) { parseOmlx(get("/v1/omlx")) }

  public suspend fun vms(): AgentList<AgentVm> =
      withContext(Dispatchers.IO) { parseVms(get("/v1/vms")) }

  public suspend fun containers(): AgentList<AgentContainer> =
      withContext(Dispatchers.IO) { parseContainers(get("/v1/containers")) }

  public suspend fun k8s(): AgentList<AgentNode> =
      withContext(Dispatchers.IO) { parseK8s(get("/v1/k8s")) }

  public suspend fun audio(): AgentAudio =
      withContext(Dispatchers.IO) { parseAudio(get("/v1/audio")) }

  public suspend fun sessions(): AgentSessions =
      withContext(Dispatchers.IO) { parseSessions(get("/v1/sessions")) }

  public suspend fun promql(query: String): AgentPromql =
      withContext(Dispatchers.IO) {
        parsePromql(get("/v1/promql?q=" + URLEncoder.encode(query, "UTF-8")))
      }

  /** Whether the agent answers at all. What the phone waits on after a Wake-on-LAN. */
  public suspend fun healthy(): Boolean =
      withContext(Dispatchers.IO) { runCatching { get("/healthz") }.isSuccess }

  // --- pairing ----------------------------------------------------------

  /**
   * One pairing attempt. The token, or null when the Mac has no matching code.
   *
   * A 403 here is the ordinary case rather than a failure: it means nobody has run the agent's
   * `pair` subcommand yet, and the phone will simply ask again on the next tick.
   */
  public suspend fun pair(code: String): String? =
      withContext(Dispatchers.IO) {
        val body = JSONObject().put("code", code.filterNot { it.isWhitespace() }).toString()
        try {
          JSONObject(post("/v1/pair", body, authenticated = false)).optString("token").ifBlank {
            null
          }
        } catch (_: AgentAuthException) {
          null
        }
      }

  // --- act: bearer token ------------------------------------------------

  public suspend fun exec(kind: ExecKind, command: String, timeoutSeconds: Int = 0): AgentExec =
      withContext(Dispatchers.IO) {
        val body =
            JSONObject().put("kind", kind.wire).put("command", command).apply {
              if (timeoutSeconds > 0) put("timeout_seconds", timeoutSeconds)
            }
        parseExec(
            post("/v1/exec", body.toString(), readTimeoutMs = execReadTimeout(timeoutSeconds)))
      }

  public suspend fun clipboard(): String =
      withContext(Dispatchers.IO) { JSONObject(get("/v1/clipboard")).optString("text") }

  public suspend fun setClipboard(text: String) {
    withContext(Dispatchers.IO) { post("/v1/clipboard", JSONObject().put("text", text).toString()) }
  }

  public suspend fun clipboardImage(): ClipboardImage? =
      withContext(Dispatchers.IO) {
        val raw = get("/v1/clipboard/image", readTimeoutMs = SHARE_TRANSFER_TIMEOUT_MS)
        if (raw.isBlank()) return@withContext null
        val o = JSONObject(raw)
        val mime = o.optString("mime").trim()
        val b64 = o.optString("base64").trim()
        if (mime.isEmpty() || b64.isEmpty()) return@withContext null
        val bytes = android.util.Base64.decode(b64, android.util.Base64.DEFAULT)
        val validMime =
            ContinuityPolicy.validateImageBytes(mime, bytes).getOrNull() ?: return@withContext null
        ClipboardImage(validMime, bytes)
      }

  public suspend fun setClipboardImage(mime: String, bytes: ByteArray) {
    withContext(Dispatchers.IO) {
      val b64 = android.util.Base64.encodeToString(bytes, android.util.Base64.NO_WRAP)
      val body =
          JSONObject()
              .put("mime", mime)
              .put("base64", b64)
              .put("sha256", ContinuityPolicy.sha256Hex(bytes))
              .toString()
      post("/v1/clipboard/image", body, readTimeoutMs = SHARE_TRANSFER_TIMEOUT_MS)
    }
  }

  // --- KDE Connect Slice 1: Core Daily Continuity -----------------------

  public data class ShareFileResult(
      val path: String,
      val filename: String,
      val bytes: Long,
      val sha256: String,
  )

  public data class DownloadedShare(
      val bytes: Long,
      val sha256: String,
      val expectedSha256: String,
  )

  public suspend fun pingMac(message: String = ""): Unit =
      withContext<Unit>(Dispatchers.IO) {
        val body = JSONObject().apply { if (message.isNotBlank()) put("message", message) }
        post("/v1/ping", body.toString(), readTimeoutMs = ACTION_TIMEOUT_MS)
      }

  public suspend fun findMac(action: String = "start", message: String = ""): Boolean =
      withContext(Dispatchers.IO) {
        val body =
            JSONObject().put("action", action).apply {
              if (message.isNotBlank()) put("message", message)
            }
        JSONObject(post("/v1/find-mac", body.toString(), readTimeoutMs = ACTION_TIMEOUT_MS))
            .optBoolean("ringing", action == "start")
      }

  public suspend fun shareUrl(url: String, title: String = ""): Unit =
      withContext<Unit>(Dispatchers.IO) {
        val body =
            JSONObject().put("url", url).apply { if (title.isNotBlank()) put("title", title) }
        post("/v1/share/url", body.toString(), readTimeoutMs = ACTION_TIMEOUT_MS)
      }

  public suspend fun shareFile(
      filename: String,
      contentLength: Long,
      openStream: () -> java.io.InputStream?,
      onProgress: (Long, Long) -> Unit = { _, _ -> },
  ): ShareFileResult =
      withContext(Dispatchers.IO) {
        val path = "/v1/share/file"
        val conn = URL(activeBaseUrl() + path).openConnection() as HttpURLConnection
        try {
          conn.connectTimeout = CONNECT_TIMEOUT_MS
          conn.readTimeout = SHARE_TRANSFER_TIMEOUT_MS
          conn.requestMethod = "POST"
          conn.doOutput = true
          conn.setRequestProperty("Accept", "application/json")
          conn.setRequestProperty("Content-Type", "application/octet-stream")
          conn.setRequestProperty("X-File-Name", filename)
          if (token.isNotBlank()) conn.setRequestProperty("Authorization", "Bearer $token")
          if (contentLength >= 0L) {
            conn.setFixedLengthStreamingMode(contentLength)
          } else {
            conn.setChunkedStreamingMode(SHARE_CHUNK_BYTES)
          }
          val input =
              openStream() ?: throw java.io.IOException("Could not open selected file for reading.")
          var sent = 0L
          input.use { src ->
            conn.outputStream.use { dst ->
              val buf = ByteArray(SHARE_CHUNK_BYTES)
              while (true) {
                val read = src.read(buf)
                if (read < 0) break
                sent += read
                if (sent > ContinuityPolicy.MAX_SHARE_FILE_BYTES) {
                  throw IllegalArgumentException("File exceeds 256 MiB maximum share size.")
                }
                dst.write(buf, 0, read)
                onProgress(sent, contentLength)
              }
              dst.flush()
            }
          }
          raiseFor(conn, path)
          val text = conn.inputStream.bufferedReader().use { it.readText() }
          val o = JSONObject(text)
          ShareFileResult(
              path = o.optString("path"),
              filename = o.optString("filename", filename),
              bytes = o.optLong("bytes", sent),
              sha256 = o.optString("sha256"),
          )
        } finally {
          conn.disconnect()
        }
      }

  public suspend fun downloadStagedShare(
      downloadPath: String,
      outStream: java.io.OutputStream,
      maxBytes: Long = ContinuityPolicy.MAX_SHARE_FILE_BYTES,
  ): DownloadedShare =
      withContext(Dispatchers.IO) {
        val cleanPath = if (downloadPath.startsWith("/")) downloadPath else "/$downloadPath"
        val conn = URL(activeBaseUrl() + cleanPath).openConnection() as HttpURLConnection
        try {
          conn.connectTimeout = CONNECT_TIMEOUT_MS
          conn.readTimeout = SHARE_TRANSFER_TIMEOUT_MS
          conn.requestMethod = "GET"
          if (token.isNotBlank()) conn.setRequestProperty("Authorization", "Bearer $token")
          raiseFor(conn, cleanPath)
          val declared = conn.contentLengthLong
          if (declared > maxBytes) {
            throw IllegalArgumentException("File exceeds 256 MiB maximum size.")
          }
          val expectedSha = conn.getHeaderField("X-Share-Sha256").orEmpty()
          val digest = java.security.MessageDigest.getInstance("SHA-256")
          var total = 0L
          conn.inputStream.use { src ->
            val buf = ByteArray(SHARE_CHUNK_BYTES)
            while (true) {
              val read = src.read(buf)
              if (read < 0) break
              total += read
              if (total > maxBytes) {
                throw IllegalArgumentException("File exceeds 256 MiB maximum size.")
              }
              digest.update(buf, 0, read)
              outStream.write(buf, 0, read)
            }
            outStream.flush()
          }
          val actualSha =
              digest.digest().joinToString("") { b -> "%02x".format(b.toInt() and 0xff) }
          DownloadedShare(bytes = total, sha256 = actualSha, expectedSha256 = expectedSha)
        } finally {
          conn.disconnect()
        }
      }

  public suspend fun pushTelemetry(snapshot: ContinuityPolicy.TelemetrySnapshot): Unit =
      withContext<Unit>(Dispatchers.IO) {
        val body = JSONObject()
        snapshot.batteryPercent?.let { pct ->
          body.put(
              "battery",
              JSONObject().put("percent", pct).put("charging", snapshot.charging),
          )
        }
        val connObj =
            JSONObject().put("type", snapshot.networkType).apply {
              if (snapshot.networkName.isNotBlank()) put("name", snapshot.networkName)
              snapshot.signalLevel?.let { put("signal_level", it) }
              snapshot.metered?.let { put("metered", it) }
            }
        body.put("connectivity", connObj)
        post("/v1/phone/telemetry", body.toString(), readTimeoutMs = ACTION_TIMEOUT_MS)
      }

  public suspend fun pushPhoneEvents(events: JSONArray): Unit =
      withContext<Unit>(Dispatchers.IO) {
        val body = JSONObject().put("events", events).toString()
        post("/v1/phone/events", body, readTimeoutMs = ACTION_TIMEOUT_MS)
      }

  public suspend fun subscribeEvents(
      handle: ExecStreamHandle = ExecStreamHandle(),
      onEvent: (SseEvent) -> Unit,
  ): Unit =
      withContext(Dispatchers.IO) {
        val conn = URL(activeBaseUrl() + "/v1/events").openConnection() as HttpURLConnection
        handle.attach(conn)
        val parser = SseParser()
        try {
          conn.connectTimeout = CONNECT_TIMEOUT_MS
          conn.readTimeout = 0
          conn.requestMethod = "GET"
          conn.setRequestProperty("Accept", "text/event-stream")
          if (token.isNotBlank()) conn.setRequestProperty("Authorization", "Bearer $token")
          raiseFor(conn, "/v1/events")
          conn.inputStream.reader(Charsets.UTF_8).use { reader ->
            val buffer = CharArray(STREAM_BUFFER)
            while (true) {
              val read = reader.read(buffer)
              if (read < 0) break
              parser.feed(String(buffer, 0, read), onEvent)
            }
          }
          parser.close(onEvent)
        } catch (e: java.io.IOException) {
          if (!handle.cancelled) throw e
        } finally {
          conn.disconnect()
        }
      }

  public suspend fun setVolume(percent: Int): AgentAudio = setAudio(volumePercent = percent)

  public suspend fun setAudio(volumePercent: Int? = null, muted: Boolean? = null): AgentAudio =
      withContext(Dispatchers.IO) {
        val body = Slice3Wire.encodeAudioBody(volumePercent = volumePercent, muted = muted)
        parseAudio(post("/v1/audio", body))
      }

  public suspend fun setAudioDevice(id: String): AgentAudio =
      withContext(Dispatchers.IO) {
        parseAudio(post("/v1/audio/device", Slice3Wire.encodeAudioDeviceBody(id)))
      }

  public suspend fun media(): AgentMediaState =
      withContext(Dispatchers.IO) { parseMedia(get("/v1/media")) }

  public suspend fun mediaControl(
      action: String,
      player: String? = null,
      positionMs: Long? = null,
  ): AgentMediaState =
      withContext(Dispatchers.IO) {
        val body =
            Slice3Wire.encodeMediaControlBody(
                action = action,
                player = player,
                positionMs = positionMs,
            )
        parseMedia(post("/v1/media/control", body))
      }

  public suspend fun inhibit(): AgentInhibitState =
      withContext(Dispatchers.IO) { parseInhibit(get("/v1/inhibit")) }

  public suspend fun setInhibit(
      enabled: Boolean,
      reason: String = "vitruvian-remote",
      ttlSeconds: Int? = null,
  ): AgentInhibitState =
      withContext(Dispatchers.IO) {
        val body =
            Slice3Wire.encodeInhibitBody(
                enabled = enabled,
                reason = reason,
                ttlSeconds = ttlSeconds,
            )
        parseInhibit(post("/v1/inhibit", body))
      }

  public suspend fun presenter(
      action: String,
      x: Float? = null,
      y: Float? = null,
      dx: Float? = null,
      dy: Float? = null,
  ): AgentPresenterState =
      withContext(Dispatchers.IO) {
        val body = Slice3Wire.encodePresenterBody(action = action, x = x, y = y, dx = dx, dy = dy)
        parsePresenter(post("/v1/presenter", body))
      }

  public suspend fun pauseMusic(): AgentPauseMusicState =
      withContext(Dispatchers.IO) { parsePauseMusic(get("/v1/pausemusic")) }

  public suspend fun setPauseMusic(
      enabled: Boolean? = null,
      resumeAfterCall: Boolean? = null,
  ): AgentPauseMusicState =
      withContext(Dispatchers.IO) {
        val body =
            Slice3Wire.encodePauseMusicBody(enabled = enabled, resumeAfterCall = resumeAfterCall)
        parsePauseMusic(post("/v1/pausemusic", body))
      }

  public suspend fun inputPointer(
      dx: Float? = null,
      dy: Float? = null,
      scrollDx: Float? = null,
      scrollDy: Float? = null,
      button: String? = null,
      action: String? = null,
  ) {
    withContext(Dispatchers.IO) {
      val body =
          Slice4Wire.encodeInputPointerBody(
              dx = dx,
              dy = dy,
              scrollDx = scrollDx,
              scrollDy = scrollDy,
              button = button,
              action = action,
          )
      post("/v1/input/pointer", body)
    }
  }

  public suspend fun inputText(text: String) {
    withContext(Dispatchers.IO) {
      val body = Slice4Wire.encodeInputTextBody(text)
      post("/v1/input/text", body)
    }
  }

  public suspend fun inputKey(key: String, modifiers: List<String> = emptyList()) {
    withContext(Dispatchers.IO) {
      val body = Slice4Wire.encodeInputKeyBody(key = key, modifiers = modifiers)
      post("/v1/input/key", body)
    }
  }

  public suspend fun commands(): AgentCommandsState =
      withContext(Dispatchers.IO) { parseCommands(get("/v1/commands")) }

  public suspend fun runConfiguredCommand(id: String): AgentCommandRunResult =
      withContext(Dispatchers.IO) {
        val body = Slice4Wire.encodeCommandRunBody(id)
        parseCommandRunResult(
            post("/v1/commands/run", body, readTimeoutMs = LONG_ACTION_TIMEOUT_MS))
      }

  public suspend fun kdePeers(): AgentKdePeersState =
      withContext(Dispatchers.IO) { parseKdePeers(get("/v1/kdeconnect/peers")) }

  public suspend fun kdePair(deviceId: String, action: String): AgentKdePeer? =
      withContext(Dispatchers.IO) {
        val body = Slice4Wire.encodeKdePairBody(deviceId = deviceId, action = action)
        parseKdePairResult(post("/v1/kdeconnect/pair", body))
      }

  public suspend fun power(action: String) {
    withContext(Dispatchers.IO) { post("/v1/power", JSONObject().put("action", action).toString()) }
  }

  // --- v1.2 read --------------------------------------------------------

  public suspend fun claudeSessions(): List<AgentClaudeSession> =
      withContext(Dispatchers.IO) { parseClaudeSessions(get("/v1/claude/sessions")) }

  public suspend fun prs(): AgentList<AgentPr> =
      withContext(Dispatchers.IO) { parsePrs(get("/v1/prs")) }

  public suspend fun argocd(): AgentList<AgentArgoApp> =
      withContext(Dispatchers.IO) { parseArgo(get("/v1/argocd")) }

  /** Whether the agent can publish notifications at all, and where. From `/healthz`. */
  public suspend fun notifyStatus(): AgentNotifyStatus =
      withContext(Dispatchers.IO) { parseNotifyStatus(get("/healthz")) }

  // --- v1.2 act ---------------------------------------------------------

  /** Resumes a Claude Code session with one more prompt. Replies in the `/v1/exec` shape. */
  public suspend fun claudeResume(sessionId: String, prompt: String): AgentExec =
      withContext(Dispatchers.IO) {
        val body = JSONObject().put("session_id", sessionId).put("prompt", prompt).toString()
        parseExec(post("/v1/claude/resume", body, readTimeoutMs = RESUME_TIMEOUT_MS))
      }

  /** `approve`, `merge`, `auto_merge` or `ready`. Anything else is a 400 from the agent. */
  public suspend fun prAction(repo: String, number: Int, action: String): AgentActionResult =
      withContext(Dispatchers.IO) {
        val body =
            JSONObject().put("repo", repo).put("number", number).put("action", action).toString()
        parseAction(post("/v1/prs/action", body, readTimeoutMs = ACTION_TIMEOUT_MS))
      }

  public suspend fun argoSync(name: String, namespace: String): AgentActionResult =
      withContext(Dispatchers.IO) {
        val body = JSONObject().put("name", name).put("namespace", namespace).toString()
        parseAction(post("/v1/argocd/sync", body, readTimeoutMs = ACTION_TIMEOUT_MS))
      }

  public suspend fun notifyTest(): Unit =
      withContext<Unit>(Dispatchers.IO) { post("/v1/notify/test", "{}") }

  // --- v1.6: Claude Code permission prompts -------------------------------

  /**
   * Installs (or removes) the agent's PermissionRequest hook in Claude Code's settings on the Mac.
   *
   * The reply is what the Mac now holds. A 500 is the Mac refusing for a reason worth reading --
   * `settings.json` is not valid JSON, say -- and arrives as [AgentRequestException] with that
   * text, so the screen can print it as the Mac wrote it.
   */
  public suspend fun setClaudePermissionsEnabled(on: Boolean): AgentClaudeHook =
      withContext(Dispatchers.IO) {
        val body = JSONObject().put("enabled", on).toString()
        val o = JSONObject(post("/v1/claude/permissions/enabled", body))
        AgentClaudeHook(o.optBoolean("enabled", false), o.optString("settings_path"))
      }

  // --- v1.13: every Claude question, as an A2UI screen ----------------------

  /**
   * Every question the Mac holds for this phone -- permissions, multiple choice, plans and MCP
   * forms -- each with its screen. Act tier. Throws [AgentNotFoundException] on a Mac helper older
   * than v1.13, which has only [claudePermissions]. Asking at all tells the Mac this phone draws
   * A2UI, so it starts holding the other kinds for it too.
   */
  public suspend fun claudeQuestions(): ClaudeQuestions =
      withContext(Dispatchers.IO) { ClaudeQuestionsWire.parse(get("/v1/claude/questions")) }

  /**
   * Sends the tapped button's action and what was filled in. The Mac checks it against its own copy
   * of the question: a refusal comes back as [ClaudeAnswerResult.Refused] with one line to show,
   * and a question it no longer holds as [ClaudeAnswerResult.Gone].
   */
  public suspend fun answerClaudeQuestion(
      id: String,
      action: String,
      context: Map<String, Any?>,
  ): ClaudeAnswerResult =
      withContext(Dispatchers.IO) {
        try {
          val reply =
              post(
                  "/v1/claude/questions/answer",
                  ClaudeQuestionsWire.answerBody(id, action, context))
          ClaudeAnswerResult.Sent(ClaudeQuestionsWire.openUrlFrom(reply))
        } catch (e: AgentNotFoundException) {
          ClaudeAnswerResult.Gone
        } catch (e: AgentRequestException) {
          if (e.status == 400) {
            ClaudeAnswerResult.Refused(e.detail.ifBlank { "The Mac did not accept that answer." })
          } else {
            throw e
          }
        }
      }

  // --- v1.7: Antigravity parity -------------------------------------------

  /** The newest Antigravity conversations. A 404 is an agent older than v1.7. */
  public suspend fun antigravitySessions(): AgentAntigravitySessions =
      withContext(Dispatchers.IO) { parseAntigravitySessions(get("/v1/antigravity/sessions")) }

  /**
   * Sends one prompt to Antigravity and hands back every line as agy prints it.
   *
   * Blank [conversationId] starts a new conversation; otherwise agy continues that one, in its own
   * workspace. The same event stream as [execStream], so Stop through [handle] works the same way:
   * hanging up is what makes the agent kill agy.
   */
  public suspend fun antigravityResume(
      conversationId: String,
      prompt: String,
      handle: ExecStreamHandle = ExecStreamHandle(),
      onLine: (String, String) -> Unit,
  ): ExecResult =
      withContext(Dispatchers.IO) {
        val body =
            JSONObject().put("conversation_id", conversationId).put("prompt", prompt).toString()
        streamLines("/v1/antigravity/resume", body, handle, onLine)
      }

  // --- v1.4: Vitruvian Speaker ---------------------------------------------------

  public suspend fun vitruvianSpeaker(): AgentVitruvianSpeaker =
      withContext(Dispatchers.IO) { parseVitruvianSpeaker(get("/v1/speaker")) }

  /**
   * Changes only the fields given. The reply is the Mac's state read back from the file, which is
   * what the dashboard should show -- not what the phone asked for.
   */
  public suspend fun setVitruvianSpeaker(
      enabled: Boolean? = null,
      defaultTarget: String? = null,
      speechLength: String? = null,
      quietHoursEnabled: Boolean? = null,
      quietHoursStart: String? = null,
      quietHoursEnd: String? = null,
      snoozeUntil: String? = null,
      snoozeMinutes: Int? = null,
      customStylePrompt: String? = null,
      localVoice: String? = null,
      previewVoice: Boolean = false,
      pauseMedia: Boolean? = null,
      pauseMediaExtraSeconds: Double? = null,
      testMediaPause: Boolean = false,
      announceVolumeEnabled: Boolean? = null,
      announceVolume: Int? = null,
      speakHome: Boolean? = null,
      speakLocal: Boolean? = null,
      localEngine: String? = null,
      geminiVoice: String? = null,
      announcementStyle: String? = null,
      styleModel: String? = null,
      homeCastVoice: Boolean? = null,
      activeDoor: String? = null,
      copy: Boolean? = null,
      discover: Boolean = false,
      structureId: String? = null,
      removeTarget: String? = null,
      signIn: Boolean = false,
      signOut: Boolean = false,
      importAntigravity: Boolean = false,
      grantChat: Boolean = false,
      disconnectChat: Boolean = false,
      speakClipboard: Boolean = false,
      googleChatSource: String? = null,
      gwsAccount: String? = null,
      pollInterval: Int? = null,
      slackToken: String? = null,
      beeperToken: String? = null,
      courierToken: String? = null,
      geminiApiKey: String? = null,
      chatMonitorAction: String? = null,
      agentHookAction: String? = null,
      oauthClientId: String? = null,
      oauthClientSecret: String? = null,
      resetSettings: Boolean = false,
      announceClaudeCode: Boolean? = null,
      announceAntigravity: Boolean? = null,
      announceOpenCode: Boolean? = null,
      announceCodex: Boolean? = null,
      slackEnabled: Boolean? = null,
      googleChatEnabled: Boolean? = null,
      beeperEnabled: Boolean? = null,
      beeperAnnounce: String? = null,
      muteOwnMessages: Boolean? = null,
      beeperNetworkKey: String? = null,
      beeperNetworkReading: Boolean? = null,
      speakPhone: Boolean? = null,
      phonePauseMedia: Boolean? = null,
      phoneHeadphonesOnly: Boolean? = null,
      courierEnabled: Boolean? = null,
      announceSource: String? = null,
      courierAnnounce: String? = null,
      courierNetworkKey: String? = null,
      courierNetworkReading: Boolean? = null,
      courierReadAnywayKey: String? = null,
      courierReadAnywayOn: Boolean? = null,
      settings: Map<String, Any>? = null,
  ): AgentVitruvianSpeaker =
      withContext(Dispatchers.IO) {
        val body =
            VitruvianSpeakerWire.encodeUpdateBody(
                enabled = enabled,
                defaultTarget = defaultTarget,
                speechLength = speechLength,
                quietHoursEnabled = quietHoursEnabled,
                quietHoursStart = quietHoursStart,
                quietHoursEnd = quietHoursEnd,
                snoozeUntil = snoozeUntil,
                snoozeMinutes = snoozeMinutes,
                customStylePrompt = customStylePrompt,
                localVoice = localVoice,
                previewVoice = previewVoice,
                pauseMedia = pauseMedia,
                pauseMediaExtraSeconds = pauseMediaExtraSeconds,
                testMediaPause = testMediaPause,
                announceVolumeEnabled = announceVolumeEnabled,
                announceVolume = announceVolume,
                speakHome = speakHome,
                speakLocal = speakLocal,
                localEngine = localEngine,
                geminiVoice = geminiVoice,
                announcementStyle = announcementStyle,
                styleModel = styleModel,
                homeCastVoice = homeCastVoice,
                activeDoor = activeDoor,
                copy = copy,
                discover = discover,
                structureId = structureId,
                removeTarget = removeTarget,
                signIn = signIn,
                signOut = signOut,
                importAntigravity = importAntigravity,
                grantChat = grantChat,
                disconnectChat = disconnectChat,
                speakClipboard = speakClipboard,
                googleChatSource = googleChatSource,
                gwsAccount = gwsAccount,
                pollInterval = pollInterval,
                slackToken = slackToken,
                beeperToken = beeperToken,
                courierToken = courierToken,
                geminiApiKey = geminiApiKey,
                chatMonitorAction = chatMonitorAction,
                agentHookAction = agentHookAction,
                oauthClientId = oauthClientId,
                oauthClientSecret = oauthClientSecret,
                resetSettings = resetSettings,
                announceClaudeCode = announceClaudeCode,
                announceAntigravity = announceAntigravity,
                announceOpenCode = announceOpenCode,
                announceCodex = announceCodex,
                slackEnabled = slackEnabled,
                googleChatEnabled = googleChatEnabled,
                beeperEnabled = beeperEnabled,
                beeperAnnounce = beeperAnnounce,
                muteOwnMessages = muteOwnMessages,
                beeperNetworkKey = beeperNetworkKey,
                beeperNetworkReading = beeperNetworkReading,
                speakPhone = speakPhone,
                phonePauseMedia = phonePauseMedia,
                phoneHeadphonesOnly = phoneHeadphonesOnly,
                courierEnabled = courierEnabled,
                courierAnnounce = courierAnnounce,
                courierNetworkKey = courierNetworkKey,
                courierNetworkReading = courierNetworkReading,
                courierReadAnywayKey = courierReadAnywayKey,
                courierReadAnywayOn = courierReadAnywayOn,
                announceSource = announceSource,
                settings = settings,
            )
        val timeout =
            if (discover || structureId != null || previewVoice || speakClipboard)
                LONG_ACTION_TIMEOUT_MS
            else ACTION_TIMEOUT_MS
        parseVitruvianSpeaker(post("/v1/speaker", body, readTimeoutMs = timeout))
      }

  /** The default speaker's volume. A round trip to Google through the Mac: seconds, not ms. */
  public suspend fun vitruvianSpeakerVolume(
      readTimeoutMs: Int = VOLUME_TIMEOUT_MS
  ): AgentSpeakerVolume =
      withContext(Dispatchers.IO) {
        parseSpeakerVolume(get("/v1/speaker/volume", readTimeoutMs = readTimeoutMs))
      }

  /**
   * Sets the level, or mutes / unmutes -- exactly one. Answers with what Google reports afterwards;
   * Google takes ~3 s to report a change and the Mac waits for it, so this can take ~15 s.
   */
  public suspend fun setVitruvianSpeakerVolume(
      percent: Int? = null,
      muted: Boolean? = null,
      readTimeoutMs: Int = VOLUME_TIMEOUT_MS,
  ): AgentSpeakerVolume =
      withContext(Dispatchers.IO) {
        val body =
            JSONObject().apply {
              if (percent != null) put("percent", Derive.clampSpeakerVolume(percent))
              if (muted != null) put("muted", muted)
            }
        parseSpeakerVolume(
            post("/v1/speaker/volume", body.toString(), readTimeoutMs = readTimeoutMs))
      }

  /** `GET /v1/tv`: Sony Google TV state over wireless ADB. */
  public suspend fun tv(): AgentTv =
      withContext(Dispatchers.IO) {
        parseTv(get(TvWire.STATE_PATH, readTimeoutMs = ACTION_TIMEOUT_MS))
      }

  /**
   * `POST /v1/tv/act`: executes an ADB action on the Sony Google TV and returns refreshed state.
   */
  public suspend fun actTv(
      action: String,
      target: String = "",
      url: String = "",
      address: String = "",
  ): AgentTv =
      withContext(Dispatchers.IO) {
        val body =
            JSONObject().apply {
              put("action", action)
              if (target.isNotEmpty()) put("target", target)
              if (url.isNotEmpty()) put("url", url)
              if (address.isNotEmpty()) put("address", address)
            }
        parseTv(post(TvWire.ACT_PATH, body.toString(), readTimeoutMs = ACTION_TIMEOUT_MS))
      }

  /** `VitruvianSpeaker --say` on the Mac: deliberate speech, so it overrides quiet hours. */
  public suspend fun vitruvianSpeakerSay(
      text: String = "",
      replay: Boolean = false,
      replayId: String? = null,
      readTimeoutMs: Int = LONG_ACTION_TIMEOUT_MS,
  ): AgentActionResult =
      withContext(Dispatchers.IO) {
        val body =
            JSONObject()
                .apply {
                  if (text.isNotBlank()) put("text", text)
                  if (replay) put("replay", true)
                  if (!replayId.isNullOrBlank()) put("replay_id", replayId)
                }
                .toString()
        parseAction(post("/v1/speaker/say", body, readTimeoutMs = readTimeoutMs))
      }

  /**
   * Turns the Mac's push notifications on or off, and returns the state it ended in.
   *
   * The agent persists this, so it survives the restart a launchd agent gets at every login. The
   * reply is parsed rather than assumed: what the Mac believes is the only state worth rendering.
   */
  public suspend fun setNotifications(enabled: Boolean): AgentNotifyStatus =
      withContext(Dispatchers.IO) {
        val body = notifySettingsBody(enabled = enabled)
        parseNotifySettings(post("/v1/notify/settings", body), enabledFallback = enabled)
      }

  /**
   * Turns one kind of push on or off (API v1.27), and returns the state the Mac ended in.
   *
   * Sends only the one kind: the agent treats `kinds` as a partial update, so the others keep
   * whatever the Mac has, even if this phone's copy is stale. An unknown kind is a 400 from the
   * agent, which surfaces as the usual act failure.
   */
  public suspend fun setNotifyKind(kind: String, on: Boolean): AgentNotifyStatus =
      withContext(Dispatchers.IO) {
        parseNotifySettings(
            post("/v1/notify/settings", notifySettingsBody(kinds = mapOf(kind to on))))
      }

  /**
   * A JPEG of the Mac's main display.
   *
   * Returns the bytes rather than a bitmap so this file stays free of Android graphics, and throws
   * [AgentUnavailableException] on the 503 that means macOS refused -- which is a sentence the user
   * can act on ("grant Screen Recording"), not a network error.
   */
  public suspend fun screen(
      width: Int = SCREEN_DEFAULT_WIDTH,
      region: Derive.PeekRegion = Derive.PeekRegion.Full,
  ): ByteArray =
      withContext(Dispatchers.IO) {
        val clamped = width.coerceIn(SCREEN_MIN_WIDTH, SCREEN_MAX_WIDTH)
        // Locale.ROOT: a comma decimal separator would be a 400 from the agent.
        val crop =
            if (region.isFull) ""
            else
                String.format(
                    Locale.ROOT,
                    "&x=%.4f&y=%.4f&w=%.4f&h=%.4f",
                    region.x,
                    region.y,
                    region.w,
                    region.h)
        getBytes("/v1/screen?width=$clamped$crop")
      }

  /**
   * Runs a command and hands back every line as the Mac produces it.
   *
   * The whole point of the endpoint: a `bazel build` that takes four minutes shows its first line
   * in under a second instead of nothing at all until it ends. [onLine] is called on an IO thread,
   * so the caller is responsible for getting onto the main one before touching UI state.
   *
   * There is no cancellation flag to poll. Stop closes the socket through [handle], the read
   * throws, and the agent -- which is watching for exactly that -- kills the process group.
   */
  public suspend fun execStream(
      kind: ExecKind,
      command: String,
      timeoutSeconds: Int = 0,
      handle: ExecStreamHandle = ExecStreamHandle(),
      onLine: (String, String) -> Unit,
  ): ExecResult =
      withContext(Dispatchers.IO) {
        val body =
            JSONObject().put("kind", kind.wire).put("command", command).apply {
              if (timeoutSeconds > 0) put("timeout_seconds", timeoutSeconds)
            }
        streamLines("/v1/exec/stream", body.toString(), handle, onLine)
      }

  /**
   * POSTs [body] to an endpoint that answers with `line` and `exit` events, and reads it to the
   * end. Runs on the caller's (IO) thread; [onLine] is called on it too.
   */
  private fun streamLines(
      path: String,
      body: String,
      handle: ExecStreamHandle,
      onLine: (String, String) -> Unit,
  ): ExecResult {
    val candidates = candidateBases()
    var lastIo: java.io.IOException? = null
    var exitCode = STREAM_NO_EXIT
    var durationMs = 0
    for ((index, candidate) in candidates.withIndex()) {
      if (handle.cancelled) break
      exitCode = STREAM_NO_EXIT
      durationMs = 0
      val parser = SseParser()
      val consume = { event: SseEvent ->
        when (event.name) {
          "line" -> {
            val o = runCatching { JSONObject(event.data) }.getOrNull()
            if (o != null) onLine(o.optString("stream", "stdout"), o.optString("text"))
          }
          "exit" -> {
            val o = runCatching { JSONObject(event.data) }.getOrNull()
            if (o != null) {
              exitCode = o.optInt("exit_code", STREAM_NO_EXIT)
              durationMs = o.optInt("duration_ms", 0)
            }
          }
          else -> Unit
        }
      }
      val conn = URL(candidate + path).openConnection() as HttpURLConnection
      handle.attach(conn)
      var connected = false
      try {
        conn.connectTimeout = CONNECT_TIMEOUT_MS
        // No read timeout: a keepalive comment arrives every 15 s while a
        // command is quiet, but a read deadline here would cut off a long
        // build the moment the agent had nothing to say.
        conn.readTimeout = 0
        conn.requestMethod = "POST"
        conn.doOutput = true
        conn.setRequestProperty("Accept", "text/event-stream")
        conn.setRequestProperty("Content-Type", "application/json")
        if (token.isNotBlank()) conn.setRequestProperty("Authorization", "Bearer $token")
        conn.outputStream.use { it.write(body.toByteArray(Charsets.UTF_8)) }
        raiseFor(conn, path)
        connected = true
        rememberEndpoint(candidate)
        conn.inputStream.reader(Charsets.UTF_8).use { reader ->
          val buffer = CharArray(STREAM_BUFFER)
          while (true) {
            val read = reader.read(buffer)
            if (read < 0) break
            parser.feed(String(buffer, 0, read), consume)
          }
        }
        parser.close(consume)
        lastIo = null
        break
      } catch (e: java.io.IOException) {
        // A hang-up is not a failure: it is what Stop does. Anything else before the stream starts
        // can fall back to the alternate address.
        if (handle.cancelled) {
          lastIo = null
          break
        }
        if (connected || index == candidates.lastIndex) throw e
        lastIo = e
      } finally {
        conn.disconnect()
      }
    }
    if (lastIo != null) throw lastIo
    return ExecResult(
        exitCode = exitCode,
        durationMs = durationMs,
        cancelled = handle.cancelled || exitCode == STREAM_NO_EXIT,
    )
  }

  // --- the phone bridge (v1.3) ------------------------------------------

  /**
   * Holds the phone's one outbound link open and hands back every event the agent sends.
   *
   * The same machinery as [execStream] and for the same reason: the agent replies to `POST
   * /v1/phone/link` with an event stream it never ends, and the phone reads it for as long as the
   * bridge is running. [body] arrives already encoded because the tool list belongs to the bridge,
   * not to this file -- `BridgePolicy.encodeLinkBody` builds it.
   *
   * [onEvent] runs on an IO thread. This function returns when the stream ends, however it ended:
   * the agent restarting, the tailnet dropping, or [handle] being cancelled. The caller decides
   * whether that is worth reconnecting for.
   */
  public suspend fun phoneLink(
      body: String,
      handle: ExecStreamHandle = ExecStreamHandle(),
      onEvent: (SseEvent) -> Unit,
  ): Unit =
      withContext(Dispatchers.IO) {
        val candidates = candidateBases()
        for ((index, candidate) in candidates.withIndex()) {
          if (handle.cancelled) break
          val conn = URL(candidate + "/v1/phone/link").openConnection() as HttpURLConnection
          handle.attach(conn)
          val parser = SseParser()
          var connected = false
          try {
            conn.connectTimeout = CONNECT_TIMEOUT_MS
            // No read deadline: `ping` arrives every 20 s, and a link that is
            // idle because nobody on the Mac has called a tool is the normal
            // case rather than a stall.
            conn.readTimeout = 0
            conn.requestMethod = "POST"
            conn.doOutput = true
            conn.setRequestProperty("Accept", "text/event-stream")
            conn.setRequestProperty("Content-Type", "application/json")
            if (token.isNotBlank()) conn.setRequestProperty("Authorization", "Bearer $token")
            conn.outputStream.use { it.write(body.toByteArray(Charsets.UTF_8)) }
            raiseFor(conn, "/v1/phone/link")
            connected = true
            rememberEndpoint(candidate)
            conn.inputStream.reader(Charsets.UTF_8).use { reader ->
              val buffer = CharArray(STREAM_BUFFER)
              while (true) {
                val read = reader.read(buffer)
                if (read < 0) break
                parser.feed(String(buffer, 0, read), onEvent)
              }
            }
            parser.close(onEvent)
            break
          } catch (e: java.io.IOException) {
            // Stopping the bridge closes the socket, which is an IOException on
            // a thread blocked in read(). That is the Stop button working.
            if (handle.cancelled) break
            if (connected || index == candidates.lastIndex) throw e
          } finally {
            conn.disconnect()
          }
        }
      }

  /**
   * Answers one `call` event.
   *
   * A 404 means the agent has forgotten the id -- the Mac-side caller timed out, or a newer link
   * replaced ours mid-call. Swallowed rather than raised: there is nothing left to answer and
   * nothing the phone could do about it, and a thrown exception here would tear down a link that is
   * otherwise healthy.
   */
  public suspend fun phoneResult(
      id: String,
      text: String,
      isError: Boolean,
      imageBase64: String? = null,
      imageMimeType: String = BridgePolicy.JPEG,
  ): Unit =
      withContext<Unit>(Dispatchers.IO) {
        runCatching {
          post(
              "/v1/phone/result",
              BridgePolicy.encodeResult(id, text, isError, imageBase64, imageMimeType),
              readTimeoutMs = ACTION_TIMEOUT_MS,
          )
        }
      }

  /** `GET /v1/phone`: what the agent believes about the link, from the other end. */
  public suspend fun phone(): AgentPhoneLink =
      withContext(Dispatchers.IO) { parsePhone(get("/v1/phone")) }

  // --- Vitruvian Hub ----------------------------------------------------

  /** `GET /v1/hub/status`: DashHub availability, profiles, and pages. */
  public suspend fun hubStatus(): HubStatus =
      withContext(Dispatchers.IO) { HubWire.parseStatus(get("/v1/hub/status")) }

  /** `POST /v1/hub/session`: mints a short-lived bootstrap token for the Hub WebView. */
  public suspend fun hubSession(): HubSession =
      withContext(Dispatchers.IO) { HubWire.parseSession(post("/v1/hub/session", "{}")) }

  /** The currently preferred active base URL (primary or LAN fallback) for this host. */
  public fun activeBaseUrl(): String =
      if (lanBase != null) {
        activeEndpointByKey[endpointKey(primaryBase, lanBase)] ?: primaryBase
      } else {
        primaryBase
      }

  // --- transport --------------------------------------------------------

  private fun candidateBases(): List<String> {
    if (lanBase == null) return listOf(primaryBase)
    val remembered = activeEndpointByKey[endpointKey(primaryBase, lanBase)]
    return if (remembered == lanBase) listOf(lanBase, primaryBase) else listOf(primaryBase, lanBase)
  }

  private fun rememberEndpoint(baseUrl: String) {
    if (lanBase != null) {
      activeEndpointByKey[endpointKey(primaryBase, lanBase)] = baseUrl
    }
  }

  private fun <T> withEndpointFallback(block: (String) -> T): T {
    val candidates = candidateBases()
    var lastError: java.io.IOException? = null
    for ((index, candidate) in candidates.withIndex()) {
      try {
        val result = block(candidate)
        rememberEndpoint(candidate)
        return result
      } catch (e: java.io.IOException) {
        lastError = e
        if (index == candidates.lastIndex) throw e
      } catch (e: AgentAuthException) {
        rememberEndpoint(candidate)
        throw e
      } catch (e: AgentNotFoundException) {
        rememberEndpoint(candidate)
        throw e
      } catch (e: AgentUnavailableException) {
        rememberEndpoint(candidate)
        throw e
      } catch (e: AgentRequestException) {
        rememberEndpoint(candidate)
        throw e
      }
    }
    throw lastError ?: java.io.IOException("no reachable endpoint")
  }

  private fun get(path: String, readTimeoutMs: Int = READ_TIMEOUT_MS): String =
      withEndpointFallback { base ->
        val conn = URL(base + path).openConnection() as HttpURLConnection
        try {
          conn.connectTimeout = CONNECT_TIMEOUT_MS
          conn.readTimeout = readTimeoutMs
          conn.requestMethod = "GET"
          conn.setRequestProperty("Accept", "application/json")
          if (token.isNotBlank()) conn.setRequestProperty("Authorization", "Bearer $token")
          raiseFor(conn, path)
          conn.inputStream.bufferedReader().use { it.readText() }
        } finally {
          conn.disconnect()
        }
      }

  /** The one endpoint that answers with something other than JSON. */
  private fun getBytes(path: String): ByteArray = withEndpointFallback { base ->
    val conn = URL(base + path).openConnection() as HttpURLConnection
    try {
      conn.connectTimeout = CONNECT_TIMEOUT_MS
      // A screenshot is `screencapture` plus `sips`, which is a second or two
      // of real work on the Mac -- the dashboard read timeout would fail it
      // while it was succeeding.
      conn.readTimeout = SCREEN_TIMEOUT_MS
      conn.requestMethod = "GET"
      conn.setRequestProperty("Accept", "image/jpeg")
      if (token.isNotBlank()) conn.setRequestProperty("Authorization", "Bearer $token")
      raiseFor(conn, path)
      conn.inputStream.use { it.readBytes() }
    } finally {
      conn.disconnect()
    }
  }

  private fun post(
      path: String,
      body: String,
      authenticated: Boolean = true,
      readTimeoutMs: Int = READ_TIMEOUT_MS,
  ): String = withEndpointFallback { base ->
    val conn = URL(base + path).openConnection() as HttpURLConnection
    try {
      conn.connectTimeout = CONNECT_TIMEOUT_MS
      conn.readTimeout = readTimeoutMs
      conn.requestMethod = "POST"
      conn.doOutput = true
      conn.setRequestProperty("Accept", "application/json")
      conn.setRequestProperty("Content-Type", "application/json")
      if (authenticated && token.isNotBlank()) {
        conn.setRequestProperty("Authorization", "Bearer $token")
      }
      conn.outputStream.use { it.write(body.toByteArray(Charsets.UTF_8)) }
      raiseFor(conn, path)
      conn.inputStream.bufferedReader().use { it.readText() }
    } finally {
      conn.disconnect()
    }
  }

  /**
   * Turns a status code into the right kind of failure.
   *
   * 401 and 403 get their own exception because they are the only ones the user can do something
   * about: everything else means the Mac is not answering, and this one means the phone has not
   * been let in. The body's `error` message is carried through, because a bare status code tells
   * nobody anything actionable.
   */
  private fun raiseFor(conn: HttpURLConnection, path: String) {
    val code = conn.responseCode
    if (code in HTTP_SUCCESS_RANGE) return
    if (code == HttpURLConnection.HTTP_UNAUTHORIZED || code == HttpURLConnection.HTTP_FORBIDDEN) {
      throw AgentAuthException("not paired (HTTP $code)")
    }
    val error =
        runCatching { conn.errorStream?.bufferedReader()?.use { it.readText() } }.getOrNull()
    val document = error?.let { runCatching { JSONObject(it) }.getOrNull() }
    if (code == HttpURLConnection.HTTP_NOT_FOUND) {
      val detail = document?.optString("error").orEmpty()
      throw AgentNotFoundException(detail.ifBlank { "Mac helper: HTTP 404 for $path" })
    }
    // 503 is the Mac saying no for a reason the user can fix -- Screen
    // Recording is not granted -- rather than the network failing. It carries
    // `available:false` and a reason, and both must survive to the screen.
    if (code == HTTP_UNAVAILABLE) {
      val reason = document?.optString("reason").orEmpty()
      throw AgentUnavailableException(
          reason.ifBlank { "the Mac helper cannot serve this, and it did not say why" })
    }
    val detail = document?.optString("error").orEmpty()
    throw AgentRequestException(
        code,
        detail,
        if (detail.isBlank()) "Mac helper: HTTP $code for $path" else "Mac helper: $detail")
  }

  /** An exec's read timeout has to outlast the command the Mac is running, plus a beat. */
  private fun execReadTimeout(timeoutSeconds: Int): Int =
      (if (timeoutSeconds > 0) timeoutSeconds else DEFAULT_EXEC_TIMEOUT_S) * 1000 +
          EXEC_TIMEOUT_SLACK_MS

  public companion object {
    private const val CONNECT_TIMEOUT_MS = 1500
    private const val READ_TIMEOUT_MS = 1500
    private const val SHARE_TRANSFER_TIMEOUT_MS = 120_000
    private const val SHARE_CHUNK_BYTES = 64 * 1024
    private val HTTP_SUCCESS_RANGE = 200..299
    private const val DEFAULT_EXEC_TIMEOUT_S = 60
    private const val EXEC_TIMEOUT_SLACK_MS = 2000
    public const val DEFAULT_PORT: Int = 7411

    /** `HttpURLConnection` has no constant for 503. */
    private const val HTTP_UNAVAILABLE = 503

    /** `/v1/claude/resume` is bounded at 300 s on the agent; outlast it by a beat. */
    private const val RESUME_TIMEOUT_MS = 305_000

    /** A `gh pr merge` is a network round trip on the Mac's side too. */
    private const val ACTION_TIMEOUT_MS = 30_000
    /**
     * Long Vitruvian Speaker actions (discovery, voice preview, speaking clipboard / text) take
     * time.
     */
    private const val LONG_ACTION_TIMEOUT_MS = 100_000
    /**
     * The agent allows Vitruvian Speaker 45 s for a volume change; wait a little longer than that.
     */
    private const val VOLUME_TIMEOUT_MS = 50_000
    private const val SCREEN_TIMEOUT_MS = 10_000
    private const val SCREEN_DEFAULT_WIDTH = 800
    private const val SCREEN_MIN_WIDTH = 200
    private const val SCREEN_MAX_WIDTH = 1600
    private const val STREAM_BUFFER = 4096

    /** No `exit` event arrived: the stream ended without the agent saying how. */
    private const val STREAM_NO_EXIT = -1

    private val activeEndpointByKey = java.util.concurrent.ConcurrentHashMap<String, String>()

    private fun endpointKey(primary: String, lan: String?): String =
        if (lan == null) primary else "$primary|$lan"

    /** Builds an [AgentClient] configured with primary URL, bearer token, and optional LAN URL. */
    public fun forHost(host: AgentHostEntry): AgentClient =
        AgentClient(host.url, host.token, host.lanBaseUrl)

    internal fun clearSessionEndpoints() {
      activeEndpointByKey.clear()
    }

    /**
     * Accepts what a person types - `100.64.0.12`, `atlas.example.ts.net:7411`,
     * `http://atlas:7411/` - and produces a base URL with a scheme and a port and no trailing
     * slash. The port default matches the agent's.
     */
    public fun normalize(input: String): String {
      // ALL whitespace, not just the ends: a phone keyboard auto-inserts a
      // space after "100." and a host can never legitimately contain one.
      var s = input.filterNot { it.isWhitespace() }.trimEnd('/')
      if (!s.startsWith("http://") && !s.startsWith("https://")) s = "http://$s"
      val afterScheme = s.substringAfter("://")
      if (!afterScheme.contains(':')) s = "$s:$DEFAULT_PORT"
      return s
    }

    /**
     * `GET /v1/metrics`. Read with [JsonReader] rather than `org.json`, which is a stub off the
     * phone, so the contract test (MetricsContractTest) can run this exact code on the helper's own
     * reply.
     */
    public fun parseMetrics(json: String): AgentMetrics {
      val o = JsonReader(json).readValue() as? Map<*, *> ?: error("metrics reply is not an object")
      fun Map<*, *>.obj(key: String): Map<*, *> =
          this[key] as? Map<*, *> ?: error("metrics reply has no $key")
      fun Map<*, *>.num(key: String): Double? = (this[key] as? Number)?.toDouble()
      fun Map<*, *>.dbl(key: String, fallback: Double = 0.0): Double = num(key) ?: fallback
      fun Map<*, *>.long(key: String, fallback: Long = 0L): Long = num(key)?.toLong() ?: fallback
      fun Map<*, *>.int(key: String, fallback: Int): Int = num(key)?.toInt() ?: fallback
      fun Map<*, *>.bool(key: String): Boolean = this[key] as? Boolean ?: false
      val cpu = o.obj("cpu")
      val mem = o.obj("memory")
      val bat = o.obj("battery")
      val disk = o.obj("disk")
      val net = o.obj("network")
      val th = o.obj("thermal")
      val un = o["unavailable"] as? Map<*, *>
      return AgentMetrics(
          cpuReady = cpu.bool("ready"),
          cpuBusyPercent = cpu.dbl("busy_percent"),
          // The documented name first; `load_avg_1` is what the Rust helper sent from its port
          // (Oct 2026) until this fix, and reading only `load_1` showed every Mac at load 0.00.
          load1 = cpu.num("load_1") ?: cpu.dbl("load_avg_1"),
          memoryUsedBytes = mem.long("used_bytes"),
          memoryTotalBytes = mem.long("total_bytes"),
          memoryFreePercent = mem.num("free_percent")?.toInt()?.coerceIn(0, 100),
          swapUsedBytes = mem.num("swap_used_bytes")?.toLong()?.coerceAtLeast(0L),
          batteryPresent = bat.bool("present"),
          batteryPercent = bat.int("percent", 0),
          onAc = bat.bool("on_ac"),
          charging = bat.bool("charging"),
          batteryTemperatureC = bat.num("temperature_c"),
          drawWatts = bat.dbl("draw_watts"),
          systemWatts = bat.num("system_watts"),
          diskUsedPercent = disk.dbl("used_percent"),
          diskUsedBytes = disk.long("used_bytes"),
          diskAvailableBytes = disk.num("available_bytes")?.toLong() ?: disk.long("avail_bytes"),
          diskTotalBytes = disk.long("total_bytes"),
          networkInterface = net["interface"] as? String ?: "",
          rxBytesPerSec = net.dbl("rx_bytes_per_sec"),
          txBytesPerSec = net.dbl("tx_bytes_per_sec"),
          throttled = th.bool("throttled"),
          cpuSpeedLimitPercent = th.int("cpu_speed_limit_percent", 100),
          uptimeSeconds = o.long("uptime_seconds"),
          unavailable = un?.keys?.mapNotNull { it as? String }?.toSet() ?: emptySet(),
          sampledAt = o["sampled_at"] as? String ?: "",
      )
    }

    public fun parseHost(json: String): AgentHost {
      val o = JSONObject(json)
      return AgentHost(
          hostname = o.optString("hostname"),
          model = o.optString("model"),
          chip = o.optString("chip"),
          cores = o.optInt("cores"),
          memoryBytes = o.optLong("memory_bytes"),
          osVersion = o.optString("os_version"),
          agentVersion = o.optString("agent_version"),
          macAddress = o.optString("mac_address"),
          wakeOnLan = o.optBoolean("wake_on_lan", false),
      )
    }

    public fun parseProcesses(json: String): List<AgentProcess> =
        JSONObject(json).optJSONArray("processes").mapObjects {
          AgentProcess(
              name = it.optString("name"),
              cpuPercent = it.optDouble("cpu_percent", 0.0),
              memoryBytes = it.optLong("memory_bytes", 0L),
          )
        }

    public fun parseTools(json: String): AgentTools {
      val t = JSONObject(json).optJSONObject("tools") ?: JSONObject()
      val out = mutableMapOf<String, AgentTool>()
      for (k in t.keys()) {
        val v = t.optJSONObject(k) ?: continue
        out[k] = AgentTool(v.optBoolean("available", false), v.optString("path"))
      }
      return AgentTools(out)
    }

    public fun parseAntigravity(json: String): AgentAntigravity {
      val o = JSONObject(json)
      return AgentAntigravity(
          available = o.optBoolean("available", false),
          reason = o.optString("reason"),
          version = o.optString("version"),
          models =
              o.optJSONArray("models").mapObjects { it.optString("id") to it.optString("label") },
          agents =
              (o.optJSONArray("agents") ?: JSONArray()).let { a ->
                (0 until a.length()).map { a.optString(it) }
              },
      )
    }

    public fun parseSpeakerVolume(json: String): AgentSpeakerVolume {
      val o = JSONObject(json)
      return AgentSpeakerVolume(
          available = o.optBoolean("available", false),
          reason = o.optString("reason"),
          speaker = o.optString("speaker"),
          percent = o.optInt("percent", 0),
          muted = o.optBoolean("muted", false),
          online = o.optBoolean("online", false),
      )
    }

    public fun parseVitruvianSpeaker(json: String): AgentVitruvianSpeaker {
      val o = JSONObject(json)
      // The v1.10 fields are read by the JVM-tested VitruvianSpeakerWire (Wire.kt).
      val sources = VitruvianSpeakerWire.sources(json)
      val quiet = o.optJSONObject("quiet_hours")
      val last = o.optJSONObject("last")
      return AgentVitruvianSpeaker(
          available = o.optBoolean("available", false),
          reason = o.optString("reason"),
          installed = o.optBoolean("installed", false),
          appRunning = o.optBoolean("app_running", false),
          signedIn = o.optBoolean("signed_in", false),
          enabled = o.optBoolean("enabled", false),
          defaultTarget = o.optString("default_target"),
          speechLength = o.optString("speech_length").ifBlank { "summary" },
          // An agent older than v1.4.1 omits both: read as the app's own defaults.
          pauseMedia = o.optBoolean("pause_media", false),
          pauseMediaExtraSeconds = o.optDouble("pause_media_extra_seconds", 1.0),
          // Absent from an agent older than v1.5: the app's own defaults.
          announceVolumeEnabled = o.optBoolean("announce_volume_enabled", false),
          announceVolume = o.optInt("announce_volume", 60),
          // Absent from an agent older than v1.8: null, so the switches are hidden.
          speakHome = if (o.has("speak_home")) o.optBoolean("speak_home", true) else null,
          speakLocal = if (o.has("speak_local")) o.optBoolean("speak_local", false) else null,
          localVoice = o.optString("local_voice"),
          localVoiceName = o.optString("local_voice_name"),
          structureName = o.optString("structure_name"),
          quietHoursEnabled = quiet?.optBoolean("enabled", false) ?: false,
          quietHoursStart = sources.quietHoursStart,
          quietHoursEnd = sources.quietHoursEnd,
          snoozeUntil = sources.snoozeUntil,
          targets =
              o.optJSONArray("targets").mapObjects {
                AgentSpeakerTarget(
                    key = it.optString("key"),
                    name = it.optString("name"),
                    room = it.optString("room"),
                    type = it.optString("type"),
                    selected = it.optBoolean("selected", false),
                    displayLine = it.optString("display_line"),
                )
              },
          last =
              last?.let {
                AgentLastBroadcast(
                    id = it.optString("id"),
                    text = it.optString("text"),
                    target = it.optString("target"),
                    source = it.optString("source"),
                    at = it.optString("at"),
                )
              },
          announceClaudeCode = sources.announceClaudeCode,
          announceAntigravity = sources.announceAntigravity,
          announceOpenCode = sources.announceOpenCode,
          announceCodex = sources.announceCodex,
          slackEnabled = sources.slackEnabled,
          googleChatEnabled = sources.googleChatEnabled,
          beeperEnabled = sources.beeperEnabled,
          recent = sources.recent,
          localEngine = sources.localEngine,
          geminiVoice = sources.geminiVoice,
          hasGeminiKey = sources.hasGeminiKey,
          announcementStyle = sources.announcementStyle,
          styleModel = sources.styleModel,
          activeDoor = sources.activeDoor,
          appInstalled = sources.appInstalled,
          extensionInstalled = sources.extensionInstalled,
          ownerRunning = sources.ownerRunning,
          genericSettings = sources.genericSettings,
          beeperAnnounce = sources.beeperAnnounce,
          muteOwnMessages = sources.muteOwnMessages,
          beeperNetworks = sources.beeperNetworks,
          speakPhone = sources.speakPhone,
          phonePauseMedia = sources.phonePauseMedia,
          phoneHeadphonesOnly = sources.phoneHeadphonesOnly,
          phoneConnected = sources.phoneConnected,
          homeCastVoice = sources.homeCastVoice,
          customVoices = sources.customVoices,
          customStylePrompt = sources.customStylePrompt,
          quietHoursActive = sources.quietHoursActive,
          availableVoices = sources.availableVoices,
          structureId = sources.structureId,
          homes = sources.homes,
          accountEmail = sources.accountEmail,
          hasOAuthClient = sources.hasOAuthClient,
          hasAntigravityTokens = sources.hasAntigravityTokens,
          monitorRunning = sources.monitorRunning,
          lastPollAt = sources.lastPollAt,
          slackIdentity = sources.slackIdentity,
          activeGoogleChatBackend = sources.activeGoogleChatBackend,
          chatRuntimeError = sources.chatRuntimeError,
          hasSlackToken = sources.hasSlackToken,
          hasBeeperToken = sources.hasBeeperToken,
          hasChatAccess = sources.hasChatAccess,
          hasGoogleChatToken = sources.hasGoogleChatToken,
          gwsInstalled = sources.gwsInstalled,
          gwsAccount = sources.gwsAccount,
          googleChatSource = sources.googleChatSource,
          pollInterval = sources.pollInterval,
          agents = sources.agents,
          legacyLaunchAgent = sources.legacyLaunchAgent,
          customOAuthClientId = sources.customOAuthClientId,
          hasCustomOAuthSecret = sources.hasCustomOAuthSecret,
          vitruvianSpeakerVersion = sources.vitruvianSpeakerVersion,
          courierEnabled = sources.courierEnabled,
          announceSource = sources.announceSource,
          courierAnnounce = sources.courierAnnounce,
          courierNetworks = sources.courierNetworks,
          hasCourierToken = sources.hasCourierToken,
          beeperNetworksListed = sources.beeperNetworksListed,
          courierNetworksListed = sources.courierNetworksListed,
          catalog = sources.catalog,
          outputsLabel = sources.outputsLabel,
          outputsFooter = sources.outputsFooter,
      )
    }

    public fun parseOllama(json: String): AgentOllama {
      val o = JSONObject(json)
      return AgentOllama(
          available = o.optBoolean("available", false),
          reason = o.optString("reason"),
          models =
              o.optJSONArray("models").mapObjects {
                AgentOllamaModel(
                    name = it.optString("name"),
                    sizeBytes = it.optLong("size_bytes", 0L),
                    modified = it.optString("modified"),
                )
              },
          running =
              o.optJSONArray("running").mapObjects {
                AgentOllamaLoaded(
                    name = it.optString("name"),
                    sizeBytes = it.optLong("size_bytes", 0L),
                    processor = it.optString("processor"),
                    context = it.optInt("context"),
                    until = it.optString("until"),
                )
              },
      )
    }

    public fun parseOmlx(json: String): AgentOmlx = OmlxWire.parse(json)

    public fun parseVms(json: String): AgentList<AgentVm> {
      val o = JSONObject(json)
      return AgentList(
          available = o.optBoolean("available", false),
          reason = o.optString("reason"),
          items =
              o.optJSONArray("vms").mapObjects {
                AgentVm(
                    name = it.optString("name"),
                    status = it.optString("status"),
                    vmType = it.optString("vm_type"),
                    cpus = it.optInt("cpus"),
                    memoryBytes = it.optLong("memory_bytes", 0L),
                    diskBytes = it.optLong("disk_bytes", 0L),
                    arch = it.optString("arch"),
                )
              },
      )
    }

    public fun parseContainers(json: String): AgentList<AgentContainer> {
      val o = JSONObject(json)
      return AgentList(
          available = o.optBoolean("available", false),
          reason = o.optString("reason"),
          items =
              o.optJSONArray("containers").mapObjects {
                AgentContainer(
                    name = it.optString("name"),
                    image = it.optString("image"),
                    status = it.optString("status"),
                )
              },
          detail = o.optString("runtime"),
      )
    }

    public fun parseK8s(json: String): AgentList<AgentNode> {
      val o = JSONObject(json)
      return AgentList(
          available = o.optBoolean("available", false),
          reason = o.optString("reason"),
          items =
              o.optJSONArray("nodes").mapObjects { node ->
                AgentNode(
                    name = node.optString("name"),
                    ready = node.optBoolean("ready", false),
                    version = node.optString("version"),
                    roles =
                        node.optJSONArray("roles")?.let { roles ->
                          List(roles.length()) { roles.optString(it) }
                        } ?: emptyList(),
                )
              },
          detail = o.optString("context"),
      )
    }

    public fun parseAudio(json: String): AgentAudio = Slice3Wire.parseAudio(json)

    public fun parseMedia(json: String): AgentMediaState = Slice3Wire.parseMedia(json)

    public fun parseInhibit(json: String): AgentInhibitState = Slice3Wire.parseInhibit(json)

    public fun parsePresenter(json: String): AgentPresenterState = Slice3Wire.parsePresenter(json)

    public fun parsePauseMusic(json: String): AgentPauseMusicState =
        Slice3Wire.parsePauseMusic(json)

    public fun parseCommands(json: String): AgentCommandsState = Slice4Wire.parseCommands(json)

    public fun parseCommandRunResult(json: String): AgentCommandRunResult =
        Slice4Wire.parseCommandRunResult(json)

    public fun parseKdePeers(json: String): AgentKdePeersState = Slice4Wire.parseKdePeers(json)

    public fun parseKdePairResult(json: String): AgentKdePeer? = Slice4Wire.parseKdePairResult(json)

    public fun parseSessions(json: String): AgentSessions {
      val o = JSONObject(json)
      return AgentSessions(
          sessions =
              o.optJSONArray("sessions").mapObjects {
                AgentSession(
                    project = it.optString("project"),
                    lastActive = it.optString("last_active"),
                    path = it.optString("path"),
                )
              },
          runningProcesses = o.optInt("running_processes", 0),
      )
    }

    public fun parseExec(json: String): AgentExec {
      val o = JSONObject(json)
      return AgentExec(
          exitCode = o.optInt("exit_code", 0),
          stdout = o.optString("stdout"),
          stderr = o.optString("stderr"),
          durationMs = o.optInt("duration_ms", 0),
          truncated = o.optBoolean("truncated", false),
      )
    }

    /**
     * Two documents behind one path.
     *
     * When Prometheus is configured the agent proxies its answer verbatim, so this is a real
     * Prometheus envelope; when it is not, the agent answers with its own `available:false` and a
     * reason. Distinguishing them by the presence of `data` rather than by `available` is
     * deliberate - a proxied Prometheus document has no `available` key at all, and `optBoolean`
     * would read that absence as false and hide a perfectly good result.
     */
    public fun parsePromql(json: String): AgentPromql {
      val o = JSONObject(json)
      val data = o.optJSONObject("data")
      if (data == null) {
        return AgentPromql(
            available = false,
            reason = o.optString("reason").ifBlank { "no data in the reply" },
            resultType = "",
            seriesCount = 0,
            firstValue = null,
        )
      }
      val result = data.optJSONArray("result")
      val first = result?.optJSONObject(0)
      // Instant vectors carry [timestamp, "value"]; range vectors carry a
      // list of those. Take the newest sample of whichever shape came back.
      val sample =
          first?.optJSONArray("value")
              ?: first?.optJSONArray("values")?.let { it.optJSONArray(it.length() - 1) }
      return AgentPromql(
          available = true,
          reason = "",
          resultType = data.optString("resultType"),
          series =
              (0 until (result?.length() ?: 0)).mapNotNull { i ->
                val item = result?.optJSONObject(i) ?: return@mapNotNull null
                val metric = item.optJSONObject("metric") ?: JSONObject()
                val labels = mutableMapOf<String, String>()
                for (k in metric.keys()) labels[k] = metric.optString(k)
                val v =
                    item.optJSONArray("value")
                        ?: item.optJSONArray("values")?.let { it.optJSONArray(it.length() - 1) }
                AgentSeries(labels, v?.optString(1)?.toDoubleOrNull())
              },
          seriesCount = result?.length() ?: 0,
          firstValue = sample?.optString(1)?.toDoubleOrNull(),
      )
    }

    public fun parseClaudeSessions(json: String): List<AgentClaudeSession> =
        JSONObject(json).optJSONArray("sessions").mapObjects {
          AgentClaudeSession(
              sessionId = it.optString("session_id"),
              project = it.optString("project"),
              cwd = it.optString("cwd"),
              path = it.optString("path"),
              lastActive = it.optString("last_active"),
              // "unknown" rather than "" so a session with nothing parseable
              // reads as a session the agent could not classify, not as one
              // with no state at all.
              state = it.optString("state").ifBlank { "unknown" },
              lastRole = it.optString("last_role"),
              lastText = it.optString("last_text"),
              lastTool = it.optString("last_tool"),
          )
        }

    public fun parseAntigravitySessions(json: String): AgentAntigravitySessions {
      val o = JSONObject(json)
      return AgentAntigravitySessions(
          // Absent reads as available when sessions came back: the list is the evidence.
          available = o.optBoolean("available", o.has("sessions")),
          reason = o.optString("reason"),
          sessions =
              o.optJSONArray("sessions")
                  .mapObjects {
                    AgentAntigravitySession(
                        id = it.optString("id"),
                        title = it.optString("title"),
                        preview = it.optString("preview"),
                        project = it.optString("project"),
                        steps = it.optInt("steps", 0),
                        updatedAt = it.optString("updated_at"),
                        state = it.optString("state").ifBlank { "unknown" },
                    )
                  }
                  // No id, no way to continue it.
                  .filter { it.id.isNotBlank() },
      )
    }

    /** RFC 3339 to epoch ms, 0 when unreadable. Offsets and a plain trailing Z both parse. */
    private fun epochMillis(iso: String): Long {
      val text = iso.trim()
      if (text.isEmpty()) return 0
      return runCatching { OffsetDateTime.parse(text).toInstant().toEpochMilli() }.getOrNull()
          ?: runCatching { Instant.parse(text).toEpochMilli() }.getOrNull()
          ?: 0
    }

    public fun parsePrs(json: String): AgentList<AgentPr> {
      val o = JSONObject(json)
      return AgentList(
          available = o.optBoolean("available", false),
          reason = o.optString("reason"),
          items =
              o.optJSONArray("prs").mapObjects { pr ->
                val checks = pr.optJSONObject("checks") ?: JSONObject()
                AgentPr(
                    repo = pr.optString("repo"),
                    number = pr.optInt("number"),
                    title = pr.optString("title"),
                    url = pr.optString("url"),
                    author = pr.optString("author"),
                    isDraft = pr.optBoolean("is_draft", false),
                    headRef = pr.optString("head_ref"),
                    baseRef = pr.optString("base_ref"),
                    mergeState = pr.optString("merge_state"),
                    reviewDecision = pr.optString("review_decision"),
                    checksSuccess = checks.optInt("success"),
                    checksFailure = checks.optInt("failure"),
                    checksPending = checks.optInt("pending"),
                    checksSkipped = checks.optInt("skipped"),
                    autoMerge = pr.optBoolean("auto_merge", false),
                    updatedAt = pr.optString("updated_at"),
                )
              },
          detail = o.optString("sampled_at"),
      )
    }

    public fun parseArgo(json: String): AgentList<AgentArgoApp> {
      val o = JSONObject(json)
      return AgentList(
          available = o.optBoolean("available", false),
          reason = o.optString("reason"),
          items =
              o.optJSONArray("apps").mapObjects {
                AgentArgoApp(
                    name = it.optString("name"),
                    namespace = it.optString("namespace"),
                    project = it.optString("project"),
                    sync = it.optString("sync"),
                    health = it.optString("health"),
                    revision = it.optString("revision"),
                    lastSynced = it.optString("last_synced"),
                    message = it.optString("message"),
                )
              },
      )
    }

    public fun parseAction(json: String): AgentActionResult {
      val o = JSONObject(json)
      return AgentActionResult(o.optBoolean("ok", false), o.optString("output"))
    }

    /**
     * `/healthz`'s new `notify` object.
     *
     * Absent on a v1.1 agent, which is not an error: it reads as "not configured", which is exactly
     * what an agent with no ntfy flags is.
     */
    public fun parseNotifyStatus(json: String): AgentNotifyStatus {
      val root = JsonReader(json).readValue() as? Map<*, *> ?: error("healthz is not an object")
      val n = root["notify"] as? Map<*, *> ?: return AgentNotifyStatus(false, "")
      // enabled defaults TRUE: an agent built before the switch existed omits the field and was
      // publishing, so reading its silence as "muted" would invent a state it is not in.
      return notifyFields(n, enabledFallback = true)
    }

    /**
     * The reply to `POST /v1/notify/settings`: the same fields as `/healthz`'s `notify`, at the top
     * level. [enabledFallback] is what to assume if a reply leaves `enabled` out.
     */
    public fun parseNotifySettings(
        json: String,
        enabledFallback: Boolean = true
    ): AgentNotifyStatus {
      val o = JsonReader(json).readValue() as? Map<*, *> ?: error("notify reply is not an object")
      return notifyFields(o, enabledFallback)
    }

    /**
     * The notify fields, read with [JsonReader] rather than `org.json`, for two reasons: `kinds` is
     * ordered (it is the Mac's settings order) and `org.json` only keeps key order on some
     * implementations; and this way the parse runs in a plain JVM test. A `kinds` value that is not
     * a boolean is dropped rather than guessed at; no `kinds` (an older helper) is an empty map,
     * which hides the per-kind switches.
     */
    private fun notifyFields(o: Map<*, *>, enabledFallback: Boolean): AgentNotifyStatus {
      val kinds = LinkedHashMap<String, Boolean>()
      (o["kinds"] as? Map<*, *>)?.forEach { (k, v) ->
        if (k is String && v is Boolean) kinds[k] = v
      }
      return AgentNotifyStatus(
          configured = o["configured"] as? Boolean ?: false,
          topic = o["topic"] as? String ?: "",
          enabled = o["enabled"] as? Boolean ?: enabledFallback,
          kinds = kinds,
      )
    }

    /**
     * The body of `POST /v1/notify/settings`: `enabled` and/or a partial `kinds` object. Built by
     * hand, not with `org.json`, so it is testable on a plain JVM.
     */
    public fun notifySettingsBody(
        enabled: Boolean? = null,
        kinds: Map<String, Boolean> = emptyMap(),
    ): String {
      val fields = mutableListOf<String>()
      if (enabled != null) fields += "\"enabled\":$enabled"
      if (kinds.isNotEmpty()) {
        fields +=
            kinds.entries.joinToString(",", prefix = "\"kinds\":{", postfix = "}") { (k, v) ->
              "${quoteJson(k)}:$v"
            }
      }
      return fields.joinToString(",", prefix = "{", postfix = "}")
    }

    private fun quoteJson(value: String): String = buildString {
      append('"')
      for (c in value) {
        when {
          c == '"' -> append("\\\"")
          c == '\\' -> append("\\\\")
          c < ' ' -> append(String.format(Locale.ROOT, "\\u%04x", c.code))
          else -> append(c)
        }
      }
      append('"')
    }

    /**
     * The plain label for each kind of push, as the Hosts screen shows it. A kind not listed here
     * (a newer helper) is shown by its raw name.
     */
    public val NOTIFY_KIND_LABELS: Map<String, String> =
        linkedMapOf(
            "questions" to "Claude questions and screen pairing",
            "waiting" to "A session may be stuck waiting",
            "turns" to "A session finished a turn",
            "prs" to "Pull request checks passed or failed",
            "antigravity" to "Antigravity runs from the phone finished",
            "mac" to "Mac events (helper online, file received)",
        )

    public fun notifyKindLabel(kind: String): String = NOTIFY_KIND_LABELS[kind] ?: kind

    /**
     * `GET /v1/phone`: the link as the AGENT sees it.
     *
     * Worth asking for even though the phone is the one holding the socket: a link this phone
     * thinks is up and the agent has already replaced is indistinguishable from a healthy one from
     * here, and the difference is whether tool calls arrive at all.
     */
    public fun parsePhone(json: String): AgentPhoneLink {
      val o = JSONObject(json)
      val device = o.optJSONObject("device")
      val tools = o.optJSONArray("tools")
      return AgentPhoneLink(
          connected = o.optBoolean("connected", false),
          since = o.optString("since"),
          model = device?.optString("model").orEmpty(),
          tools = (0 until (tools?.length() ?: 0)).mapNotNull { tools?.optString(it) },
          trustUntil = o.optString("trust_until").takeIf { it.isNotBlank() && it != "null" },
      )
    }

    /** `GET /v1/tv` and `POST /v1/tv/act` response parser. */
    public fun parseTv(json: String): AgentTv = TvWire.parse(json)

    /** `JSONArray` predates the collections API by two decades and iterates like it. */
    private fun <T> JSONArray?.mapObjects(build: (JSONObject) -> T): List<T> {
      val array = this ?: return emptyList()
      return (0 until array.length()).mapNotNull { array.optJSONObject(it)?.let(build) }
    }
  }
}

/**
 * A number the agent may send as JSON `null`, or leave out, meaning "no reading".
 *
 * `optDouble(key, 0.0)` turned both into a confident zero -- which is how a Mac with no battery
 * sensor reading came out as "battery 0°". NaN is folded in too, because `optDouble` returns it for
 * anything it cannot parse as a number.
 */
internal fun JSONObject.optNullableDouble(key: String): Double? {
  if (!has(key) || isNull(key)) return null
  return optDouble(key).takeUnless { it.isNaN() }
}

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

package dev.vitruvian.remote.bridge

import android.app.Notification
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.Uri
import android.os.Build
import android.os.IBinder
import android.os.SystemClock
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import dev.vitruvian.remote.MainActivity
import dev.vitruvian.remote.R
import dev.vitruvian.remote.commands.PhoneCommandTools
import dev.vitruvian.remote.comms.CommsEventBus
import dev.vitruvian.remote.comms.CommsTools
import dev.vitruvian.remote.comms.TelephonyAndSmsMonitor
import dev.vitruvian.remote.continuity.ContinuityBridgeTools
import dev.vitruvian.remote.continuity.RingManager
import dev.vitruvian.remote.continuity.TelemetryCollector
import dev.vitruvian.remote.files.SafFileTools
import dev.vitruvian.remote.media.PhoneMediaAndVolumeTools
import dev.vitruvian.remote.media.PhoneMediaMonitor
import dev.vitruvian.remote.state.AgentClient
import dev.vitruvian.remote.state.AgentHostEntry
import dev.vitruvian.remote.state.BridgeDecision
import dev.vitruvian.remote.state.BridgePolicy
import dev.vitruvian.remote.state.BridgeRestartPolicy
import dev.vitruvian.remote.state.DeepLink
import dev.vitruvian.remote.state.ExecStreamHandle
import dev.vitruvian.remote.state.HostCodec
import dev.vitruvian.remote.state.Persistence
import dev.vitruvian.remote.state.SseEvent
import dev.vitruvian.remote.state.ToolTier
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import org.json.JSONObject

/**
 * The phone's half of the bridge: one outbound link to the Mac agent, held open.
 *
 * A foreground service because that is the only way Android keeps a socket alive while the phone is
 * in a pocket. `connectedDevice` is the type: this is a continuous network connection to the user's
 * own paired Mac, has no 6-hour per 24-hour runtime limit on Android 15+ (unlike `dataSync`), and
 * is allowed to start from `BOOT_COMPLETED`. The notification it obliges us to show is the feature
 * -- it says whether the link is up and how long agents stay trusted, and it carries the Stop
 * button.
 *
 * The phone never listens. It dials out, reads `call` events, runs the tool, and posts the answer
 * back. That is what makes this work over cellular, behind NAT, with no second pairing and no wifi
 * debugging -- see `docs/phone-bridge.md`.
 */
public class PhoneBridgeService : Service() {

  private val registry = ToolRegistry()
  private var scope: CoroutineScope? = null
  private var link: Job? = null
  private var stopped: Boolean = false
  private var inForeground: Boolean = false
  private val handle = ExecStreamHandle()
  @Volatile private var activeHost: AgentHostEntry? = null
  private var telemetryCollector: TelemetryCollector? = null
  private var commsMonitor: TelephonyAndSmsMonitor? = null
  private var mediaMonitor: PhoneMediaMonitor? = null

  /**
   * "Dial now": cuts the backoff short. Conflated, because three taps on Reconnect while the loop
   * is asleep mean one attempt, not three.
   */
  private val kick = Channel<Unit>(Channel.CONFLATED)

  private val hubListener: () -> Unit = { if (inForeground) updateNotification() }

  override fun onBind(intent: Intent?): IBinder? = null

  override fun onCreate() {
    super.onCreate()
    BridgeHub.attach(this)
    BridgeHub.addListener(hubListener)
    // Nothing downstream needs to know these exist -- the descriptor list, the
    // tier gate, the approval prompt and the audit trail all read from the
    // registry. The notification and screen tools are registered here even
    // when their Settings switches are off: a tool that is missing from
    // tools/list is invisible on the Mac, whereas one that answers "turn this
    // on, here is where" is how the user finds out what to do.
    registry.registerAll(PhoneTools.standard(applicationContext))
    registry.registerAll(NotificationTools.all(applicationContext))
    registry.registerAll(ScreenTools.all(applicationContext))
    registry.registerAll(ContinuityBridgeTools.all(applicationContext) { activeHost })
    registry.registerAll(CommsTools.all(applicationContext))
    registry.registerAll(PhoneMediaAndVolumeTools.all(applicationContext))
    registry.registerAll(SafFileTools.all(applicationContext))
    registry.registerAll(PhoneCommandTools.all(applicationContext))
  }

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    BridgeHub.attach(this)
    if (intent?.action == ACTION_STOP) {
      // A user-pressed Stop must also mean "stay stopped": without this a reboot,
      // app update, or the next app launch would start the bridge again.
      val outcome = BridgeRestartPolicy.onUserStop()
      BridgeHub.setEnabled(outcome.bridgeEnabled)
      stop(outcome.linkStatus)
      return START_NOT_STICKY
    }
    stopped = false
    if (!startForegroundNotification()) {
      // Android refused startForeground (ForegroundServiceStartNotAllowedException on
      // API 31+ or SecurityException). Stop cleanly and return START_NOT_STICKY so
      // START_STICKY never turns a refused start into a crash loop, while keeping
      // bridgeEnabled true so opening the app resumes the bridge.
      val outcome = BridgeRestartPolicy.onStartRefused(BridgeHub.enabled())
      stop(outcome.linkStatus)
      return START_NOT_STICKY
    }
    running = true
    // Reconnect also starts the service when it was not running, so the
    // loop below is launched either way; the kick only matters to one asleep.
    if (intent?.action == ACTION_RECONNECT) kick.trySend(Unit)
    if (link == null) {
      val created = CoroutineScope(SupervisorJob() + Dispatchers.IO)
      scope = created
      telemetryCollector = TelemetryCollector(applicationContext, created)
      link = created.launch { linkLoop() }
      created.launch { notificationTicker() }
    }
    // STICKY: the system killing this for memory is exactly the case where the
    // bridge should come back on its own -- the phone is in a pocket and
    // nobody is going to notice it went quiet.
    return START_STICKY
  }

  override fun onTimeout(startId: Int, fgsType: Int) {
    // Android 15+ defence: connectedDevice has no system time cap today, but if
    // the platform ever times this foreground service out we must stopSelf()
    // within seconds to avoid a RemoteServiceException crash while keeping
    // bridgeEnabled true so the bridge comes back when next allowed.
    BridgeHub.attach(this)
    val outcome = BridgeRestartPolicy.onSystemTimeout(BridgeHub.enabled())
    stop(outcome.linkStatus)
  }

  override fun onDestroy() {
    BridgeHub.removeListener(hubListener)
    stop()
    RingManager.stop(applicationContext)
    PhoneTools.shutdownMlKitTts()
    super.onDestroy()
  }

  private fun stop(status: String = BridgeRestartPolicy.STATUS_OFF) {
    running = false
    commsMonitor?.stop()
    commsMonitor = null
    mediaMonitor?.stop()
    mediaMonitor = null
    CommsEventBus.detach()
    telemetryCollector?.stop()
    telemetryCollector = null
    activeHost = null
    handle.cancel()
    link = null
    scope?.cancel()
    scope = null
    if (!stopped) {
      stopped = true
      BridgeHub.setLink(false, status)
    }
    if (inForeground) {
      inForeground = false
      runCatching { ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE) }
    }
    runCatching { stopSelf() }
  }

  // --- the link ---------------------------------------------------------

  /**
   * Dials the Mac, reads until the stream ends, waits, dials again.
   *
   * Backoff doubles from two seconds to a minute because the two reasons a link ends are opposite:
   * the agent restarting (back in seconds) and the phone being somewhere with no signal (back in
   * however long the train takes). A fixed two-second retry would be a battery drain in the second
   * case; a fixed minute would make the first case feel broken.
   */
  private suspend fun linkLoop() {
    var backoffMs = MIN_BACKOFF_MS
    val store = Persistence(applicationContext)
    while (scope?.isActive == true) {
      val host = selectedHost(store)
      when {
        host == null || host.url.isBlank() ->
            BridgeHub.setLink(false, "no Mac selected — add one on the Settings screen")
        host.token.isBlank() ->
            BridgeHub.setLink(
                false,
                "not paired with ${host.alias.ifBlank { "the Mac" }} — pair on the Settings screen")
        else -> connect(store, host)
      }
      if (handle.cancelled) return
      // Asleep until the backoff runs out or someone asks for a retry.
      val kicked = withTimeoutOrNull(backoffMs) { kick.receive() } != null
      backoffMs = if (kicked) MIN_BACKOFF_MS else (backoffMs * 2).coerceAtMost(MAX_BACKOFF_MS)
      // A link that came up and stayed up resets the wait: an agent restarting
      // twice in a morning should not leave the phone waiting a minute.
      if (BridgeHub.linked) backoffMs = MIN_BACKOFF_MS
    }
  }

  private suspend fun connect(store: Persistence, host: AgentHostEntry) {
    val client = AgentClient.forHost(host)
    val deviceName = store.deviceName.ifBlank { Build.MODEL.orEmpty() }
    BridgeHub.activeHostName = host.alias.ifBlank { HostCodec.aliasFor(host.url) }
    val body =
        BridgePolicy.encodeLinkBody(
            model = Build.MODEL.orEmpty(),
            android = Build.VERSION.RELEASE.orEmpty(),
            tools = registry.descriptors(),
            deviceId = store.deviceId,
            deviceName = deviceName,
        )
    BridgeHub.setLink(false, "connecting to ${host.alias.ifBlank { "the Mac" }}…")
    updateNotification()
    activeHost = host
    try {
      runCatching { client.phoneLink(body, handle) { event -> onEvent(client, event) } }
          .onFailure { failure ->
            BridgeHub.setLink(false, failure.message?.lineSequence()?.first() ?: "no answer")
          }
    } finally {
      commsMonitor?.stop()
      commsMonitor = null
      mediaMonitor?.stop()
      mediaMonitor = null
      CommsEventBus.detach()
      telemetryCollector?.stop()
      activeHost = null
    }
    if (!handle.cancelled && BridgeHub.linked) {
      BridgeHub.setLink(false, "the Mac closed the link")
    }
    updateNotification()
  }

  /**
   * One event off the link.
   *
   * A `call` is dispatched to its own coroutine on purpose: a tool that waits sixty seconds for
   * someone to tap Approve must not stop the reader, or the `ping` that proves the link is alive
   * would be sixty seconds late and a second call could not arrive at all.
   */
  private fun onEvent(client: AgentClient, event: SseEvent) {
    when (event.name) {
      "hello" -> {
        BridgeHub.setLink(true, "linked")
        telemetryCollector?.start(client)
        scope?.let { activeScope -> CommsEventBus.attach(client, activeScope) }
        commsMonitor?.stop()
        commsMonitor = TelephonyAndSmsMonitor(applicationContext).also { it.start() }
        mediaMonitor?.stop()
        mediaMonitor = PhoneMediaMonitor(applicationContext).also { it.start() }
        BridgeNotificationListener.pushInitialSnapshot(applicationContext)
        updateNotification()
      }
      "ping" -> Unit
      "call" -> {
        val o = runCatching { JSONObject(event.data) }.getOrNull() ?: return
        val id = o.optString("id")
        val name = o.optString("tool")
        val arguments = o.optJSONObject("arguments") ?: JSONObject()
        if (id.isBlank() || name.isBlank()) return
        scope?.launch { handleCall(client, id, name, arguments) }
      }
      else -> Unit
    }
  }

  /** The approval rule, the tool, the audit line and the answer, in that order. */
  private suspend fun handleCall(
      client: AgentClient,
      id: String,
      name: String,
      arguments: JSONObject,
  ) {
    val flatArgs = flatten(arguments)
    val summary = BridgePolicy.summarize(flatArgs)
    val tool = registry.get(name)
    if (tool == null) {
      BridgeHub.record(name, summary, "no such tool", "—")
      client.phoneResult(id, "this phone has no tool called $name", true)
      return
    }
    val effectiveTier = BridgePolicy.effectiveTier(tool.name, tool.tier, flatArgs)
    val decision =
        BridgePolicy.decide(effectiveTier, BridgeHub.trustUntil, System.currentTimeMillis())
    val approver: String
    when (decision) {
      is BridgeDecision.Deny -> {
        BridgeHub.record(name, summary, "denied", "trust window closed")
        client.phoneResult(id, decision.reason, true)
        return
      }
      BridgeDecision.Allow ->
          // Read tools are never gated; act and outbound got here because the
          // window is open, and the audit line must say which of the two it was.
          approver = if (effectiveTier == ToolTier.Read) "read tier" else "trust window"
      BridgeDecision.Prompt -> {
        val answer = BridgeHub.awaitApproval(id, name, question(name, arguments))
        when (answer) {
          null -> {
            BridgeHub.record(name, summary, "no answer", "nobody")
            client.phoneResult(id, BridgePolicy.NO_ANSWER, true)
            return
          }
          false -> {
            BridgeHub.record(name, summary, "denied", "person")
            client.phoneResult(id, BridgePolicy.REFUSED, true)
            return
          }
          true -> approver = "approved"
        }
      }
    }
    val result =
        runCatching { withContext(Dispatchers.IO) { tool.call(arguments) } }
            .getOrElse { ToolResult("the tool failed: ${it.message}", true) }
    BridgeHub.record(name, summary, if (result.isError) "error" else "ok", approver)
    client.phoneResult(id, result.text, result.isError, result.imageBase64, result.imageMimeType)
  }

  /**
   * The sentence on the approval notification.
   *
   * Names the recipient and quotes the start of the message, because "an agent wants to send an
   * SMS" is not something anyone can answer: what makes the difference between yes and no is who it
   * is going to and what it says.
   */
  private fun question(name: String, arguments: JSONObject): String =
      when (name) {
        "sms.send" -> {
          val addrs = arguments.optJSONArray("addresses")
          val target =
              if (addrs != null && addrs.length() > 1) {
                (0 until addrs.length()).joinToString(", ") { addrs.optString(it) }
              } else {
                arguments.optString("to")
              }
          val mediaTag = if (arguments.optString("media_base64").isNotBlank()) " [+ image]" else ""
          val preview = arguments.optString("body").ifBlank { arguments.optString("text") }
          "send SMS/MMS$mediaTag to $target : \"${preview.take(BridgePolicy.TEXT_VALUE_MAX)}…\""
        }
        "calls.dial" -> "call ${arguments.optString("number")}"
        "phone.telephony.action" ->
            when (arguments.optString("action").trim().lowercase()) {
              "decline" -> "decline incoming phone call"
              "reply_sms" ->
                  "send SMS to ${arguments.optString("number")} : " +
                      "\"${arguments.optString("text").take(BridgePolicy.TEXT_VALUE_MAX)}…\""
              else -> "run $name ${BridgePolicy.summarize(flatten(arguments))}"
            }
        else -> "run $name ${BridgePolicy.summarize(flatten(arguments))}"
      }

  private fun flatten(arguments: JSONObject): List<Pair<String, String>> =
      arguments
          .keys()
          .asSequence()
          .map { key -> key to arguments.opt(key)?.toString().orEmpty() }
          .toList()

  private fun selectedHost(store: Persistence): AgentHostEntry? {
    val hosts = store.hosts
    val id = store.selectedHostId
    return hosts.firstOrNull { it.id == id } ?: hosts.firstOrNull()
  }

  // --- the notification -------------------------------------------------

  private fun startForegroundNotification(): Boolean {
    val type =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
          ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE
        } else {
          0
        }
    return try {
      ServiceCompat.startForeground(this, NOTIFICATION_ID, buildNotification(), type)
      inForeground = true
      true
    } catch (_: SecurityException) {
      false
    } catch (e: IllegalStateException) {
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
        false
      } else {
        throw e
      }
    }
  }

  /**
   * Redraws the notification while nothing else is happening.
   *
   * The trust window is a countdown, and a countdown that only updates when a tool runs is a
   * countdown that says "58 min left" an hour after it closed.
   */
  private suspend fun notificationTicker() {
    while (scope?.isActive == true) {
      updateNotification()
      delay(TICK_MS)
    }
  }

  private fun updateNotification() {
    runCatching {
      getSystemService(android.app.NotificationManager::class.java)
          ?.notify(NOTIFICATION_ID, buildNotification())
    }
  }

  private fun buildNotification(): Notification {
    val open = BridgeHub.trustOpen()
    val trust = if (open) "agents trusted · ${BridgeHub.trustRemaining()}" else "agents not trusted"
    val stop =
        PendingIntent.getService(
            this,
            0,
            Intent(this, PhoneBridgeService::class.java).setAction(ACTION_STOP),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
    val openApp =
        PendingIntent.getActivity(
            this,
            1,
            Intent(
                    Intent.ACTION_VIEW,
                    Uri.parse(DeepLink.uriFor("hosts")),
                    this,
                    MainActivity::class.java,
                )
                .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP)
                .putExtra(MainActivity.EXTRA_CREATED_AT, SystemClock.elapsedRealtimeNanos()),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
    return NotificationCompat.Builder(this, BridgeHub.CHANNEL_LINK)
        .setSmallIcon(R.drawable.ic_notification)
        .setContentTitle(
            if (BridgeHub.linked) "Phone bridge · linked"
            else "Phone bridge · ${BridgeHub.linkStatus}")
        .setContentText(trust)
        .setOngoing(true)
        .setOnlyAlertOnce(true)
        .setPriority(NotificationCompat.PRIORITY_LOW)
        .setContentIntent(openApp)
        .addAction(0, "Stop bridge", stop)
        .build()
  }

  public companion object {
    /** Whether [PhoneBridgeService] is currently active in this process. */
    @Volatile
    public var running: Boolean = false
      private set

    /** The notification action, and what the Stop button sends. */
    public const val ACTION_STOP: String = "dev.vitruvian.remote.bridge.STOP"

    /** Dial the Mac now; starts the service first if it is not running. */
    public const val ACTION_RECONNECT: String = "dev.vitruvian.remote.bridge.RECONNECT"

    private const val NOTIFICATION_ID = 0x8101
    private const val MIN_BACKOFF_MS = 2_000L
    private const val MAX_BACKOFF_MS = 60_000L
    private const val TICK_MS = 30_000L

    /** Starts the bridge. Safe to call when it is already running. */
    public fun start(context: Context) {
      ContextCompat.startForegroundService(context, Intent(context, PhoneBridgeService::class.java))
    }

    /** Starts it if needed and dials now instead of waiting out the backoff. */
    public fun reconnect(context: Context) {
      ContextCompat.startForegroundService(
          context, Intent(context, PhoneBridgeService::class.java).setAction(ACTION_RECONNECT))
    }

    /** Stops it, through the same path the notification's button uses. */
    public fun stop(context: Context) {
      runCatching {
        context.startService(Intent(context, PhoneBridgeService::class.java).setAction(ACTION_STOP))
      }
    }
  }
}

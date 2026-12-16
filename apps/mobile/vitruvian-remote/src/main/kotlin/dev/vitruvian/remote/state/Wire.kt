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

/**
 * The three wire formats the phone parses by hand, kept away from Compose and from Android.
 *
 * Each of these fails SILENTLY when it is wrong, which is the same reason `HidCodes` and
 * `WakeOnLan` live in their own libraries: a server-sent event whose `data:` was split across two
 * reads is dropped with no error anywhere, a host list that decodes to nothing looks exactly like a
 * phone that was never paired, and a deep link that does not parse simply opens the Home screen.
 * None of the three would fail a build or raise an exception, so they get a JVM test that runs on
 * every PR instead of a device someone has to hold.
 *
 * There is no `org.json` here on purpose: it is part of the Android platform, not of the JVM, and a
 * file that imports it can only be tested on a device. The JSON reader below is the small price of
 * a test that runs in CI.
 */

// --- server-sent events -------------------------------------------------

/**
 * One event from `POST /v1/exec/stream`.
 *
 * [name] is the `event:` field ("line" or "exit"); [data] is the concatenated `data:` payload.
 */
public data class SseEvent(val name: String, val data: String)

/**
 * The SSE reader, as an incremental state machine.
 *
 * Fed raw chunks rather than whole lines because that is what a socket actually delivers: one read
 * can end halfway through `data: {"stream":"stdo`, and a parser that assumed a chunk was a line
 * would drop the rest of that command's output without a word. The trailing partial line is held
 * until the read that finishes it.
 *
 * Per the SSE grammar: a line beginning `:` is a comment (the agent's 15-second keepalive) and is
 * ignored, a blank line dispatches whatever has accumulated, and repeated `data:` lines are joined
 * with newlines. `\r\n` is accepted as well as `\n` because nothing guarantees which one arrives.
 */
public class SseParser {
  private val pending = StringBuilder()
  private var name = ""
  private val data = StringBuilder()
  private var hasData = false

  /** Feeds one chunk, calling [emit] once per completed event, in order. */
  public fun feed(chunk: String, emit: (SseEvent) -> Unit) {
    for (char in chunk) {
      if (char == '\n') {
        val line = pending.toString().removeSuffix("\r")
        pending.setLength(0)
        onLine(line, emit)
      } else {
        pending.append(char)
      }
    }
  }

  /**
   * Dispatches whatever is still buffered when the connection closes.
   *
   * An agent that exits without a trailing blank line would otherwise have its LAST event -- which
   * is always `exit`, the one carrying the exit code -- silently thrown away.
   */
  public fun close(emit: (SseEvent) -> Unit) {
    if (pending.isNotEmpty()) {
      val line = pending.toString().removeSuffix("\r")
      pending.setLength(0)
      onLine(line, emit)
    }
    dispatch(emit)
  }

  private fun onLine(line: String, emit: (SseEvent) -> Unit) {
    when {
      line.isEmpty() -> dispatch(emit)
      line.startsWith(":") -> Unit // comment: the keepalive, and nothing else
      else -> {
        val field = line.substringBefore(':')
        // "data: x" and "data:x" are the same field; exactly one leading
        // space after the colon is part of the grammar, not of the value.
        val value = line.substringAfter(':', missingDelimiterValue = "").removePrefix(" ")
        when (field) {
          "event" -> name = value
          "data" -> {
            if (hasData) data.append('\n')
            data.append(value)
            hasData = true
          }
          // id, retry and anything else this agent never sends.
          else -> Unit
        }
      }
    }
  }

  private fun dispatch(emit: (SseEvent) -> Unit) {
    if (!hasData && name.isEmpty()) return
    emit(SseEvent(name, data.toString()))
    name = ""
    data.setLength(0)
    hasData = false
  }
}

// --- the host list ------------------------------------------------------

/**
 * One saved Mac.
 *
 * [id] is generated on the phone and never leaves it; it is what the selection and every per-host
 * setting hang off, so an alias the user renames does not orphan the token. [lanBaseUrl] is an
 * optional local-network fallback (from QR pairing or manual entry) used automatically when [url]
 * cannot be reached.
 */
public data class AgentHostEntry(
    val id: String,
    val alias: String,
    val url: String,
    val token: String,
    val mac: String,
    val lanBaseUrl: String? = null,
)

/**
 * The host list's storage format: a JSON array, one object per Mac.
 *
 * JSON rather than the separator-delimited records the macros use, because this list grows fields
 * (a per-host refresh interval, a note) and an unknown key must be ignorable rather than fatal.
 * Written and read here rather than with `org.json` so that the round trip -- the part that would
 * silently lose every paired Mac if it were wrong -- has a test that runs without a device.
 */
public object HostCodec {
  public fun encode(hosts: List<AgentHostEntry>): String =
      hosts.joinToString(",", prefix = "[", postfix = "]") { host ->
        buildString {
          append('{')
          field("id", host.id)
          append(',')
          field("alias", host.alias)
          append(',')
          field("url", host.url)
          append(',')
          field("token", host.token)
          append(',')
          field("mac", host.mac)
          val lan = host.lanBaseUrl?.trim().orEmpty()
          if (lan.isNotEmpty()) {
            append(',')
            field("lan_base_url", lan)
          }
          append('}')
        }
      }

  /**
   * Decodes what [encode] wrote. Anything unparseable decodes to an empty list.
   *
   * An entry with no URL is dropped: it would show as a host row that can never connect and offers
   * nothing to fix it.
   */
  public fun decode(text: String): List<AgentHostEntry> {
    val value = runCatching { JsonReader(text).readValue() }.getOrNull() ?: return emptyList()
    val array = value as? List<*> ?: return emptyList()
    return array.mapNotNull { element ->
      val o = element as? Map<*, *> ?: return@mapNotNull null
      val url = o.string("url")
      if (url.isBlank()) return@mapNotNull null
      val rawAlias = o.string("alias")
      val normalizedAlias =
          if (rawAlias == legacyAliasFor(url) && rawAlias != aliasFor(url)) {
            aliasFor(url)
          } else {
            rawAlias
          }
      val lan = o.string("lan_base_url").ifBlank { o.string("lanBaseUrl") }.trim().ifBlank { null }
      AgentHostEntry(
          id = o.string("id").ifBlank { url },
          alias = normalizedAlias,
          url = url,
          token = o.string("token"),
          mac = o.string("mac"),
          lanBaseUrl = lan,
      )
    }
  }

  /**
   * The single-host settings, as a one-entry list.
   *
   * v1.1 stored one URL, one token, one MAC and one alias in four keys. Folding them into the list
   * rather than starting empty is the difference between an upgrade and a re-pairing: the token is
   * the part that cannot be typed back in.
   *
   * A blank URL means there was never a host, and the result is an empty list -- not a nameless
   * entry pointing at nothing.
   */
  public fun migrate(
      url: String,
      token: String,
      mac: String,
      alias: String,
  ): List<AgentHostEntry> {
    val trimmed = url.trim()
    if (trimmed.isBlank()) return emptyList()
    return listOf(
        AgentHostEntry(
            id = MIGRATED_ID,
            alias = alias.trim().ifBlank { aliasFor(trimmed) },
            url = trimmed,
            token = token.trim(),
            mac = mac.trim(),
        ))
  }

  /**
   * A default name for a host the user has not named: the address, without the noise.
   *
   * `http://atlas.example.ts.net:7411/` becomes `atlas`, which is what the top-bar chip has room
   * for and what the person calls the machine anyway. IPv4 and bracketed IPv6 literals are kept
   * intact (without port) so `http://10.0.2.2:7411` is not shortened to `10`.
   */
  public fun aliasFor(url: String): String {
    val authority = url.trim().substringAfter("://").substringBefore('/')
    if (authority.startsWith('[') && authority.contains(']')) {
      return authority.substringBefore(']') + ']'
    }
    val host = authority.substringBefore(':')
    if (isIpv4Literal(host)) return host
    return host.substringBefore('.').ifBlank { "mac" }
  }

  /** True when [alias] was not typed by the user (blank, or matches [aliasFor]). */
  public fun isAutoAlias(alias: String, url: String): Boolean {
    val trimmed = alias.trim()
    return trimmed.isEmpty() || trimmed == aliasFor(url) || trimmed == legacyAliasFor(url)
  }

  private fun isIpv4Literal(host: String): Boolean {
    val parts = host.split('.')
    return parts.size == 4 &&
        parts.all { part ->
          part.isNotEmpty() &&
              part.length <= 3 &&
              part.all { it.isDigit() } &&
              (part.toIntOrNull() ?: 999) in 0..255
        }
  }

  private fun legacyAliasFor(url: String): String =
      url.trim()
          .substringAfter("://")
          .substringBefore('/')
          .substringBefore(':')
          .substringBefore('.')
          .ifBlank { "mac" }

  /** The stable id of the host carried over from the single-host settings. */
  public const val MIGRATED_ID: String = "host-1"

  private fun Map<*, *>.string(key: String): String = (this[key] as? String).orEmpty()

  private fun StringBuilder.field(key: String, value: String) {
    append('"').append(key).append("\":")
    jsonQuote(value)
  }
}

private fun StringBuilder.jsonQuote(value: String) {
  append('"')
  for (c in value) {
    when (c) {
      '"' -> append("\\\"")
      '\\' -> append("\\\\")
      '\n' -> append("\\n")
      '\r' -> append("\\r")
      '\t' -> append("\\t")
      else -> if (c < ' ') append("\\u").append(c.code.toString(16).padStart(4, '0')) else append(c)
    }
  }
  append('"')
}

// --- Vitruvian Speaker's sources and recent broadcasts ------------------------

/** One Vitruvian Speaker broadcast, as `/v1/speaker` lists it in `last` and `recent`. */
public data class AgentLastBroadcast(
    val text: String,
    val target: String,
    val source: String,
    val at: String,
    val id: String = "",
)

/** One system speech voice reported by `GET /v1/speaker`. */
public data class AgentVoice(
    val id: String,
    val name: String,
    val lang: String,
)

/** One Google Home structure reported by `GET /v1/speaker`. */
public data class AgentHome(
    val id: String,
    val name: String,
    val selected: Boolean = false,
)

/** One coding agent's hook and instruction status reported by `GET /v1/speaker`. */
public data class AgentHookStatus(
    val agent: String,
    val hookState: String,
    val speaksTwice: Boolean = false,
    val configuredByInstruction: Boolean = false,
    val agentSlug: String = "",
    val staleCommand: String? = null,
    val hookProgram: String? = null,
) {
  val canonicalSlug: String
    get() =
        agentSlug.ifBlank {
          when (agent.trim().lowercase()) {
            "claude code",
            "claude-code",
            "claude" -> "claude-code"
            "antigravity" -> "antigravity"
            "opencode" -> "opencode"
            "codex" -> "codex"
            else -> agent.trim().lowercase().replace(' ', '-')
          }
        }
}

/**
 * One Beeper or Courier network reported by `GET /v1/speaker` (`reading`, `muted`, or `skipped`).
 * [readAnyway] is Courier's only: read through Courier although Vitruvian Speaker's own Slack or
 * Google Chat reader covers it.
 */
public data class AgentBeeperNetwork(
    val key: String,
    val name: String,
    val state: String,
    val readAnyway: Boolean = false,
)

/** One cloned voice from `custom_voices`; its [id] is a valid `gemini_voice`. */
public data class AgentCustomVoice(val id: String, val name: String)

/** One selectable option in a Vitruvian Speaker catalog setting (`choices[]`). */
public data class VitruvianSpeakerChoice(val value: String, val label: String)

/** Numeric range, step and default for a Vitruvian Speaker `.number` catalog setting (`limits`). */
public data class VitruvianSpeakerLimits(
    val min: Double,
    val max: Double,
    val step: Double,
    val defaultValue: Double,
) {
  public val minInt: Int
    get() = min.toInt()

  public val maxInt: Int
    get() = max.toInt()

  public val stepInt: Int
    get() = step.toInt()
}

/** One entry in Vitruvian Speaker's `settings[]` catalog relayed by `GET /v1/speaker`. */
public data class VitruvianSpeakerSetting(
    val key: String,
    val kind: String,
    val label: String,
    val stringValue: String = "",
    val boolValue: Boolean? = null,
    val numberValue: Double? = null,
    val shown: Boolean = true,
    val choices: List<VitruvianSpeakerChoice> = emptyList(),
    val limits: VitruvianSpeakerLimits? = null,
)

/** Lookup wrapper over Vitruvian Speaker's `settings[]` catalog. */
public class VitruvianSpeakerCatalog(
    public val settings: List<VitruvianSpeakerSetting> = emptyList()
) {
  private val byKey: Map<String, VitruvianSpeakerSetting> = settings.associateBy { it.key }

  public val isEmpty: Boolean
    get() = settings.isEmpty()

  public operator fun get(key: String): VitruvianSpeakerSetting? = byKey[key]

  override fun equals(other: Any?): Boolean =
      other is VitruvianSpeakerCatalog && settings == other.settings

  override fun hashCode(): Int = settings.hashCode()
}

/** Pure-JVM wire representation of one entry in `targets[]` from `GET /v1/speaker`. */
public data class VitruvianSpeakerTargetWire(
    val key: String,
    val name: String,
    val room: String,
    val type: String,
    val selected: Boolean,
    val displayLine: String = "",
)

/**
 * The parts of `GET /v1/speaker` added in agent v1.10+: which senders Vitruvian Speaker speaks for,
 * and its newest broadcasts.
 *
 * Each switch is null when the key is absent -- an agent older than v1.10 -- so the dashboard hides
 * it instead of drawing a guess that the Mac would then refuse. That distinction is the whole
 * point, and it fails silently if wrong, so it is parsed here, where a JVM test reaches it.
 */
public data class VitruvianSpeakerSources(
    val announceClaudeCode: Boolean?,
    val announceAntigravity: Boolean?,
    val announceOpenCode: Boolean?,
    val announceCodex: Boolean?,
    val slackEnabled: Boolean?,
    val googleChatEnabled: Boolean?,
    val beeperEnabled: Boolean?,
    val recent: List<AgentLastBroadcast>,
    val localEngine: String = "apple",
    val geminiVoice: String = "Kore",
    val hasGeminiKey: Boolean = false,
    val announcementStyle: String = "verbatim",
    val styleModel: String = "apple",
    val activeDoor: String = "app",
    val appInstalled: Boolean? = null,
    val extensionInstalled: Boolean = false,
    val ownerRunning: Boolean? = null,
    val genericSettings: Boolean = false,
    val beeperAnnounce: String = "direct_and_mentions",
    val muteOwnMessages: Boolean? = null,
    val beeperNetworks: List<AgentBeeperNetwork> = emptyList(),
    val speakPhone: Boolean? = null,
    val phonePauseMedia: Boolean = false,
    val phoneHeadphonesOnly: Boolean = false,
    val phoneConnected: Boolean = false,
    val homeCastVoice: Boolean = false,
    val customVoices: List<AgentCustomVoice> = emptyList(),
    val customStylePrompt: String = "",
    val quietHoursActive: Boolean = false,
    val quietHoursStart: String = VitruvianSpeakerWire.DEFAULT_QUIET_START,
    val quietHoursEnd: String = VitruvianSpeakerWire.DEFAULT_QUIET_END,
    val snoozeUntil: String? = null,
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
    /** Courier's switch; null from an older agent, which does not know Courier. */
    val courierEnabled: Boolean? = null,
    /** Whether announcements say who they are from: `off`, `app` or `app_and_session`. */
    val announceSource: String = "off",
    val courierAnnounce: String = "direct_and_mentions",
    val courierNetworks: List<AgentBeeperNetwork> = emptyList(),
    /** Whether a Courier token is saved on the Mac. The token itself never comes to the phone. */
    val hasCourierToken: Boolean = false,
    /**
     * Whether the running monitor has listed each app's networks; null from an older agent. Until
     * it has, only the saved mutes are known, and the phone says where the others will show.
     */
    val beeperNetworksListed: Boolean? = null,
    val courierNetworksListed: Boolean? = null,
    val settings: List<VitruvianSpeakerSetting> = emptyList(),
    val catalog: VitruvianSpeakerCatalog = VitruvianSpeakerCatalog(settings),
    val outputsLabel: String? = null,
    val outputsFooter: String? = null,
    val targets: List<VitruvianSpeakerTargetWire> = emptyList(),
)

public object VitruvianSpeakerWire {
  public const val DEFAULT_QUIET_START: String = "22:00"
  public const val DEFAULT_QUIET_END: String = "07:00"
  public const val DEFAULT_POLL_INTERVAL: Int = 15

  /**
   * Reads the v1.10+ fields; anything unparseable reads as an older agent (all null, no history,
   * default local engine and style).
   */
  public fun sources(json: String): VitruvianSpeakerSources {
    val o =
        runCatching { JsonReader(json).readValue() as? Map<*, *> }.getOrNull()
            ?: emptyMap<Any, Any>()
    fun flag(key: String): Boolean? = o[key] as? Boolean
    fun str(key: String, def: String): String =
        (o[key] as? String)?.takeIf { it.isNotBlank() } ?: def
    val recent =
        (o["recent"] as? List<*>).orEmpty().mapNotNull { element ->
          val it = element as? Map<*, *> ?: return@mapNotNull null
          AgentLastBroadcast(
              id = it["id"] as? String ?: "",
              text = it["text"] as? String ?: "",
              target = it["target"] as? String ?: "",
              source = it["source"] as? String ?: "",
              at = it["at"] as? String ?: "",
          )
        }

    fun networks(field: String): List<AgentBeeperNetwork> =
        (o[field] as? List<*>).orEmpty().mapNotNull { element ->
          val it = element as? Map<*, *> ?: return@mapNotNull null
          val key = (it["key"] as? String)?.trim().orEmpty()
          if (key.isEmpty()) return@mapNotNull null
          AgentBeeperNetwork(
              key = key,
              name = (it["name"] as? String)?.takeIf { n -> n.isNotBlank() } ?: key,
              state = (it["state"] as? String)?.takeIf { s -> s.isNotBlank() } ?: "reading",
              readAnyway = it["read_anyway"] as? Boolean ?: false,
          )
        }
    val beeperNetworks = networks("beeper_networks")
    val customVoices =
        (o["custom_voices"] as? List<*>).orEmpty().mapNotNull { element ->
          val it = element as? Map<*, *> ?: return@mapNotNull null
          val id = (it["id"] as? String)?.trim().orEmpty()
          if (id.isEmpty()) return@mapNotNull null
          AgentCustomVoice(
              id = id,
              name = (it["name"] as? String)?.takeIf { n -> n.isNotBlank() } ?: id,
          )
        }
    val availableVoices =
        (o["available_voices"] as? List<*>).orEmpty().mapNotNull { element ->
          val it = element as? Map<*, *> ?: return@mapNotNull null
          val id = (it["id"] as? String)?.trim().orEmpty()
          if (id.isEmpty()) return@mapNotNull null
          AgentVoice(
              id = id,
              name = (it["name"] as? String)?.takeIf { n -> n.isNotBlank() } ?: id,
              lang = (it["lang"] as? String).orEmpty(),
          )
        }
    val homes =
        (o["homes"] as? List<*>).orEmpty().mapNotNull { element ->
          val it = element as? Map<*, *> ?: return@mapNotNull null
          val id = (it["id"] as? String)?.trim().orEmpty()
          if (id.isEmpty()) return@mapNotNull null
          AgentHome(
              id = id,
              name = (it["name"] as? String)?.takeIf { n -> n.isNotBlank() } ?: id,
              selected = (it["selected"] as? Boolean) ?: false,
          )
        }
    val agents =
        (o["agents"] as? List<*>).orEmpty().mapNotNull { element ->
          val it = element as? Map<*, *> ?: return@mapNotNull null
          val agent = (it["agent"] as? String)?.trim().orEmpty()
          if (agent.isEmpty()) return@mapNotNull null
          AgentHookStatus(
              agent = agent,
              hookState = (it["hook_state"] as? String).orEmpty(),
              speaksTwice = (it["speaks_twice"] as? Boolean) ?: false,
              configuredByInstruction = (it["configured_by_instruction"] as? Boolean) ?: false,
              agentSlug = (it["agent_slug"] as? String).orEmpty(),
              staleCommand = (it["stale_command"] as? String)?.takeIf { s -> s.isNotBlank() },
              hookProgram = (it["hook_program"] as? String)?.takeIf { s -> s.isNotBlank() },
          )
        }
    val quiet = o["quiet_hours"] as? Map<*, *>
    val quietHoursStart =
        (quiet?.get("start") as? String)?.takeIf { it.isNotBlank() } ?: DEFAULT_QUIET_START
    val quietHoursEnd =
        (quiet?.get("end") as? String)?.takeIf { it.isNotBlank() } ?: DEFAULT_QUIET_END
    val pollInterval = (o["poll_interval"] as? Number)?.toInt() ?: DEFAULT_POLL_INTERVAL
    val settings =
        (o["settings"] as? List<*>).orEmpty().mapNotNull { element ->
          val it = element as? Map<*, *> ?: return@mapNotNull null
          val key = (it["key"] as? String)?.trim().orEmpty()
          val kind = (it["kind"] as? String)?.trim().orEmpty()
          val label = (it["label"] as? String).orEmpty()
          if (key.isEmpty() || kind.isEmpty()) return@mapNotNull null
          val rawValue = it["value"]
          val choices =
              (it["choices"] as? List<*>).orEmpty().mapNotNull { ch ->
                val c = ch as? Map<*, *> ?: return@mapNotNull null
                val v = c["value"] as? String ?: return@mapNotNull null
                val l = c["label"] as? String ?: v
                VitruvianSpeakerChoice(value = v, label = l)
              }
          val limMap = it["limits"] as? Map<*, *>
          val limits =
              if (limMap != null) {
                val min = (limMap["min"] as? Number)?.toDouble()
                val max = (limMap["max"] as? Number)?.toDouble()
                val step = (limMap["step"] as? Number)?.toDouble()
                val def = (limMap["default_value"] as? Number)?.toDouble()
                if (min != null && max != null && step != null && def != null) {
                  VitruvianSpeakerLimits(min = min, max = max, step = step, defaultValue = def)
                } else null
              } else null
          VitruvianSpeakerSetting(
              key = key,
              kind = kind,
              label = label,
              stringValue =
                  when (rawValue) {
                    is String -> rawValue
                    is Boolean -> rawValue.toString()
                    is Number -> {
                      val d = rawValue.toDouble()
                      if (d % 1.0 == 0.0) d.toLong().toString() else d.toString()
                    }
                    else -> ""
                  },
              boolValue = rawValue as? Boolean,
              numberValue = (rawValue as? Number)?.toDouble(),
              shown = (it["shown"] as? Boolean) ?: true,
              choices = choices,
              limits = limits,
          )
        }
    val outputsLabel = o["outputs_label"] as? String
    val outputsFooter = o["outputs_footer"] as? String
    val targets =
        (o["targets"] as? List<*>).orEmpty().mapNotNull { element ->
          val it = element as? Map<*, *> ?: return@mapNotNull null
          val key = (it["key"] as? String).orEmpty()
          val name = (it["name"] as? String).orEmpty()
          if (key.isEmpty() && name.isEmpty()) return@mapNotNull null
          VitruvianSpeakerTargetWire(
              key = key,
              name = name,
              room = (it["room"] as? String).orEmpty(),
              type = (it["type"] as? String).orEmpty(),
              selected = (it["selected"] as? Boolean) ?: false,
              displayLine = (it["display_line"] as? String).orEmpty(),
          )
        }
    return VitruvianSpeakerSources(
        announceClaudeCode = flag("announce_claude_code"),
        announceAntigravity = flag("announce_antigravity"),
        announceOpenCode = flag("announce_opencode"),
        announceCodex = flag("announce_codex"),
        slackEnabled = flag("slack_enabled"),
        googleChatEnabled = flag("google_chat_enabled"),
        beeperEnabled = flag("beeper_enabled"),
        recent = recent,
        localEngine = str("local_engine", "apple"),
        geminiVoice = str("gemini_voice", "Kore"),
        hasGeminiKey = flag("has_gemini_key") ?: false,
        announcementStyle = str("announcement_style", "verbatim"),
        styleModel = str("style_model", "apple"),
        activeDoor = str("active_door", "app"),
        appInstalled = flag("app_installed"),
        extensionInstalled = flag("extension_installed") ?: false,
        ownerRunning = flag("owner_running"),
        genericSettings = flag("generic_settings") ?: false,
        beeperAnnounce = str("beeper_announce", "direct_and_mentions"),
        muteOwnMessages = flag("mute_own_messages"),
        beeperNetworks = beeperNetworks,
        speakPhone = flag("speak_phone"),
        phonePauseMedia = flag("phone_pause_media") ?: false,
        phoneHeadphonesOnly = flag("phone_headphones_only") ?: false,
        phoneConnected = flag("phone_connected") ?: false,
        homeCastVoice = flag("home_cast_voice") ?: false,
        customVoices = customVoices,
        customStylePrompt = (o["custom_style_prompt"] as? String).orEmpty(),
        quietHoursActive = flag("quiet_hours_active") ?: false,
        quietHoursStart = quietHoursStart,
        quietHoursEnd = quietHoursEnd,
        snoozeUntil = (o["snooze_until"] as? String)?.trim()?.takeIf { it.isNotEmpty() },
        availableVoices = availableVoices,
        structureId = str("structure_id", ""),
        homes = homes,
        accountEmail = str("account_email", ""),
        hasOAuthClient = flag("has_oauth_client") ?: false,
        hasAntigravityTokens = flag("has_antigravity_tokens") ?: false,
        monitorRunning = flag("monitor_running") ?: false,
        lastPollAt = str("last_poll_at", ""),
        slackIdentity = str("slack_identity", ""),
        activeGoogleChatBackend = str("active_google_chat_backend", ""),
        chatRuntimeError = str("chat_runtime_error", ""),
        hasSlackToken = flag("has_slack_token") ?: false,
        hasBeeperToken = flag("has_beeper_token") ?: false,
        hasChatAccess = flag("has_chat_access") ?: false,
        hasGoogleChatToken = flag("has_google_chat_token") ?: flag("has_chat_access") ?: false,
        gwsInstalled = flag("gws_installed") ?: false,
        gwsAccount = str("gws_account", ""),
        googleChatSource = str("google_chat_source", "auto"),
        pollInterval = pollInterval,
        agents = agents,
        legacyLaunchAgent = flag("legacy_launch_agent") ?: false,
        customOAuthClientId = str("custom_oauth_client_id", ""),
        hasCustomOAuthSecret = flag("has_custom_oauth_secret") ?: false,
        vitruvianSpeakerVersion = str("speaker_version", ""),
        courierEnabled =
            if (o.containsKey("courier_enabled") ||
                o.containsKey("has_courier_token") ||
                o.containsKey("courier_announce") ||
                o.containsKey("courier_networks")) {
              flag("courier_enabled") ?: false
            } else {
              null
            },
        announceSource = str("announce_source", "off"),
        courierAnnounce = str("courier_announce", "direct_and_mentions"),
        courierNetworks = networks("courier_networks"),
        hasCourierToken = flag("has_courier_token") ?: false,
        beeperNetworksListed = flag("beeper_networks_listed"),
        courierNetworksListed = flag("courier_networks_listed"),
        settings = settings,
        catalog = VitruvianSpeakerCatalog(settings),
        outputsLabel = outputsLabel,
        outputsFooter = outputsFooter,
        targets = targets,
    )
  }

  /**
   * Encodes a `POST /v1/speaker` update body without `org.json`, so
   * `AgentClient.setVitruvianSpeaker` and JVM unit tests exercise the exact same wire serialiser.
   */
  public fun encodeUpdateBody(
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
      courierAnnounce: String? = null,
      courierNetworkKey: String? = null,
      courierNetworkReading: Boolean? = null,
      courierReadAnywayKey: String? = null,
      courierReadAnywayOn: Boolean? = null,
      announceSource: String? = null,
      settings: Map<String, Any>? = null,
  ): String = buildString {
    append('{')
    var first = true
    fun sep(key: String) {
      if (!first) append(',')
      first = false
      jsonQuote(key)
      append(':')
    }
    fun putBool(key: String, v: Boolean?) {
      if (v != null) {
        sep(key)
        append(v)
      }
    }
    fun putTrue(key: String, v: Boolean) {
      if (v) {
        sep(key)
        append(true)
      }
    }
    fun putStr(key: String, v: String?) {
      if (v != null) {
        sep(key)
        jsonQuote(v)
      }
    }
    fun putInt(key: String, v: Int?) {
      if (v != null) {
        sep(key)
        append(v)
      }
    }
    fun putDouble(key: String, v: Double?) {
      if (v != null) {
        require(v.isFinite()) { "non-finite JSON number for $key: $v" }
        sep(key)
        if (v % 1.0 == 0.0 && v >= Long.MIN_VALUE && v <= Long.MAX_VALUE) {
          append(v.toLong())
        } else {
          append(v)
        }
      }
    }

    putBool("speak_home", speakHome)
    putBool("speak_local", speakLocal)
    putBool("speak_phone", speakPhone)
    putBool("phone_pause_media", phonePauseMedia)
    putBool("phone_headphones_only", phoneHeadphonesOnly)
    putStr("local_engine", localEngine)
    putStr("gemini_voice", geminiVoice)
    putStr("announcement_style", announcementStyle)
    putStr("style_model", styleModel)
    putBool("home_cast_voice", homeCastVoice)
    putBool("announce_claude_code", announceClaudeCode)
    putBool("announce_antigravity", announceAntigravity)
    putBool("announce_opencode", announceOpenCode)
    putBool("announce_codex", announceCodex)
    putBool("slack_enabled", slackEnabled)
    putBool("google_chat_enabled", googleChatEnabled)
    putBool("beeper_enabled", beeperEnabled)
    putStr("beeper_announce", beeperAnnounce)
    putBool("mute_own_messages", muteOwnMessages)
    if (beeperNetworkKey != null && beeperNetworkReading != null) {
      sep("beeper_network")
      append("{\"key\":")
      jsonQuote(beeperNetworkKey)
      append(",\"reading\":")
      append(beeperNetworkReading)
      append('}')
    }
    putBool("courier_enabled", courierEnabled)
    putStr("announce_source", announceSource)
    putStr("courier_announce", courierAnnounce)
    if (courierNetworkKey != null && courierNetworkReading != null) {
      sep("courier_network")
      append("{\"key\":")
      jsonQuote(courierNetworkKey)
      append(",\"reading\":")
      append(courierNetworkReading)
      append('}')
    }
    if (courierReadAnywayKey != null && courierReadAnywayOn != null) {
      sep("courier_read_anyway")
      append("{\"key\":")
      jsonQuote(courierReadAnywayKey)
      append(",\"on\":")
      append(courierReadAnywayOn)
      append('}')
    }
    putBool("enabled", enabled)
    putStr("default_target", defaultTarget)
    putStr("speech_length", speechLength)
    putBool("quiet_hours_enabled", quietHoursEnabled)
    putStr("quiet_hours_start", quietHoursStart)
    putStr("quiet_hours_end", quietHoursEnd)
    putStr("snooze_until", snoozeUntil)
    putInt("snooze_minutes", snoozeMinutes)
    putStr("custom_style_prompt", customStylePrompt)
    putStr("local_voice", localVoice)
    putTrue("preview_voice", previewVoice)
    putBool("pause_media", pauseMedia)
    putDouble("pause_media_extra_seconds", pauseMediaExtraSeconds)
    putTrue("test_media_pause", testMediaPause)
    putBool("announce_volume_enabled", announceVolumeEnabled)
    putInt("announce_volume", announceVolume)
    putStr("active_door", activeDoor)
    putBool("copy", copy)
    putTrue("discover", discover)
    putStr("structure_id", structureId)
    putStr("remove_target", removeTarget)
    putTrue("sign_in", signIn)
    putTrue("sign_out", signOut)
    putTrue("import_antigravity", importAntigravity)
    putTrue("grant_chat", grantChat)
    putTrue("disconnect_chat", disconnectChat)
    putTrue("speak_clipboard", speakClipboard)
    putStr("google_chat_source", googleChatSource)
    putStr("gws_account", gwsAccount)
    putInt("poll_interval", pollInterval)
    putStr("slack_token", slackToken)
    putStr("beeper_token", beeperToken)
    putStr("courier_token", courierToken)
    putStr("gemini_api_key", geminiApiKey)
    putStr("chat_monitor_action", chatMonitorAction)
    putStr("agent_hook_action", agentHookAction)
    putStr("oauth_client_id", oauthClientId)
    putStr("oauth_client_secret", oauthClientSecret)
    putTrue("reset_settings", resetSettings)
    if (!settings.isNullOrEmpty()) {
      sep("settings")
      append('{')
      var firstSetting = true
      for ((k, v) in settings) {
        if (!firstSetting) append(',')
        firstSetting = false
        jsonQuote(k)
        append(':')
        when (v) {
          is Boolean -> append(v)
          is Int -> append(v)
          is Long -> append(v)
          is Double -> {
            require(v.isFinite()) { "non-finite JSON number for settings.$k: $v" }
            if (v % 1.0 == 0.0 && v >= Long.MIN_VALUE && v <= Long.MAX_VALUE) {
              append(v.toLong())
            } else {
              append(v)
            }
          }
          is Number -> {
            val d = v.toDouble()
            require(d.isFinite()) { "non-finite JSON number for settings.$k: $d" }
            if (d % 1.0 == 0.0 && d >= Long.MIN_VALUE && d <= Long.MAX_VALUE) {
              append(d.toLong())
            } else {
              append(d)
            }
          }
          is String -> jsonQuote(v)
          else -> jsonQuote(v.toString())
        }
      }
      append('}')
    }
    append('}')
  }
}

// --- oMLX (`GET /v1/omlx`) ---------------------------------------------

/** `GET /v1/omlx`: local oMLX inference server models and usage stats. */
public data class AgentOmlx(
    val available: Boolean,
    val reason: String,
    val endpoint: String,
    val models: List<AgentOmlxModel>,
    val stats: AgentOmlxStats?,
)

public data class AgentOmlxModel(
    val id: String,
    val modelType: String,
    val maxModelLen: Long,
)

public data class AgentOmlxStats(
    val requests: Long,
    val promptTokens: Long,
    val completionTokens: Long,
    val cacheHitRate: Double,
)

/** Pure-JVM wire parser for `GET /v1/omlx`, shared by `AgentClient` and `WireTest`. */
public object OmlxWire {
  public fun parse(json: String): AgentOmlx {
    val o =
        runCatching { JsonReader(json).readValue() as? Map<*, *> }.getOrNull()
            ?: return AgentOmlx(
                available = false,
                reason = "invalid oMLX response",
                endpoint = "",
                models = emptyList(),
                stats = null,
            )
    val available = (o["available"] as? Boolean) ?: false
    val reason = (o["reason"] as? String).orEmpty()
    val endpoint = (o["endpoint"] as? String).orEmpty()
    val models =
        (o["models"] as? List<*>).orEmpty().mapNotNull { element ->
          val item = element as? Map<*, *> ?: return@mapNotNull null
          val id = (item["id"] as? String)?.trim().orEmpty()
          if (id.isEmpty()) return@mapNotNull null
          val modelType = (item["model_type"] as? String)?.trim().orEmpty()
          val maxModelLen = ((item["max_model_len"] as? Number)?.toLong() ?: 0L).coerceAtLeast(0L)
          AgentOmlxModel(id = id, modelType = modelType, maxModelLen = maxModelLen)
        }
    val statsObj = o["stats"] as? Map<*, *>
    val stats =
        if (statsObj != null) {
          val requests = ((statsObj["requests"] as? Number)?.toLong() ?: 0L).coerceAtLeast(0L)
          val promptTokens =
              ((statsObj["prompt_tokens"] as? Number)?.toLong() ?: 0L).coerceAtLeast(0L)
          val completionTokens =
              ((statsObj["completion_tokens"] as? Number)?.toLong() ?: 0L).coerceAtLeast(0L)
          val rawRate = (statsObj["cache_hit_rate"] as? Number)?.toDouble() ?: 0.0
          val cacheHitRate = if (rawRate.isFinite()) rawRate.coerceIn(0.0, 1.0) else 0.0
          AgentOmlxStats(
              requests = requests,
              promptTokens = promptTokens,
              completionTokens = completionTokens,
              cacheHitRate = cacheHitRate,
          )
        } else {
          null
        }
    return AgentOmlx(
        available = available,
        reason = reason,
        endpoint = endpoint,
        models = models,
        stats = stats,
    )
  }
}

/**
 * The smallest JSON reader that can read what [HostCodec] writes, and survive what it did not.
 *
 * Deliberately generic over the whole grammar rather than tuned to five string keys: a reader that
 * only understands the shape it wrote is a reader that throws the day someone adds a number.
 *
 * Public, not internal, because `BridgePolicy` reads the stored audit trail and is a separate
 * library for the same reason this one is -- a second hand-rolled JSON reader in the same app would
 * be a second place for the same bug.
 */
public class JsonReader(private val text: String) {
  private var index = 0

  /** The document, as `Map`, `List`, `String`, `Double`, `Boolean` or null. Throws on garbage. */
  public fun readValue(): Any? {
    skipSpace()
    val value = value()
    skipSpace()
    return value
  }

  private fun value(): Any? {
    return when (val c = peek()) {
      '{' -> obj()
      '[' -> array()
      '"' -> string()
      't' -> literal("true", true)
      'f' -> literal("false", false)
      'n' -> literal("null", null)
      else -> if (c == '-' || c.isDigit()) number() else error("unexpected '$c' at $index")
    }
  }

  private fun obj(): Map<String, Any?> {
    expect('{')
    val out = LinkedHashMap<String, Any?>()
    skipSpace()
    if (peek() == '}') {
      index++
      return out
    }
    while (true) {
      skipSpace()
      val key = string()
      skipSpace()
      expect(':')
      skipSpace()
      out[key] = value()
      skipSpace()
      when (val c = next()) {
        ',' -> Unit
        '}' -> return out
        else -> error("expected , or } but found '$c'")
      }
    }
  }

  private fun array(): List<Any?> {
    expect('[')
    val out = mutableListOf<Any?>()
    skipSpace()
    if (peek() == ']') {
      index++
      return out
    }
    while (true) {
      skipSpace()
      out += value()
      skipSpace()
      when (val c = next()) {
        ',' -> Unit
        ']' -> return out
        else -> error("expected , or ] but found '$c'")
      }
    }
  }

  private fun string(): String {
    expect('"')
    val out = StringBuilder()
    while (true) {
      when (val c = next()) {
        '"' -> return out.toString()
        '\\' ->
            when (val esc = next()) {
              '"' -> out.append('"')
              '\\' -> out.append('\\')
              '/' -> out.append('/')
              'b' -> out.append('\b')
              'f' -> out.append('\u000C')
              'n' -> out.append('\n')
              'r' -> out.append('\r')
              't' -> out.append('\t')
              'u' -> {
                val hex = text.substring(index, index + HEX_DIGITS)
                index += HEX_DIGITS
                out.append(hex.toInt(HEX_RADIX).toChar())
              }
              else -> error("bad escape '\\$esc'")
            }
        else -> out.append(c)
      }
    }
  }

  private fun number(): Double {
    val start = index
    if (peek() == '-') index++
    while (index < text.length && (text[index].isDigit() || text[index] in ".eE+-")) index++
    return text.substring(start, index).toDouble()
  }

  private fun <T> literal(word: String, value: T): T {
    require(text.startsWith(word, index)) { "expected $word at $index" }
    index += word.length
    return value
  }

  private fun skipSpace() {
    while (index < text.length && text[index].isWhitespace()) index++
  }

  private fun peek(): Char = if (index < text.length) text[index] else error("end of input")

  private fun next(): Char = peek().also { index++ }

  private fun expect(c: Char) {
    require(next() == c) { "expected '$c' at ${index - 1}" }
  }

  private companion object {
    const val HEX_DIGITS = 4
    const val HEX_RADIX = 16
  }
}

// --- deep links ---------------------------------------------------------

/**
 * `vitruvian-remote://<screen>`, the one URL this app answers to.
 *
 * Both the agent's ntfy `Click` header and the phone's own notifications use it, so the mapping
 * lives in one place rather than being spelled out at each end. Returned as a plain lower-case key
 * rather than a `Screen`: this file is deliberately free of the Compose-side model.
 */
/**
 * Module ids a rename retired, and the id each one became.
 *
 * The phone saves module ids (the installed list, hidden widgets) and old notifications carry them
 * in links. A rename that only changes the code leaves every phone that updates with an id nothing
 * knows: HomeSpeaker's module vanished from the dashboard when it became Vitruvian Speaker. So the
 * old id is kept here and mapped forward wherever a saved or linked id is read.
 */
public object RenamedModules {
  /** Old id to new id. Never remove an entry: a phone may update from any older version. */
  public val ids: Map<String, String> = mapOf("homespeaker" to "speaker")

  /** The id [id] goes by now: itself unless a rename retired it. */
  public fun current(id: String): String = ids[id] ?: id

  /** [saved] with every retired id replaced by its new one, or null when nothing changes. */
  public fun migrate(saved: Set<String>): Set<String>? =
      saved.map(::current).toSet().takeIf { it != saved }
}

public object DeepLink {
  public const val SCHEME: String = "vitruvian-remote"

  /** Every screen a link may name. Anything else is not a destination and returns null. */
  public val SCREENS: List<String> =
      listOf("home", "remote", "mac", "apps", "console", "hosts", "hub")

  /**
   * The screen a link names, or null.
   *
   * Tolerant of the shapes a notification service may hand back -- a trailing slash, a query
   * string, upper case, `vitruvian-remote:///console` from a URL builder that insisted on an empty
   * authority -- and null for every URL that is not ours, because opening the app on a random
   * screen because a link nearly matched is worse than ignoring it.
   */
  public fun screen(url: String?): String? {
    val text = url?.trim().orEmpty()
    if (!text.startsWith("$SCHEME://", ignoreCase = true)) return null
    val rest = text.substring(SCHEME.length + "://".length)
    val name =
        rest
            .substringBefore('?')
            .substringBefore('#')
            .trim('/')
            .lowercase()
            // Only the first segment names a screen; nothing consumes a deeper path yet.
            .substringBefore('/')
    return name.takeIf { it in SCREENS }
  }

  /**
   * The module a link names under Apps -- `claude` in `vitruvian-remote://apps/claude` -- or null.
   *
   * The agent's Claude prompt notification links there, and "Apps" alone would open whichever
   * module was last on screen, possibly the Gallery: the person tapped to answer a prompt and would
   * land somewhere else. Only a lower-case id of letters, digits and dashes is returned; the caller
   * still checks it names an installed module.
   */
  public fun appsModule(url: String?): String? {
    if (screen(url) != "apps") return null
    val rest = url.orEmpty().trim().substring(SCHEME.length + "://".length)
    val module =
        rest
            .substringBefore('?')
            .substringBefore('#')
            .trim('/')
            .lowercase()
            .split('/')
            .getOrNull(1)
            .orEmpty()
    return module
        .takeIf { it.isNotEmpty() && it.all { c -> c.isLetterOrDigit() || c == '-' } }
        ?.let(RenamedModules::current)
  }

  /** The link that opens [screen]. */
  public fun uriFor(screen: String): String = "$SCHEME://${screen.lowercase()}"

  /**
   * The optional `show` target (`profile:<id>` or `pages:<id>,<id>`) on a `vitruvian-remote://hub`
   * link, or null when none is carried.
   */
  public fun hubShow(url: String?): String? {
    if (screen(url) != "hub") return null
    val text = url?.trim().orEmpty()
    val query = text.substringAfter('?', missingDelimiterValue = "").substringBefore('#')
    if (query.isEmpty()) return null
    val rawShow =
        query
            .split('&')
            .filter { it.isNotEmpty() }
            .firstNotNullOfOrNull { part ->
              val key = part.substringBefore('=')
              if (key == "show") {
                runCatching { java.net.URLDecoder.decode(part.substringAfter('=', ""), "UTF-8") }
                    .getOrNull()
              } else {
                null
              }
            }
            ?.trim()
            .orEmpty()
    return rawShow.takeIf { it.isNotEmpty() && it.length <= HUB_SHOW_MAX_LEN }
  }

  /** Deep link that launches Vitruvian Hub, optionally pinned to [show]. */
  public fun hubUri(show: String? = null): String {
    val trimmed = show?.trim().orEmpty()
    if (trimmed.isEmpty()) return uriFor("hub")
    return "${uriFor("hub")}?show=${java.net.URLEncoder.encode(trimmed, "UTF-8")}"
  }

  private const val HUB_SHOW_MAX_LEN = 256
  private val PAIR_URL = Regex("^https?://[A-Za-z0-9.-]{1,253}(:[0-9]{1,5})?/?$")
  private val PAIR_CODE = Regex("^[0-9]{6}$")
  private val PAIR_NAME = Regex("[^A-Za-z0-9-]")

  /** The Mac's QR code: its `/pair` page, as `(base address, query)`. */
  private val PAIR_PAGE =
      Regex("^(https?://[A-Za-z0-9.-]{1,253}(?::[0-9]{1,5})?)/pair/?\\?([^#]*)(?:#.*)?$")

  /**
   * A pairing request from a QR code, or null.
   *
   * `vitruvian-remote://pair?code=482917&name=atlas&url=http%3A%2F%2F100.64.0.12%3A7411` -- built
   * by the agent's `/pair` page, which the Mac's QR code opens. Strict on purpose: this link can
   * arrive from any web page, so a malformed field rejects the whole link rather than being guessed
   * at, and the address may only be a plain host and port, never a path or userinfo. The caller
   * still asks the person before pairing with it.
   */
  public fun pairing(url: String?): PairLink? {
    val text = url?.trim().orEmpty()
    val prefix = "$SCHEME://pair"
    if (!text.startsWith(prefix, ignoreCase = true)) return null
    val rest = text.substring(prefix.length).trimStart('/')
    if (!rest.startsWith("?")) return null
    val params =
        rest
            .substring(1)
            .substringBefore('#')
            .split('&')
            .filter { it.isNotEmpty() }
            .associate {
              val key = it.substringBefore('=')
              val value = java.net.URLDecoder.decode(it.substringAfter('=', ""), "UTF-8")
              key to value
            }
    val code = params["code"].orEmpty()
    val address = params["url"].orEmpty().trim()
    if (!PAIR_CODE.matches(code) || !PAIR_URL.matches(address)) return null
    val rawLan = (params["lan"] ?: params["lan_url"]).orEmpty().trim()
    val lanBaseUrl =
        if (rawLan.isEmpty()) {
          null
        } else {
          val candidate = if (rawLan.contains("://")) rawLan else "http://$rawLan"
          if (!PAIR_URL.matches(candidate)) return null
          candidate.trimEnd('/')
        }
    val name = params["name"].orEmpty().replace(PAIR_NAME, "").take(32)
    return PairLink(
        url = address.trimEnd('/'),
        code = code,
        name = name,
        lanBaseUrl = lanBaseUrl,
    )
  }

  /**
   * A pairing request from a QR code scanned inside the app, or null.
   *
   * Takes what the Mac's QR code holds -- `http://100.64.0.12:7411/pair?code=482917` with optional
   * `name` and `lan` -- and the app's own [pairing] link, so either code the Mac shows works. The
   * web form is held to the same rules as the app link: a plain host and port, exactly `/pair`,
   * nothing else in the address, so a QR from anywhere else cannot smuggle in a path or a login.
   */
  public fun pairingScan(text: String?): PairLink? {
    val raw = text?.trim().orEmpty()
    pairing(raw)?.let {
      return it
    }
    val match = PAIR_PAGE.matchEntire(raw) ?: return null
    val base = match.groupValues[1]
    val query = match.groupValues[2]
    // Re-uses the app link's checks rather than a second copy of them.
    val params =
        query
            .split('&')
            .filter { it.isNotEmpty() }
            .associate { it.substringBefore('=') to it.substringAfter('=', "") }
    val link = buildString {
      append("$SCHEME://pair?code=").append(params["code"].orEmpty())
      append("&url=").append(java.net.URLEncoder.encode(base, "UTF-8"))
      params["name"]?.let { append("&name=").append(it) }
      params["lan"]?.let { append("&lan=").append(it) }
    }
    return pairing(link)
  }
}

/** What a pairing QR code carries: where the Mac is, the one-time code, and what to call it. */
public data class PairLink(
    val url: String,
    val code: String,
    val name: String,
    val lanBaseUrl: String? = null,
)

// --- Vitruvian Hub (`/v1/hub/*`) ----------------------------------------

/** One DashHub profile from `GET /v1/hub/status`. */
public data class HubProfile(val id: String, val name: String)

/** One DashHub page from `GET /v1/hub/status`. */
public data class HubPage(val id: String, val name: String, val icon: String = "")

/** Availability, profiles, and pages reported by `GET /v1/hub/status`. */
public data class HubStatus(
    val available: Boolean,
    val reason: String,
    val profiles: List<HubProfile> = emptyList(),
    val pages: List<HubPage> = emptyList(),
)

/** Session token and relative bootstrap URL returned by `POST /v1/hub/session`. */
public data class HubSession(
    val sessionToken: String,
    val bootstrapUrl: String,
)

/** Pure-JVM wire helpers for Vitruvian Hub status, session bootstrap, and same-origin checks. */
public object HubWire {
  public fun parseStatus(json: String): HubStatus {
    val o =
        runCatching { JsonReader(json).readValue() as? Map<*, *> }.getOrNull()
            ?: emptyMap<Any, Any>()
    val profiles =
        (o["profiles"] as? List<*>).orEmpty().mapNotNull { element ->
          val m = element as? Map<*, *> ?: return@mapNotNull null
          val id = (m["id"] as? String)?.trim().orEmpty()
          if (id.isEmpty()) return@mapNotNull null
          val name = (m["name"] as? String)?.trim().orEmpty().ifBlank { id }
          HubProfile(id = id, name = name)
        }
    val pages =
        (o["pages"] as? List<*>).orEmpty().mapNotNull { element ->
          val m = element as? Map<*, *> ?: return@mapNotNull null
          val id = (m["id"] as? String)?.trim().orEmpty()
          if (id.isEmpty()) return@mapNotNull null
          val name = (m["name"] as? String)?.trim().orEmpty().ifBlank { id }
          val icon = (m["icon"] as? String)?.trim().orEmpty()
          HubPage(id = id, name = name, icon = icon)
        }
    return HubStatus(
        available = (o["available"] as? Boolean) ?: false,
        reason = (o["reason"] as? String).orEmpty(),
        profiles = profiles,
        pages = pages,
    )
  }

  public fun parseSession(json: String): HubSession {
    val o =
        runCatching { JsonReader(json).readValue() as? Map<*, *> }.getOrNull()
            ?: emptyMap<Any, Any>()
    return HubSession(
        sessionToken = (o["session_token"] as? String).orEmpty(),
        bootstrapUrl = (o["bootstrap_url"] as? String).orEmpty(),
    )
  }

  /**
   * Builds the full WebView bootstrap URL from [activeBaseUrl], [bootstrapPath] (e.g.
   * `/hub?_vhub_session=<token>`), and an optional [show] target (`profile:<id>` or
   * `pages:<id>,<id>`).
   */
  public fun bootstrapUrl(
      activeBaseUrl: String,
      bootstrapPath: String,
      show: String? = null,
  ): String {
    val base = activeBaseUrl.trim().trimEnd('/')
    val path =
        if (bootstrapPath.startsWith("http://") || bootstrapPath.startsWith("https://")) {
          bootstrapPath.trim()
        } else {
          val rel = if (bootstrapPath.startsWith('/')) bootstrapPath else "/$bootstrapPath"
          base + rel
        }
    val target = show?.trim().orEmpty()
    if (target.isEmpty()) return path
    val sep = if ('?' in path) '&' else '?'
    val param =
        when {
          target.startsWith("profile:") -> {
            val id = target.removePrefix("profile:").trim()
            if (id.isEmpty()) return path
            "profile=${java.net.URLEncoder.encode(id, "UTF-8")}"
          }
          target.startsWith("pages:") -> {
            val ids = target.removePrefix("pages:").trim()
            if (ids.isEmpty()) return path
            "pages=${java.net.URLEncoder.encode(ids, "UTF-8")}"
          }
          else -> "show=${java.net.URLEncoder.encode(target, "UTF-8")}"
        }
    return "$path$sep$param"
  }

  /**
   * How long the Hub screen waits before signing in again by itself a second time. A session that
   * fails again within this window is not a restarted helper, so the screen stops and says so
   * instead of minting sessions in a loop.
   */
  public const val AUTO_RENEW_COOLDOWN_MS: Long = 30_000L

  /** What the Hub screen does with an HTTP error the WebView saw. */
  public enum class HttpErrorAction {
    /** Not ours to act on (a success, another site, or a stray subresource). */
    Ignore,
    /** The helper no longer knows this session: sign in again with a fresh one. */
    Renew,
    /** The page itself failed: cover it with a card rather than show the raw error body. */
    Show,
  }

  /**
   * Classifies an HTTP error the Hub WebView received.
   *
   * The helper keeps Hub sessions in memory only, so restarting it (an update, or Atrium restarting
   * its tools) forgets every one, and rotating the paired token clears them too. The next request
   * then gets `401`/`403` with a JSON body, which the WebView would otherwise show as raw text. A
   * `401`/`403` on the page itself, or on one of DashHub's `/api/` calls (its event stream
   * reconnecting), means the session is gone; any other error on the page itself is shown as a
   * card.
   */
  public fun httpErrorAction(
      requestUrl: String?,
      isMainFrame: Boolean,
      status: Int,
      activeBaseUrl: String?,
  ): HttpErrorAction {
    if (status < 400) return HttpErrorAction.Ignore
    if (!isSameOrigin(requestUrl, activeBaseUrl)) return HttpErrorAction.Ignore
    val path = runCatching { java.net.URI(requestUrl!!.trim()).path }.getOrNull().orEmpty()
    val sessionError = status == 401 || status == 403
    return when {
      sessionError && (isMainFrame || path.startsWith("/api/")) -> HttpErrorAction.Renew
      isMainFrame -> HttpErrorAction.Show
      else -> HttpErrorAction.Ignore
    }
  }

  /**
   * True when the Hub screen may sign in again by itself: never before, or not within
   * [AUTO_RENEW_COOLDOWN_MS] of the last time.
   */
  public fun mayAutoRenew(lastAutoRenewAtMs: Long?, nowMs: Long): Boolean =
      lastAutoRenewAtMs == null || nowMs - lastAutoRenewAtMs >= AUTO_RENEW_COOLDOWN_MS

  /** The card text for an HTTP error on the Hub page itself. */
  public fun httpErrorText(status: Int): String =
      "Vitruvian Hub answered with an error (HTTP $status). Reload to try again."

  /**
   * True only when [targetUrl] shares the exact scheme, host, and port of [activeBaseUrl]. External
   * links (e.g. MCP OAuth / elicitation URLs) return false so the WebView hands them off to the
   * system browser.
   */
  public fun isSameOrigin(targetUrl: String?, activeBaseUrl: String?): Boolean {
    val target = parseOrigin(targetUrl) ?: return false
    val active = parseOrigin(activeBaseUrl) ?: return false
    return target == active
  }

  private data class Origin(val scheme: String, val host: String, val port: Int)

  private fun parseOrigin(rawUrl: String?): Origin? {
    val raw = rawUrl?.trim().orEmpty()
    if (raw.isEmpty()) return null
    val uri = runCatching { java.net.URI(raw) }.getOrNull() ?: return null
    val scheme = uri.scheme?.lowercase() ?: return null
    if (scheme != "http" && scheme != "https") return null
    val host = uri.host?.lowercase()?.takeIf { it.isNotEmpty() } ?: return null
    val port = if (uri.port != -1) uri.port else if (scheme == "https") 443 else 80
    return Origin(scheme = scheme, host = host, port = port)
  }
}

// --- Sony Google TV (`/v1/tv`) ------------------------------------------

/** State of the Sony Google TV reported by `GET /v1/tv` and `POST /v1/tv/act`. */
public data class AgentTv(
    val available: Boolean,
    val connected: Boolean,
    val awake: Boolean,
    val dreaming: Boolean,
    val foreground: String,
    val memAvailableMb: Int,
    val address: String,
    val reason: String = "",
)

public object TvWire {
  public const val DEFAULT_ADDRESS: String = "192.168.86.31:5555"
  public const val STATE_PATH: String = "/v1/tv"
  public const val ACT_PATH: String = "/v1/tv/act"

  /**
   * Parses `GET /v1/tv` and `POST /v1/tv/act` responses without `org.json` so JVM unit tests run.
   */
  public fun parse(json: String): AgentTv {
    val o =
        runCatching { JsonReader(json).readValue() as? Map<*, *> }.getOrNull()
            ?: emptyMap<Any, Any>()
    fun flag(key: String): Boolean = (o[key] as? Boolean) ?: false
    fun str(key: String, def: String = ""): String =
        (o[key] as? String)?.takeIf { it.isNotBlank() } ?: def
    val memMb = ((o["mem_available_mb"] as? Number)?.toInt() ?: 0).coerceAtLeast(0)
    return AgentTv(
        available = flag("available"),
        connected = flag("connected"),
        awake = flag("awake"),
        dreaming = flag("dreaming"),
        foreground = str("foreground", "Standby"),
        memAvailableMb = memMb,
        address = str("address", DEFAULT_ADDRESS),
        reason = (o["reason"] as? String).orEmpty(),
    )
  }
}

// --- Slice 3 & PauseMusic (`/v1/audio`, `/v1/media`, `/v1/inhibit`, `/v1/presenter`,
// `/v1/pausemusic`) ---

/** One macOS audio output device reported inside `GET /v1/audio`. */
public data class AgentAudioDevice(
    val id: String,
    val name: String,
    val uid: String,
    val isDefault: Boolean,
    val volumePercent: Int?,
    val muted: Boolean?,
    val supportsVolume: Boolean,
)

/** `GET /v1/audio` - the Mac's output volume, mute state, and available output devices. */
public data class AgentAudio(
    val volumePercent: Int,
    val muted: Boolean,
    val devices: List<AgentAudioDevice> = emptyList(),
)

/** One running macOS media player from `GET /v1/media` (`mpriscontrol`). */
public data class AgentMediaPlayer(
    val id: String,
    val name: String,
    val playing: Boolean,
    val title: String,
    val artist: String,
    val album: String,
    val durationMs: Long,
    val positionMs: Long,
    val canSeek: Boolean,
    val artworkBase64: String? = null,
    val artworkMime: String? = null,
)

/** `GET /v1/media` and `POST /v1/media/control` response. */
public data class AgentMediaState(
    val available: Boolean,
    val reason: String,
    val activePlayer: String,
    val players: List<AgentMediaPlayer>,
)

/** `GET /v1/inhibit` and `POST /v1/inhibit` response (`screensaver-inhibit`). */
public data class AgentInhibitState(
    val active: Boolean,
    val reasons: List<String>,
    val expiresAt: String?,
)

/** `POST /v1/presenter` response (`presenter`). */
public data class AgentPresenterState(
    val ok: Boolean,
    val action: String,
    val active: Boolean,
    val pointerVisible: Boolean,
    val x: Float,
    val y: Float,
)

/** `GET /v1/pausemusic` and `POST /v1/pausemusic` response (`pausemusic`, API.md v1.24). */
public data class AgentPauseMusicState(
    val enabled: Boolean,
    val resumeAfterCall: Boolean,
    val pausedByCall: Boolean,
    val pausedPlayers: List<String>,
    val lastCallState: String,
)

/** One allow-listed Mac command from `GET /v1/commands` (`runcommand`). */
public data class AgentCommandItem(
    val id: String,
    val name: String,
    val description: String,
    val kind: String,
)

/** `GET /v1/commands` response. */
public data class AgentCommandsState(
    val allowlistOnly: Boolean,
    val configPath: String,
    val commands: List<AgentCommandItem>,
)

/** `POST /v1/commands/run` response. */
public data class AgentCommandRunResult(
    val id: String,
    val name: String,
    val exitCode: Int,
    val stdout: String,
    val stderr: String,
    val timedOut: Boolean,
    val durationMs: Int,
)

/** One discovered or paired KDE Connect LAN peer (`GET /v1/kdeconnect/peers`). */
public data class AgentKdePeer(
    val deviceId: String,
    val name: String,
    val type: String,
    val address: String,
    val tcpPort: Int,
    val state: String,
    val verificationKey: String,
    val trusted: Boolean,
    val batteryPercent: Int?,
    val batteryCharging: Boolean?,
    val lastSeenEpochSecs: Long,
)

/** `GET /v1/kdeconnect/peers` response. */
public data class AgentKdePeersState(
    val enabled: Boolean,
    val reason: String,
    val localDeviceId: String,
    val localDeviceName: String,
    val tcpPort: Int,
    val peers: List<AgentKdePeer>,
)

/** Pure-JVM wire codecs for Slice 3 endpoints and `/v1/pausemusic`. */
public object Slice3Wire {
  private fun readObject(json: String): Map<*, *> =
      runCatching { JsonReader(json).readValue() as? Map<*, *> }.getOrNull() ?: emptyMap<Any, Any>()

  private fun appendFieldSep(sb: StringBuilder, first: Boolean): Boolean {
    if (!first) sb.append(',')
    return false
  }

  public fun parseAudio(json: String): AgentAudio {
    val o = readObject(json)
    val devices =
        (o["devices"] as? List<*>).orEmpty().mapNotNull { item ->
          val d = item as? Map<*, *> ?: return@mapNotNull null
          AgentAudioDevice(
              id = (d["id"] as? String).orEmpty(),
              name = (d["name"] as? String).orEmpty(),
              uid = (d["uid"] as? String).orEmpty(),
              isDefault = (d["is_default"] as? Boolean) ?: false,
              volumePercent = (d["volume_percent"] as? Number)?.toInt(),
              muted = d["muted"] as? Boolean,
              supportsVolume = (d["supports_volume"] as? Boolean) ?: false,
          )
        }
    return AgentAudio(
        volumePercent = (o["volume_percent"] as? Number)?.toInt() ?: 0,
        muted = (o["muted"] as? Boolean) ?: false,
        devices = devices,
    )
  }

  public fun encodeAudioBody(volumePercent: Int? = null, muted: Boolean? = null): String =
      buildString {
        append('{')
        var first = true
        if (volumePercent != null) {
          first = appendFieldSep(this, first)
          jsonQuote("volume_percent")
          append(':').append(volumePercent.coerceIn(0, 100))
        }
        if (muted != null) {
          appendFieldSep(this, first)
          jsonQuote("muted")
          append(':').append(muted)
        }
        append('}')
      }

  public fun encodeAudioDeviceBody(id: String): String = buildString {
    append('{')
    jsonQuote("id")
    append(':')
    jsonQuote(id)
    append('}')
  }

  public fun parseMedia(json: String): AgentMediaState {
    val o = readObject(json)
    val players =
        (o["players"] as? List<*>).orEmpty().mapNotNull { item ->
          val p = item as? Map<*, *> ?: return@mapNotNull null
          val rawArt = (p["artwork_base64"] as? String)?.trim()?.takeIf { it.isNotEmpty() }
          val rawMime = (p["artwork_mime"] as? String)?.trim()?.lowercase()
          val validArt =
              rawArt != null &&
                  rawArt.length <= 128 * 1024 &&
                  (rawMime == "image/png" || rawMime == "image/jpeg")
          AgentMediaPlayer(
              id = (p["id"] as? String).orEmpty(),
              name = (p["name"] as? String).orEmpty(),
              playing = (p["playing"] as? Boolean) ?: false,
              title = (p["title"] as? String).orEmpty(),
              artist = (p["artist"] as? String).orEmpty(),
              album = (p["album"] as? String).orEmpty(),
              durationMs = (p["duration_ms"] as? Number)?.toLong() ?: 0L,
              positionMs = (p["position_ms"] as? Number)?.toLong() ?: 0L,
              canSeek = (p["can_seek"] as? Boolean) ?: false,
              artworkBase64 = if (validArt) rawArt else null,
              artworkMime = if (validArt) rawMime else null,
          )
        }
    return AgentMediaState(
        available = (o["available"] as? Boolean) ?: false,
        reason = (o["reason"] as? String).orEmpty(),
        activePlayer = (o["active_player"] as? String).orEmpty(),
        players = players,
    )
  }

  public fun encodeMediaControlBody(
      action: String,
      player: String? = null,
      positionMs: Long? = null,
  ): String = buildString {
    append('{')
    jsonQuote("action")
    append(':')
    jsonQuote(action)
    if (!player.isNullOrBlank()) {
      append(',')
      jsonQuote("player")
      append(':')
      jsonQuote(player)
    }
    if (positionMs != null) {
      append(',')
      jsonQuote("position_ms")
      append(':').append(positionMs.coerceAtLeast(0L))
    }
    append('}')
  }

  public fun parseInhibit(json: String): AgentInhibitState {
    val o = readObject(json)
    val reasons =
        (o["reasons"] as? List<*>).orEmpty().mapNotNull {
          (it as? String)?.takeIf { s -> s.isNotBlank() }
        }
    val expires = (o["expires_at"] as? String)?.takeIf { it.isNotBlank() && it != "null" }
    return AgentInhibitState(
        active = (o["active"] as? Boolean) ?: false,
        reasons = reasons,
        expiresAt = expires,
    )
  }

  public fun encodeInhibitBody(
      enabled: Boolean,
      reason: String = "vitruvian-remote",
      ttlSeconds: Int? = null,
  ): String = buildString {
    append('{')
    jsonQuote("enabled")
    append(':').append(enabled).append(',')
    jsonQuote("reason")
    append(':')
    jsonQuote(reason)
    if (ttlSeconds != null) {
      append(',')
      jsonQuote("ttl_seconds")
      append(':').append(ttlSeconds)
    }
    append('}')
  }

  public fun parsePresenter(json: String): AgentPresenterState {
    val o = readObject(json)
    return AgentPresenterState(
        ok = (o["ok"] as? Boolean) ?: false,
        action = (o["action"] as? String).orEmpty(),
        active = (o["active"] as? Boolean) ?: false,
        pointerVisible = (o["pointer_visible"] as? Boolean) ?: false,
        x = (o["x"] as? Number)?.toFloat() ?: 0.5f,
        y = (o["y"] as? Number)?.toFloat() ?: 0.5f,
    )
  }

  public fun encodePresenterBody(
      action: String,
      x: Float? = null,
      y: Float? = null,
      dx: Float? = null,
      dy: Float? = null,
  ): String = buildString {
    append('{')
    jsonQuote("action")
    append(':')
    jsonQuote(action)
    if (x != null && x.isFinite()) {
      append(',')
      jsonQuote("x")
      append(':').append(x.toDouble())
    }
    if (y != null && y.isFinite()) {
      append(',')
      jsonQuote("y")
      append(':').append(y.toDouble())
    }
    if (dx != null && dx.isFinite()) {
      append(',')
      jsonQuote("dx")
      append(':').append(dx.toDouble())
    }
    if (dy != null && dy.isFinite()) {
      append(',')
      jsonQuote("dy")
      append(':').append(dy.toDouble())
    }
    append('}')
  }

  public fun parsePauseMusic(json: String): AgentPauseMusicState {
    val o = readObject(json)
    val pausedPlayers =
        (o["paused_players"] as? List<*>).orEmpty().mapNotNull {
          (it as? String)?.takeIf { s -> s.isNotBlank() }
        }
    return AgentPauseMusicState(
        enabled = (o["enabled"] as? Boolean) ?: false,
        resumeAfterCall = (o["resume_after_call"] as? Boolean) ?: true,
        pausedByCall = (o["paused_by_call"] as? Boolean) ?: false,
        pausedPlayers = pausedPlayers,
        lastCallState = (o["last_call_state"] as? String).orEmpty(),
    )
  }

  public fun encodePauseMusicBody(
      enabled: Boolean? = null,
      resumeAfterCall: Boolean? = null,
  ): String = buildString {
    append('{')
    var first = true
    if (enabled != null) {
      first = appendFieldSep(this, first)
      jsonQuote("enabled")
      append(':').append(enabled)
    }
    if (resumeAfterCall != null) {
      appendFieldSep(this, first)
      jsonQuote("resume_after_call")
      append(':').append(resumeAfterCall)
    }
    append('}')
  }
}

/**
 * Pure-JVM wire codecs for Slice 4 endpoints (`/v1/input/…`, `/v1/commands…`, `/v1/kdeconnect/…`).
 */
public object Slice4Wire {
  private fun readObject(json: String): Map<*, *> =
      runCatching { JsonReader(json).readValue() as? Map<*, *> }.getOrNull() ?: emptyMap<Any, Any>()

  private fun appendFieldSep(sb: StringBuilder, first: Boolean): Boolean {
    if (!first) sb.append(',')
    return false
  }

  public fun encodeInputPointerBody(
      dx: Float? = null,
      dy: Float? = null,
      scrollDx: Float? = null,
      scrollDy: Float? = null,
      button: String? = null,
      action: String? = null,
  ): String = buildString {
    append('{')
    var first = true
    if (dx != null && dx.isFinite()) {
      first = appendFieldSep(this, first)
      jsonQuote("dx")
      append(':').append(dx.toDouble())
    }
    if (dy != null && dy.isFinite()) {
      first = appendFieldSep(this, first)
      jsonQuote("dy")
      append(':').append(dy.toDouble())
    }
    if (scrollDx != null && scrollDx.isFinite()) {
      first = appendFieldSep(this, first)
      jsonQuote("scroll_dx")
      append(':').append(scrollDx.toDouble())
    }
    if (scrollDy != null && scrollDy.isFinite()) {
      first = appendFieldSep(this, first)
      jsonQuote("scroll_dy")
      append(':').append(scrollDy.toDouble())
    }
    if (!button.isNullOrBlank()) {
      first = appendFieldSep(this, first)
      jsonQuote("button")
      append(':')
      jsonQuote(button.trim())
    }
    if (!action.isNullOrBlank()) {
      appendFieldSep(this, first)
      jsonQuote("action")
      append(':')
      jsonQuote(action.trim())
    }
    append('}')
  }

  public fun encodeInputTextBody(text: String): String = buildString {
    append('{')
    jsonQuote("text")
    append(':')
    jsonQuote(text)
    append('}')
  }

  public fun encodeInputKeyBody(key: String, modifiers: List<String> = emptyList()): String =
      buildString {
        append('{')
        jsonQuote("key")
        append(':')
        jsonQuote(key)
        if (modifiers.isNotEmpty()) {
          append(',')
          jsonQuote("modifiers")
          append(":[")
          modifiers.forEachIndexed { idx, m ->
            if (idx > 0) append(',')
            jsonQuote(m)
          }
          append(']')
        }
        append('}')
      }

  public fun parseCommands(json: String): AgentCommandsState {
    val o = readObject(json)
    val commands =
        (o["commands"] as? List<*>).orEmpty().mapNotNull { item ->
          val m = item as? Map<*, *> ?: return@mapNotNull null
          val id = (m["id"] as? String)?.trim().orEmpty()
          if (id.isEmpty()) return@mapNotNull null
          AgentCommandItem(
              id = id,
              name = (m["name"] as? String).orEmpty().ifBlank { id },
              description = (m["description"] as? String).orEmpty(),
              kind = (m["kind"] as? String).orEmpty().ifBlank { "shell" },
          )
        }
    return AgentCommandsState(
        allowlistOnly = (o["allowlist_only"] as? Boolean) ?: false,
        configPath = (o["config_path"] as? String).orEmpty(),
        commands = commands,
    )
  }

  public fun encodeCommandRunBody(id: String): String = buildString {
    append('{')
    jsonQuote("id")
    append(':')
    jsonQuote(id)
    append('}')
  }

  public fun parseCommandRunResult(json: String): AgentCommandRunResult {
    val o = readObject(json)
    return AgentCommandRunResult(
        id = (o["id"] as? String).orEmpty(),
        name = (o["name"] as? String).orEmpty(),
        exitCode = (o["exit_code"] as? Number)?.toInt() ?: 0,
        stdout = (o["stdout"] as? String).orEmpty(),
        stderr = (o["stderr"] as? String).orEmpty(),
        timedOut = (o["timed_out"] as? Boolean) ?: false,
        durationMs = (o["duration_ms"] as? Number)?.toInt() ?: 0,
    )
  }

  private fun parseKdePeerMap(m: Map<*, *>): AgentKdePeer? {
    val id = (m["device_id"] as? String)?.trim().orEmpty()
    if (id.isEmpty()) return null
    return AgentKdePeer(
        deviceId = id,
        name = (m["name"] as? String).orEmpty().ifBlank { id },
        type = (m["type"] as? String).orEmpty().ifBlank { "unknown" },
        address = (m["address"] as? String).orEmpty(),
        tcpPort = (m["tcp_port"] as? Number)?.toInt() ?: 1716,
        state = (m["state"] as? String).orEmpty().ifBlank { "unpaired" },
        verificationKey = (m["verification_key"] as? String).orEmpty(),
        trusted = (m["trusted"] as? Boolean) ?: false,
        batteryPercent = (m["battery_percent"] as? Number)?.toInt(),
        batteryCharging = m["battery_charging"] as? Boolean,
        lastSeenEpochSecs = (m["last_seen_epoch_secs"] as? Number)?.toLong() ?: 0L,
    )
  }

  public fun parseKdePeers(json: String): AgentKdePeersState {
    val o = readObject(json)
    val peers =
        (o["peers"] as? List<*>).orEmpty().mapNotNull { item ->
          val m = item as? Map<*, *> ?: return@mapNotNull null
          parseKdePeerMap(m)
        }
    return AgentKdePeersState(
        enabled = (o["enabled"] as? Boolean) ?: false,
        reason = (o["reason"] as? String).orEmpty(),
        localDeviceId = (o["local_device_id"] as? String).orEmpty(),
        localDeviceName = (o["local_device_name"] as? String).orEmpty(),
        tcpPort = (o["tcp_port"] as? Number)?.toInt() ?: 1716,
        peers = peers,
    )
  }

  public fun encodeKdePairBody(deviceId: String, action: String): String = buildString {
    append('{')
    jsonQuote("device_id")
    append(':')
    jsonQuote(deviceId)
    append(',')
    jsonQuote("action")
    append(':')
    jsonQuote(action)
    append('}')
  }

  public fun parseKdePairResult(json: String): AgentKdePeer? {
    val o = readObject(json)
    val peerMap = o["peer"] as? Map<*, *> ?: return null
    return parseKdePeerMap(peerMap)
  }
}

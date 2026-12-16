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

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The three formats that fail in silence.
 *
 * Each case here is a shape that produced no error and no exception on the way to being wrong: a
 * dropped output line, a host list that decoded to nothing, a link that opened the wrong screen.
 */
public class WireTest {

  // --- server-sent events ------------------------------------------------

  private fun parse(vararg chunks: String): List<SseEvent> {
    val parser = SseParser()
    val out = mutableListOf<SseEvent>()
    chunks.forEach { parser.feed(it) { event -> out += event } }
    parser.close { event -> out += event }
    return out
  }

  @Test
  public fun `reads one line event`() {
    val events = parse("event: line\ndata: {\"stream\":\"stdout\",\"text\":\"hello\"}\n\n")
    assertEquals(1, events.size)
    assertEquals("line", events[0].name)
    assertEquals("{\"stream\":\"stdout\",\"text\":\"hello\"}", events[0].data)
  }

  @Test
  public fun `ignores keepalive comments and blank lines between events`() {
    val events =
        parse(
            ": keepalive\n",
            "\n",
            "event: line\ndata: one\n\n",
            ": keepalive\n\n",
            "event: exit\ndata: {\"exit_code\":0}\n\n",
        )
    // The comments and the stray blank line contribute nothing: two events, in
    // order. A comment counted as an event would deliver a blank output line
    // every 15 seconds for the length of a build.
    assertEquals(
        listOf(SseEvent("line", "one"), SseEvent("exit", "{\"exit_code\":0}")),
        events,
    )
  }

  @Test
  public fun `joins a data field split across two chunks`() {
    // The case the parser exists for: a socket read that ends mid-payload.
    // A reader that treated a chunk as a line would lose "rest of the line"
    // entirely, with nothing anywhere to say a line had gone missing.
    val events = parse("event: line\ndata: start of ", "the line\n\n")
    assertEquals(listOf(SseEvent("line", "start of the line")), events)
  }

  @Test
  public fun `joins an event split mid-field-name`() {
    val events = parse("eve", "nt: ex", "it\nda", "ta: {\"exit_code\":3}\n\n")
    assertEquals(listOf(SseEvent("exit", "{\"exit_code\":3}")), events)
  }

  @Test
  public fun `concatenates repeated data lines with a newline`() {
    val events = parse("event: line\ndata: first\ndata: second\n\n")
    assertEquals(listOf(SseEvent("line", "first\nsecond")), events)
  }

  @Test
  public fun `accepts carriage returns and a missing space after the colon`() {
    val events = parse("event:line\r\ndata:tight\r\n\r\n")
    assertEquals(listOf(SseEvent("line", "tight")), events)
  }

  @Test
  public fun `dispatches a final event with no trailing blank line`() {
    // The agent's exit event is always last; a stream that ends without the
    // blank line would otherwise throw away the exit code.
    val events = parse("event: exit\ndata: {\"exit_code\":7}\n")
    assertEquals(listOf(SseEvent("exit", "{\"exit_code\":7}")), events)
  }

  @Test
  public fun `emits nothing for a stream of only comments`() {
    assertTrue(parse(": keepalive\n: keepalive\n").isEmpty())
  }

  // --- the host list -----------------------------------------------------

  private val hosts =
      listOf(
          AgentHostEntry("host-1", "atlas", "http://100.64.0.12:7411", "deadbeef", "aa:bb:cc"),
          AgentHostEntry("host-2", "forge", "forge.ts.net", "", ""),
      )

  @Test
  public fun `host list survives a round trip`() {
    assertEquals(hosts, HostCodec.decode(HostCodec.encode(hosts)))
  }

  @Test
  public fun `host list round trips an alias with quotes and a backslash`() {
    // A name is free text typed on a phone. An unescaped quote here would
    // produce a document that decodes to an empty list -- every paired Mac
    // gone, with no error at any point.
    val awkward =
        listOf(AgentHostEntry("host-1", "james' \"mac\" \\ office", "10.0.0.2", "tok", ""))
    assertEquals(awkward, HostCodec.decode(HostCodec.encode(awkward)))
  }

  @Test
  public fun `empty list round trips`() {
    assertEquals(emptyList<AgentHostEntry>(), HostCodec.decode(HostCodec.encode(emptyList())))
  }

  @Test
  public fun `unknown keys are ignored rather than fatal`() {
    val text = """[{"id":"h","alias":"a","url":"u","token":"t","mac":"m","refreshSeconds":5}]"""
    assertEquals(
        listOf(AgentHostEntry("h", "a", "u", "t", "m")),
        HostCodec.decode(text),
    )
  }

  @Test
  public fun `garbage decodes to nothing rather than throwing`() {
    assertEquals(emptyList<AgentHostEntry>(), HostCodec.decode("not json at all"))
    assertEquals(emptyList<AgentHostEntry>(), HostCodec.decode(""))
    assertEquals(emptyList<AgentHostEntry>(), HostCodec.decode("[{\"id\":"))
  }

  @Test
  public fun `an entry with no url is dropped`() {
    assertEquals(
        emptyList<AgentHostEntry>(),
        HostCodec.decode("""[{"id":"h","alias":"a","url":"","token":"t","mac":""}]"""),
    )
  }

  @Test
  public fun `migration folds the four old keys into one host`() {
    val migrated =
        HostCodec.migrate(
            url = "100.64.0.12:7411",
            token = "cafebabe",
            mac = "aa:bb:cc:dd:ee:ff",
            alias = "atlas",
        )
    assertEquals(
        listOf(
            AgentHostEntry(
                HostCodec.MIGRATED_ID,
                "atlas",
                "100.64.0.12:7411",
                "cafebabe",
                "aa:bb:cc:dd:ee:ff")),
        migrated,
    )
  }

  @Test
  public fun `migration names the host after its address when there was no alias`() {
    // v1.1 had no alias field at all, so this is the ordinary upgrade path,
    // not the exception.
    val migrated =
        HostCodec.migrate(
            url = "http://atlas.example.ts.net:7411/", token = "t", mac = "", alias = "")
    assertEquals("atlas", migrated.single().alias)
  }

  @Test
  public fun `nothing to migrate when no agent was ever configured`() {
    assertEquals(emptyList<AgentHostEntry>(), HostCodec.migrate("", "", "", ""))
    assertEquals(emptyList<AgentHostEntry>(), HostCodec.migrate("   ", "tok", "mac", "alias"))
  }

  @Test
  public fun `a migrated host survives the round trip that stores it`() {
    val migrated = HostCodec.migrate("10.0.0.2", "tok", "aa:bb", "atlas")
    assertEquals(migrated, HostCodec.decode(HostCodec.encode(migrated)))
  }

  @Test
  public fun `aliasFor preserves IPv4 and bracketed IPv6 literals and shortens DNS names`() {
    assertEquals("10.0.2.2", HostCodec.aliasFor("http://10.0.2.2:7411"))
    assertEquals("100.64.0.12", HostCodec.aliasFor("100.64.0.12:7411/"))
    assertEquals("[fd7a:115c:a1e0::1]", HostCodec.aliasFor("http://[fd7a:115c:a1e0::1]:7411"))
    assertEquals("[::1]", HostCodec.aliasFor("http://[::1]:7411/"))
    assertEquals("atlas", HostCodec.aliasFor("http://atlas.tailnet.ts.net:7411/"))
    assertEquals("mac", HostCodec.aliasFor("https://mac.example.com"))
    assertEquals("macbook", HostCodec.aliasFor("http://macbook.local:7411"))

    // Legacy "10" alias saved by the old first-dot cut on an IPv4 URL is repaired on decode.
    val repaired =
        HostCodec.decode(
            """[{"id":"h1","alias":"10","url":"http://10.0.2.2:7411","token":"t","mac":""}]""")
    assertEquals("10.0.2.2", repaired.single().alias)
  }

  // --- deep links --------------------------------------------------------

  @Test
  public fun `every screen has a link that round trips`() {
    DeepLink.SCREENS.forEach { screen ->
      assertEquals(screen, DeepLink.screen(DeepLink.uriFor(screen)))
    }
  }

  @Test
  public fun `link parsing tolerates case slashes and a query string`() {
    assertEquals("console", DeepLink.screen("vitruvian-remote://console/"))
    assertEquals("console", DeepLink.screen("VITRUVIAN-REMOTE://Console"))
    assertEquals("hosts", DeepLink.screen("vitruvian-remote://hosts?from=ntfy"))
    assertEquals("mac", DeepLink.screen("  vitruvian-remote://mac  "))
    // A URL builder that insisted on an empty authority.
    assertEquals("apps", DeepLink.screen("vitruvian-remote:///apps"))
  }

  @Test
  public fun `an apps link can name the module to open`() {
    // The agent's Claude prompt notification: it must land on the Claude
    // dashboard, not on whichever module was last open.
    assertEquals("apps", DeepLink.screen("vitruvian-remote://apps/claude"))
    assertEquals("claude", DeepLink.appsModule("vitruvian-remote://apps/claude"))
    assertEquals("claude", DeepLink.appsModule("vitruvian-remote:///Apps/Claude/?from=ntfy"))
    assertNull(DeepLink.appsModule("vitruvian-remote://apps"))
    assertNull(DeepLink.appsModule("vitruvian-remote://console/claude"))
    assertNull(DeepLink.appsModule("vitruvian-remote://apps/../x y"))
    assertNull(DeepLink.appsModule(null))
  }

  @Test
  public fun `the Antigravity link opens its dashboard`() {
    // What the agent's ntfy push for a finished Antigravity run carries (API v1.7).
    assertEquals("apps", DeepLink.screen("vitruvian-remote://apps/antigravity"))
    assertEquals("antigravity", DeepLink.appsModule("vitruvian-remote://apps/antigravity"))
    assertEquals(
        "antigravity", DeepLink.appsModule("vitruvian-remote://apps/Antigravity/?from=ntfy"))
  }

  @Test
  public fun `a link that is not ours opens nothing`() {
    // Opening the app on a screen because a link nearly matched is worse than
    // ignoring it: the notification would have said one thing and shown
    // another.
    assertNull(DeepLink.screen(null))
    assertNull(DeepLink.screen(""))
    assertNull(DeepLink.screen("https://example.com/console"))
    assertNull(DeepLink.screen("vitruvian-remote://nowhere"))
    assertNull(DeepLink.screen("vitruvian-remote://"))
    assertNull(DeepLink.screen("vitruvianremote://console"))
  }

  // The exact link the agent's /pair page builds; pairpage_test.go asserts the same string, so the
  // Mac and the phone cannot drift apart on its shape.
  private val pairFixture =
      "vitruvian-remote://pair?code=482917&name=atlas&url=http%3A%2F%2F100.64.0.12%3A7411"

  @Test
  public fun pairingLinkFromTheAgentParses() {
    assertEquals(
        PairLink(url = "http://100.64.0.12:7411", code = "482917", name = "atlas"),
        DeepLink.pairing(pairFixture),
    )
    // It is not a screen: the screen router must leave it alone.
    assertNull(DeepLink.screen(pairFixture))
  }

  @Test
  public fun pairingLinkToleratesShapeButNotContent() {
    assertEquals(
        "482917",
        DeepLink.pairing("vitruvian-remote://pair/?code=482917&url=http://atlas:7411/")?.code)
    assertEquals(
        "http://atlas:7411",
        DeepLink.pairing("vitruvian-remote://pair?code=482917&url=http://atlas:7411/")?.url)
    // A name is optional and scrubbed to letters, digits and dashes.
    assertEquals(
        "", DeepLink.pairing("vitruvian-remote://pair?code=482917&url=http://atlas:7411")?.name)
    assertEquals(
        "evilname",
        DeepLink.pairing(
                "vitruvian-remote://pair?code=482917&url=http://atlas:7411&name=%3Cevil%3E+name")
            ?.name)
  }

  @Test
  public fun pairingLinkRejectsAnythingOdd() {
    listOf(
            null,
            "",
            "vitruvian-remote://hosts",
            "vitruvian-remote://pair",
            "vitruvian-remote://pairing?code=482917&url=http://atlas:7411",
            "https://example.com/pair?code=482917&url=http://atlas:7411",
            "vitruvian-remote://pair?code=48291&url=http://atlas:7411",
            "vitruvian-remote://pair?code=4829170&url=http://atlas:7411",
            "vitruvian-remote://pair?code=48291a&url=http://atlas:7411",
            "vitruvian-remote://pair?code=482917",
            "vitruvian-remote://pair?code=482917&url=ftp://atlas:7411",
            "vitruvian-remote://pair?code=482917&url=http://user@atlas:7411",
            "vitruvian-remote://pair?code=482917&url=http://atlas:7411/evil",
            "vitruvian-remote://pair?code=482917&url=http://atlas:7411?x=1",
        )
        .forEach { assertNull(it, DeepLink.pairing(it)) }
  }

  @Test
  public fun aScannedMacQrCodeParses() {
    // What QRPairing.pageURL on the Mac encodes, with and without the optional parts.
    assertEquals(
        PairLink(url = "http://100.64.0.12:7411", code = "482917", name = ""),
        DeepLink.pairingScan("http://100.64.0.12:7411/pair?code=482917"),
    )
    assertEquals(
        PairLink(
            url = "http://100.64.0.12:7411",
            code = "482917",
            name = "atlas",
            lanBaseUrl = "http://192.168.1.20:7411",
        ),
        DeepLink.pairingScan(
            " http://100.64.0.12:7411/pair?code=482917&lan=http%3A%2F%2F192.168.1.20%3A7411" +
                "&name=atlas\n"),
    )
    // The app's own link, as the agent's /pair page builds it, scans too.
    assertEquals(DeepLink.pairing(pairFixture), DeepLink.pairingScan(pairFixture))
  }

  @Test
  public fun aScannedQrCodeThatIsNotTheMacsIsRefused() {
    listOf(
            null,
            "",
            "hello",
            "http://100.64.0.12:7411/pair",
            "http://100.64.0.12:7411/pair?code=48291",
            "http://100.64.0.12:7411/pairing?code=482917",
            "http://100.64.0.12:7411/evil/pair?code=482917",
            "http://user@100.64.0.12:7411/pair?code=482917",
            "ftp://100.64.0.12:7411/pair?code=482917",
            "http://100.64.0.12:7411/pair?code=482917&lan=ftp%3A%2F%2Fx",
            // The address is the QR's own host; a url= in the query cannot replace it.
            "http://100.64.0.12:7411/pair?code=482917%26url%3Dhttp%3A%2F%2Fevil",
        )
        .forEach { assertNull(it, DeepLink.pairingScan(it)) }
    assertEquals(
        "http://100.64.0.12:7411",
        DeepLink.pairingScan("http://100.64.0.12:7411/pair?code=482917&url=http://evil:1")?.url,
    )
  }

  // --- Vitruvian Speaker sources and recent broadcasts (agent v1.10) -------------

  /** What a v1.10 agent sends: every switch, and the history newest first. */
  private val vitruvianSpeakerV110 =
      """
      {"available":true,"enabled":true,"speak_home":true,"speak_local":false,
       "announce_claude_code":false,"announce_antigravity":true,"announce_opencode":false,
       "announce_codex":true,
       "slack_enabled":true,"google_chat_enabled":false,"beeper_enabled":true,
       "last":{"text":"Build is green.","target":"Kitchen speaker","source":"Claude Code","at":"2026-10-17T09:00:00Z"},
       "recent":[
         {"text":"Build is green.","target":"Kitchen speaker","source":"Claude Code","at":"2026-10-17T09:00:00Z"},
         {"text":"New message from Ana","target":"Kitchen speaker","source":"Slack","at":"2026-10-17T08:59:00Z"}
       ]}
      """
          .trimIndent()

  @Test
  public fun `speaker reads every source switch and the recent list in order`() {
    val s = VitruvianSpeakerWire.sources(vitruvianSpeakerV110)
    assertEquals(false, s.announceClaudeCode)
    assertEquals(true, s.announceAntigravity)
    assertEquals(false, s.announceOpenCode)
    assertEquals(true, s.announceCodex)
    assertEquals(true, s.slackEnabled)
    assertEquals(false, s.googleChatEnabled)
    assertEquals(true, s.beeperEnabled)
    assertEquals(
        listOf(
            AgentLastBroadcast(
                "Build is green.", "Kitchen speaker", "Claude Code", "2026-10-17T09:00:00Z"),
            AgentLastBroadcast(
                "New message from Ana", "Kitchen speaker", "Slack", "2026-10-17T08:59:00Z"),
        ),
        s.recent)
  }

  /**
   * An agent older than v1.10 sends none of these. Null -- not false -- is what hides the switches:
   * a false would draw "off" for Claude Code on a Mac that is in fact speaking every reply.
   */
  @Test
  public fun `speaker from an older agent reads as unknown, not off`() {
    val old =
        """{"available":true,"enabled":true,"speak_home":true,"speak_local":false,""" +
            """"last":{"text":"hi","target":"Kitchen","source":"Say","at":"2026-10-17T09:00:00Z"}}"""
    val s = VitruvianSpeakerWire.sources(old)
    assertNull(s.announceClaudeCode)
    assertNull(s.announceAntigravity)
    assertNull(s.announceOpenCode)
    assertNull(s.announceCodex)
    assertNull(s.slackEnabled)
    assertNull(s.googleChatEnabled)
    assertNull(s.beeperEnabled)
    assertTrue(s.recent.isEmpty())
  }

  @Test
  public fun `speaker survives odd shapes without inventing switches`() {
    listOf("", "not json", "[]", """{"announce_claude_code":"yes","recent":{"text":"x"}}""")
        .forEach { json ->
          val s = VitruvianSpeakerWire.sources(json)
          assertNull(json, s.announceClaudeCode)
          assertTrue(json, s.recent.isEmpty())
        }
    // One bad entry in the list is skipped, not fatal for the rest.
    val mixed = VitruvianSpeakerWire.sources("""{"recent":[42,{"text":"ok"}]}""")
    assertEquals(listOf(AgentLastBroadcast("ok", "", "", "")), mixed.recent)
  }

  @Test
  public fun `speaker reads Courier beside Beeper and an older agent hides it`() {
    val old = VitruvianSpeakerWire.sources(vitruvianSpeakerV110)
    assertNull("an agent that does not know Courier: no switch", old.courierEnabled)
    assertEquals("direct_and_mentions", old.courierAnnounce)
    assertTrue(old.courierNetworks.isEmpty())
    assertEquals(false, old.hasCourierToken)
    assertNull(old.beeperNetworksListed)
    assertNull(old.courierNetworksListed)

    val s =
        VitruvianSpeakerWire.sources(
            """{"beeper_enabled":true,"beeper_networks":[{"key":"signal","name":"Signal","state":"reading"}],""" +
                """"beeper_networks_listed":true,"courier_enabled":true,"courier_announce":"all",""" +
                """"has_courier_token":true,"courier_networks_listed":false,""" +
                """"courier_networks":[{"key":"slack","name":"Slack","state":"reading","read_anyway":true},""" +
                """{"key":"whatsapp","name":"WhatsApp","state":"muted"},{"key":" ","name":"blank"}]}""")
    assertEquals(true, s.courierEnabled)
    assertEquals("all", s.courierAnnounce)
    assertEquals(true, s.hasCourierToken)
    assertEquals(
        listOf(
            AgentBeeperNetwork("slack", "Slack", "reading", readAnyway = true),
            AgentBeeperNetwork("whatsapp", "WhatsApp", "muted"),
        ),
        s.courierNetworks)
    assertEquals(listOf(AgentBeeperNetwork("signal", "Signal", "reading")), s.beeperNetworks)
    assertEquals(true, s.beeperNetworksListed)
    assertEquals(false, s.courierNetworksListed)

    // When the Mac agent supports Courier (`has_courier_token` / `courier_enabled` present in JSON)
    // but `courier_enabled` is null (unconfigured/off), it decodes as false rather than null so the
    // Courier row stays visible.
    val offNull =
        VitruvianSpeakerWire.sources(
            """{"courier_enabled":null,"has_courier_token":false,"courier_announce":"direct_and_mentions"}""")
    assertEquals(false, offNull.courierEnabled)
    assertEquals(false, offNull.hasCourierToken)
  }

  @Test
  public fun `speaker reads v1_11 local engine, gemini voice, style and active door with safe defaults`() {
    val old = VitruvianSpeakerWire.sources(vitruvianSpeakerV110)
    assertEquals("apple", old.localEngine)
    assertEquals("Kore", old.geminiVoice)
    assertEquals(false, old.hasGeminiKey)
    assertEquals("verbatim", old.announcementStyle)
    assertEquals("apple", old.styleModel)
    assertEquals("app", old.activeDoor)
    assertEquals("direct_and_mentions", old.beeperAnnounce)
    assertNull(old.muteOwnMessages)
    assertTrue(old.beeperNetworks.isEmpty())

    val v111 =
        VitruvianSpeakerWire.sources(
            """{"local_engine":"gemini","gemini_voice":"Fenrir","has_gemini_key":true,""" +
                """"announcement_style":"briefing","style_model":"gemini","active_door":"extension",""" +
                """"beeper_announce":"all","mute_own_messages":true,""" +
                """"beeper_networks":[{"key":"whatsapp","name":"WhatsApp","state":"reading"},{"key":"googlechat","name":"Google Chat","state":"skipped"}]}""")
    assertEquals("gemini", v111.localEngine)
    assertEquals("Fenrir", v111.geminiVoice)
    assertEquals(true, v111.hasGeminiKey)
    assertEquals("briefing", v111.announcementStyle)
    assertEquals("gemini", v111.styleModel)
    assertEquals("extension", v111.activeDoor)
    assertEquals("all", v111.beeperAnnounce)
    assertEquals(true, v111.muteOwnMessages)
    assertEquals(
        listOf(
            AgentBeeperNetwork("whatsapp", "WhatsApp", "reading"),
            AgentBeeperNetwork("googlechat", "Google Chat", "skipped"),
        ),
        v111.beeperNetworks)
    assertNull(v111.speakPhone)
    assertEquals(false, v111.phonePauseMedia)
    assertEquals(false, v111.phoneHeadphonesOnly)
    assertEquals(false, v111.phoneConnected)

    val v112 =
        VitruvianSpeakerWire.sources(
            """{"speak_phone":true,"phone_pause_media":true,"phone_headphones_only":true,"phone_connected":true}""")
    assertEquals(true, v112.speakPhone)
    assertEquals(true, v112.phonePauseMedia)
    assertEquals(true, v112.phoneHeadphonesOnly)
    assertEquals(true, v112.phoneConnected)
  }

  @Test
  public fun `speaker reads cast voice, cloned voices and the custom style prompt`() {
    val old = VitruvianSpeakerWire.sources(vitruvianSpeakerV110)
    assertEquals(false, old.homeCastVoice)
    assertTrue(old.customVoices.isEmpty())
    assertEquals("", old.customStylePrompt)

    val v =
        VitruvianSpeakerWire.sources(
            """
        {"home_cast_voice":true,
         "gemini_voice":"clone-1",
         "announcement_style":"custom",
         "custom_style_prompt":"Speak like a pirate.",
         "custom_voices":[
           {"id":"clone-1","name":"James"},
           {"name":"no id"},
           42,
           {"id":"clone-2"}
         ]}
        """
                .trimIndent())
    assertEquals(true, v.homeCastVoice)
    assertEquals("clone-1", v.geminiVoice)
    assertEquals("custom", v.announcementStyle)
    assertEquals("Speak like a pirate.", v.customStylePrompt)
    // Entries without an id are skipped; a missing name falls back to the id.
    assertEquals(
        listOf(AgentCustomVoice("clone-1", "James"), AgentCustomVoice("clone-2", "clone-2")),
        v.customVoices)
  }

  @Test
  public fun `speaker reads full parity status fields, voices, homes and agent hooks`() {
    val json =
        """
      {
        "quiet_hours_active": true,
        "structure_id": "home-xyz",
        "account_email": "user@example.com",
        "has_oauth_client": true,
        "has_antigravity_tokens": true,
        "monitor_running": true,
        "last_poll_at": "2026-10-21T20:00:00Z",
        "slack_identity": "U12345",
        "active_google_chat_backend": "api",
        "chat_runtime_error": "",
        "has_slack_token": true,
        "has_beeper_token": true,
        "has_chat_access": true,
        "gws_installed": true,
        "gws_account": "user@gws.com",
        "google_chat_source": "gws",
        "poll_interval": 15,
        "legacy_launch_agent": true,
        "custom_oauth_client_id": "client-id-custom",
        "has_custom_oauth_secret": true,
        "speaker_version": "1.23.0",
        "recent": [
          {"id": "b-1", "text": "Turn complete", "target": "Living Room", "source": "claudeCode", "at": "2026-10-21T20:00:00Z"}
        ],
        "available_voices": [
          {"id": "v-1", "name": "Aaron", "lang": "en_US"},
          {"id": "v-2", "name": "Alex", "lang": "en_US"}
        ],
        "homes": [
          {"id": "home-xyz", "name": "Main Residence"}
        ],
        "agents": [
          {"agent": "Claude Code", "hook_state": "installed", "speaks_twice": true, "configured_by_instruction": true}
        ]
      }
    """
            .trimIndent()

    val v = VitruvianSpeakerWire.sources(json)
    assertEquals(true, v.quietHoursActive)
    assertEquals("home-xyz", v.structureId)
    assertEquals("user@example.com", v.accountEmail)
    assertEquals(true, v.hasOAuthClient)
    assertEquals(true, v.hasAntigravityTokens)
    assertEquals(true, v.monitorRunning)
    assertEquals("2026-10-21T20:00:00Z", v.lastPollAt)
    assertEquals("U12345", v.slackIdentity)
    assertEquals("api", v.activeGoogleChatBackend)
    assertEquals("", v.chatRuntimeError)
    assertEquals(true, v.hasSlackToken)
    assertEquals(true, v.hasBeeperToken)
    assertEquals(true, v.hasChatAccess)
    assertEquals(true, v.gwsInstalled)
    assertEquals("user@gws.com", v.gwsAccount)
    assertEquals("gws", v.googleChatSource)
    assertEquals(15, v.pollInterval)
    assertEquals(true, v.legacyLaunchAgent)
    assertEquals("client-id-custom", v.customOAuthClientId)
    assertEquals(true, v.hasCustomOAuthSecret)
    assertEquals("1.23.0", v.vitruvianSpeakerVersion)

    assertEquals(1, v.recent.size)
    assertEquals("b-1", v.recent[0].id)
    assertEquals("Turn complete", v.recent[0].text)

    assertEquals(2, v.availableVoices.size)
    assertEquals(AgentVoice("v-1", "Aaron", "en_US"), v.availableVoices[0])

    assertEquals(1, v.homes.size)
    assertEquals(AgentHome("home-xyz", "Main Residence"), v.homes[0])

    assertEquals(1, v.agents.size)
    assertEquals(
        AgentHookStatus(
            "Claude Code", "installed", speaksTwice = true, configuredByInstruction = true),
        v.agents[0])
  }

  @Test
  public fun `agent hook status parses agent_slug and derives canonicalSlug`() {
    val json =
        """
        {
          "agents": [
            {"agent": "Claude Code", "agent_slug": "claude-code", "hook_state": "installed"},
            {"agent": "Antigravity", "hook_state": "installed", "configured_by_instruction": true},
            {"agent": "OpenCode", "agent_slug": "opencode", "hook_state": "none"},
            {"agent": "Codex", "hook_state": "installed"},
            {"agent": "Custom Tool", "hook_state": "none"}
          ]
        }
        """
            .trimIndent()
    val v = VitruvianSpeakerWire.sources(json)
    assertEquals(5, v.agents.size)

    assertEquals("Claude Code", v.agents[0].agent)
    assertEquals("claude-code", v.agents[0].agentSlug)
    assertEquals("claude-code", v.agents[0].canonicalSlug)

    assertEquals("Antigravity", v.agents[1].agent)
    assertEquals("", v.agents[1].agentSlug)
    assertEquals("antigravity", v.agents[1].canonicalSlug)

    assertEquals("OpenCode", v.agents[2].agent)
    assertEquals("opencode", v.agents[2].agentSlug)
    assertEquals("opencode", v.agents[2].canonicalSlug)

    assertEquals("Codex", v.agents[3].agent)
    assertEquals("", v.agents[3].agentSlug)
    assertEquals("codex", v.agents[3].canonicalSlug)

    assertEquals("Custom Tool", v.agents[4].agent)
    assertEquals("", v.agents[4].agentSlug)
    assertEquals("custom-tool", v.agents[4].canonicalSlug)
  }

  @Test
  public fun `tv wire parses state and falls back cleanly on missing fields`() {
    val parsed =
        TvWire.parse(
            """
            {
              "available": true,
              "connected": true,
              "awake": true,
              "dreaming": false,
              "foreground": "SmartTube 4K",
              "mem_available_mb": 1024,
              "address": "192.168.86.42:5555"
            }
            """
                .trimIndent())
    assertEquals(
        AgentTv(
            available = true,
            connected = true,
            awake = true,
            dreaming = false,
            foreground = "SmartTube 4K",
            memAvailableMb = 1024,
            address = "192.168.86.42:5555",
            reason = "",
        ),
        parsed)

    val fallback = TvWire.parse("not json")
    assertEquals(false, fallback.available)
    assertEquals(false, fallback.connected)
    assertEquals("Standby", fallback.foreground)
    assertEquals(TvWire.DEFAULT_ADDRESS, fallback.address)
    assertEquals("/v1/tv", TvWire.STATE_PATH)
    assertEquals("/v1/tv/act", TvWire.ACT_PATH)
  }

  @Test
  public fun `speaker defaults quiet hours to 22_00 to 07_00 and leaves poll interval unclamped with default 15`() {
    val defaults = VitruvianSpeakerWire.sources("{}")
    assertEquals("22:00", defaults.quietHoursStart)
    assertEquals("07:00", defaults.quietHoursEnd)
    assertEquals(15, defaults.pollInterval)

    val blankQuiet =
        VitruvianSpeakerWire.sources("""{"quiet_hours":{"enabled":true,"start":"","end":"  "}}""")
    assertEquals("22:00", blankQuiet.quietHoursStart)
    assertEquals("07:00", blankQuiet.quietHoursEnd)

    val customQuiet =
        VitruvianSpeakerWire.sources(
            """{"quiet_hours":{"enabled":true,"start":"23:30","end":"06:30"}}""")
    assertEquals("23:30", customQuiet.quietHoursStart)
    assertEquals("06:30", customQuiet.quietHoursEnd)

    assertEquals(1, VitruvianSpeakerWire.sources("""{"poll_interval":1}""").pollInterval)
    assertEquals(900, VitruvianSpeakerWire.sources("""{"poll_interval":900}""").pollInterval)
    assertEquals(45, VitruvianSpeakerWire.sources("""{"poll_interval":45}""").pollInterval)
  }

  @Test
  public fun `speaker extension_installed defaults to false and parses true`() {
    assertEquals(false, VitruvianSpeakerWire.sources("{}").extensionInstalled)
    assertEquals(
        false, VitruvianSpeakerWire.sources("""{"extension_installed":false}""").extensionInstalled)
    assertEquals(
        true, VitruvianSpeakerWire.sources("""{"extension_installed":true}""").extensionInstalled)
  }

  @Test
  public fun `speaker has_google_chat_token defaults to false and parses true`() {
    assertEquals(false, VitruvianSpeakerWire.sources("{}").hasGoogleChatToken)
    assertEquals(
        false,
        VitruvianSpeakerWire.sources("""{"has_google_chat_token":false}""").hasGoogleChatToken)
    assertEquals(
        true, VitruvianSpeakerWire.sources("""{"has_google_chat_token":true}""").hasGoogleChatToken)
  }

  @Test
  public fun `speaker snooze_until defaults to null and parses non-blank ISO-8601 string`() {
    assertEquals(null, VitruvianSpeakerWire.sources("{}").snoozeUntil)
    assertEquals(null, VitruvianSpeakerWire.sources("""{"snooze_until":null}""").snoozeUntil)
    assertEquals(null, VitruvianSpeakerWire.sources("""{"snooze_until":"   "}""").snoozeUntil)
    assertEquals(
        "2026-11-10T06:30:00Z",
        VitruvianSpeakerWire.sources("""{"snooze_until":"2026-11-10T06:30:00Z"}""").snoozeUntil)
  }

  @Test
  public fun `probe relay payload preserves courier read_anyway chat_runtime_error and active_door`() {
    val v =
        VitruvianSpeakerWire.sources(
            """
            {
              "enabled": true,
              "app_running": true,
              "active_door": "extension",
              "extension_installed": true,
              "local_engine": "gemini",
              "gemini_voice": "Kore",
              "announcement_style": "custom",
              "style_model": "gemini",
              "custom_style_prompt": "Keep it crisp.",
              "home_cast_voice": true,
              "has_gemini_key": true,
              "courier_enabled": true,
              "courier_announce": "all",
              "courier_networks_listed": true,
              "has_courier_token": true,
              "courier_networks": [
                {"key": "telegram", "name": "Telegram", "state": "reading"},
                {"key": "slack", "name": "Slack", "state": "reading", "read_anyway": true}
              ],
              "chat_runtime_error": "Slack token expired",
              "snooze_until": "2026-11-10T23:45:00Z",
              "agents": [
                {"agent": "Claude Code", "agent_slug": "claude-code", "hook_state": "installed", "speaks_twice": false, "configured_by_instruction": false}
              ]
            }
            """
                .trimIndent())
    assertEquals("extension", v.activeDoor)
    assertEquals(true, v.extensionInstalled)
    assertEquals("Keep it crisp.", v.customStylePrompt)
    assertEquals("Slack token expired", v.chatRuntimeError)
    assertEquals("2026-11-10T23:45:00Z", v.snoozeUntil)
    assertEquals(true, v.courierEnabled)
    assertEquals("all", v.courierAnnounce)
    assertEquals(true, v.courierNetworksListed)
    assertEquals(true, v.hasCourierToken)
    assertEquals(
        listOf(
            AgentBeeperNetwork("telegram", "Telegram", "reading", readAnyway = false),
            AgentBeeperNetwork("slack", "Slack", "reading", readAnyway = true),
        ),
        v.courierNetworks)
    assertEquals("claude-code", v.agents.single().canonicalSlug)
  }

  private fun readRunfile(relPath: String): String {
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

  @Test
  public fun `golden state payload parses settings catalog choices limits outputs and target display_line`() {
    val json = readRunfile("apps/mobile/vitruvian-remote/macagent/golden_speaker_v1.json")
    val s = VitruvianSpeakerWire.sources(json)

    // Every setting parses, with no duplicate keys. The count is not pinned: Vitruvian Speaker adds
    // settings without a phone release, and DeriveTest's "Other settings" list is where a new key
    // must be named.
    assertTrue("at least the 39 settings this test was written against", s.settings.size >= 39)
    assertEquals(s.settings.size, s.settings.map { it.key }.toSet().size)
    assertTrue(s.settings.all { it.key.isNotEmpty() && it.kind.isNotEmpty() })
    assertFalse(s.catalog.isEmpty)

    // "Say who it's from": a choice the phone shows and sends back by its catalog key.
    assertEquals("off", s.announceSource)
    val source = s.catalog["announce_source"]!!
    assertEquals("choice", source.kind)
    assertTrue(source.shown)
    assertEquals(listOf("off", "app", "app_and_session"), source.choices.map { it.value })
    assertEquals(
        "app_and_session",
        VitruvianSpeakerWire.sources("""{"announce_source":"app_and_session"}""").announceSource)
    // An older Mac sends nothing; the phone reads that as off.
    assertEquals("off", VitruvianSpeakerWire.sources("{}").announceSource)

    val speech = s.catalog["speech_length"]!!
    assertEquals("choice", speech.kind)
    assertEquals("Speak", speech.label)
    assertEquals("summary", speech.stringValue)
    assertTrue(speech.shown)
    assertEquals(
        listOf(
            VitruvianSpeakerChoice("headline", "Headline (1-2 sentences)"),
            VitruvianSpeakerChoice("summary", "Summary (about 4 lines)"),
            VitruvianSpeakerChoice("full", "Full reply"),
        ),
        speech.choices,
    )

    val hiddenPrompt = s.catalog["custom_style_prompt"]!!
    assertEquals("text", hiddenPrompt.kind)
    assertEquals("Custom style", hiddenPrompt.label)
    assertEquals(false, hiddenPrompt.shown)

    val volume = s.catalog["speaker_volume"]!!
    assertEquals("number", volume.kind)
    assertEquals("Volume", volume.label)
    assertEquals(45.0, volume.numberValue!!, 0.0)
    assertEquals(VitruvianSpeakerLimits(0.0, 100.0, 10.0, 60.0), volume.limits)
    assertEquals(11, volume.choices.size)
    assertEquals(VitruvianSpeakerChoice("0", "0%"), volume.choices.first())
    assertEquals(VitruvianSpeakerChoice("100", "100%"), volume.choices.last())

    val announceVol = s.catalog["announce_volume"]!!
    assertEquals(VitruvianSpeakerLimits(0.0, 100.0, 5.0, 60.0), announceVol.limits)

    val pauseExtra = s.catalog["pause_media_extra_seconds"]!!
    assertEquals("Resume after", pauseExtra.label)
    assertEquals(VitruvianSpeakerLimits(0.0, 10.0, 1.0, 1.0), pauseExtra.limits)

    val poll = s.catalog["poll_interval_seconds"]!!
    assertEquals("Poll Interval", poll.label)
    assertEquals(VitruvianSpeakerLimits(5.0, 300.0, 5.0, 15.0), poll.limits)

    assertEquals("Office Mini + This Mac + Your phone", s.outputsLabel)
    assertTrue(s.outputsFooter.orEmpty().contains("Your phone"))

    assertEquals(
        listOf("Bedroom Hub", "Kitchen Speaker", "Office Mini"),
        s.targets.map { it.displayLine },
    )
    assertEquals("office", s.targets.single { it.selected }.key)

    // The phone does not clamp poll_interval on wire parse; the Mac owns limits.
    assertEquals(1, VitruvianSpeakerWire.sources("""{"poll_interval":1}""").pollInterval)
    assertEquals(900, VitruvianSpeakerWire.sources("""{"poll_interval":900}""").pollInterval)
  }

  @Test
  public fun `probe unknown catalog setting keys unknown kinds and partial limits parse without crashing`() {
    val json =
        """
        {
          "available": true,
          "settings": [
            42,
            {"key": "", "kind": "toggle", "label": "Blank key"},
            {"key": "no_kind", "kind": "   ", "label": "Blank kind"},
            {
              "key": "future_quantum_chime",
              "kind": "toggle",
              "label": "Quantum chime",
              "value": true
            },
            {
              "key": "future_curve_setting",
              "kind": "curve",
              "label": "Voice curve on Your phone",
              "value": 2.5,
              "shown": false,
              "choices": [
                {"value": "soft"},
                {"label": "missing value"}
              ],
              "limits": {"min": 0, "max": 10}
            }
          ]
        }
        """
            .trimIndent()

    val s = VitruvianSpeakerWire.sources(json)
    assertEquals(2, s.settings.size)

    val chime = s.catalog["future_quantum_chime"]!!
    assertEquals("toggle", chime.kind)
    assertEquals("Quantum chime", chime.label)
    assertEquals(true, chime.boolValue)
    assertEquals("true", chime.stringValue)
    assertTrue(chime.shown)

    val curve = s.catalog["future_curve_setting"]!!
    assertEquals("curve", curve.kind)
    assertEquals(2.5, curve.numberValue!!, 0.0)
    assertEquals("2.5", curve.stringValue)
    assertFalse(curve.shown)
    assertEquals(listOf(VitruvianSpeakerChoice("soft", "soft")), curve.choices)
    assertNull(curve.limits)
  }

  @Test
  public fun `speaker parses homes selected stale hook fields appInstalled and ownerRunning and degrades quietly on older payloads`() {
    val golden =
        VitruvianSpeakerWire.sources(
            readRunfile("apps/mobile/vitruvian-remote/macagent/golden_speaker_v1.json"))
    assertEquals(true, golden.appInstalled)
    assertEquals(true, golden.ownerRunning)
    assertEquals(
        listOf(
            AgentHome("home-structure-1", "Home", selected = true),
            AgentHome("home-structure-2", "Lake Cabin", selected = false),
        ),
        golden.homes,
    )
    val claude = golden.agents.single { it.canonicalSlug == "claude-code" }
    assertEquals("installed", claude.hookState)
    assertNull(claude.staleCommand)
    assertEquals(
        "/Applications/Vitruvian Speaker.app/Contents/MacOS/VitruvianSpeaker",
        claude.hookProgram,
    )

    val stalePayload =
        VitruvianSpeakerWire.sources(
            """
            {
              "app_installed": false,
              "owner_running": false,
              "agents": [
                {
                  "agent": "Antigravity",
                  "agent_slug": "antigravity",
                  "hook_state": "stale",
                  "stale_command": "'/Applications/Vitruvian Speaker.app/Contents/MacOS/VitruvianSpeaker' --antigravity-hook",
                  "hook_program": "/Applications/Vitruvian Speaker.app/Contents/MacOS/VitruvianSpeaker"
                }
              ]
            }
            """
                .trimIndent())
    assertEquals(false, stalePayload.appInstalled)
    assertEquals(false, stalePayload.ownerRunning)
    val staleAgent = stalePayload.agents.single()
    assertEquals("stale", staleAgent.hookState)
    assertEquals(
        "'/Applications/Vitruvian Speaker.app/Contents/MacOS/VitruvianSpeaker' --antigravity-hook",
        staleAgent.staleCommand,
    )
    assertEquals(
        "/Applications/Vitruvian Speaker.app/Contents/MacOS/VitruvianSpeaker",
        staleAgent.hookProgram,
    )

    val older =
        VitruvianSpeakerWire.sources("""{"available":true,"homes":[{"id":"h1","name":"Home"}]}""")
    assertNull(older.appInstalled)
    assertNull(older.ownerRunning)
    assertFalse(older.genericSettings)
    assertEquals(listOf(AgentHome("h1", "Home", selected = false)), older.homes)
  }

  @Test
  public fun `encodeUpdateBody serialises generic settings toggle number and text values`() {
    val body =
        VitruvianSpeakerWire.encodeUpdateBody(
            settings =
                linkedMapOf(
                    "future_toggle" to true,
                    "future_int" to 65,
                    "future_decimal" to 1.5,
                    "future_text" to "http://127.0.0.1:23373/\"api\"",
                ))
    assertEquals(
        """{"settings":{"future_toggle":true,"future_int":65,"future_decimal":1.5,"future_text":"http://127.0.0.1:23373/\"api\""}}""",
        body,
    )
    val parsed = JsonReader(body).readValue() as Map<*, *>
    val settings = parsed["settings"] as Map<*, *>
    assertEquals(true, settings["future_toggle"])
    assertEquals(65.0, settings["future_int"])
    assertEquals(1.5, settings["future_decimal"])
    assertEquals("http://127.0.0.1:23373/\"api\"", settings["future_text"])
  }

  @Test
  public fun `encodeUpdateBody serialises stale hook remove request body`() {
    val body = VitruvianSpeakerWire.encodeUpdateBody(agentHookAction = "remove:claude-code")
    assertEquals("""{"agent_hook_action":"remove:claude-code"}""", body)
    val parsed = JsonReader(body).readValue() as Map<*, *>
    assertEquals(mapOf("agent_hook_action" to "remove:claude-code"), parsed)
  }

  @Test
  public fun `encodeUpdateBody serialises door switch with copy true`() {
    val body = VitruvianSpeakerWire.encodeUpdateBody(activeDoor = "extension", copy = true)
    assertEquals("""{"active_door":"extension","copy":true}""", body)
    val parsed = JsonReader(body).readValue() as Map<*, *>
    assertEquals(mapOf("active_door" to "extension", "copy" to true), parsed)
  }

  @Test
  fun `a phone that saved HomeSpeaker keeps it as Vitruvian Speaker`() {
    assertEquals(
        setOf("claude", "speaker", "tv"),
        RenamedModules.migrate(setOf("claude", "homespeaker", "tv")))
    // Both ids saved (an install of the new one before the move) collapse to one.
    assertEquals(setOf("speaker"), RenamedModules.migrate(setOf("homespeaker", "speaker")))
    // Nothing to move: null, so the caller writes nothing.
    assertNull(RenamedModules.migrate(setOf("claude", "speaker")))
    assertEquals("claude", RenamedModules.current("claude"))
  }

  @Test
  fun `an old notification's HomeSpeaker link opens Vitruvian Speaker`() {
    assertEquals("speaker", DeepLink.appsModule("vitruvian-remote://apps/homespeaker"))
    assertEquals("speaker", DeepLink.appsModule("vitruvian-remote://apps/speaker"))
  }

  @Test
  fun `HostCodec preserves optional lanBaseUrl across encode and decode`() {
    val entries =
        listOf(
            AgentHostEntry(
                id = "h1",
                alias = "Studio",
                url = "https://studio.tailnet.ts.net:8765",
                token = "tok1",
                mac = "aa:bb:cc:dd:ee:ff",
                lanBaseUrl = "http://192.168.1.42:8765",
            ),
            AgentHostEntry(
                id = "h2",
                alias = "Air",
                url = "http://192.168.1.99:8765",
                token = "",
                mac = "",
            ),
        )
    val decoded = HostCodec.decode(HostCodec.encode(entries))
    assertEquals(entries, decoded)
    assertEquals("http://192.168.1.42:8765", decoded[0].lanBaseUrl)
    assertNull(decoded[1].lanBaseUrl)
  }

  @Test
  fun `DeepLink parses lan URL in pairing QR and hub deep link show parameter`() {
    val pair =
        DeepLink.pairing(
            "vitruvian-remote://pair?code=123456&name=MacStudio&url=https://mac.ts.net&lan=http://192.168.1.42:8765")
    assertNotNull(pair)
    assertEquals("123456", pair!!.code)
    assertEquals("MacStudio", pair.name)
    assertEquals("https://mac.ts.net", pair.url)
    assertEquals("http://192.168.1.42:8765", pair.lanBaseUrl)

    assertEquals("hub", DeepLink.screen("vitruvian-remote://hub?show=profile:desk"))
    assertEquals("profile:desk", DeepLink.hubShow("vitruvian-remote://hub?show=profile%3Adesk"))
    assertEquals("vitruvian-remote://hub", DeepLink.hubUri())
    assertEquals(
        "vitruvian-remote://hub?show=profile%3Adesk",
        DeepLink.hubUri("profile:desk"),
    )
  }

  @Test
  fun `HubWire parses status, session, bootstrap URLs, and enforces same-origin navigation`() {
    val status =
        HubWire.parseStatus(
            """
            {
              "available": true,
              "reason": "",
              "profiles": [{"id": "desk", "name": "Desk Stand"}],
              "pages": [{"id": "home", "name": "Home"}, {"id": "cluster", "name": "Cluster"}]
            }
            """
                .trimIndent())
    assertTrue(status.available)
    assertEquals(listOf(HubProfile("desk", "Desk Stand")), status.profiles)
    assertEquals(2, status.pages.size)

    val session =
        HubWire.parseSession(
            """{"session_token":"sess-abc","bootstrap_url":"/hub?_vhub_session=sess-abc"}""")
    assertEquals("sess-abc", session.sessionToken)
    assertEquals(
        "https://mac.ts.net:8765/hub?_vhub_session=sess-abc&profile=desk",
        HubWire.bootstrapUrl(
            "https://mac.ts.net:8765",
            session.bootstrapUrl,
            "profile:desk",
        ),
    )
    assertEquals(
        "http://192.168.1.42:8765/hub?_vhub_session=sess-abc&pages=home%2Ccluster",
        HubWire.bootstrapUrl(
            "http://192.168.1.42:8765",
            "/hub?_vhub_session=sess-abc",
            "pages:home,cluster",
        ),
    )

    assertTrue(
        HubWire.isSameOrigin("http://192.168.1.42:8765/api/events", "http://192.168.1.42:8765"))
    assertTrue(HubWire.isSameOrigin("https://mac.ts.net/hub?profile=desk", "https://mac.ts.net"))
    assertFalse(HubWire.isSameOrigin("https://github.com/vitruvian", "http://192.168.1.42:8765"))
    assertFalse(HubWire.isSameOrigin("http://192.168.1.42:9999/other", "http://192.168.1.42:8765"))
  }

  @Test
  fun `HubWire treats an expired session as a renewal and other page errors as a card`() {
    val origin = "http://100.64.0.13:7411"
    fun action(url: String, mainFrame: Boolean, status: Int) =
        HubWire.httpErrorAction(url, mainFrame, status, origin)

    // The page itself after the helper restarted: 403 on /hub, 401 with no cookie at all.
    assertEquals(HubWire.HttpErrorAction.Renew, action("$origin/hub?profile=desk", true, 403))
    assertEquals(HubWire.HttpErrorAction.Renew, action("$origin/hub", true, 401))
    // DashHub's event stream reconnecting with the dead cookie.
    assertEquals(HubWire.HttpErrorAction.Renew, action("$origin/api/events", false, 403))
    // Other failures of the page itself are covered by a card, never shown raw.
    assertEquals(HubWire.HttpErrorAction.Show, action("$origin/hub", true, 503))
    assertEquals(HubWire.HttpErrorAction.Show, action("$origin/hub", true, 502))
    // Not ours: a stray subresource, a success, or another site.
    assertEquals(HubWire.HttpErrorAction.Ignore, action("$origin/icons/x.png", false, 403))
    assertEquals(HubWire.HttpErrorAction.Ignore, action("$origin/api/meta", false, 500))
    assertEquals(HubWire.HttpErrorAction.Ignore, action("$origin/hub", true, 200))
    assertEquals(HubWire.HttpErrorAction.Ignore, action("https://example.com/hub", true, 403))
    assertEquals(HubWire.HttpErrorAction.Ignore, HubWire.httpErrorAction(null, true, 403, origin))
    assertEquals(
        HubWire.HttpErrorAction.Ignore, HubWire.httpErrorAction("$origin/hub", true, 403, null))

    assertTrue(HubWire.mayAutoRenew(null, 1_000L))
    assertFalse(HubWire.mayAutoRenew(1_000L, 1_000L + HubWire.AUTO_RENEW_COOLDOWN_MS - 1))
    assertTrue(HubWire.mayAutoRenew(1_000L, 1_000L + HubWire.AUTO_RENEW_COOLDOWN_MS))

    assertTrue(HubWire.httpErrorText(503).contains("HTTP 503"))
  }

  @Test
  fun `Slice4Wire encodes input bodies and decodes commands and kdeconnect peers`() {
    val ptrBody =
        Slice4Wire.encodeInputPointerBody(dx = 12.5f, dy = -4.0f, button = "left", action = "click")
    val ptrObj = JsonReader(ptrBody).readValue() as Map<*, *>
    assertEquals(12.5, (ptrObj["dx"] as Number).toDouble(), 0.001)
    assertEquals(-4.0, (ptrObj["dy"] as Number).toDouble(), 0.001)
    assertEquals("left", ptrObj["button"])
    assertEquals("click", ptrObj["action"])

    val txtBody = Slice4Wire.encodeInputTextBody("Hello 👋\nWorld")
    val txtObj = JsonReader(txtBody).readValue() as Map<*, *>
    assertEquals("Hello 👋\nWorld", txtObj["text"])

    val keyBody = Slice4Wire.encodeInputKeyBody("space", listOf("cmd"))
    val keyObj = JsonReader(keyBody).readValue() as Map<*, *>
    assertEquals("space", keyObj["key"])
    assertEquals(listOf("cmd"), keyObj["modifiers"])

    val cmds =
        Slice4Wire.parseCommands(
            """{"allowlist_only":true,"config_path":"/Users/test/.config/vitruvian-remote-agent/commands.json","commands":[{"id":"lock","name":"Lock Screen","description":"Locks the Mac","kind":"shell"}]}""")
    assertTrue(cmds.allowlistOnly)
    assertEquals(1, cmds.commands.size)
    assertEquals("lock", cmds.commands[0].id)
    assertEquals("Lock Screen", cmds.commands[0].name)

    val runRes =
        Slice4Wire.parseCommandRunResult(
            """{"id":"lock","name":"Lock Screen","exit_code":0,"stdout":"done","stderr":"","timed_out":false,"duration_ms":18}""")
    assertEquals(0, runRes.exitCode)
    assertEquals("done", runRes.stdout)
    assertEquals(18, runRes.durationMs)

    val peers =
        Slice4Wire.parseKdePeers(
            """{"enabled":true,"reason":"","local_device_id":"abc","local_device_name":"MacStudio","tcp_port":1716,"peers":[{"device_id":"pixel9","name":"Pixel 9","type":"phone","address":"192.168.1.44","tcp_port":1716,"state":"requested_by_peer","verification_key":"0011 2233 4455 6677 8899 aabb ccdd eeff","trusted":false,"battery_percent":84,"battery_charging":true,"last_seen_epoch_secs":1765161000}]}""")
    assertTrue(peers.enabled)
    assertEquals(1716, peers.tcpPort)
    assertEquals(1, peers.peers.size)
    assertEquals("requested_by_peer", peers.peers[0].state)
    assertEquals(84, peers.peers[0].batteryPercent)
    assertEquals(true, peers.peers[0].batteryCharging)
  }

  @Test
  fun `Slice3Wire parseMedia preserves bounded artwork and drops oversized or invalid mime`() {
    val oversized = "A".repeat(128 * 1024 + 4)
    val media =
        Slice3Wire.parseMedia(
            """{
              "available": true,
              "reason": "",
              "active_player": "spotify",
              "players": [
                {"id":"spotify","name":"Spotify","playing":true,"title":"Track","artist":"Artist","album":"Album","duration_ms":1000,"position_ms":500,"can_seek":true,"artwork_base64":"AAAA","artwork_mime":"image/jpeg"},
                {"id":"chrome","name":"Chrome","playing":false,"title":"Video","artist":"youtube.com","album":"","duration_ms":0,"position_ms":0,"can_seek":false,"artwork_base64":"$oversized","artwork_mime":"image/png"},
                {"id":"safari","name":"Safari","playing":false,"title":"Audio","artist":"soundcloud.com","album":"","duration_ms":0,"position_ms":0,"can_seek":false,"artwork_base64":"BBBB","artwork_mime":"image/gif"}
              ]
            }""")
    assertEquals(3, media.players.size)
    assertEquals("AAAA", media.players[0].artworkBase64)
    assertEquals("image/jpeg", media.players[0].artworkMime)
    assertNull(media.players[1].artworkBase64)
    assertNull(media.players[2].artworkBase64)
  }

  @Test
  public fun `OmlxWire parses full payload, null stats, unavailable reason, and malformed input`() {
    val full =
        OmlxWire.parse(
            """
            {
              "available": true,
              "reason": "",
              "endpoint": "http://127.0.0.1:8000",
              "models": [
                {"id": "mlx-community--Qwen3-32B-4bit", "model_type": "chat", "max_model_len": 65536},
                {"id": "mlx-community--Qwen3-TTS-12Hz-1.7B-Base-4bit", "model_type": "audio_tts", "max_model_len": 131072},
                {"id": "", "model_type": "ignored"}
              ],
              "stats": {
                "requests": 24,
                "prompt_tokens": 12000,
                "completion_tokens": 3400,
                "cache_hit_rate": 0.72
              }
            }
            """
                .trimIndent())
    assertTrue(full.available)
    assertEquals("", full.reason)
    assertEquals("http://127.0.0.1:8000", full.endpoint)
    assertEquals(2, full.models.size)
    assertEquals(
        AgentOmlxModel("mlx-community--Qwen3-32B-4bit", "chat", 65536L),
        full.models[0],
    )
    assertEquals(
        AgentOmlxModel("mlx-community--Qwen3-TTS-12Hz-1.7B-Base-4bit", "audio_tts", 131072L),
        full.models[1],
    )
    assertNotNull(full.stats)
    assertEquals(24L, full.stats!!.requests)
    assertEquals(12000L, full.stats!!.promptTokens)
    assertEquals(3400L, full.stats!!.completionTokens)
    assertEquals(0.72, full.stats!!.cacheHitRate, 1e-9)

    val down =
        OmlxWire.parse(
            """{"available":false,"reason":"oMLX unreachable","endpoint":"http://127.0.0.1:8000","models":[],"stats":null}""")
    assertFalse(down.available)
    assertEquals("oMLX unreachable", down.reason)
    assertTrue(down.models.isEmpty())
    assertNull(down.stats)

    val nullReason =
        OmlxWire.parse(
            """{"available":true,"reason":null,"endpoint":"http://127.0.0.1:8000","models":[],"stats":null}""")
    assertTrue(nullReason.available)
    assertEquals("", nullReason.reason)
    assertNull(nullReason.stats)

    val invalid = OmlxWire.parse("not json")
    assertFalse(invalid.available)
    assertTrue(invalid.reason.isNotBlank())
    assertNull(invalid.stats)
  }
}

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
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The phone reads the Mac helper's `GET /v1/metrics` reply under the names the helper writes.
 *
 * The reply here is produced by the helper's own parsers (`macagent:golden_metrics`), not typed in
 * by hand. When the helper was ported to Rust it renamed or dropped half the fields the phone
 * reads, nothing failed, and the phone showed 100% memory pressure, load 0.00 and "no battery" on a
 * MacBook for seven weeks. If either side renames a field again, this test fails.
 */
public class MetricsContractTest {

  private val golden: AgentMetrics by lazy {
    AgentClient.parseMetrics(
        readRunfile("apps/mobile/vitruvian-remote/macagent/golden_metrics.json"))
  }

  @Test
  public fun `every figure the Mac screen shows arrives under the name the helper sends`() {
    val m = golden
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
}

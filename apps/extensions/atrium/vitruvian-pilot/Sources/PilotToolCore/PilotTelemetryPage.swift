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

import VitruvianToolKit
import VitruvianToolProtocol

/// Well-formed Atrium block IDs for Pilot's Usage, Cost & Telemetry Settings section.
public enum TelemetryBlocks {
    public static let localMetrics = "telemetry.localMetrics"
    public static let otlpExport = "telemetry.otlpExport"
    public static let otlpEndpoint = "telemetry.otlpEndpoint"

    public static func owns(_ block: String?) -> Bool {
        guard let block else { return false }
        return block.hasPrefix("telemetry.")
    }
}

public extension PilotTelemetryPanelState {
    @UITreeBuilder
    func settingsBlocks(composer: Bool) -> [UIBlock] {
        heading("Usage, Cost & Telemetry")
        row(
            nil,
            "Recent usage",
            subtitle: .plain(summary.headline),
            icon: "chart.bar"
        )
        if let routinesLine = summary.routineHeadline {
            row(nil, "Routines & workflows", subtitle: .plain(routinesLine), icon: "repeat")
        }
        toggle(
            TelemetryBlocks.localMetrics,
            "Record local task, token, and cost history",
            isOn: settings.localMetricsEnabled
        )
        toggle(
            TelemetryBlocks.otlpExport,
            "Export task & cost metrics to Vitruvian Telemetry (OTLP)",
            isOn: settings.otlpExportEnabled
        )
        if settings.otlpExportEnabled {
            field(
                TelemetryBlocks.otlpEndpoint,
                title: "OTLP collector URL",
                value: settings.otlpEndpoint,
                placeholder: "http://127.0.0.1:4318/v1/metrics",
                submitTitle: composer ? "Save" : nil
            )
            text(
                "Sends non-blocking OTLP metrics (task counts, duration, tokens, cost, routine reliability) to your collector over https:// or loopback http://.",
                style: .secondary
            )
        }
        if let msg = statusMessage, !msg.isEmpty {
            text(.plain(msg), style: .secondary)
        }
    }
}

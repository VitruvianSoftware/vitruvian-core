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

/// Well-formed Atrium block IDs for Pilot's Fast-Lane Tools & Web Research section.
public enum FastLaneBlocks {
    public static let enabled = "fastlane.enabled"
    public static let webResearch = "fastlane.webResearch"
    public static let shortcutsEnabled = "fastlane.shortcutsEnabled"
    public static let allowedShortcuts = "fastlane.allowedShortcuts"
    public static let mcpEnabled = "fastlane.mcpEnabled"
    public static let firecrawlKey = "fastlane.firecrawlKey"

    /// True when `block` belongs to the Fast-Lane Tools & Web Research section.
    public static func owns(_ block: String?) -> Bool {
        guard let block else { return false }
        return block.hasPrefix("fastlane.")
    }
}

public extension PilotFastLanePanelState {
    /// Renders the Fast-Lane Tools & Web Research controls inside Atrium's Pilot Settings panel.
    @UITreeBuilder
    func settingsBlocks(composer: Bool) -> [UIBlock] {
        heading("Fast-Lane Tools & Web Research")
        toggle(
            FastLaneBlocks.enabled,
            "Run fast-lane tools before GUI clicking",
            isOn: settings.enabled
        )
        text(
            "Lets Pilot answer web research, URL summaries, allow-listed Shortcuts, and configured MCP tools directly without opening browser windows.",
            style: .secondary
        )
        row(
            nil,
            "Active fast-lane",
            subtitle: .plain(settings.activeSummary),
            icon: settings.enabled ? "bolt.fill" : "bolt.slash"
        )
        if settings.enabled {
            toggle(
                FastLaneBlocks.webResearch,
                "Headless web research & URL summaries",
                isOn: settings.webResearch
            )
            text(
                "Fetches public https:// pages while blocking private and local network addresses. Works with zero keys, or add an optional Firecrawl key for richer Markdown scraping.",
                style: .secondary
            )
            if settings.webResearch {
                field(
                    FastLaneBlocks.firecrawlKey,
                    title: .plain(hasFirecrawlKey ? "Firecrawl API key (Optional, saved)" : "Firecrawl API key (Optional)"),
                    kind: .secret,
                    submitTitle: composer ? "Save" : nil,
                    clearOnSubmit: composer ? true : nil
                )
            }
            toggle(
                FastLaneBlocks.shortcutsEnabled,
                "Allow-listed macOS Shortcuts",
                isOn: settings.shortcutsEnabled
            )
            text(
                "Runs only the exact Shortcut names listed below via \"run shortcut <name>\", pausing for confirmation in Background and Drive.",
                style: .secondary
            )
            if settings.shortcutsEnabled {
                field(
                    FastLaneBlocks.allowedShortcuts,
                    title: "Allowed Shortcut names (comma-separated)",
                    value: settings.allowedShortcutsCSV,
                    placeholder: "Morning Brief, Toggle Focus",
                    submitTitle: composer ? "Save" : nil
                )
            }
            toggle(
                FastLaneBlocks.mcpEnabled,
                "Allow-listed local MCP servers",
                isOn: settings.mcpEnabled
            )
            let mcpCount = settings.mcpServers.filter(\.enabled).count
            let mcpNote = configPath.isEmpty
                ? "Configure stdio MCP servers in fastlane/settings.json (\(mcpCount) enabled). Tools outside read-only servers ask for confirmation when confirmations are on."
                : "Configure stdio MCP servers in \(configPath) (\(mcpCount) enabled). Tools outside read-only servers ask for confirmation when confirmations are on."
            text(.plain(mcpNote), style: .secondary)
        }
        if let msg = statusMessage, !msg.isEmpty {
            text(.plain(msg), style: .secondary)
        }
    }
}

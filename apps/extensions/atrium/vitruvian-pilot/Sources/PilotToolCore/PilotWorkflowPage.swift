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

/// Well-formed Atrium block IDs for Pilot's Multi-App Parameterized Workflows.
public enum WorkflowBlocks {
    public static let draftName = "workflow.draftName"
    public static let draftSteps = "workflow.draftSteps"
    public static let save = "workflow.save"
    public static func arg(_ i: Int) -> String { "workflow.arg.\(i)" }
    public static func run(_ i: Int) -> String { "workflow.run.\(i)" }
    public static func delete(_ i: Int) -> String { "workflow.delete.\(i)" }
    public static func promoteRoutine(_ i: Int) -> String { "workflow.promote.\(i)" }

    public static func owns(_ block: String?) -> Bool {
        guard let block else { return false }
        return block.hasPrefix("workflow.")
    }

    public static func index(for block: String, prefix: String) -> Int? {
        guard block.hasPrefix(prefix) else { return nil }
        return Int(block.dropFirst(prefix.count))
    }
}

public extension PilotWorkflowPanelState {
    /// Renders saved multi-app workflows inside the Island panel so they can be run in 1 click.
    @UITreeBuilder
    func islandBlocks(busy: Bool, composer: Bool) -> [UIBlock] {
        if !workflows.isEmpty {
            heading("Multi-App Workflows", section: true)
            for (i, wf) in workflows.enumerated() {
                let paramList = wf.parameters.isEmpty
                    ? "\(wf.steps.count) steps"
                    : "\(wf.steps.count) steps · params: \(wf.parameters.joined(separator: ", "))"
                row(nil, .plain(wf.name), subtitle: .plain(paramList), icon: "arrow.triangle.branch")
                if !wf.parameters.isEmpty {
                    let placeholder = wf.parameters.count == 1
                        ? "Value for \(wf.parameters[0])"
                        : wf.parameters.map { "\($0)=..." }.joined(separator: " ")
                    field(
                        WorkflowBlocks.arg(i),
                        value: argValues[wf.name] ?? "",
                        placeholder: .plain(placeholder),
                        submitTitle: composer ? "Run" : nil
                    )
                }
                button(WorkflowBlocks.run(i), .plain("Run \(wf.name)"), enabled: !busy)
                button(WorkflowBlocks.delete(i), "Delete")
            }
        }
    }

    /// Renders the Multi-App Workflow builder inside Atrium's Pilot Settings panel.
    @UITreeBuilder
    func settingsBlocks(composer: Bool) -> [UIBlock] {
        heading("Multi-App & Parameterized Workflows")
        text(
            "Chain steps across multiple apps and background tools with {{placeholders}}. Run them from the Island, by voice (\"run File expense for Uber\"), or with the Pilot: Run Routine shortcut.",
            style: .secondary
        )
        field(
            WorkflowBlocks.draftName,
            title: "Workflow name",
            value: draftName,
            placeholder: "File expense",
            submitTitle: composer ? "Set" : nil
        )
        field(
            WorkflowBlocks.draftSteps,
            title: "Steps (one per line: App: instruction, web_search: ..., shortcut: ...)",
            value: draftSteps,
            placeholder: "Mail: Find receipt from {{vendor}} | Notes: Log {{vendor}} total",
            submitTitle: composer ? "Save workflow" : nil
        )
        button(WorkflowBlocks.save, "Save workflow")
        if !workflows.isEmpty {
            for (i, wf) in workflows.enumerated() {
                let detail = wf.steps.map(\.summary).joined(separator: " -> ")
                row(nil, .plain(wf.name), subtitle: .plain(String(detail.prefix(160))), icon: "arrow.triangle.branch")
                button(WorkflowBlocks.delete(i), .plain("Delete \(wf.name)"))
            }
        }
        if let msg = statusMessage, !msg.isEmpty {
            text(.plain(msg), style: .secondary)
        }
    }
}

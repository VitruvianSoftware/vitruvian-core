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
//
// Shared by the standalone Vitruvian Code app and the Code feature of the
// Vitruvian desktop app. Written for Vitruvian and released under MIT by its
// copyright holder on 2026-10-09 (apps/desktop/vitruvian-atrium/UPSTREAM.md).

import AppKit
import SwiftUI
import VitruvianCodeCore

/// Native SwiftUI renderer for a Vitruvian A2UI v0.9 trust-catalog surface.
/// Validates the surface fail-closed before rendering any of the 14 allowlisted
/// trust components, and enforces a two-tap arming window for sensitive actions.
struct VitruvianCodeA2UICard: View {
    let surface: VitruvianA2UISurface
    let strings: VitruvianCodeChatStrings
    var onAction: ((VitruvianA2UIActionEvent) -> Void)? = nil

    @State private var mode: SurfaceViewMode = .card
    @State private var copied = false
    @State private var armedActionID: String?
    @State private var armedExpiresAt: Date?
    @State private var lastActionFeedback: String?
    @Environment(\.colorScheme) private var colorScheme

    private enum SurfaceViewMode: String, CaseIterable, Identifiable {
        case card = "Card"
        case json = "JSON"
        var id: String { rawValue }
    }

    private var validationErrors: [String] {
        VitruvianA2UICatalog.validateSurface(surface)
    }

    var body: some View {
        let errors = validationErrors
        VStack(alignment: .leading, spacing: 0) {
            headerBar
            Divider().opacity(0.3)

            if !errors.isEmpty {
                VStack(alignment: .leading, spacing: 4) {
                    HStack(spacing: 5) {
                        Image(systemName: "exclamationmark.triangle.fill")
                            .font(.system(size: 11))
                            .foregroundStyle(.orange)
                        Text(errors[0])
                            .font(.system(size: 11, weight: .medium))
                            .foregroundStyle(.secondary)
                    }
                    if errors.count > 1 {
                        Text("\(errors.count - 1) additional validation error(s)")
                            .font(.system(size: 10))
                            .foregroundStyle(.tertiary)
                    }
                }
                .padding(10)
            } else if mode == .card {
                let byID = Dictionary(surface.components.map { ($0.id, $0) }, uniquingKeysWith: { a, _ in a })
                if let root = byID[surface.rootId] {
                    VitruvianA2UINodeView(
                        node: root,
                        byID: byID,
                        dataModel: surface.dataModel,
                        visited: [],
                        armedActionID: armedActionID,
                        armedExpiresAt: armedExpiresAt,
                        onButtonTap: handleActionTap
                    )
                    .padding(10)
                }
            } else {
                ScrollView([.horizontal, .vertical]) {
                    Text(surface.formattedJSONString)
                        .font(.system(size: 11, design: .monospaced))
                        .padding(8)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                .frame(maxHeight: 260)
            }

            if let lastActionFeedback, !lastActionFeedback.isEmpty {
                Divider().opacity(0.25)
                HStack(spacing: 5) {
                    Image(systemName: "checkmark.circle.fill")
                        .font(.system(size: 10))
                        .foregroundStyle(.green)
                    Text(lastActionFeedback)
                        .font(.system(size: 10))
                        .foregroundStyle(.secondary)
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 5)
            }
        }
        .background(
            RoundedRectangle(cornerRadius: 8, style: .continuous)
                .fill(Color.black.opacity(colorScheme == .dark ? 0.25 : 0.035))
        )
        .overlay(
            RoundedRectangle(cornerRadius: 8, style: .continuous)
                .strokeBorder(Color.primary.opacity(0.12), lineWidth: 0.5)
        )
    }

    private var headerBar: some View {
        HStack(spacing: 8) {
            Image(systemName: "checkmark.shield")
                .font(.system(size: 12, weight: .medium))
                .foregroundStyle(VitruvianCodeTheme.warmCoral)
            Text("A2UI Surface")
                .font(.system(size: 11, weight: .semibold))
                .foregroundStyle(.secondary)
            Text(surface.surfaceId)
                .font(.system(size: 10, design: .monospaced))
                .foregroundStyle(.tertiary)
                .lineLimit(1)
                .truncationMode(.middle)
            Spacer()
            Picker("", selection: $mode) {
                ForEach(SurfaceViewMode.allCases) { item in
                    Text(item.rawValue).tag(item)
                }
            }
            .pickerStyle(.segmented)
            .controlSize(.small)
            .frame(width: 120)

            Button {
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(surface.formattedJSONString, forType: .string)
                copied = true
                DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) {
                    copied = false
                }
            } label: {
                Image(systemName: copied ? "checkmark" : "doc.on.doc")
                    .font(.system(size: 11))
                    .foregroundStyle(copied ? Color.green : Color.secondary)
            }
            .buttonStyle(.plain)
            .help(strings.copySource)
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 6)
        .background(Color.primary.opacity(0.04))
    }

    private func handleActionTap(componentId: String, actionSpec: [String: ACPJSONValue]) {
        let actionName = VitruvianA2UICatalog.resolveString(actionSpec["action"], in: surface.dataModel)
            ?? VitruvianA2UICatalog.resolveString(actionSpec["label"], in: surface.dataModel)
            ?? "action"
        let buttonID = actionSpec["id"]?.stringValue ?? actionName
        let confirmTap = actionSpec["confirmTap"]?.boolValue ?? false

        if confirmTap {
            let now = Date()
            if armedActionID == buttonID, let exp = armedExpiresAt, now <= exp {
                armedActionID = nil
                armedExpiresAt = nil
            } else {
                armedActionID = buttonID
                let windowSec = TimeInterval(VitruvianA2UICatalog.confirmTapWindowMs) / 1_000.0
                armedExpiresAt = now.addingTimeInterval(windowSec)
                return
            }
        }

        let resolvedContext = VitruvianA2UICatalog.resolveActionContext(
            actionSpec["context"]?.objectValue,
            in: surface.dataModel
        )
        let event = VitruvianA2UIActionEvent(
            surfaceId: surface.surfaceId,
            componentId: componentId,
            action: actionName,
            context: resolvedContext
        )
        lastActionFeedback = "Action sent: \(actionName)"
        onAction?(event)
    }
}

private struct VitruvianA2UINodeView: View {
    let node: VitruvianA2UIComponent
    let byID: [String: VitruvianA2UIComponent]
    let dataModel: [String: ACPJSONValue]
    let visited: Set<String>
    let armedActionID: String?
    let armedExpiresAt: Date?
    let onButtonTap: (String, [String: ACPJSONValue]) -> Void

    var body: some View {
        if visited.contains(node.id) {
            Text("Cyclic A2UI node: \(node.id)")
                .font(.system(size: 11))
                .foregroundStyle(.orange)
        } else {
            let nextVisited = visited.union([node.id])
            switch node.component {
            case "VColumn":
                VStack(alignment: alignment(node.prop("align")), spacing: spacing(node.prop("gap"))) {
                    ForEach(childNodes, id: \.id) { child in
                        childView(child, nextVisited: nextVisited)
                    }
                }

            case "VRow":
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(alignment: verticalAlignment(node.prop("align")), spacing: spacing(node.prop("gap"))) {
                        ForEach(childNodes, id: \.id) { child in
                            childView(child, nextVisited: nextVisited)
                        }
                    }
                }

            case "VCard":
                VStack(alignment: .leading, spacing: 6) {
                    let kicker = VitruvianA2UICatalog.resolveString(node.prop("kicker"), in: dataModel)
                    let title = VitruvianA2UICatalog.resolveString(node.prop("title"), in: dataModel)
                    let meta = VitruvianA2UICatalog.resolveString(node.prop("meta"), in: dataModel)
                    let isLive = VitruvianA2UICatalog.resolveBool(node.prop("live"), in: dataModel) ?? false

                    if kicker != nil || title != nil || meta != nil || isLive {
                        HStack(spacing: 6) {
                            VStack(alignment: .leading, spacing: 2) {
                                if let kicker, !kicker.isEmpty {
                                    Text(kicker.uppercased())
                                        .font(.system(size: 9, weight: .semibold, design: .monospaced))
                                        .foregroundStyle(VitruvianCodeTheme.warmCoral)
                                }
                                if let title, !title.isEmpty {
                                    Text(title)
                                        .font(.system(size: 12, weight: .semibold))
                                        .foregroundStyle(.primary)
                                }
                            }
                            Spacer()
                            if let meta, !meta.isEmpty {
                                Text(meta)
                                    .font(.system(size: 10, design: .monospaced))
                                    .foregroundStyle(.secondary)
                            }
                            if isLive {
                                HStack(spacing: 3) {
                                    Circle()
                                        .fill(Color.green)
                                        .frame(width: 6, height: 6)
                                    Text("LIVE")
                                        .font(.system(size: 9, weight: .bold, design: .monospaced))
                                        .foregroundStyle(.green)
                                }
                            }
                        }
                    }

                    ForEach(childNodes, id: \.id) { child in
                        childView(child, nextVisited: nextVisited)
                    }
                }
                .padding(10)
                .background(RoundedRectangle(cornerRadius: 7, style: .continuous).fill(Color.primary.opacity(0.035)))
                .overlay(RoundedRectangle(cornerRadius: 7, style: .continuous).strokeBorder(Color.primary.opacity(0.09), lineWidth: 0.5))

            case "VText":
                let text = VitruvianA2UICatalog.resolveString(node.prop("text"), in: dataModel) ?? ""
                let variant = node.prop("variant")?.stringValue ?? "body"
                let isDim = VitruvianA2UICatalog.resolveBool(node.prop("dim"), in: dataModel) ?? false
                Text(text)
                    .font(textFont(for: variant))
                    .foregroundStyle(isDim ? Color.secondary : Color.primary)
                    .fixedSize(horizontal: false, vertical: true)

            case "VStatus":
                let signal = (VitruvianA2UICatalog.resolveString(node.prop("signal"), in: dataModel) ?? "info").lowercased()
                let text = VitruvianA2UICatalog.resolveString(node.prop("text"), in: dataModel) ?? ""
                let label = VitruvianA2UICatalog.resolveString(node.prop("label"), in: dataModel)
                HStack(spacing: 6) {
                    Circle()
                        .fill(toneColor(signal))
                        .frame(width: 7, height: 7)
                    if let label, !label.isEmpty {
                        Text(label)
                            .font(.system(size: 10, weight: .medium))
                            .foregroundStyle(.secondary)
                    }
                    Text(text)
                        .font(.system(size: 11, weight: .semibold))
                        .foregroundStyle(toneColor(signal))
                }
                .padding(.horizontal, 8)
                .padding(.vertical, 4)
                .background(Capsule().fill(toneColor(signal).opacity(0.12)))

            case "VMetric":
                let label = VitruvianA2UICatalog.resolveString(node.prop("label"), in: dataModel) ?? ""
                let value = VitruvianA2UICatalog.resolveString(node.prop("value"), in: dataModel) ?? ""
                let delta = VitruvianA2UICatalog.resolveString(node.prop("delta"), in: dataModel)
                let down = VitruvianA2UICatalog.resolveBool(node.prop("down"), in: dataModel) ?? false
                VStack(alignment: .leading, spacing: 2) {
                    Text(label)
                        .font(.system(size: 10))
                        .foregroundStyle(.secondary)
                    HStack(alignment: .firstTextBaseline, spacing: 5) {
                        Text(value)
                            .font(.system(size: 15, weight: .semibold, design: .monospaced))
                            .foregroundStyle(.primary)
                        if let delta, !delta.isEmpty {
                            Text(delta)
                                .font(.system(size: 10, weight: .medium, design: .monospaced))
                                .foregroundStyle(down ? Color.red : Color.green)
                        }
                    }
                }
                .padding(8)
                .background(RoundedRectangle(cornerRadius: 6, style: .continuous).fill(Color.primary.opacity(0.03)))

            case "VMeter":
                let rawValue = VitruvianA2UICatalog.resolveDouble(node.prop("value"), in: dataModel) ?? 0
                let normalized = min(max(rawValue > 1.0 ? rawValue / 100.0 : rawValue, 0.0), 1.0)
                let label = VitruvianA2UICatalog.resolveString(node.prop("label"), in: dataModel)
                let tone = (VitruvianA2UICatalog.resolveString(node.prop("tone"), in: dataModel) ?? "accent").lowercased()
                VStack(alignment: .leading, spacing: 4) {
                    HStack {
                        if let label, !label.isEmpty {
                            Text(label)
                                .font(.system(size: 10, weight: .medium))
                                .foregroundStyle(.secondary)
                        }
                        Spacer()
                        Text("\(Int((normalized * 100).rounded()))%")
                            .font(.system(size: 10, weight: .semibold, design: .monospaced))
                            .foregroundStyle(.secondary)
                    }
                    ProgressView(value: normalized)
                        .tint(toneColor(tone))
                }

            case "VSegBar":
                let total = min(max(VitruvianA2UICatalog.resolveInt(node.prop("total"), in: dataModel) ?? 5, 1), 32)
                let filled = min(max(VitruvianA2UICatalog.resolveInt(node.prop("filled"), in: dataModel) ?? 0, 0), total)
                let warn = min(max(VitruvianA2UICatalog.resolveInt(node.prop("warn"), in: dataModel) ?? 0, 0), max(0, total - filled))
                HStack(spacing: 3) {
                    ForEach(0..<total, id: \.self) { idx in
                        Capsule()
                            .fill(segmentColor(index: idx, filled: filled, warn: warn))
                            .frame(height: 6)
                    }
                }

            case "VTag":
                let text = VitruvianA2UICatalog.resolveString(node.prop("text"), in: dataModel) ?? ""
                let tone = (VitruvianA2UICatalog.resolveString(node.prop("tone"), in: dataModel) ?? "neutral").lowercased()
                Text(text)
                    .font(.system(size: 10, weight: .semibold, design: .monospaced))
                    .foregroundStyle(tone == "neutral" ? Color.secondary : toneColor(tone))
                    .padding(.horizontal, 7)
                    .padding(.vertical, 3)
                    .background(Capsule().fill((tone == "neutral" ? Color.primary : toneColor(tone)).opacity(0.12)))

            case "VBanner":
                let label = VitruvianA2UICatalog.resolveString(node.prop("label"), in: dataModel) ?? ""
                let bodyText = VitruvianA2UICatalog.resolveString(node.prop("body"), in: dataModel) ?? ""
                let tone = (VitruvianA2UICatalog.resolveString(node.prop("tone"), in: dataModel) ?? "info").lowercased()
                VStack(alignment: .leading, spacing: 3) {
                    Text(label.uppercased())
                        .font(.system(size: 9, weight: .bold, design: .monospaced))
                        .foregroundStyle(toneColor(tone))
                    Text(bodyText)
                        .font(.system(size: 11))
                        .foregroundStyle(.primary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                .padding(8)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(RoundedRectangle(cornerRadius: 6, style: .continuous).fill(toneColor(tone).opacity(0.10)))
                .overlay(RoundedRectangle(cornerRadius: 6, style: .continuous).strokeBorder(toneColor(tone).opacity(0.28), lineWidth: 0.5))

            case "VKeyValue":
                let items = VitruvianA2UICatalog.resolveValue(node.prop("items"), in: dataModel)?.arrayValue ?? []
                VStack(alignment: .leading, spacing: 4) {
                    ForEach(Array(items.enumerated()), id: \.offset) { _, rawItem in
                        if case .object(let entry) = rawItem {
                            let k = VitruvianA2UICatalog.resolveString(entry["key"] ?? entry["label"], in: dataModel) ?? ""
                            let v = VitruvianA2UICatalog.resolveString(entry["value"], in: dataModel) ?? ""
                            HStack(alignment: .top, spacing: 8) {
                                Text(k)
                                    .font(.system(size: 11, weight: .medium))
                                    .foregroundStyle(.secondary)
                                    .frame(minWidth: 80, alignment: .leading)
                                Spacer()
                                Text(v)
                                    .font(.system(size: 11, design: .monospaced))
                                    .foregroundStyle(.primary)
                                    .multilineTextAlignment(.trailing)
                            }
                        }
                    }
                }

            case "VCode":
                let code = VitruvianA2UICatalog.resolveString(node.prop("code"), in: dataModel) ?? ""
                let title = VitruvianA2UICatalog.resolveString(node.prop("title"), in: dataModel)
                VStack(alignment: .leading, spacing: 4) {
                    if let title, !title.isEmpty {
                        Text(title)
                            .font(.system(size: 10, weight: .semibold, design: .monospaced))
                            .foregroundStyle(.secondary)
                    }
                    ScrollView(.horizontal, showsIndicators: false) {
                        Text(code)
                            .font(.system(size: 11, design: .monospaced))
                            .foregroundStyle(.primary)
                            .padding(8)
                    }
                    .background(RoundedRectangle(cornerRadius: 6, style: .continuous).fill(Color.black.opacity(0.16)))
                }

            case "VTerminal":
                let title = VitruvianA2UICatalog.resolveString(node.prop("title"), in: dataModel)
                let lines = VitruvianA2UICatalog.resolveValue(node.prop("lines"), in: dataModel)?.arrayValue ?? []
                VStack(alignment: .leading, spacing: 4) {
                    if let title, !title.isEmpty {
                        HStack(spacing: 4) {
                            Image(systemName: "terminal")
                                .font(.system(size: 10))
                                .foregroundStyle(.secondary)
                            Text(title)
                                .font(.system(size: 10, weight: .semibold, design: .monospaced))
                                .foregroundStyle(.secondary)
                        }
                    }
                    VStack(alignment: .leading, spacing: 2) {
                        ForEach(Array(lines.enumerated()), id: \.offset) { _, lineVal in
                            let lineObj = lineVal.objectValue ?? [:]
                            let kind = (lineObj["kind"]?.stringValue ?? "out").lowercased()
                            let text = VitruvianA2UICatalog.resolveString(lineObj["text"] ?? lineVal, in: dataModel) ?? ""
                            Text(kind == "cmd" ? "$ \(text)" : text)
                                .font(.system(size: 11, design: .monospaced))
                                .foregroundStyle(terminalLineColor(kind))
                                .frame(maxWidth: .infinity, alignment: .leading)
                        }
                    }
                    .padding(8)
                    .background(RoundedRectangle(cornerRadius: 6, style: .continuous).fill(Color.black.opacity(0.24)))
                }

            case "VActionRow":
                let actions = VitruvianA2UICatalog.resolveValue(node.prop("actions"), in: dataModel)?.arrayValue ?? []
                HStack(spacing: spacing(node.prop("gap"))) {
                    ForEach(Array(actions.enumerated()), id: \.offset) { _, rawAct in
                        if case .object(let act) = rawAct {
                            let label = VitruvianA2UICatalog.resolveString(act["label"], in: dataModel)
                                ?? act["action"]?.stringValue
                                ?? "Run"
                            let variant = (act["variant"]?.stringValue ?? "secondary").lowercased()
                            let btnID = act["id"]?.stringValue ?? (act["action"]?.stringValue ?? label)
                            let isArmed = (act["confirmTap"]?.boolValue ?? false)
                                && armedActionID == btnID
                                && (armedExpiresAt.map { Date() <= $0 } ?? false)
                            Button {
                                onButtonTap(node.id, act)
                            } label: {
                                Text(isArmed ? "Confirm \(label)" : label)
                                    .font(.system(size: 11, weight: .semibold))
                                    .padding(.horizontal, 10)
                                    .padding(.vertical, 5)
                            }
                            .buttonStyle(.borderedProminent)
                            .tint(actionTint(variant: variant, isArmed: isArmed))
                        }
                    }
                }

            default:
                Text("Unsupported component: \(node.component)")
                    .font(.system(size: 11))
                    .foregroundStyle(.orange)
            }
        }
    }

    private var childNodes: [VitruvianA2UIComponent] {
        VitruvianA2UICatalog.childIdentifiers(of: node).compactMap { byID[$0] }
    }

    private func childView(_ child: VitruvianA2UIComponent, nextVisited: Set<String>) -> VitruvianA2UINodeView {
        VitruvianA2UINodeView(
            node: child,
            byID: byID,
            dataModel: dataModel,
            visited: nextVisited,
            armedActionID: armedActionID,
            armedExpiresAt: armedExpiresAt,
            onButtonTap: onButtonTap
        )
    }

    private func spacing(_ raw: ACPJSONValue?) -> CGFloat {
        switch raw?.stringValue?.lowercased() {
        case "s1", "xs": return 4
        case "s2", "sm": return 6
        case "s4", "lg": return 12
        default: return 8
        }
    }

    private func alignment(_ raw: ACPJSONValue?) -> HorizontalAlignment {
        switch raw?.stringValue?.lowercased() {
        case "center": return .center
        case "end", "trailing": return .trailing
        default: return .leading
        }
    }

    private func verticalAlignment(_ raw: ACPJSONValue?) -> VerticalAlignment {
        switch raw?.stringValue?.lowercased() {
        case "top": return .top
        case "bottom": return .bottom
        default: return .center
        }
    }

    private func textFont(for variant: String) -> Font {
        switch variant.lowercased() {
        case "title": return .system(size: 14, weight: .semibold)
        case "subtitle": return .system(size: 12, weight: .medium)
        case "mono": return .system(size: 11, design: .monospaced)
        case "caption": return .system(size: 10)
        default: return .system(size: 12)
        }
    }

    private func toneColor(_ tone: String) -> Color {
        switch tone {
        case "ok", "good", "green", "success": return .green
        case "warn", "warning", "amber": return .orange
        case "err", "error", "crit", "critical", "danger", "red": return .red
        default: return VitruvianCodeTheme.warmCoral
        }
    }

    private func segmentColor(index: Int, filled: Int, warn: Int) -> Color {
        if index < filled { return .green }
        if index < filled + warn { return .orange }
        return Color.primary.opacity(0.14)
    }

    private func terminalLineColor(_ kind: String) -> Color {
        switch kind {
        case "cmd": return .cyan
        case "ok": return .green
        case "warn": return .orange
        case "err": return .red
        default: return .primary
        }
    }

    private func actionTint(variant: String, isArmed: Bool) -> Color {
        if isArmed { return .orange }
        switch variant {
        case "danger": return .red
        case "primary": return VitruvianCodeTheme.warmCoral
        default: return .gray
        }
    }
}

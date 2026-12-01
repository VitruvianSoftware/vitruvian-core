// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import AppKit
import VitruvianCourierCore
import SwiftUI

public struct CommandBarOverlay: View {
    @ObservedObject public var model: CommandBarModel
    /// False while the panel fades out after the bar closed: it then takes no keys and no clicks, and lets go of
    /// the text field, though it still shows what it showed.
    private let isInteractive: Bool
    @FocusState private var isSearchFocused: Bool
    @Environment(\.redactNamesAndPictures) private var isRedacted
    @Environment(\.themeAccentColor) private var themeAccent
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion
    @Environment(\.courierReduceMotionOverride) private var reduceMotionOverride

    private var reduceMotionEnabled: Bool {
        courierReduceMotion(override: reduceMotionOverride, accessibility: accessibilityReduceMotion)
    }

    public init(model: CommandBarModel, isInteractive: Bool = true) {
        self.model = model
        self.isInteractive = isInteractive
    }

    public var body: some View {
        ZStack(alignment: .top) {
            Color.black.opacity(0.28)
                .ignoresSafeArea()
                .onTapGesture {
                    model.close()
                }
                .accessibilityHidden(true)

            VStack(spacing: 0) {
                searchHeader
                Divider()

                if let banner = model.statusBanner {
                    statusBannerRow(banner)
                    Divider()
                }

                if let pending = model.pendingConfirmation {
                    confirmationRow(pending)
                    Divider()
                }

                if model.mode == .recentChats {
                    recentChatsList
                } else {
                    commandsList
                }

                Divider()
                CommandBarFooterView()
            }
            .frame(width: 560)
            .frame(maxHeight: 440)
            .courierSurface(.floatingPanel(cornerRadius: 12, opaque: true))
            .overlay(
                RoundedRectangle(cornerRadius: 12, style: .continuous)
                    .strokeBorder(Color.primary.opacity(0.14), lineWidth: 1)
            )
            .shadow(color: .black.opacity(0.28), radius: 24, x: 0, y: 12)
            .padding(.top, 28)
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("commandBar.overlay")
        .background(numberKeys)
        .allowsHitTesting(isInteractive)
        .onAppear {
            isSearchFocused = isInteractive
        }
        .onChange(of: isInteractive) { _, interactive in
            isSearchFocused = interactive
        }
        .onKeyPress(.upArrow) {
            guard isInteractive else { return .ignored }
            model.moveSelection(delta: -1)
            return .handled
        }
        .onKeyPress(.downArrow) {
            guard isInteractive else { return .ignored }
            model.moveSelection(delta: 1)
            return .handled
        }
        .onKeyPress(.escape) {
            guard isInteractive else { return .ignored }
            if model.pendingConfirmation != nil {
                model.cancelPendingConfirmation()
            } else if !model.breadcrumb.isEmpty || model.mode == .recentChats {
                model.popBreadcrumbToRoot()
            } else {
                model.close()
            }
            return .handled
        }
        .onKeyPress(.return) {
            guard isInteractive else { return .ignored }
            model.executeSelected()
            return .handled
        }
        .onKeyPress(.delete) {
            guard isInteractive else { return .ignored }
            if model.query.isEmpty, !model.breadcrumb.isEmpty || model.mode == .recentChats {
                _ = model.handleBackspaceOnEmptyQuery()
                return .handled
            }
            return .ignored
        }
    }

    /// ⌘1 to ⌘9 (Select First 9 Commands Modifier) pick the nth result. They are buttons with key equivalents, not
    /// key presses: a ⌘-digit goes to the window's key equivalents and then the menu bar (where ⌘1 is Go to Space)
    /// before a text field sees it, and the window's own are asked first.
    @ViewBuilder
    private var numberKeys: some View {
        if isInteractive, let chord = model.numberChord() {
            let modifiers = EventModifiers(chord: chord)
            ZStack {
                ForEach(1 ... CommandBarModel.numberedRowCount, id: \.self) { number in
                    Button("") { model.executeNumbered(number) }
                        .keyboardShortcut(KeyEquivalent(Character(String(number))), modifiers: modifiers)
                }
            }
            .opacity(0)
            .allowsHitTesting(false)
            .accessibilityHidden(true)
        }
    }

    private var searchHeader: some View {
        HStack(spacing: 8) {
            Image(systemName: "command")
                .font(.system(size: 14, weight: .semibold))
                .foregroundStyle(.secondary)

            if !model.breadcrumb.isEmpty {
                ForEach(Array(model.breadcrumb.enumerated()), id: \.offset) { index, crumb in
                    Button {
                        if index == 0 {
                            model.popBreadcrumbToRoot()
                        } else {
                            model.popBreadcrumb(to: index - 1)
                        }
                    } label: {
                        HStack(spacing: 4) {
                            Text(crumb.title)
                                .font(.caption.weight(.semibold))
                            Image(systemName: "chevron.right")
                                .font(.system(size: 9, weight: .bold))
                        }
                        .padding(.horizontal, 7)
                        .padding(.vertical, 3)
                        .background(
                            Capsule()
                                .fill(themeAccent.opacity(0.16))
                        )
                        .foregroundStyle(themeAccent)
                    }
                    .buttonStyle(.plain)
                }
            } else if model.mode == .recentChats {
                HStack(spacing: 4) {
                    Image(systemName: "clock.arrow.circlepath")
                        .font(.system(size: 10, weight: .semibold))
                    Text("Recent Chats")
                        .font(.caption.weight(.semibold))
                }
                .padding(.horizontal, 7)
                .padding(.vertical, 3)
                .background(
                    Capsule()
                        .fill(themeAccent.opacity(0.16))
                )
                .foregroundStyle(themeAccent)
            }

            TextField(
                "",
                text: $model.query,
                prompt: Text(model.searchPlaceholder)
            )
            .labelsHidden()
            .textFieldStyle(.plain)
            .font(.system(size: 15))
            .focused($isSearchFocused)
            .accessibilityIdentifier("commandBar.searchField")
            .onSubmit {
                model.executeSelected()
            }

            if !model.query.isEmpty {
                Button {
                    model.query = ""
                } label: {
                    Image(systemName: "xmark.circle.fill")
                        .foregroundStyle(.secondary)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Clear command search")
            } else {
                Text("⌘J")
                    .font(.system(size: 11, weight: .medium, design: .rounded))
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 6)
                    .padding(.vertical, 2)
                    .background(
                        RoundedRectangle(cornerRadius: 4, style: .continuous)
                            .fill(Color.primary.opacity(0.07))
                    )
            }
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 11)
    }

    private func statusBannerRow(_ message: String) -> some View {
        HStack(spacing: 8) {
            Image(systemName: "info.circle.fill")
                .foregroundStyle(themeAccent)
            Text(message)
                .font(.caption)
                .foregroundStyle(.primary)
            Spacer()
            Button("Dismiss") {
                model.statusBanner = nil
            }
            .buttonStyle(.borderless)
            .font(.caption.weight(.semibold))
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 8)
        .background(themeAccent.opacity(0.08))
    }

    private func confirmationRow(_ command: CourierCommand) -> some View {
        HStack(spacing: 10) {
            Image(systemName: "exclamationmark.triangle.fill")
                .foregroundStyle(.orange)
            Text(command.confirmation ?? "Run \(command.title)?")
                .font(.caption.weight(.medium))
                .lineLimit(2)
            Spacer()
            Button("Cancel") {
                model.cancelPendingConfirmation()
            }
            .controlSize(.small)
            Button("Confirm") {
                model.confirmPendingCommand()
            }
            .buttonStyle(.borderedProminent)
            .tint(.red)
            .controlSize(.small)
            .accessibilityIdentifier("commandBar.confirmButton")
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 8)
        .background(Color.orange.opacity(0.10))
    }

    private var commandsList: some View {
        let filtered = model.displayedCommands
        let isRootEmptyQuery = model.query.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            && model.breadcrumb.isEmpty
        let recentIDSet = Set(model.recentCommandIDs)

        return ScrollViewReader { proxy in
            ScrollView {
                VStack(alignment: .leading, spacing: 2) {
                    if filtered.isEmpty {
                        HStack {
                            Spacer()
                            VStack(spacing: 6) {
                                Image(systemName: "magnifyingglass")
                                    .font(.title3)
                                    .foregroundStyle(.secondary)
                                Text("No matching commands")
                                    .font(.callout)
                                    .foregroundStyle(.secondary)
                            }
                            .padding(.vertical, 32)
                            Spacer()
                        }
                    } else {
                        ForEach(Array(filtered.enumerated()), id: \.element.id) { index, cmd in
                            if isRootEmptyQuery,
                               let header = sectionHeaderTitle(at: index, in: filtered, recentIDSet: recentIDSet) {
                                sectionHeader(header)
                            }
                            commandRow(
                                cmd,
                                isSelected: index == model.selectedIndex,
                                idPrefix: "cmd",
                                numberHint: model.numberHint(forRowAt: index)
                            )
                            .id(cmd.id)
                            .onTapGesture {
                                model.selectedIndex = index
                                model.execute(cmd)
                            }
                        }
                    }
                }
                .padding(.horizontal, 8)
                .padding(.vertical, 6)
            }
            .courierScrollEdgeFade(refreshToken: filtered.count)
            .onChange(of: model.selectedIndex) { _, newIndex in
                guard filtered.indices.contains(newIndex) else { return }
                if CommandBarMotion.animatesSelectionScroll(reduceMotion: reduceMotionEnabled) {
                    withAnimation(.easeInOut(duration: 0.12)) {
                        proxy.scrollTo(filtered[newIndex].id, anchor: .center)
                    }
                } else {
                    proxy.scrollTo(filtered[newIndex].id, anchor: .center)
                }
            }
        }
    }

    private func sectionHeaderTitle(
        at index: Int,
        in commands: [CourierCommand],
        recentIDSet: Set<String>
    ) -> String? {
        guard commands.indices.contains(index) else { return nil }
        let current = commands[index]
        let isCurrentRecent = recentIDSet.contains(current.id) || current.category == .recent
        if index == 0 {
            return isCurrentRecent ? "Recent" : current.category.title
        }
        let previous = commands[index - 1]
        let isPreviousRecent = recentIDSet.contains(previous.id) || previous.category == .recent
        if isCurrentRecent {
            return isPreviousRecent ? nil : "Recent"
        }
        if isPreviousRecent || previous.category != current.category {
            return current.category.title
        }
        return nil
    }

    private func sectionHeader(_ title: String) -> some View {
        Text(title.uppercased())
            .font(.system(size: 10, weight: .semibold))
            .foregroundStyle(.secondary)
            .padding(.horizontal, 10)
            .padding(.top, 6)
            .padding(.bottom, 2)
    }

    private func commandRow(
        _ command: CourierCommand,
        isSelected: Bool,
        idPrefix: String,
        numberHint: String? = nil
    ) -> some View {
        let enabled = command.enabled
        return HStack(spacing: 10) {
            Image(systemName: command.icon)
                .font(.system(size: 13, weight: .medium))
                .frame(width: 20, alignment: .center)
                .foregroundStyle(isSelected ? themeAccent : .secondary)

            VStack(alignment: .leading, spacing: 1) {
                Text(command.title)
                    .font(.system(size: 13, weight: isSelected ? .semibold : .regular))
                    .foregroundStyle(enabled ? .primary : .secondary)
                    .lineLimit(1)
                if let subtitle = command.subtitle, !subtitle.isEmpty {
                    Text(subtitle)
                        .font(.system(size: 11))
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
            }

            Spacer(minLength: 8)

            if !model.query.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
               model.breadcrumb.isEmpty {
                Text(command.category.title)
                    .font(.system(size: 10, weight: .medium))
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 6)
                    .padding(.vertical, 2)
                    .background(
                        Capsule()
                            .fill(Color.primary.opacity(0.06))
                    )
            }

            if let shortcut = command.shortcut, !shortcut.isEmpty {
                shortcutBadge(shortcut)
            }

            if !command.children.isEmpty {
                Image(systemName: "chevron.right")
                    .font(.system(size: 11, weight: .semibold))
                    .foregroundStyle(.secondary)
            }

            if let numberHint {
                numberBadge(numberHint, row: command.id)
            }
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 7)
        .background(
            RoundedRectangle(cornerRadius: 7, style: .continuous)
                .fill(isSelected ? themeAccent.opacity(0.16) : Color.clear)
        )
        .opacity(enabled ? 1.0 : 0.48)
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("commandBar.\(idPrefix).\(command.id)")
    }

    /// "⌘1" to "⌘9" on the right of the first nine results: the key that picks that one.
    private func numberBadge(_ hint: String, row: String) -> some View {
        Text(hint)
            .font(.system(size: 11, weight: .medium, design: .rounded))
            .foregroundStyle(.secondary)
            .monospacedDigit()
            .accessibilityLabel(String(localized: "Shortcut \(hint)"))
            .accessibilityIdentifier("commandBar.numberHint.\(row)")
    }

    private func shortcutBadge(_ shortcut: String) -> some View {
        Text(shortcut)
            .font(.system(size: 11, weight: .medium, design: .rounded))
            .foregroundStyle(.secondary)
            .padding(.horizontal, 6)
            .padding(.vertical, 2)
            .background(
                RoundedRectangle(cornerRadius: 4, style: .continuous)
                    .fill(Color.primary.opacity(0.08))
            )
            .overlay(
                RoundedRectangle(cornerRadius: 4, style: .continuous)
                    .strokeBorder(Color.primary.opacity(0.10), lineWidth: 0.5)
            )
    }

    private var recentChatsList: some View {
        let rows = model.displayedRecentChats
        return ScrollViewReader { proxy in
            ScrollView {
                VStack(alignment: .leading, spacing: 2) {
                    if rows.isEmpty {
                        HStack {
                            Spacer()
                            Text("No recently viewed chats")
                                .font(.callout)
                                .foregroundStyle(.secondary)
                                .padding(.vertical, 28)
                            Spacer()
                        }
                    } else {
                        sectionHeader("Recently Viewed Chats")
                        ForEach(Array(rows.enumerated()), id: \.element.roomID) { index, row in
                            let isSelected = index == model.selectedIndex
                            HStack(spacing: 10) {
                                Image(systemName: row.isDirect ? "person.crop.circle.fill" : "person.2.circle.fill")
                                    .font(.system(size: 16))
                                    .foregroundStyle(isSelected ? themeAccent : .secondary)
                                    .frame(width: 22)

                                VStack(alignment: .leading, spacing: 1) {
                                    HStack(spacing: 6) {
                                        Text(isRedacted
                                            ? AppearancePreferences.redactedText(row.name, kind: .chatTitle) : row.name)
                                            .font(.system(size: 13, weight: isSelected ? .semibold : .medium))
                                            .lineLimit(1)
                                        Text(row.network.capitalized)
                                            .font(.system(size: 10, weight: .semibold))
                                            .foregroundStyle(.secondary)
                                            .padding(.horizontal, 5)
                                            .padding(.vertical, 1)
                                            .background(
                                                Capsule().fill(Color.primary.opacity(0.08))
                                            )
                                        if model.isSnoozed(row.roomID) {
                                            Text(String(localized: "Snoozed"))
                                                .font(.system(size: 10, weight: .semibold))
                                                .foregroundStyle(.secondary)
                                                .padding(.horizontal, 5)
                                                .padding(.vertical, 1)
                                                .background(Capsule().strokeBorder(.tertiary))
                                        }
                                    }
                                    if !row.preview.isEmpty {
                                        Text(row.preview)
                                            .font(.system(size: 11))
                                            .foregroundStyle(.secondary)
                                            .lineLimit(1)
                                    }
                                }
                                Spacer()
                                if let hint = model.numberHint(forRowAt: index) {
                                    numberBadge(hint, row: row.roomID)
                                }
                                Image(systemName: "arrow.turn.down.left")
                                    .font(.system(size: 11))
                                    .foregroundStyle(.secondary)
                            }
                            .padding(.horizontal, 10)
                            .padding(.vertical, 7)
                            .background(
                                RoundedRectangle(cornerRadius: 7, style: .continuous)
                                    .fill(isSelected ? themeAccent.opacity(0.16) : Color.clear)
                            )
                            .contentShape(Rectangle())
                            .onTapGesture {
                                model.selectedIndex = index
                                model.close()
                                model.onSelectRecentChat(row.roomID)
                            }
                            .id(row.roomID)
                            .accessibilityIdentifier("commandBar.recentChat.\(row.roomID)")
                        }
                    }
                }
                .padding(.horizontal, 8)
                .padding(.vertical, 6)
            }
            .courierScrollEdgeFade(refreshToken: rows.count)
            // ↑ and ↓ keep the highlighted chat in view, as they do in the command list.
            .onChange(of: model.selectedIndex) { _, newIndex in
                guard rows.indices.contains(newIndex) else { return }
                if CommandBarMotion.animatesSelectionScroll(reduceMotion: reduceMotionEnabled) {
                    withAnimation(.easeInOut(duration: 0.12)) {
                        proxy.scrollTo(rows[newIndex].roomID, anchor: .center)
                    }
                } else {
                    proxy.scrollTo(rows[newIndex].roomID, anchor: .center)
                }
            }
        }
    }
}

public struct CommandBarFooterView: View {
    public static let closeKeyLabel = "esc"

    public init() {}

    public var body: some View {
        HStack(spacing: 14) {
            footerHint(key: "↑↓", label: "Navigate")
            footerHint(key: "↵", label: "Run")
            footerHint(key: "⌫", label: "Back")
            footerHint(key: Self.closeKeyLabel, label: "Close")
            Spacer()
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 8)
        .background(Color.primary.opacity(0.03))
    }

    private func footerHint(key: String, label: String) -> some View {
        HStack(spacing: 4) {
            Text(key)
                .font(.system(size: 10, weight: .semibold, design: .rounded))
                .foregroundStyle(.secondary)
                .padding(.horizontal, 5)
                .padding(.vertical, 1.5)
                .background(
                    RoundedRectangle(cornerRadius: 3.5, style: .continuous)
                        .fill(Color.primary.opacity(0.08))
                )
            Text(label)
                .font(.system(size: 11))
                .foregroundStyle(.secondary)
        }
    }
}

public struct ConfettiOverlayView: View {
    public let triggerCount: Int
    @State private var isAnimating = false

    public init(triggerCount: Int) {
        self.triggerCount = triggerCount
    }

    private static let palette: [Color] = [
        .red, .orange, .yellow, .green, .mint, .cyan, .blue, .purple, .pink,
    ]

    public var body: some View {
        GeometryReader { geo in
            if isAnimating, !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
                ZStack {
                    ForEach(0..<28, id: \.self) { index in
                        let xFraction = CGFloat((index * 37) % 100) / 100.0
                        let delay = Double(index % 7) * 0.04
                        Circle()
                            .fill(Self.palette[index % Self.palette.count])
                            .frame(width: 8, height: 8)
                            .position(
                                x: geo.size.width * xFraction,
                                y: isAnimating ? geo.size.height + 20 : -20
                            )
                            .animation(.easeOut(duration: 1.1).delay(delay), value: isAnimating)
                    }
                }
            }
        }
        .allowsHitTesting(false)
        .onChange(of: triggerCount) { _, _ in
            guard !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion else { return }
            isAnimating = true
            DispatchQueue.main.asyncAfter(deadline: .now() + 1.4) {
                isAnimating = false
            }
        }
    }
}

extension EventModifiers {
    /// The modifiers of a hotkey chord, for `keyboardShortcut`.
    init(chord: KeyChord) {
        var modifiers: EventModifiers = []
        if chord.command { modifiers.insert(.command) }
        if chord.shift { modifiers.insert(.shift) }
        if chord.option { modifiers.insert(.option) }
        if chord.control { modifiers.insert(.control) }
        self = modifiers
    }
}

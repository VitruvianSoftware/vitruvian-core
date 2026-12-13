// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 VitruvianSoftware

import SwiftUI
import VitruvianAtriumCore
import VitruvianAtriumDesign
import VitruvianAtriumServices
import VitruvianToolProtocol

/// One open panel of a tool from outside, in any place: a small spinner
/// while the tool has not answered, its page once it has, and the app's one
/// sentence when it could not be shown, which says why when the tool's
/// first page was refused. The panel host says which.
package struct ToolPanelView: View {
    package let key: ToolPanelHost.Key
    package let size: BlockTreeContent.Size
    package let focus: FocusState<ExternalToolDetail.Focus?>.Binding?
    /// The items of a page to draw, by their place in it; nil for all. A
    /// search of an extension's settings sheet keeps only what it found.
    package let keeping: Set<Int>?
    /// True in an extension's settings sheet: see `BlockTreeView`.
    package let marksSections: Bool
    /// Set where the panel scrolls itself (the island, a tall window): a
    /// page's header and footer stay put and its blocks scroll between
    /// them. Nil where the place around the panel scrolls it, if anything
    /// does: the page is drawn in one column.
    package let pinned: BlockTreeView.PinnedStyle?
    @ObservedObject private var host: ToolPanelHost
    @ObservedObject private var l10n = L10n.shared

    package init(key: ToolPanelHost.Key, size: BlockTreeContent.Size,
                 focus: FocusState<ExternalToolDetail.Focus?>.Binding? = nil, keeping: Set<Int>? = nil,
                 marksSections: Bool = false, pinned: BlockTreeView.PinnedStyle? = nil,
                 host: ToolPanelHost = .shared) {
        self.key = key
        self.size = size
        self.focus = focus
        self.keeping = keeping
        self.marksSections = marksSections
        self.pinned = pinned
        self.host = host
    }

    /// `tree` as this view draws it.
    private func content(_ tree: UITree) -> BlockTreeContent {
        let content = BlockTreeContent(tree: tree, language: l10n.language.rawValue,
                                       folder: ExternalToolStore.shared.installed[key.tool]?.files, size: size)
        return keeping.map(content.keeping) ?? content
    }

    /// Why the tool's page was refused, in the app's language, naming the
    /// tool as its manifest does.
    private func why(_ problem: ToolPanelProblem) -> String {
        FeatureStrings.externalTools(l10n.language)
            .panelRefused(host.name(of: key.tool, language: l10n.language.rawValue), problem)
    }

    package var body: some View {
        if case .page(let tree)? = host.shown[key] {
            BlockTreeView(
                content: content(tree),
                size: size,
                act: { block, event, value in host.act(key, block: block, event: event, value: value) },
                follow: { host.follow(key, $0) },
                preview: { block, image, alt in host.showPreview(key, block: block, image: image, alt: alt) },
                focus: focus,
                marksSections: marksSections,
                revision: host.revisions[key] ?? 0,
                layout: pinned.map(BlockTreeView.Layout.pinned) ?? .stacked)
        } else if let pinned {
            // Not a page yet, or not one of blocks: it scrolls as a whole.
            ScrollView(showsIndicators: pinned.showsIndicators) {
                state
                    .frame(maxWidth: .infinity, alignment: .topLeading)
                    .padding(pinned.inset)
                    .padding(.bottom, pinned.bottomRoom)
            }
            .modifier(ToolScrollEdgeFade(on: pinned.fadesEdges))
        } else {
            state
        }
    }

    /// The panel while it shows no page of blocks.
    @ViewBuilder
    private var state: some View {
        switch host.shown[key] {
        case .waiting?:
            ProgressView().controlSize(.small).frame(maxWidth: .infinity, minHeight: 44)
        case .web(let page, let folder)?:
            ToolWebPanelView(key: key, page: page, folder: folder)
                .frame(minHeight: size == .island ? 160 : 240)
        case .notShown(let refused)?:
            ToolPanelNotShown(size: size, why: refused.map(why))
        case .page?, nil:
            EmptyView()
        }
    }
}

/// A `ScrollView` that scrolls to its bottom anchor (`toolPanelBottom`)
/// when it appears and whenever a new page arrives (`revision`), for a page
/// that sets `scrollToBottom: true`: a conversation opens on its latest
/// message.
package struct ToolScrollView<Content: View>: View {
    package let scrollToBottom: Bool
    package let revision: Int
    package let showsIndicators: Bool
    @ViewBuilder private let content: () -> Content

    package init(scrollToBottom: Bool, revision: Int, showsIndicators: Bool = true,
                 @ViewBuilder content: @escaping () -> Content) {
        self.scrollToBottom = scrollToBottom
        self.revision = revision
        self.showsIndicators = showsIndicators
        self.content = content
    }

    /// The anchor at the bottom of the scrolling content.
    package static var bottomAnchor: String { "toolPanelBottom" }

    package var body: some View {
        ScrollViewReader { proxy in
            ScrollView(showsIndicators: showsIndicators) {
                VStack(spacing: 0) {
                    content()
                    Color.clear.frame(height: 0).id(Self.bottomAnchor)
                }
            }
            .onAppear {
                if scrollToBottom {
                    proxy.scrollTo(Self.bottomAnchor, anchor: .bottom)
                }
            }
            .onChange(of: revision) { _, _ in
                if scrollToBottom {
                    proxy.scrollTo(Self.bottomAnchor, anchor: .bottom)
                }
            }
        }
    }
}

/// The island's fading scroll edges, where `on`; nothing elsewhere.
struct ToolScrollEdgeFade: ViewModifier {
    let on: Bool

    func body(content: Content) -> some View {
        if on {
            content.notchScrollEdgeFade()
        } else {
            content
        }
    }
}

/// Where a panel would be, when it could not be shown: why, when the app
/// knows, or else the app's one sentence that the tool's log says why.
package struct ToolPanelNotShown: View {
    package let size: BlockTreeContent.Size
    /// The sentence that says why, in the app's language; nil for the
    /// one that points to the log.
    package let why: String?
    @ObservedObject private var l10n = L10n.shared

    package init(size: BlockTreeContent.Size, why: String? = nil) {
        self.size = size
        self.why = why
    }

    package var body: some View {
        VStack(spacing: 8) {
            Image(systemName: ExternalToolManifest.defaultSymbol)
                .font(.system(size: size == .island ? 16 : 22, weight: .regular))
                .foregroundStyle(size == .island ? AnyShapeStyle(Color.white.opacity(0.42)) : AnyShapeStyle(.tertiary))
                .accessibilityHidden(true)
            Text(why ?? FeatureStrings.externalTools(l10n.language).panelNotShown)
                .font(size == .island ? .system(size: 11) : .callout)
                .foregroundStyle(size == .island ? AnyShapeStyle(Color.white.opacity(0.62)) : AnyShapeStyle(.secondary))
                .multilineTextAlignment(.center)
                .fixedSize(horizontal: false, vertical: true)
        }
        .padding(16)
        .frame(maxWidth: .infinity, minHeight: 80)
    }
}

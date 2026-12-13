// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 VitruvianSoftware

import AppKit
import SwiftUI
import VitruvianAtriumCore
import VitruvianAtriumDesign
import VitruvianAtriumServices
import VitruvianToolProtocol

/// A page a tool sent, as the app draws it: every word in the person's
/// language and cut to its line limit, every picture found, and nothing
/// the app does not know how to draw. Plain values, so the tests check
/// what a page shows without drawing it.
package struct BlockTreeContent: Equatable {
    /// The island draws smaller, in white on black; Settings and windows
    /// draw at the system's sizes.
    package enum Size: Equatable, Sendable {
        case island, standard
    }

    /// One row of a `row` block or of a `list`.
    package struct Row: Identifiable, Equatable, Sendable {
        package let id: String
        package let title: String
        package let subtitle: String?
        package let symbol: String?
        package let trailing: String?
        package let avatar: ToolPanelImage?
        package let badge: String?
        package let emphasis: Bool

        package init(id: String, title: String, subtitle: String?, symbol: String?, trailing: String?,
                     avatar: ToolPanelImage? = nil, badge: String? = nil, emphasis: Bool = false) {
            self.id = id
            self.title = title
            self.subtitle = subtitle
            self.symbol = symbol
            self.trailing = trailing
            self.avatar = avatar
            self.badge = badge
            self.emphasis = emphasis
        }
    }

    /// One action button in an `actions` bar.
    package struct Action: Identifiable, Equatable, Sendable {
        package let id: String
        package let title: String
        package let symbol: String?
        package let style: ButtonBlock.Style
        package let enabled: Bool

        package init(id: String, title: String, symbol: String? = nil, style: ButtonBlock.Style = .plain,
                     enabled: Bool = true) {
            self.id = id
            self.title = title
            self.symbol = symbol
            self.style = style
            self.enabled = enabled
        }

        /// True for an action drawn as its symbol alone: it has one, and
        /// no words. Its button holds the symbol and nothing beside it.
        package var iconOnly: Bool {
            symbol != nil && title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        }
    }

    /// One conversation bubble.
    package struct Message: Equatable, Sendable {
        package let sender: String?
        package let text: String
        package let timestamp: String?
        package let outgoing: Bool
        package let avatar: ToolPanelImage?
        package let caption: String?
        /// The text read as Markdown, when the tool asked for that
        /// (`MessageBlock.markdown`) and it has something to format; nil
        /// draws `text` exactly as written.
        package let markdown: [MessageMarkdownBlock]?
        /// The picture in the bubble (`MessageBlock.image`), found in the
        /// tool's folder or in its own bytes; nil for none, or one that
        /// cannot be drawn.
        package let image: ToolPanelImage?
        /// What the picture shows, for VoiceOver and the preview's title.
        package let imageAlt: String?

        package init(sender: String? = nil, text: String, timestamp: String? = nil, outgoing: Bool = false,
                     avatar: ToolPanelImage? = nil, caption: String? = nil, markdown: [MessageMarkdownBlock]? = nil,
                     image: ToolPanelImage? = nil, imageAlt: String? = nil) {
            self.sender = sender
            self.text = text
            self.timestamp = timestamp
            self.outgoing = outgoing
            self.avatar = avatar
            self.caption = caption
            self.markdown = markdown
            self.image = image
            self.imageAlt = imageAlt
        }
    }

    /// One option of chips: what its event carries, what it says, whether
    /// it is on, and whether it can be turned. Only a chip that cannot be
    /// turned has a reason: why not.
    package struct Chip: Identifiable, Equatable, Sendable {
        package let value: String
        package let title: String
        package let on: Bool
        package let enabled: Bool
        package let reason: String?

        package var id: String { value }

        package init(value: String, title: String, on: Bool, enabled: Bool, reason: String?) {
            self.value = value
            self.title = title
            self.on = on
            self.enabled = enabled
            self.reason = reason
        }
    }

    /// One block, ready to draw. A control's `help` is a line or two drawn
    /// under it.
    package enum Kind: Equatable, Sendable {
        case text(String, style: TextBlock.Style, lines: Int)
        /// A heading; one that starts a section is drawn a little larger,
        /// with more room above it, and is listed in `sections`.
        case heading(String, section: Bool)
        /// A row; with an id it can be tapped.
        case row(Row, tappable: Bool)
        case button(id: String, title: String, style: ButtonBlock.Style, enabled: Bool)
        case toggle(id: String, title: String, isOn: Bool, enabled: Bool, help: String?)
        case field(id: String, title: String?, value: String, placeholder: String, kind: FieldBlock.Kind, help: String?,
                   submitTitle: String?, submitSymbol: String?, clearOnSubmit: Bool)
        case list(id: String, rows: [Row])
        case progress(value: Double?, label: String?)
        /// A picture, or nil for one the app does not draw: its alt text
        /// stands in.
        case image(ToolPanelImage?, alt: String?, height: Double)
        case divider
        /// A link the app may open; with no address it is drawn as text.
        case link(title: String, url: URL?)
        case spacer(Double)
        /// A pop-up menu: its title, the selected value and its rows. A
        /// value that is no option's is an extra first row, as written.
        case choice(id: String, title: String?, selected: String, options: [ExternalToolSetting.Choice], enabled: Bool,
                    help: String?)
        /// Chips: options each on or off, any number at once, drawn as a
        /// row of small buttons that wraps.
        case chips(id: String, title: String?, options: [Chip], enabled: Bool, help: String?)
        /// Horizontal bar of compact action buttons.
        case actions(id: String, items: [Action])
        /// One conversation message bubble.
        case message(Message)
        /// A block of a kind the app does not know, drawn as its fallback.
        case fallback(String)
    }

    package struct Item: Identifiable, Equatable, Sendable {
        /// Where the block is in the page.
        package let id: Int
        package let kind: Kind
        /// The block's own `id` in the protocol (`UIBlock.id`), kept for a
        /// picture or a message, whose press it names. Apart from `id`,
        /// which numbers the page's items and is never the tool's.
        package let blockID: String?

        package init(id: Int, kind: Kind, blockID: String? = nil) {
            self.id = id
            self.kind = kind
            self.blockID = blockID
        }

        /// Whether it is a heading that starts a section.
        package var isSection: Bool {
            if case .heading(_, section: true) = kind { return true }
            return false
        }
    }

    /// The most characters of a tool's words one text draws. A page may
    /// weigh 256 KB, and no line limit makes a long text cheap to lay out.
    package static let maxCharacters = 2_000
    /// The lines each kind of text takes, at most.
    package static let textLines = 4
    package static let headingLines = 2
    package static let toggleLines = 2
    package static let fallbackLines = 2
    package static let helpLines = 2
    /// The narrowest a menu is drawn when its row is short of room, in
    /// points: its arrows and a word or two of its option.
    package static let menuLeastWidth: CGFloat = 64
    /// The least room between a choice's title and its menu, as between a
    /// switch's title and its switch.
    package static let choiceGap: CGFloat = 28
    /// The most of a choice's row its title takes when the title and the
    /// menu do not both fit; it wraps onto two lines in it.
    package static let choiceTitleShare: CGFloat = 0.6
    /// The height of a picture that does not say, in points.
    package static func imageHeight(_ size: Size) -> Double { size == .island ? 40 : 64 }
    /// The height of a spacer that does not say, in points.
    package static let spacerSize = 8.0

    /// The blocks pinned above the page's scrolling middle
    /// (`UITree.header`); empty for a page with none.
    package let header: [Item]
    /// The page's blocks, the part that scrolls when the page is taller
    /// than its place.
    package let items: [Item]
    /// The blocks pinned below the scrolling middle (`UITree.footer`).
    package let footer: [Item]
    package let scrollToBottom: Bool

    /// Every item, as one column reads them: the header's, the blocks',
    /// then the footer's. Each item's `id` is its place in this order, so
    /// no two of a page share one.
    package var allItems: [Item] { header + items + footer }

    /// Whether the page pins anything above or below its blocks.
    package var hasBars: Bool { !header.isEmpty || !footer.isEmpty }

    /// The page with only the items of `ids`, in order: what a search of
    /// an extension's settings sheet keeps of it.
    package func keeping(_ ids: Set<Int>) -> BlockTreeContent {
        BlockTreeContent(header: header.filter { ids.contains($0.id) }, items: items.filter { ids.contains($0.id) },
                         footer: footer.filter { ids.contains($0.id) }, scrollToBottom: scrollToBottom)
    }

    private init(header: [Item], items: [Item], footer: [Item], scrollToBottom: Bool = false) {
        self.header = header
        self.items = items
        self.footer = footer
        self.scrollToBottom = scrollToBottom
    }

    /// The page's sections, in order: each section heading's words and the
    /// `id` of its item, its place in the page.
    package var sections: [(title: String, index: Int)] {
        allItems.compactMap { item in
            guard case .heading(let title, section: true) = item.kind else { return nil }
            return (title, item.id)
        }
    }

    /// Turns the chip of `value`, of the chips `id`: `act` is told `change`
    /// with the values of every chip then on, in the options' order. Chips
    /// that are not enabled, a chip that is not, or a value that is no
    /// chip's tell it nothing.
    package static func turnChip(_ value: String, of id: String, options: [Chip], enabled: Bool,
                                 act: (String, UIEventKind, JSONValue?) -> Void) {
        guard enabled, let turned = options.first(where: { $0.value == value }), turned.enabled else { return }
        let on = options.filter { $0.value == value ? !$0.on : $0.on }.map { JSONValue.string($0.value) }
        act(id, .change, .array(on))
    }

    /// The chips the person last picked in each chips block, until the
    /// tool sends a page again. A tap works out the set from the page as
    /// last drawn, so a second tap before the tool's next page would start
    /// from the set before the first and undo it. Until the next page (the
    /// page's `revision` changes), a tap starts from the last pick, and the
    /// chips are drawn as picked; whatever the next page says, matching the
    /// pick or not, is followed from then on, so a pick the tool refused
    /// is never sent again.
    package struct ChipPicks: Equatable, Sendable {
        private struct Pick: Equatable, Sendable {
            /// The page's revision when it was picked.
            let revision: Int
            /// The set sent.
            let on: [String]
        }

        private var picks: [String: Pick] = [:]

        package init() {}

        /// The values on in the chips `id`: the last pick while the page is
        /// still `revision`, else the page's.
        private func on(_ id: String, options: [Chip], revision: Int) -> Set<String> {
            Set(picks[id].flatMap { $0.revision == revision ? $0.on : nil } ?? options.filter(\.on).map(\.value))
        }

        /// The chips `id` as drawn: as last picked while the page is still
        /// `revision`.
        package func drawn(_ options: [Chip], of id: String, revision: Int) -> [Chip] {
            let on = on(id, options: options, revision: revision)
            return options.map {
                Chip(value: $0.value, title: $0.title, on: on.contains($0.value), enabled: $0.enabled, reason: $0.reason)
            }
        }

        /// Turns the chip of `value`, of the chips `id`, as `turnChip`
        /// does, from the set last picked while the page is still
        /// `revision`. Returns the value of the `change` to send, nil when
        /// there is none to send.
        package mutating func turn(_ value: String, of id: String, options: [Chip], enabled: Bool,
                                   revision: Int) -> JSONValue? {
            var sent: JSONValue?
            BlockTreeContent.turnChip(value, of: id, options: drawn(options, of: id, revision: revision),
                                      enabled: enabled) { _, _, set in sent = set }
            if let sent {
                picks[id] = Pick(revision: revision, on: sent.arrayValue?.compactMap(\.stringValue) ?? [])
            }
            return sent
        }
    }

    /// Where chips of `sizes` go in `width`: in rows, each chip after the
    /// last with `spacing` between, a chip that does not fit starting the
    /// next row, and a chip wider than `width` cut to it.
    package static func chipFrames(_ sizes: [CGSize], width: CGFloat, spacing: CGFloat) -> [CGRect] {
        var frames: [CGRect] = []
        var x: CGFloat = 0
        var y: CGFloat = 0
        var rowHeight: CGFloat = 0
        for size in sizes {
            let chipWidth = min(size.width, max(width, 0))
            if x > 0, x + chipWidth > width {
                x = 0
                y += rowHeight + spacing
                rowHeight = 0
            }
            frames.append(CGRect(x: x, y: y, width: chipWidth, height: size.height))
            x += chipWidth + spacing
            rowHeight = max(rowHeight, size.height)
        }
        return frames
    }

    /// `tree` as the app draws it in `language`. A picture is looked for in
    /// `folder`, the app's copy of the tool's folder.
    package init(tree: UITree, language: String, folder: URL?, size: Size) {
        func words(_ text: UIText?) -> String? {
            guard let text else { return nil }
            let shown = text.text(for: language)
            return shown.count > Self.maxCharacters ? String(shown.prefix(Self.maxCharacters - 1)) + "…" : shown
        }
        func row(_ id: String, _ title: UIText, _ subtitle: UIText?, _ icon: String?, _ trailing: UIText?,
                 _ avatar: String? = nil, _ badge: UIText? = nil, _ emphasis: Bool? = nil) -> Row {
            let avatarImg = avatar.flatMap { source in folder.flatMap { ToolPanelImage.resolve(source, in: $0) } }
            return Row(id: id, title: words(title) ?? "", subtitle: words(subtitle), symbol: icon,
                       trailing: words(trailing), avatar: avatarImg, badge: words(badge), emphasis: emphasis ?? false)
        }
        func read(_ blocks: [UIBlock], from first: Int) -> [Item] {
            var items: [Item] = []
            for (offset, block) in blocks.enumerated() {
                if let kind = kind(of: block) {
                    items.append(Item(id: first + offset, kind: kind, blockID: pressable(block)))
                }
            }
            return items
        }
        // A picture's or a message's id: what its press is sent as.
        func pressable(_ block: UIBlock) -> String? {
            switch block.content {
            case .image, .message: return block.id.flatMap { $0.isEmpty ? nil : $0 }
            default: return nil
            }
        }
        func kind(of block: UIBlock) -> Kind? {
            let kind: Kind?
            switch block.content {
            case .text(let text):
                kind = .text(words(text.text) ?? "", style: text.style ?? .body, lines: text.lines ?? Self.textLines)
            case .heading(let heading):
                kind = .heading(words(heading.text) ?? "", section: heading.section ?? false)
            case .row(let shown):
                kind = .row(row(block.id ?? "", shown.title, shown.subtitle, shown.icon, shown.trailing,
                                shown.avatar, shown.badge, shown.emphasis),
                            tappable: block.id != nil)
            case .button(let button):
                kind = .button(id: block.id ?? "", title: words(button.title) ?? "", style: button.style ?? .plain,
                               enabled: button.enabled ?? true)
            case .toggle(let toggle):
                kind = .toggle(id: block.id ?? "", title: words(toggle.title) ?? "", isOn: toggle.value,
                               enabled: toggle.enabled ?? true, help: words(toggle.help))
            case .field(let field):
                kind = .field(id: block.id ?? "", title: words(field.title), value: field.value ?? "",
                              placeholder: words(field.placeholder) ?? "", kind: field.kind ?? .text,
                              help: words(field.help), submitTitle: words(field.submitTitle),
                              submitSymbol: field.submitIcon, clearOnSubmit: field.clearOnSubmit ?? false)
            case .list(let list):
                kind = .list(id: block.id ?? "", rows: list.rows.map {
                    row($0.id, $0.title, $0.subtitle, $0.icon, $0.trailing, $0.avatar, $0.badge, $0.emphasis)
                })
            case .progress(let progress):
                kind = .progress(value: progress.value, label: words(progress.label))
            case .image(let image):
                kind = .image(folder.flatMap { ToolPanelImage.resolve(image.source, in: $0) }, alt: words(image.alt),
                              height: image.height ?? Self.imageHeight(size))
            case .divider:
                kind = .divider
            case .link(let link):
                let url = URL(string: link.url).flatMap { url in
                    url.scheme.map { ToolPanelHost.linkSchemes.contains($0.lowercased()) } == true ? url : nil
                }
                kind = .link(title: words(link.title) ?? "", url: url)
            case .spacer(let spacer):
                kind = .spacer(spacer.size ?? Self.spacerSize)
            case .unknown:
                kind = words(block.fallback).map(Kind.fallback)
            case .choice(let choice):
                let options = choice.options.map { (value: $0.value, title: $0.title.text(for: language)) }
                kind = .choice(id: block.id ?? "", title: words(choice.title), selected: choice.value,
                               options: ExternalToolSetting.Choice.menu(selected: choice.value, options: options,
                                                                        limit: ToolOwnWords.limit),
                               enabled: choice.enabled ?? true, help: words(choice.help))
            case .chips(let chips):
                kind = .chips(id: block.id ?? "", title: words(chips.title),
                              options: chips.options.map { option in
                                  let enabled = option.enabled ?? true
                                  return Chip(value: option.value,
                                              title: ToolOwnWords.oneLine(option.title.text(for: language)),
                                              on: option.on, enabled: enabled,
                                              reason: enabled ? nil : words(option.reason))
                              },
                              enabled: chips.enabled ?? true, help: words(chips.help))
            case .actions(let actions):
                kind = .actions(id: block.id ?? "", items: actions.items.map { item in
                    // An empty symbol is none: the button is not drawn
                    // with a blank image.
                    Action(id: item.id, title: ToolOwnWords.oneLine(item.title.text(for: language)),
                           symbol: item.icon.flatMap { $0.isEmpty ? nil : $0 }, style: item.style ?? .plain,
                           enabled: item.enabled ?? true)
                })
            case .message(let msg):
                let avatarImg = msg.avatar.flatMap { src in folder.flatMap { ToolPanelImage.resolve(src, in: $0) } }
                let text = words(msg.text) ?? ""
                kind = .message(Message(sender: words(msg.sender), text: text,
                                        timestamp: words(msg.timestamp), outgoing: msg.outgoing ?? false,
                                        avatar: avatarImg, caption: words(msg.caption),
                                        markdown: msg.markdown == true
                                            ? MessageMarkdown.blocks(text, linkSchemes: ToolPanelHost.linkSchemes)
                                            : nil,
                                        image: msg.image.flatMap { src in
                                            folder.flatMap { ToolPanelImage.resolve(src, in: $0) }
                                        },
                                        imageAlt: words(msg.imageAlt)))
            }
            return kind
        }
        let header = tree.header ?? []
        let footer = tree.footer ?? []
        self.header = read(header, from: 0)
        self.items = read(tree.blocks, from: header.count)
        self.footer = read(footer, from: header.count + tree.blocks.count)
        self.scrollToBottom = tree.scrollToBottom ?? false
    }
}

/// The look of a page in each place: the island's own small white type, or
/// the system's.
private struct BlockMetrics {
    let size: BlockTreeContent.Size

    var spacing: CGFloat { size == .island ? 8 : 10 }
    var body: Font { size == .island ? .system(size: 12) : .callout }
    var caption: Font { size == .island ? .system(size: 10.5) : .caption }
    var heading: Font { size == .island ? .system(size: 13, weight: .semibold) : .headline }
    /// A heading that starts a section: a step larger than a heading.
    var section: Font { size == .island ? .system(size: 14, weight: .bold) : .title3.weight(.semibold) }
    /// The room above a section heading, beyond the page's spacing.
    var sectionRoom: CGFloat { size == .island ? 4 : 8 }
    var chip: Font { size == .island ? .system(size: 11, weight: .medium) : .callout }
    var chipPadding: EdgeInsets {
        size == .island ? EdgeInsets(top: 3, leading: 9, bottom: 3, trailing: 9)
            : EdgeInsets(top: 4, leading: 11, bottom: 4, trailing: 11)
    }
    var chipSpacing: CGFloat { size == .island ? 5 : 6 }
    /// An off chip's outline.
    var chipOutline: Color { size == .island ? Color.white.opacity(0.3) : Color.primary.opacity(0.22) }
    var rowTitle: Font { size == .island ? .system(size: 12, weight: .semibold) : .body }
    var fill: Color { size == .island ? Color.white.opacity(0.08) : Color.primary.opacity(0.045) }
    var secondary: Color { size == .island ? Color.white.opacity(0.62) : Color.secondary }
    var tertiary: Color { size == .island ? Color.white.opacity(0.42) : Color(nsColor: .tertiaryLabelColor) }
    var monospaced: Font { size == .island ? .system(size: 10.5, design: .monospaced) : .caption.monospaced() }
    /// The line between a page's pinned bars and its scrolling middle.
    var hairline: Color { size == .island ? Color.white.opacity(0.14) : Color.primary.opacity(0.12) }
    /// A link's colour in a message: the accent, lighter on the island's black.
    var link: Color { size == .island ? Color(red: 0.55, green: 0.75, blue: 1) : Color.accentColor }
}

/// A thin line across a page, between its pinned bars and its middle.
private struct Hairline: View {
    let color: Color
    @Environment(\.displayScale) private var scale

    var body: some View {
        Rectangle().fill(color).frame(height: 1 / max(scale, 1)).accessibilityHidden(true)
    }
}

/// A page a tool sent, drawn with the app's own controls. A tool's words
/// are drawn as plain text with a line limit, never as a link of their
/// own; only a message the tool marks as Markdown is read as Markdown
/// (`MessageMarkdown`), and its links open only web and mail addresses.
package struct BlockTreeView: View {
    /// How a page is laid out in its place.
    package enum Layout: Equatable, Sendable {
        /// One column: the header, the blocks, then the footer, with a
        /// hairline between each part. The place the page is drawn in
        /// scrolls it, if anything does.
        case stacked
        /// The header stays at the top and the footer at the bottom; only
        /// the blocks between them scroll.
        case pinned(PinnedStyle)
    }

    /// How a pinned page sits in its place.
    package struct PinnedStyle: Equatable, Sendable {
        /// The room around the page's parts, inside the scrolling middle.
        package let inset: CGFloat
        /// More room under the last part, so its last row clears the
        /// place's edge.
        package let bottomRoom: CGFloat
        package let showsIndicators: Bool
        /// The middle fades where more of it lies beyond an edge, as the
        /// island's pages do.
        package let fadesEdges: Bool

        package init(inset: CGFloat, bottomRoom: CGFloat, showsIndicators: Bool, fadesEdges: Bool) {
            self.inset = inset
            self.bottomRoom = bottomRoom
            self.showsIndicators = showsIndicators
            self.fadesEdges = fadesEdges
        }

        /// The island's page: edge to edge, no scroll bar, faded edges.
        package static let island = PinnedStyle(inset: 0, bottomRoom: NotchLayout.scrollBottomPadding,
                                                showsIndicators: false, fadesEdges: true)
        /// A tool's window: 16 points of room, the system's scroll bar.
        package static let window = PinnedStyle(inset: 16, bottomRoom: 0, showsIndicators: true, fadesEdges: false)
    }
    package let content: BlockTreeContent
    package let size: BlockTreeContent.Size
    /// What the person did: the block's id, the event, and its value.
    package let act: (String, UIEventKind, JSONValue?) -> Void
    /// The person clicked a link block.
    package let follow: (URL) -> Void
    /// The person pressed a picture, of an `image` block or in a message:
    /// the block's protocol id when it has one, the picture, and what it
    /// shows. Nil where pictures open nothing.
    package let preview: ((String?, ToolPanelImage, String?) -> Void)?
    /// The focus of the view the page is drawn in, when that view keeps one
    /// for every control: a tool's detail in Settings.
    package let focus: FocusState<ExternalToolDetail.Focus?>.Binding?
    /// What is typed in the page's fields and not yet sent. Clicking a
    /// button on macOS leaves the field focused, so it is sent here, before
    /// the click, or the tool acts on what it had before.
    @State private var pending: PendingFields
    /// The chips last picked, until the page shows them.
    @State private var picks = BlockTreeContent.ChipPicks()
    /// True in an extension's settings sheet: each section heading is a
    /// place its row of links scrolls to and lights up for.
    private let marksSections: Bool
    /// Which page of its panel this is: the host counts every page a tool
    /// sends, the same as the last or not. A new one ends the chips' picks,
    /// and scrolls a page that asks to its bottom.
    private let revision: Int
    private let layout: Layout

    package init(content: BlockTreeContent, size: BlockTreeContent.Size,
                 act: @escaping (String, UIEventKind, JSONValue?) -> Void, follow: @escaping (URL) -> Void,
                 preview: ((String?, ToolPanelImage, String?) -> Void)? = nil,
                 focus: FocusState<ExternalToolDetail.Focus?>.Binding? = nil, marksSections: Bool = false,
                 revision: Int = 0, layout: Layout = .stacked) {
        self.content = content
        self.size = size
        self.act = act
        self.follow = follow
        self.preview = preview
        self.focus = focus
        self.marksSections = marksSections
        self.revision = revision
        self.layout = layout
        _pending = State(initialValue: PendingFields())
    }

    /// `act` for every control but a field: the fields' unsent text first.
    private var send: (String, UIEventKind, JSONValue?) -> Void { pending.flushing(into: act) }

    private var metrics: BlockMetrics { BlockMetrics(size: size) }

    package var body: some View {
        Group {
            switch layout {
            case .stacked: stacked
            case .pinned(let style): pinned(style)
            }
        }
        .foregroundStyle(size == .island ? Color.white : Color.primary)
    }

    /// The page in one column; a page with no bars is its blocks alone.
    private var stacked: some View {
        VStack(alignment: .leading, spacing: metrics.spacing) {
            if !content.header.isEmpty {
                column(content.header)
                Hairline(color: metrics.hairline)
            }
            if !content.items.isEmpty || !content.hasBars {
                column(content.items)
            }
            if !content.footer.isEmpty {
                Hairline(color: metrics.hairline)
                column(content.footer)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    /// The header pinned above, the footer pinned below, and the blocks
    /// scrolling between them, to their bottom when the page asks.
    private func pinned(_ style: PinnedStyle) -> some View {
        VStack(spacing: 0) {
            if !content.header.isEmpty {
                column(content.header)
                    .padding(.horizontal, style.inset)
                    .padding(.top, style.inset)
                    .padding(.bottom, metrics.spacing)
                Hairline(color: metrics.hairline)
            }
            ToolScrollView(scrollToBottom: content.scrollToBottom, revision: revision,
                           showsIndicators: style.showsIndicators) {
                column(content.items)
                    .padding(.horizontal, style.inset)
                    .padding(.top, content.header.isEmpty ? style.inset : metrics.spacing)
                    .padding(.bottom, content.footer.isEmpty ? style.inset + style.bottomRoom : metrics.spacing)
            }
            .modifier(ToolScrollEdgeFade(on: style.fadesEdges))
            if !content.footer.isEmpty {
                Hairline(color: metrics.hairline)
                column(content.footer)
                    .padding(.horizontal, style.inset)
                    .padding(.top, metrics.spacing)
                    .padding(.bottom, style.inset + style.bottomRoom)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
    }

    /// One part of the page, its items one under the other.
    private func column(_ items: [BlockTreeContent.Item]) -> some View {
        VStack(alignment: .leading, spacing: metrics.spacing) {
            ForEach(items) { item in
                block(item.kind, blockID: item.blockID)
                    .padding(.top, item.isSection && item.id != items.first?.id ? metrics.sectionRoom : 0)
                    .modifier(SettingsSheetMark(anchor: marksSections && item.isSection ? .panelItem(item.id) : nil))
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    @ViewBuilder
    private func block(_ kind: BlockTreeContent.Kind, blockID: String?) -> some View {
        switch kind {
        case .text(let text, let style, let lines):
            Text(verbatim: text)
                .font(style == .monospaced ? metrics.monospaced : style == .caption ? metrics.caption : metrics.body)
                .foregroundStyle(style == .body || style == .monospaced ? AnyShapeStyle(.primary) : AnyShapeStyle(metrics.secondary))
                .lineLimit(lines)
                .fixedSize(horizontal: false, vertical: true)
                .textSelection(.enabled)
        case .heading(let text, let section):
            Text(verbatim: text).font(section ? metrics.section : metrics.heading)
                .lineLimit(BlockTreeContent.headingLines)
                .fixedSize(horizontal: false, vertical: true)
                .accessibilityAddTraits(.isHeader)
        case .row(let row, let tappable):
            if tappable {
                Button { send(row.id, .tap, nil) } label: { rowLabel(row, chevron: true) }
                    .buttonStyle(.plain)
                    .modifier(Focused(focus: focus, id: row.id))
            } else {
                rowLabel(row, chevron: false)
            }
        case .button(let id, let title, let style, let enabled):
            button(id: id, title: title, style: style)
                .disabled(!enabled)
                .modifier(Focused(focus: focus, id: id))
        case .toggle(let id, let title, let isOn, let enabled, let help):
            // Laid out as a choice is: the title leading, the switch at the
            // trailing edge, so a page's switches and menus line up. A long
            // title wraps before it reaches the switch. The switch carries
            // the title as its name; the drawn title is not read twice.
            helped(help) {
                HStack(spacing: 10) {
                    Text(verbatim: title).font(metrics.body).lineLimit(BlockTreeContent.toggleLines)
                        .fixedSize(horizontal: false, vertical: true)
                        .accessibilityHidden(true)
                    Spacer(minLength: 8)
                    Toggle(title, isOn: Binding(get: { isOn }, set: { send(id, .toggle, .bool($0)) }))
                        .labelsHidden()
                        .controlNamed(title)
                        .toggleStyle(.switch)
                        .controlSize(.small)
                        .fixedSize()
                        .disabled(!enabled)
                        .modifier(Focused(focus: focus, id: id))
                }
            }
        case .field(let id, let title, let value, let placeholder, let kind, let help,
                    let submitTitle, let submitSymbol, let clearOnSubmit):
            helped(help) {
                BlockField(id: id, title: title, value: value, placeholder: placeholder, kind: kind,
                           submitTitle: submitTitle, submitSymbol: submitSymbol, clearOnSubmit: clearOnSubmit,
                           metrics: metrics, focus: focus, pending: pending, act: act)
            }
        case .list(let id, let rows):
            VStack(spacing: 0) {
                ForEach(Array(rows.enumerated()), id: \.offset) { index, row in
                    Button { send(id, .tap, .string(row.id)) } label: { rowLabel(row, chevron: false) }
                        .buttonStyle(.plain)
                        .modifier(Focused(focus: focus, id: id + "/" + row.id))
                    if index < rows.count - 1 { Divider().padding(.leading, 8) }
                }
            }
            .background(metrics.fill, in: RoundedRectangle(cornerRadius: 10, style: .continuous))
        case .progress(let value, let label):
            VStack(alignment: .leading, spacing: 4) {
                if let label {
                    Text(verbatim: label).font(metrics.caption).foregroundStyle(metrics.secondary).lineLimit(1)
                }
                if let value {
                    ProgressView(value: value).progressViewStyle(.linear)
                } else {
                    ProgressView().progressViewStyle(.linear)
                }
            }
            .controlSize(.small)
        case .image(let image, let alt, let height):
            BlockImage(image: image, alt: alt, height: height, metrics: metrics)
                .modifier(PressablePicture(image: image, alt: alt, blockID: blockID, open: openPreview))
        case .divider:
            Divider()
        case .link(let title, let url):
            if let url {
                Button { follow(url) } label: { Text(verbatim: title).lineLimit(1) }
                    .buttonStyle(.link)
                    .font(metrics.body)
                    .modifier(Focused(focus: focus, id: url.absoluteString))
            } else {
                Text(verbatim: title).font(metrics.body).lineLimit(1)
            }
        case .spacer(let height):
            Color.clear.frame(height: height)
        case .choice(let id, let title, let selected, let options, let enabled, let help):
            // The title leading and the menu trailing, as a switch's row is.
            // When both do not fit, the title takes at most
            // `choiceTitleShare` of the row and wraps onto two lines, and
            // the menu has the rest and cuts its own words: on the island a
            // long option once left the title as "…", and a long title the
            // menu as "Ev…".
            helped(help) {
                ChoiceRow(gap: BlockTreeContent.choiceGap, titleShare: BlockTreeContent.choiceTitleShare,
                          menuLeast: BlockTreeContent.menuLeastWidth) {
                    if let title {
                        Text(verbatim: title).font(metrics.body).lineLimit(BlockTreeContent.toggleLines)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    // A pick is the event a field's change is, with the
                    // option's value. The page is the tool's to send again.
                    Picker(title ?? "",
                           selection: Binding(get: { selected }, set: { send(id, .change, .string($0)) })) {
                        // The tool's own words: plain text, one line each.
                        ForEach(options) { Text(verbatim: $0.title).tag($0.value) }
                    }
                    .pickerStyle(.menu)
                    .labelsHidden()
                    .controlSize(.small)
                    .disabled(!enabled)
                    .modifier(Focused(focus: focus, id: id))
                }
            }
        case .chips(let id, let title, let options, let enabled, let help):
            helped(help) {
                VStack(alignment: .leading, spacing: 6) {
                    if let title {
                        Text(verbatim: title).font(metrics.body).lineLimit(BlockTreeContent.toggleLines)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    // Drawn as last picked until the tool's next page.
                    ChipFlow(spacing: metrics.chipSpacing) {
                        ForEach(picks.drawn(options, of: id, revision: revision)) { chip in
                            self.chip(chip, of: id, options: options, enabled: enabled)
                        }
                    }
                }
            }
        case .actions(let id, let items):
            ChipFlow(spacing: 6) {
                ForEach(items) { item in
                    actionButton(blockID: id, item: item)
                }
            }
        case .message(let msg):
            messageBubble(msg, blockID: blockID)
        case .fallback(let text):
            Text(verbatim: text).font(metrics.caption).italic().foregroundStyle(metrics.secondary)
                .lineLimit(BlockTreeContent.fallbackLines)
        }
    }

    /// A control with its help, if it has any: a caption line or two
    /// directly under it.
    @ViewBuilder
    private func helped(_ help: String?, @ViewBuilder _ control: () -> some View) -> some View {
        if let help {
            VStack(alignment: .leading, spacing: 3) {
                control()
                Text(verbatim: help).font(metrics.caption).foregroundStyle(metrics.secondary)
                    .lineLimit(BlockTreeContent.helpLines)
                    .fixedSize(horizontal: false, vertical: true)
            }
        } else {
            control()
        }
    }

    /// One chip: a small capsule that is filled while it is on and outlined
    /// while it is off. To VoiceOver it is a switch named by its title. One
    /// that cannot be turned is dimmed, says why when pointed at and to
    /// VoiceOver, and does nothing when tapped.
    private func chip(_ chip: BlockTreeContent.Chip, of id: String, options: [BlockTreeContent.Chip],
                      enabled: Bool) -> some View {
        let turns = enabled && chip.enabled
        return Toggle(isOn: Binding(get: { chip.on }, set: { _ in
            if let set = picks.turn(chip.value, of: id, options: options, enabled: enabled, revision: revision) {
                send(id, .change, set)
            }
        })) {
            Text(verbatim: chip.title).lineLimit(1).truncationMode(.tail)
        }
        .toggleStyle(ChipStyle(metrics: metrics, turns: turns))
        .controlNamed(chip.title)
        .disabled(!turns)
        .modifier(Why(reason: chip.reason))
        .modifier(Focused(focus: focus, id: id + "/" + chip.value))
    }

    private func rowLabel(_ row: BlockTreeContent.Row, chevron: Bool) -> some View {
        HStack(spacing: 10) {
            if let avatar = row.avatar, let picture = BlockImage.load(avatar) {
                Image(nsImage: picture)
                    .resizable()
                    .scaledToFill()
                    .frame(width: size == .island ? 20 : 26, height: size == .island ? 20 : 26)
                    .clipShape(Circle())
                    .accessibilityHidden(true)
            } else if let symbol = row.symbol {
                Image(systemName: symbol)
                    .font(.system(size: size == .island ? 11 : 13, weight: .medium))
                    .foregroundStyle(size == .island ? metrics.secondary : Color.accentColor)
                    .frame(width: size == .island ? 16 : 20)
                    .accessibilityHidden(true)
            }
            if row.emphasis {
                Circle()
                    .fill(Color.accentColor)
                    .frame(width: 6, height: 6)
                    .accessibilityHidden(true)
            }
            VStack(alignment: .leading, spacing: 1) {
                Text(verbatim: row.title)
                    .font(row.emphasis ? metrics.rowTitle.weight(.bold) : metrics.rowTitle)
                    .lineLimit(1)
                if let subtitle = row.subtitle {
                    Text(verbatim: subtitle).font(metrics.caption).foregroundStyle(metrics.secondary).lineLimit(1)
                }
            }
            Spacer(minLength: 8)
            if let badge = row.badge, !badge.isEmpty {
                Text(verbatim: badge)
                    .font(.system(size: 10, weight: .semibold))
                    .foregroundStyle(.white)
                    .padding(.horizontal, 6)
                    .padding(.vertical, 2)
                    .background(Color.accentColor, in: Capsule(style: .continuous))
                    .monospacedDigit()
            }
            if let trailing = row.trailing {
                Text(verbatim: trailing).font(metrics.caption).foregroundStyle(metrics.tertiary).lineLimit(1)
                    .monospacedDigit()
            }
            if chevron {
                Image(systemName: "chevron.forward")
                    .font(.system(size: 9, weight: .semibold))
                    .foregroundStyle(metrics.tertiary)
                    .accessibilityHidden(true)
            }
        }
        .padding(.vertical, size == .island ? 6 : 7)
        .padding(.horizontal, 8)
        .contentShape(Rectangle())
    }

    @ViewBuilder
    private func actionButton(blockID: String, item: BlockTreeContent.Action) -> some View {
        // An action with a symbol and no words is its symbol alone, with no
        // empty text beside it; VoiceOver reads the symbol's own name.
        let label = HStack(spacing: 4) {
            if let symbol = item.symbol {
                Image(systemName: symbol).font(.system(size: 10.5, weight: .semibold))
            }
            if !item.iconOnly {
                Text(verbatim: item.title).lineLimit(1)
            }
        }
        .padding(.horizontal, item.iconOnly ? 1 : 0)
        let press = { send(blockID, .tap, .string(item.id)) }
        Group {
            switch item.style {
            case .plain:
                Button(action: press) { label }.controlSize(.small)
            case .prominent:
                Button(action: press) { label }.buttonStyle(.borderedProminent).controlSize(.small)
            case .destructive:
                Button(role: .destructive, action: press) { label }.controlSize(.small)
            }
        }
        .disabled(!item.enabled)
        .modifier(Focused(focus: focus, id: blockID + "/" + item.id))
    }

    /// Opens a pressed picture large, the page's fields sent first as for
    /// any other press. Nil where pictures open nothing.
    private var openPreview: ((String?, ToolPanelImage, String?) -> Void)? {
        guard let preview else { return nil }
        let pending = pending
        return { block, image, alt in
            pending.flush()
            preview(block, image, alt)
        }
    }

    private func messageBubble(_ msg: BlockTreeContent.Message, blockID: String?) -> some View {
        let bubbleFill: Color = msg.outgoing
            ? Color.accentColor.opacity(size == .island ? 0.36 : 0.16)
            : metrics.fill
        return HStack(alignment: .bottom, spacing: 6) {
            if msg.outgoing { Spacer(minLength: 24) }
            if !msg.outgoing, let avatar = msg.avatar, let picture = BlockImage.load(avatar) {
                Image(nsImage: picture)
                    .resizable()
                    .scaledToFill()
                    .frame(width: 20, height: 20)
                    .clipShape(Circle())
                    .accessibilityHidden(true)
            }
            VStack(alignment: msg.outgoing ? .trailing : .leading, spacing: 2) {
                if !msg.outgoing, let sender = msg.sender, !sender.isEmpty {
                    Text(verbatim: sender)
                        .font(metrics.caption.weight(.semibold))
                        .foregroundStyle(metrics.secondary)
                        .lineLimit(1)
                }
                VStack(alignment: .leading, spacing: 3) {
                    if let image = msg.image {
                        MessagePicture(image: image, alt: msg.imageAlt, size: size)
                            .modifier(PressablePicture(image: image, alt: msg.imageAlt, blockID: blockID,
                                                       open: openPreview))
                    }
                    if let blocks = msg.markdown {
                        MessageMarkdownText(blocks: blocks, metrics: metrics, follow: follow)
                    } else if msg.image == nil || !msg.text.isEmpty {
                        Text(verbatim: msg.text)
                            .font(metrics.body)
                            .foregroundStyle(size == .island ? Color.white : Color.primary)
                            .fixedSize(horizontal: false, vertical: true)
                            .textSelection(.enabled)
                    }
                    if let timestamp = msg.timestamp, !timestamp.isEmpty {
                        Text(verbatim: timestamp)
                            .font(.system(size: 9.5))
                            .foregroundStyle(metrics.tertiary)
                            .frame(maxWidth: .infinity, alignment: .trailing)
                    }
                }
                .padding(.horizontal, 9)
                .padding(.vertical, 6)
                .background(bubbleFill, in: RoundedRectangle(cornerRadius: 11, style: .continuous))
                if let caption = msg.caption, !caption.isEmpty {
                    Text(verbatim: caption)
                        .font(.system(size: 10))
                        .foregroundStyle(metrics.tertiary)
                        .lineLimit(1)
                }
            }
            if !msg.outgoing { Spacer(minLength: 24) }
        }
    }

    @ViewBuilder
    private func button(id: String, title: String, style: ButtonBlock.Style) -> some View {
        let label = Text(verbatim: title).lineLimit(1)
        switch style {
        case .plain:
            Button { send(id, .tap, nil) } label: { label }.controlSize(.small)
        case .prominent:
            Button { send(id, .tap, nil) } label: { label }.buttonStyle(.borderedProminent).controlSize(.small)
        case .destructive:
            Button(role: .destructive) { send(id, .tap, nil) } label: { label }.controlSize(.small)
        }
    }
}

/// A chip's look: a capsule of the accent colour while it is on, an
/// outline while it is off, and dimmed when it cannot be turned.
private struct ChipStyle: ToggleStyle {
    let metrics: BlockMetrics
    let turns: Bool

    func makeBody(configuration: Configuration) -> some View {
        Button { configuration.isOn.toggle() } label: {
            configuration.label
                .font(metrics.chip)
                .foregroundStyle(configuration.isOn || metrics.size == .island ? Color.white : Color.primary)
                .padding(metrics.chipPadding)
                .background {
                    if configuration.isOn {
                        Capsule(style: .continuous).fill(Color.accentColor)
                    } else {
                        Capsule(style: .continuous).strokeBorder(metrics.chipOutline, lineWidth: 1)
                    }
                }
                .contentShape(Capsule(style: .continuous))
        }
        .buttonStyle(.plain)
        .opacity(turns ? 1 : 0.4)
        // Read as a switch, on or off, as the app's other on-off buttons are.
        .accessibilityAddTraits(.isToggle)
        .accessibilityAddTraits(configuration.isOn ? .isSelected : [])
        .accessibilityValue(configuration.isOn ? "1" : "0")
    }
}

/// A message's Markdown, block by block: paragraphs and headings, list
/// items with their markers, quotes behind a bar, code in a box. Its words
/// carry their bold, italic, strikethrough, code and links; a link opens
/// through the page's `follow`, and only when it is a web or mail address.
private struct MessageMarkdownText: View {
    let blocks: [MessageMarkdownBlock]
    let metrics: BlockMetrics
    let follow: (URL) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            ForEach(Array(blocks.enumerated()), id: \.offset) { _, block in
                quoted(block.quoteDepth) { line(block) }
            }
        }
        .tint(metrics.link)
        .environment(\.openURL, OpenURLAction { url in
            if MessageMarkdown.allows(url, linkSchemes: ToolPanelHost.linkSchemes) { follow(url) }
            return .handled
        })
    }

    @ViewBuilder
    private func line(_ block: MessageMarkdownBlock) -> some View {
        switch block.kind {
        case .paragraph:
            words(block).font(metrics.body)
        case .heading(let level):
            words(block).font(level <= 2 ? metrics.heading : metrics.body.weight(.semibold))
                .accessibilityAddTraits(.isHeader)
        case .bullet(let marker, let depth):
            HStack(alignment: .firstTextBaseline, spacing: 5) {
                Text(verbatim: marker).font(metrics.body).foregroundStyle(metrics.secondary).monospacedDigit()
                    .accessibilityHidden(true)
                words(block).font(metrics.body)
            }
            .padding(.leading, CGFloat(max(depth - 1, 0)) * 12)
        case .code:
            words(block).font(metrics.monospaced)
                .padding(.horizontal, 6)
                .padding(.vertical, 4)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(metrics.fill, in: RoundedRectangle(cornerRadius: 6, style: .continuous))
        case .rule:
            Hairline(color: metrics.hairline).padding(.vertical, 2)
        }
    }

    /// A block's words. Words with a link are not selectable, so a click
    /// on the link opens it.
    @ViewBuilder
    private func words(_ block: MessageMarkdownBlock) -> some View {
        let text = Text(block.text).fixedSize(horizontal: false, vertical: true)
        if block.hasLink {
            text
        } else {
            text.textSelection(.enabled)
        }
    }

    /// `content` behind a bar for each quote it is in.
    @ViewBuilder
    private func quoted(_ depth: Int, @ViewBuilder _ content: () -> some View) -> some View {
        if depth > 0 {
            HStack(alignment: .top, spacing: 6) {
                ForEach(0..<depth, id: \.self) { _ in
                    RoundedRectangle(cornerRadius: 1, style: .continuous).fill(metrics.tertiary).frame(width: 2)
                }
                content().foregroundStyle(metrics.secondary)
            }
            .fixedSize(horizontal: false, vertical: true)
        } else {
            content()
        }
    }
}

/// Why a chip cannot be turned, when it cannot: shown when the pointer
/// rests on it, and said to VoiceOver after its name. Outside the chip's
/// `disabled`, so a dimmed chip still says it.
private struct Why: ViewModifier {
    let reason: String?

    func body(content: Content) -> some View {
        if let reason {
            content
                .help(Text(verbatim: reason))
                .accessibilityHint(Text(verbatim: reason))
        } else {
            content
        }
    }
}

/// A choice's row: its title (when it has one) at the leading edge and its
/// menu, the last view, at the trailing edge. Each is as wide as it wants
/// when both fit. When they do not, the title has at most `titleShare` of
/// the row, or more when the menu needs less, and the menu the rest, never
/// under `menuLeast`.
struct ChoiceRow: Layout {
    let gap: CGFloat
    let titleShare: CGFloat
    let menuLeast: CGFloat

    /// The title's width and the menu's in a row `width` wide.
    private func widths(_ width: CGFloat, _ subviews: Subviews) -> (title: CGFloat, menu: CGFloat) {
        guard let menu = subviews.last else { return (0, 0) }
        let menuIdeal = menu.sizeThatFits(.unspecified).width
        let menuLeast = min(self.menuLeast, menuIdeal)
        guard subviews.count > 1, let title = subviews.first else {
            return (0, max(menuLeast, min(menuIdeal, width)))
        }
        let titleIdeal = title.sizeThatFits(.unspecified).width
        let room = max(0, width - gap)
        guard titleIdeal + menuIdeal > room else { return (titleIdeal, menuIdeal) }
        let titleWidth = min(titleIdeal, max(room * titleShare, room - menuIdeal))
        let menuWidth = max(menuLeast, min(menuIdeal, room - titleWidth))
        return (titleWidth, menuWidth)
    }

    private func ideal(_ subviews: Subviews) -> CGFloat {
        let widths = subviews.map { $0.sizeThatFits(.unspecified).width }
        return widths.reduce(0, +) + (subviews.count > 1 ? gap : 0)
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let width = proposal.width.flatMap { $0.isFinite ? $0 : nil } ?? ideal(subviews)
        let parts = widths(width, subviews)
        let menuHeight = subviews.last?.sizeThatFits(ProposedViewSize(width: parts.menu, height: nil)).height ?? 0
        let titleHeight = subviews.count > 1
            ? subviews[0].sizeThatFits(ProposedViewSize(width: parts.title, height: nil)).height : 0
        return CGSize(width: width, height: max(menuHeight, titleHeight))
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let parts = widths(bounds.width, subviews)
        if subviews.count > 1 {
            subviews[0].place(at: CGPoint(x: bounds.minX, y: bounds.midY), anchor: .leading,
                              proposal: ProposedViewSize(width: parts.title, height: nil))
        }
        subviews.last?.place(at: CGPoint(x: bounds.maxX, y: bounds.midY), anchor: .trailing,
                             proposal: ProposedViewSize(width: parts.menu, height: nil))
    }
}

/// Chips in rows: each after the last, the next row when one does not fit,
/// and none wider than the room (`BlockTreeContent.chipFrames`). The links
/// of an extension's settings wrap the same way.
package struct ChipFlow: Layout {
    let spacing: CGFloat

    package init(spacing: CGFloat) {
        self.spacing = spacing
    }

    package func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let width = proposal.width ?? .infinity
        let frames = BlockTreeContent.chipFrames(sizes(subviews, width: width), width: width, spacing: spacing)
        return CGSize(width: frames.map(\.maxX).max() ?? 0, height: frames.map(\.maxY).max() ?? 0)
    }

    package func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let frames = BlockTreeContent.chipFrames(sizes(subviews, width: bounds.width), width: bounds.width,
                                                 spacing: spacing)
        for (subview, frame) in zip(subviews, frames) {
            subview.place(at: CGPoint(x: bounds.minX + frame.minX, y: bounds.minY + frame.minY),
                          proposal: ProposedViewSize(frame.size))
        }
    }

    /// Each chip's size, its title cut to fit when it is wider than `width`.
    private func sizes(_ subviews: Subviews, width: CGFloat) -> [CGSize] {
        subviews.map { subview in
            let ideal = subview.sizeThatFits(.unspecified)
            guard ideal.width > width else { return ideal }
            return subview.sizeThatFits(ProposedViewSize(width: width, height: nil))
        }
    }
}

/// Binds a control to the focus of the view the page is in, when it keeps
/// one: every control of a tool's detail is bound to one focus, so the first
/// focus macOS places can be moved.
private struct Focused: ViewModifier {
    let focus: FocusState<ExternalToolDetail.Focus?>.Binding?
    let id: String

    func body(content: Content) -> some View {
        if let focus {
            content.focused(focus, equals: .panel(id))
        } else {
            content
        }
    }
}

/// Text typed in a page's fields that has not reached its tool. On macOS a
/// click on a button, switch or menu does not take the focus from a field,
/// so the field never learns it was left; the page sends each field's text
/// as `change` before the click's own event, so the tool acts on what is
/// on screen.
@MainActor
package final class PendingFields {
    private var sends: [(id: String, send: () -> Void)] = []

    package init() {}

    /// Whether no field holds text the tool has not had.
    package var isEmpty: Bool { sends.isEmpty }

    /// The field `id` holds text its tool has not had; `send` sends it.
    /// A second hold for the field takes the place of the first.
    package func hold(_ id: String, send: @escaping () -> Void) {
        if let index = sends.firstIndex(where: { $0.id == id }) {
            sends[index].send = send
        } else {
            sends.append((id, send))
        }
    }

    /// The field `id` has sent its text, or has none to send.
    package func drop(_ id: String) {
        sends.removeAll { $0.id == id }
    }

    /// Sends every field's text, in the order they were first typed in,
    /// once.
    package func flush() {
        let due = sends
        sends = []
        for entry in due { entry.send() }
    }

    /// `act`, sending the fields' text first.
    package func flushing(into act: @escaping (String, UIEventKind, JSONValue?) -> Void)
        -> (String, UIEventKind, JSONValue?) -> Void {
        { [self] id, kind, value in
            flush()
            act(id, kind, value)
        }
    }
}

/// A field: Return sends `submit`, and leaving it with other text sends
/// `change`, each with the text. What is typed stays here until then, or
/// until another control of the page is used (`PendingFields`). A secret
/// field sends `change` as it is typed in: the tool never draws its value
/// back, and keeps it only as a draft until its own button saves it.
private struct BlockField: View {
    let id: String
    let title: String?
    let value: String
    let placeholder: String
    let kind: FieldBlock.Kind
    let submitTitle: String?
    let submitSymbol: String?
    let clearOnSubmit: Bool
    let metrics: BlockMetrics
    let focus: FocusState<ExternalToolDetail.Focus?>.Binding?
    let pending: PendingFields
    let act: (String, UIEventKind, JSONValue?) -> Void
    @State private var text: String = ""
    @State private var sent: String = ""
    @FocusState private var own: Bool

    private var isFocused: Bool { focus.map { $0.wrappedValue == .panel(id) } ?? own }

    private func submitCurrent() {
        let draft = text
        if clearOnSubmit {
            text = ""
            sent = ""
        } else {
            sent = draft
        }
        pending.drop(id)
        act(id, .submit, .string(draft))
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            if let title {
                Text(verbatim: title).font(metrics.caption).foregroundStyle(metrics.secondary).lineLimit(1)
            }
            HStack(spacing: 6) {
                field
                    .textFieldStyle(.roundedBorder)
                    .controlNamed(title)
                    .controlSize(.small)
                    .onSubmit { submitCurrent() }
                if submitSymbol != nil || submitTitle != nil {
                    Button { submitCurrent() } label: {
                        if let submitSymbol {
                            Image(systemName: submitSymbol)
                        }
                        if let submitTitle {
                            Text(verbatim: submitTitle).lineLimit(1)
                        }
                    }
                    .controlSize(.small)
                    .buttonStyle(.borderedProminent)
                    .disabled(text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    .modifier(Focused(focus: focus, id: id + "/submit"))
                }
            }
        }
        .onAppear {
            text = value
            sent = value
        }
        .onChange(of: value) { _, new in
            text = new
            sent = new
        }
        .onChange(of: text) { _, typed in
            guard typed != sent else {
                pending.drop(id)
                return
            }
            if kind == .secret {
                sendChange()
            } else {
                pending.hold(id) { sendChange() }
            }
        }
        .onChange(of: isFocused) { _, focused in
            guard !focused else { return }
            sendChange()
        }
        .onDisappear { pending.drop(id) }
    }

    /// Sends what is typed as `change`, unless the tool has it already.
    private func sendChange() {
        pending.drop(id)
        guard text != sent else { return }
        sent = text
        act(id, .change, .string(text))
    }

    @ViewBuilder
    private var field: some View {
        let prompt = Text(verbatim: placeholder)
        let label = Text(verbatim: title ?? "")
        if kind == .secret {
            bound(SecureField(text: $text, prompt: prompt) { label })
        } else {
            bound(TextField(text: $text, prompt: prompt) { label }
                .onChange(of: text) { _, typed in
                    // A number field keeps digits, one point and a leading minus.
                    guard kind == .number else { return }
                    let kept = BlockField.number(typed)
                    if kept != typed { text = kept }
                })
        }
    }

    @ViewBuilder
    private func bound(_ control: some View) -> some View {
        if let focus {
            control.focused(focus, equals: .panel(id))
        } else {
            control.focused($own)
        }
    }

    /// What a number field keeps of what was typed.
    static func number(_ typed: String) -> String {
        var kept = ""
        var point = false
        for (index, character) in typed.enumerated() {
            if character.isASCII, character.isNumber {
                kept.append(character)
            } else if character == ".", !point {
                point = true
                kept.append(character)
            } else if character == "-", index == 0 {
                kept.append(character)
            }
        }
        return kept
    }
}

/// The bounds of a picture in a message bubble, so a tall or wide one never
/// takes over the island or a window. Plain numbers, for the tests.
package enum MessagePictureLook {
    /// The widest and tallest a message's picture is drawn, in points.
    package static func bounds(_ size: BlockTreeContent.Size) -> CGSize {
        size == .island ? CGSize(width: 200, height: 140) : CGSize(width: 240, height: 180)
    }

    /// The size a picture of `pixels` is drawn at in a bubble: as large as
    /// it is, made smaller, never larger, to fit `bounds`, its shape kept.
    package static func fitted(_ pixels: CGSize, in bounds: CGSize) -> CGSize {
        guard pixels.width > 0, pixels.height > 0 else { return bounds }
        let scale = min(1, bounds.width / pixels.width, bounds.height / pixels.height)
        return CGSize(width: (pixels.width * scale).rounded(), height: (pixels.height * scale).rounded())
    }

    /// How round a message picture's corners are.
    package static let cornerRadius: CGFloat = 8
}

/// A message's picture: read once, fitted to its bounds, its corners
/// rounded. One that cannot be read shows its alt text, or nothing.
private struct MessagePicture: View {
    let image: ToolPanelImage
    let alt: String?
    let size: BlockTreeContent.Size
    @State private var loaded: NSImage?
    @State private var failed = false

    var body: some View {
        Group {
            if let loaded {
                let drawn = MessagePictureLook.fitted(loaded.size, in: MessagePictureLook.bounds(size))
                Image(nsImage: loaded)
                    .resizable()
                    .interpolation(.high)
                    .aspectRatio(contentMode: .fit)
                    .frame(width: drawn.width, height: drawn.height)
                    .clipShape(RoundedRectangle(cornerRadius: MessagePictureLook.cornerRadius, style: .continuous))
                    .accessibilityLabel(Text(verbatim: alt ?? ""))
                    .accessibilityHidden(alt == nil)
            } else if failed, let alt {
                Text(verbatim: alt).font(.system(size: 10)).foregroundStyle(.secondary).lineLimit(2)
            } else if !failed {
                RoundedRectangle(cornerRadius: MessagePictureLook.cornerRadius, style: .continuous)
                    .fill(Color.primary.opacity(0.06))
                    .frame(width: MessagePictureLook.bounds(size).width / 2,
                           height: MessagePictureLook.bounds(size).height / 2)
            }
        }
        .task(id: image) {
            loaded = BlockImage.load(image)
            failed = loaded == nil
        }
    }
}

/// A picture the person may press to see it large: the pointing hand over
/// it, a button for VoiceOver. Nothing changes where pictures open nothing.
private struct PressablePicture: ViewModifier {
    let image: ToolPanelImage?
    let alt: String?
    let blockID: String?
    let open: ((String?, ToolPanelImage, String?) -> Void)?

    /// Whether this picture has pushed the hand, so each push is popped once.
    @State private var hovering = false

    func body(content: Content) -> some View {
        if let image, let open {
            content
                .contentShape(Rectangle())
                .onTapGesture { open(blockID, image, alt) }
                .onHover { inside in
                    if inside, !hovering {
                        hovering = true
                        NSCursor.pointingHand.push()
                    } else if !inside, hovering {
                        hovering = false
                        NSCursor.pop()
                    }
                }
                // A message scrolled away or a panel closed while hovered
                // gets no exit event: do not leave the hand stuck.
                .onDisappear {
                    if hovering {
                        hovering = false
                        NSCursor.pop()
                    }
                }
                .accessibilityAddTraits(.isButton)
                .accessibilityAction { open(blockID, image, alt) }
        } else {
            content
        }
    }
}

/// A picture of the tool's, read from its folder or from its own bytes. One
/// that cannot be drawn shows its alt text, or nothing.
private struct BlockImage: View {
    let image: ToolPanelImage?
    let alt: String?
    let height: Double
    let metrics: BlockMetrics

    var body: some View {
        if let picture = loaded {
            Image(nsImage: picture)
                .resizable()
                .scaledToFit()
                .frame(height: height)
                .accessibilityLabel(Text(verbatim: alt ?? ""))
                .accessibilityHidden(alt == nil)
        } else if let alt {
            Text(verbatim: alt).font(metrics.caption).foregroundStyle(metrics.secondary).lineLimit(1)
        }
    }

    private var loaded: NSImage? { Self.load(image) }

    static func load(_ image: ToolPanelImage?) -> NSImage? {
        switch image {
        case .file(let url)?: return NSImage(contentsOf: url)
        case .bytes(let data)?: return NSImage(data: data)
        case nil: return nil
        }
    }
}

extension View {
    /// The control's name for assistive technology: its row's title, said
    /// outright. A switch beside its title is otherwise a text and then a
    /// switch with no name of its own, and a text field's label never
    /// reaches assistive technology; with this each says what it switches
    /// or takes. Not for a pop-up menu: its own label, even hidden, already
    /// names it, and this would say the name twice. A control with no title
    /// keeps what it had.
    @ViewBuilder
    func controlNamed(_ title: String?) -> some View {
        if let title, !title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            accessibilityLabel(Text(verbatim: title))
        } else {
            self
        }
    }
}

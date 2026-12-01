// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import AppKit
import Combine
import Foundation

public enum ThemeMode: String, CaseIterable, Codable, Sendable {
    case system
    case light
    case dark

    public var label: String {
        switch self {
        case .system: String(localized: "System")
        case .light: String(localized: "Light")
        case .dark: String(localized: "Dark")
        }
    }
}

public enum CourierThemePreset: String, CaseIterable, Codable, Sendable, Identifiable {
    case classicTeal
    case slate
    case midnightIndigo
    case warmPaper
    case evergreen
    case sunsetCoral
    case roseQuartz
    case oceanDeep

    public var id: String { rawValue }

    public var title: String {
        switch self {
        case .classicTeal: String(localized: "Classic Teal")
        case .slate: String(localized: "Slate")
        case .midnightIndigo: String(localized: "Midnight Indigo")
        case .warmPaper: String(localized: "Warm Paper")
        case .evergreen: String(localized: "Evergreen")
        case .sunsetCoral: String(localized: "Sunset Coral")
        case .roseQuartz: String(localized: "Rose Quartz")
        case .oceanDeep: String(localized: "Ocean Deep")
        }
    }

    public var defaultAccentHex: String {
        switch self {
        case .classicTeal: "#0D9488"
        case .slate: "#475569"
        case .midnightIndigo: "#4F46E5"
        case .warmPaper: "#B45309"
        case .evergreen: "#059669"
        case .sunsetCoral: "#EA580C"
        case .roseQuartz: "#DB2777"
        case .oceanDeep: "#0284C7"
        }
    }

    public var defaultOutgoingBubbleHexLight: String {
        switch self {
        case .classicTeal: "#0B7F75"
        case .slate: "#3556C8"
        case .midnightIndigo: "#4338CA"
        case .warmPaper: "#B45309"
        case .evergreen: "#047857"
        case .sunsetCoral: "#C2410C"
        case .roseQuartz: "#BE185D"
        case .oceanDeep: "#0369A1"
        }
    }

    public var defaultOutgoingBubbleHexDark: String {
        switch self {
        case .classicTeal: "#0D8277"
        case .slate: "#3D63DD"
        case .midnightIndigo: "#5B4FE0"
        case .warmPaper: "#B85A0B"
        case .evergreen: "#0A7F5A"
        case .sunsetCoral: "#CC4510"
        case .roseQuartz: "#D61F69"
        case .oceanDeep: "#0875BB"
        }
    }

    public var defaultIncomingBubbleHexLight: String {
        switch self {
        case .classicTeal: "#E8EEED"
        case .slate: "#ECEEF2"
        case .midnightIndigo: "#ECEDF6"
        case .warmPaper: "#F3EEE4"
        case .evergreen: "#E9F0EC"
        case .sunsetCoral: "#F3ECE8"
        case .roseQuartz: "#F3EBEF"
        case .oceanDeep: "#E7EFF4"
        }
    }

    public var defaultIncomingBubbleHexDark: String {
        switch self {
        case .classicTeal: "#272B2B"
        case .slate: "#2B2D31"
        case .midnightIndigo: "#2A2B33"
        case .warmPaper: "#2D2A26"
        case .evergreen: "#272B29"
        case .sunsetCoral: "#2E2A28"
        case .roseQuartz: "#2E2A2D"
        case .oceanDeep: "#272B2F"
        }
    }

    public var canvasTintHexLight: String {
        switch self {
        case .classicTeal: "#F7FCFB"
        case .slate: "#F8FAFC"
        case .midnightIndigo: "#F8F9FF"
        case .warmPaper: "#FFFBEB"
        case .evergreen: "#F4FBF7"
        case .sunsetCoral: "#FFF7ED"
        case .roseQuartz: "#FDF2F8"
        case .oceanDeep: "#F0F9FF"
        }
    }

    public var canvasTintHexDark: String {
        switch self {
        case .classicTeal: "#0B1716"
        case .slate: "#0F172A"
        case .midnightIndigo: "#111029"
        case .warmPaper: "#1C160E"
        case .evergreen: "#041B14"
        case .sunsetCoral: "#1A0F0A"
        case .roseQuartz: "#1B0B14"
        case .oceanDeep: "#081724"
        }
    }
}

public enum CourierWallpaperPreset: String, CaseIterable, Codable, Sendable, Identifiable {
    case none
    case subtleGrid
    case topographicLines
    case softWaves
    case starfield
    case auroraGlow
    case dotMatrix
    case paperGrain

    public var id: String { rawValue }

    public var title: String {
        switch self {
        case .none: String(localized: "None")
        case .subtleGrid: String(localized: "Subtle Grid")
        case .topographicLines: String(localized: "Topographic Lines")
        case .softWaves: String(localized: "Soft Waves")
        case .starfield: String(localized: "Starfield")
        case .auroraGlow: String(localized: "Aurora Glow")
        case .dotMatrix: String(localized: "Dot Matrix")
        case .paperGrain: String(localized: "Paper Grain")
        }
    }

    public var subtitle: String {
        switch self {
        case .none: String(localized: "Solid conversation background")
        case .subtleGrid: String(localized: "Fine architectural rule lines")
        case .topographicLines: String(localized: "Flowing elevation contours")
        case .softWaves: String(localized: "Calm layered sine waves")
        case .starfield: String(localized: "Quiet constellation points")
        case .auroraGlow: String(localized: "Luminous northern sky ribbons")
        case .dotMatrix: String(localized: "Evenly spaced halftone dots")
        case .paperGrain: String(localized: "Warm woven stationery texture")
        }
    }
}

public enum FontSizeScale: String, CaseIterable, Codable, Sendable, Identifiable {
    case extraSmall
    case small
    case `default`
    case large
    case extraLarge

    public var id: String { rawValue }

    public var label: String {
        switch self {
        case .extraSmall: String(localized: "Extra Small (85%)")
        case .small: String(localized: "Small (92%)")
        case .default: String(localized: "Default (100%)")
        case .large: String(localized: "Large (110%)")
        case .extraLarge: String(localized: "Extra Large (125%)")
        }
    }

    public var multiplier: CGFloat {
        switch self {
        case .extraSmall: 0.85
        case .small: 0.92
        case .default: 1.0
        case .large: 1.10
        case .extraLarge: 1.25
        }
    }

    public var messageBodyPointSize: CGFloat { round(13.0 * multiplier * 2) / 2 }
    public var inboxPreviewPointSize: CGFloat { round(12.0 * multiplier * 2) / 2 }
    public var inboxTitlePointSize: CGFloat { max(inboxPreviewPointSize + 1, round(13.0 * multiplier * 2) / 2) }
    public var inboxTimePointSize: CGFloat { min(inboxPreviewPointSize - 0.5, round(11.0 * multiplier * 2) / 2) }

    /// Point sizes for an inbox row's chat name, preview, and timestamp at `scale` and `zoom`, guaranteeing
    /// `title > preview > time` across all scales and zoom levels.
    public static func inboxRowPointSizes(
        scale: FontSizeScale,
        zoom: CGFloat = 1
    ) -> (title: CGFloat, preview: CGFloat, time: CGFloat) {
        let preview = round(scale.inboxPreviewPointSize * zoom * 2) / 2
        let title = max(preview + 1, round(scale.inboxTitlePointSize * zoom * 2) / 2)
        let time = min(preview - 0.5, round(scale.inboxTimePointSize * zoom * 2) / 2)
        return (title: title, preview: preview, time: time)
    }
}

public enum RedactedTextKind: String, Codable, Sendable {
    case name
    case chatTitle
    case handle
}

public struct ChatThemeOverride: Codable, Equatable, Sendable {
    public var preset: CourierThemePreset?
    public var accentColorHex: String?
    public var outgoingBubbleColorHex: String?
    public var incomingBubbleColorHex: String?
    public var wallpaper: CourierWallpaperPreset?
    public var customWallpaperPath: String?
    public var wallpaperOpacity: Double?
    public var wallpaperBlur: Bool?

    public init(
        preset: CourierThemePreset? = nil,
        accentColorHex: String? = nil,
        outgoingBubbleColorHex: String? = nil,
        incomingBubbleColorHex: String? = nil,
        wallpaper: CourierWallpaperPreset? = nil,
        customWallpaperPath: String? = nil,
        wallpaperOpacity: Double? = nil,
        wallpaperBlur: Bool? = nil
    ) {
        self.preset = preset
        self.accentColorHex = accentColorHex
        self.outgoingBubbleColorHex = outgoingBubbleColorHex
        self.incomingBubbleColorHex = incomingBubbleColorHex
        self.wallpaper = wallpaper
        self.customWallpaperPath = customWallpaperPath
        self.wallpaperOpacity = wallpaperOpacity
        self.wallpaperBlur = wallpaperBlur
    }
}

public struct ResolvedChatTheme: Equatable, Sendable {
    public let preset: CourierThemePreset
    public let accentColorHex: String
    public let outgoingBubbleHexLight: String
    public let outgoingBubbleHexDark: String
    public let incomingBubbleHexLight: String
    public let incomingBubbleHexDark: String
    public let wallpaper: CourierWallpaperPreset
    public let customWallpaperPath: String?
    public let wallpaperOpacity: Double
    public let wallpaperBlur: Bool
    public let isOverriddenForRoom: Bool

    public init(
        preset: CourierThemePreset,
        accentColorHex: String,
        outgoingBubbleHexLight: String,
        outgoingBubbleHexDark: String,
        incomingBubbleHexLight: String,
        incomingBubbleHexDark: String,
        wallpaper: CourierWallpaperPreset,
        customWallpaperPath: String?,
        wallpaperOpacity: Double,
        wallpaperBlur: Bool,
        isOverriddenForRoom: Bool
    ) {
        self.preset = preset
        self.accentColorHex = accentColorHex
        self.outgoingBubbleHexLight = outgoingBubbleHexLight
        self.outgoingBubbleHexDark = outgoingBubbleHexDark
        self.incomingBubbleHexLight = incomingBubbleHexLight
        self.incomingBubbleHexDark = incomingBubbleHexDark
        self.wallpaper = wallpaper
        self.customWallpaperPath = customWallpaperPath
        self.wallpaperOpacity = wallpaperOpacity
        self.wallpaperBlur = wallpaperBlur
        self.isOverriddenForRoom = isOverriddenForRoom
    }
}

@MainActor
public final class AppearancePreferences: ObservableObject {
    public static let zoomSteps: [Int] = [75, 80, 90, 100, 110, 125, 150]

    private enum Keys {
        static let themeMode = "courier.appearance.themeMode"
        static let themePreset = "courier.appearance.themePreset"
        static let accentColorHex = "courier.appearance.accentColorHex"
        static let outgoingBubbleColorHex = "courier.appearance.outgoingBubbleColorHex"
        static let incomingBubbleColorHex = "courier.appearance.incomingBubbleColorHex"
        static let perParticipantBubbleColors = "courier.appearance.perParticipantBubbleColors"
        static let defaultWallpaper = "courier.appearance.defaultWallpaper"
        static let customWallpaperPath = "courier.appearance.customWallpaperPath"
        static let wallpaperOpacity = "courier.appearance.wallpaperOpacity"
        static let wallpaperBlur = "courier.appearance.wallpaperBlur"
        static let chatThemes = "courier.appearance.chatThemes"
        static let fontSizeScale = "courier.appearance.fontSizeScale"
        static let zoomPercent = "courier.appearance.zoomPercent"
        static let reduceTransparency = "courier.appearance.reduceTransparency"
        static let useLiquidGlass = "courier.appearance.useLiquidGlass"
        static let enableMessageAnimations = "courier.appearance.enableMessageAnimations"
        static let autoplayGIFs = MotionSettings.autoplayGIFsKey
        static let animateAvatarsAndEmoji = MotionSettings.animateAvatarsAndEmojiKey
        static let balanceMessageText = "courier.appearance.balanceMessageText"
        static let usePointerCursor = "courier.appearance.usePointerCursor"
        static let showFeedbackWidget = "courier.appearance.showFeedbackWidget"
        static let showEmptyStateBackground = "courier.appearance.showEmptyStateBackground"
        static let showHoneycombCards = "courier.appearance.showHoneycombCards"
        static let redactNamesAndPictures = "courier.appearance.redactNamesAndPictures"
        static let selectedAppIcon = "courier.appearance.selectedAppIcon"
        static let customAppIconPath = "courier.appearance.customAppIconPath"
    }

    private let defaults: UserDefaults
    private var isInitializing = true

    public let themeFileLoader: any ThemeFileLoader
    public let appIconApplier: any AppIconApplying

    @Published public var themeMode: ThemeMode {
        didSet {
            guard !isInitializing else { return }
            guard AppLockGate.shared.canPerform(.settingsChange) else {
                isInitializing = true
                themeMode = oldValue
                isInitializing = false
                return
            }
            defaults.set(themeMode.rawValue, forKey: Keys.themeMode)
        }
    }

    @Published public var themePreset: CourierThemePreset {
        didSet {
            guard !isInitializing else { return }
            guard AppLockGate.shared.canPerform(.settingsChange) else {
                isInitializing = true
                themePreset = oldValue
                isInitializing = false
                return
            }
            defaults.set(themePreset.rawValue, forKey: Keys.themePreset)
        }
    }

    @Published public var accentColorHex: String? {
        didSet {
            guard !isInitializing else { return }
            guard AppLockGate.shared.canPerform(.settingsChange) else {
                isInitializing = true
                accentColorHex = oldValue
                isInitializing = false
                return
            }
            defaults.set(accentColorHex, forKey: Keys.accentColorHex)
        }
    }

    @Published public var outgoingBubbleColorHex: String? {
        didSet {
            guard !isInitializing else { return }
            guard AppLockGate.shared.canPerform(.settingsChange) else {
                isInitializing = true
                outgoingBubbleColorHex = oldValue
                isInitializing = false
                return
            }
            defaults.set(outgoingBubbleColorHex, forKey: Keys.outgoingBubbleColorHex)
        }
    }

    @Published public var incomingBubbleColorHex: String? {
        didSet {
            guard !isInitializing else { return }
            guard AppLockGate.shared.canPerform(.settingsChange) else {
                isInitializing = true
                incomingBubbleColorHex = oldValue
                isInitializing = false
                return
            }
            defaults.set(incomingBubbleColorHex, forKey: Keys.incomingBubbleColorHex)
        }
    }

    @Published public var perParticipantBubbleColors: Bool {
        didSet {
            guard !isInitializing else { return }
            guard AppLockGate.shared.canPerform(.settingsChange) else {
                isInitializing = true
                perParticipantBubbleColors = oldValue
                isInitializing = false
                return
            }
            defaults.set(perParticipantBubbleColors, forKey: Keys.perParticipantBubbleColors)
        }
    }

    @Published public var defaultWallpaper: CourierWallpaperPreset {
        didSet {
            guard !isInitializing else { return }
            guard AppLockGate.shared.canPerform(.settingsChange) else {
                isInitializing = true
                defaultWallpaper = oldValue
                isInitializing = false
                return
            }
            defaults.set(defaultWallpaper.rawValue, forKey: Keys.defaultWallpaper)
        }
    }

    @Published public var customWallpaperPath: String? {
        didSet {
            guard !isInitializing else { return }
            guard AppLockGate.shared.canPerform(.settingsChange) else {
                isInitializing = true
                customWallpaperPath = oldValue
                isInitializing = false
                return
            }
            defaults.set(customWallpaperPath, forKey: Keys.customWallpaperPath)
        }
    }

    @Published public var wallpaperOpacity: Double {
        didSet {
            guard !isInitializing else { return }
            guard AppLockGate.shared.canPerform(.settingsChange) else {
                isInitializing = true
                wallpaperOpacity = oldValue
                isInitializing = false
                return
            }
            let clamped = min(1.0, max(0.0, wallpaperOpacity))
            if clamped != wallpaperOpacity {
                isInitializing = true
                wallpaperOpacity = clamped
                isInitializing = false
            }
            defaults.set(wallpaperOpacity, forKey: Keys.wallpaperOpacity)
        }
    }

    @Published public var wallpaperBlur: Bool {
        didSet {
            guard !isInitializing else { return }
            guard AppLockGate.shared.canPerform(.settingsChange) else {
                isInitializing = true
                wallpaperBlur = oldValue
                isInitializing = false
                return
            }
            defaults.set(wallpaperBlur, forKey: Keys.wallpaperBlur)
        }
    }

    @Published public private(set) var chatThemes: [String: ChatThemeOverride]

    @Published public var fontSizeScale: FontSizeScale {
        didSet {
            guard !isInitializing else { return }
            guard AppLockGate.shared.canPerform(.settingsChange) else {
                isInitializing = true
                fontSizeScale = oldValue
                isInitializing = false
                return
            }
            defaults.set(fontSizeScale.rawValue, forKey: Keys.fontSizeScale)
        }
    }

    @Published public var zoomPercent: Int {
        didSet {
            guard !isInitializing else { return }
            guard AppLockGate.shared.canPerform(.settingsChange) else {
                isInitializing = true
                zoomPercent = oldValue
                isInitializing = false
                return
            }
            let clamped = min(Self.zoomSteps.last ?? 150, max(Self.zoomSteps.first ?? 75, zoomPercent))
            if clamped != zoomPercent {
                isInitializing = true
                zoomPercent = clamped
                isInitializing = false
            }
            defaults.set(zoomPercent, forKey: Keys.zoomPercent)
        }
    }

    @Published public var reduceTransparency: Bool {
        didSet {
            guard !isInitializing else { return }
            guard AppLockGate.shared.canPerform(.settingsChange) else {
                isInitializing = true
                reduceTransparency = oldValue
                isInitializing = false
                return
            }
            defaults.set(reduceTransparency, forKey: Keys.reduceTransparency)
        }
    }

    /// Settings ▸ Appearance ▸ Use Liquid Glass: the sidebar's space bar, the composer, the side panes (thread,
    /// Chat Info, Calendar) and the floating panels (search, the command bar) drawn in Apple's Liquid Glass. On by
    /// default where the Mac has it (macOS 26 and later). A chat's wallpaper never sits behind glass: the chat pane
    /// itself stays plain, so a busy picture can't make the messages or the composer harder to read.
    @Published public var useLiquidGlass: Bool {
        didSet {
            guard !isInitializing else { return }
            guard AppLockGate.shared.canPerform(.settingsChange) else {
                isInitializing = true
                useLiquidGlass = oldValue
                isInitializing = false
                return
            }
            defaults.set(useLiquidGlass, forKey: Keys.useLiquidGlass)
        }
    }

    /// Whether this Mac can draw Liquid Glass at all. The option is shown only where it can.
    public let liquidGlassIsSupported: Bool

    /// macOS 26 and later draw Liquid Glass.
    public nonisolated static var systemSupportsLiquidGlass: Bool {
        if #available(macOS 26.0, *) { return true }
        return false
    }

    /// Whether the views draw Liquid Glass now: the Mac supports it, the person has it on, and Reduce transparency
    /// (which asks for solid backgrounds) is off.
    public var liquidGlassIsActive: Bool {
        liquidGlassIsSupported && useLiquidGlass && !reduceTransparency
    }

    @Published public var enableMessageAnimations: Bool {
        didSet {
            guard !isInitializing else { return }
            guard AppLockGate.shared.canPerform(.settingsChange) else {
                isInitializing = true
                enableMessageAnimations = oldValue
                isInitializing = false
                return
            }
            defaults.set(enableMessageAnimations, forKey: Keys.enableMessageAnimations)
        }
    }

    /// Settings ▸ Appearance ▸ Autoplay GIFs. Until chosen it follows this Mac's Reduce motion setting. Off, a GIF shows
    /// its first frame and a play badge, and plays when it is pointed at or clicked.
    @Published public var autoplayGIFs: MotionChoice {
        didSet {
            guard !isInitializing else { return }
            guard AppLockGate.shared.canPerform(.settingsChange) else {
                isInitializing = true
                autoplayGIFs = oldValue
                isInitializing = false
                return
            }
            defaults.set(autoplayGIFs.rawValue, forKey: Keys.autoplayGIFs)
        }
    }

    /// Settings ▸ Appearance ▸ Animate avatars and emoji: animated avatars, stickers and emoji. Until chosen it follows
    /// Reduce motion. Off, they show a still frame.
    @Published public var animateAvatarsAndEmoji: MotionChoice {
        didSet {
            guard !isInitializing else { return }
            guard AppLockGate.shared.canPerform(.settingsChange) else {
                isInitializing = true
                animateAvatarsAndEmoji = oldValue
                isInitializing = false
                return
            }
            defaults.set(animateAvatarsAndEmoji.rawValue, forKey: Keys.animateAvatarsAndEmoji)
        }
    }

    @Published public var balanceMessageText: Bool {
        didSet {
            guard !isInitializing else { return }
            guard AppLockGate.shared.canPerform(.settingsChange) else {
                isInitializing = true
                balanceMessageText = oldValue
                isInitializing = false
                return
            }
            defaults.set(balanceMessageText, forKey: Keys.balanceMessageText)
        }
    }

    @Published public var usePointerCursor: Bool {
        didSet {
            guard !isInitializing else { return }
            guard AppLockGate.shared.canPerform(.settingsChange) else {
                isInitializing = true
                usePointerCursor = oldValue
                isInitializing = false
                return
            }
            defaults.set(usePointerCursor, forKey: Keys.usePointerCursor)
        }
    }

    @Published public var showFeedbackWidget: Bool {
        didSet {
            guard !isInitializing else { return }
            guard AppLockGate.shared.canPerform(.settingsChange) else {
                isInitializing = true
                showFeedbackWidget = oldValue
                isInitializing = false
                return
            }
            defaults.set(showFeedbackWidget, forKey: Keys.showFeedbackWidget)
        }
    }

    @Published public var showEmptyStateBackground: Bool {
        didSet {
            guard !isInitializing else { return }
            guard AppLockGate.shared.canPerform(.settingsChange) else {
                isInitializing = true
                showEmptyStateBackground = oldValue
                isInitializing = false
                return
            }
            defaults.set(showEmptyStateBackground, forKey: Keys.showEmptyStateBackground)
        }
    }

    @Published public var showHoneycombCards: Bool {
        didSet {
            guard !isInitializing else { return }
            guard AppLockGate.shared.canPerform(.settingsChange) else {
                isInitializing = true
                showHoneycombCards = oldValue
                isInitializing = false
                return
            }
            defaults.set(showHoneycombCards, forKey: Keys.showHoneycombCards)
        }
    }

    @Published public var redactNamesAndPictures: Bool {
        didSet {
            guard !isInitializing else { return }
            guard AppLockGate.shared.canPerform(.settingsChange) else {
                isInitializing = true
                redactNamesAndPictures = oldValue
                isInitializing = false
                return
            }
            defaults.set(redactNamesAndPictures, forKey: Keys.redactNamesAndPictures)
        }
    }

    @Published public var selectedAppIcon: CourierAppIconVariant {
        didSet {
            guard !isInitializing else { return }
            guard AppLockGate.shared.canPerform(.settingsChange) else {
                isInitializing = true
                selectedAppIcon = oldValue
                isInitializing = false
                return
            }
            defaults.set(selectedAppIcon.rawValue, forKey: Keys.selectedAppIcon)
            isInitializing = true
            customAppIconPath = nil
            isInitializing = false
            defaults.removeObject(forKey: Keys.customAppIconPath)
            appIconApplier.apply(variant: selectedAppIcon)
        }
    }

    @Published public var customAppIconPath: String? {
        didSet {
            guard !isInitializing else { return }
            guard AppLockGate.shared.canPerform(.settingsChange) else {
                isInitializing = true
                customAppIconPath = oldValue
                isInitializing = false
                return
            }
            if let path = customAppIconPath {
                do {
                    try appIconApplier.applyCustomImage(at: path)
                    defaults.set(path, forKey: Keys.customAppIconPath)
                } catch {
                    isInitializing = true
                    customAppIconPath = oldValue
                    isInitializing = false
                }
            } else {
                defaults.removeObject(forKey: Keys.customAppIconPath)
                appIconApplier.apply(variant: selectedAppIcon)
            }
        }
    }

    @Published public private(set) var confettiTriggerCount: Int = 0
    @Published public private(set) var lastThemeFileNotice: String?

    public init(
        defaults: UserDefaults = .standard,
        themeFileLoader: any ThemeFileLoader = UnavailableThemeFileLoader(),
        appIconApplier: any AppIconApplying = MACAppIconApplier(),
        liquidGlassSupported: Bool = AppearancePreferences.systemSupportsLiquidGlass
    ) {
        self.defaults = defaults
        self.liquidGlassIsSupported = liquidGlassSupported
        self.themeFileLoader = themeFileLoader
        self.appIconApplier = appIconApplier

        if let raw = defaults.string(forKey: Keys.themeMode),
           let parsed = ThemeMode(rawValue: raw) {
            self.themeMode = parsed
        } else {
            self.themeMode = .system
        }

        if let raw = defaults.string(forKey: Keys.themePreset),
           let parsed = CourierThemePreset(rawValue: raw) {
            self.themePreset = parsed
        } else {
            self.themePreset = .classicTeal
        }

        self.accentColorHex = defaults.string(forKey: Keys.accentColorHex)
        self.outgoingBubbleColorHex = defaults.string(forKey: Keys.outgoingBubbleColorHex)
        self.incomingBubbleColorHex = defaults.string(forKey: Keys.incomingBubbleColorHex)
        self.perParticipantBubbleColors = defaults.object(forKey: Keys.perParticipantBubbleColors) as? Bool ?? false

        if let raw = defaults.string(forKey: Keys.defaultWallpaper),
           let parsed = CourierWallpaperPreset(rawValue: raw) {
            self.defaultWallpaper = parsed
        } else {
            self.defaultWallpaper = .none
        }

        self.customWallpaperPath = defaults.string(forKey: Keys.customWallpaperPath)
        if let savedOpacity = defaults.object(forKey: Keys.wallpaperOpacity) as? Double {
            self.wallpaperOpacity = min(1.0, max(0.0, savedOpacity))
        } else {
            self.wallpaperOpacity = 0.25
        }
        self.wallpaperBlur = defaults.object(forKey: Keys.wallpaperBlur) as? Bool ?? false

        if let data = defaults.data(forKey: Keys.chatThemes),
           let decoded = try? JSONDecoder().decode([String: ChatThemeOverride].self, from: data) {
            self.chatThemes = decoded
        } else {
            self.chatThemes = [:]
        }

        if let raw = defaults.string(forKey: Keys.fontSizeScale),
           let parsed = FontSizeScale(rawValue: raw) {
            self.fontSizeScale = parsed
        } else {
            self.fontSizeScale = .default
        }

        if let savedZoom = defaults.object(forKey: Keys.zoomPercent) as? Int {
            self.zoomPercent = min(Self.zoomSteps.last ?? 150, max(Self.zoomSteps.first ?? 75, savedZoom))
        } else {
            self.zoomPercent = 100
        }

        self.reduceTransparency = defaults.object(forKey: Keys.reduceTransparency) as? Bool ?? false
        self.useLiquidGlass = defaults.object(forKey: Keys.useLiquidGlass) as? Bool ?? true
        self.enableMessageAnimations = defaults.object(forKey: Keys.enableMessageAnimations) as? Bool ?? true
        self.autoplayGIFs = MotionSettings.choice(forKey: Keys.autoplayGIFs, in: defaults)
        self.animateAvatarsAndEmoji = MotionSettings.choice(forKey: Keys.animateAvatarsAndEmoji, in: defaults)
        self.balanceMessageText = defaults.object(forKey: Keys.balanceMessageText) as? Bool ?? true
        self.usePointerCursor = defaults.object(forKey: Keys.usePointerCursor) as? Bool ?? false
        self.showFeedbackWidget = defaults.object(forKey: Keys.showFeedbackWidget) as? Bool ?? false
        self.showEmptyStateBackground = defaults.object(forKey: Keys.showEmptyStateBackground) as? Bool ?? true
        self.showHoneycombCards = defaults.object(forKey: Keys.showHoneycombCards) as? Bool ?? false
        self.redactNamesAndPictures = defaults.object(forKey: Keys.redactNamesAndPictures) as? Bool ?? false

        if let raw = defaults.string(forKey: Keys.selectedAppIcon),
           let parsed = CourierAppIconVariant(rawValue: raw) {
            self.selectedAppIcon = parsed
        } else {
            self.selectedAppIcon = .classicTeal
        }

        self.customAppIconPath = defaults.string(forKey: Keys.customAppIconPath)
        self.isInitializing = false
    }

    public func effectiveTheme(for roomID: String?) -> ResolvedChatTheme {
        let override = roomID.flatMap { chatThemes[$0] }
        let preset = override?.preset ?? themePreset
        let accent = override?.accentColorHex ?? accentColorHex ?? preset.defaultAccentHex
        let outgoingLight = override?.outgoingBubbleColorHex ?? outgoingBubbleColorHex ?? preset.defaultOutgoingBubbleHexLight
        let outgoingDark = override?.outgoingBubbleColorHex ?? outgoingBubbleColorHex ?? preset.defaultOutgoingBubbleHexDark
        let incomingLight = override?.incomingBubbleColorHex ?? incomingBubbleColorHex ?? preset.defaultIncomingBubbleHexLight
        let incomingDark = override?.incomingBubbleColorHex ?? incomingBubbleColorHex ?? preset.defaultIncomingBubbleHexDark
        let wallpaper = override?.wallpaper ?? defaultWallpaper
        let customPath = override?.customWallpaperPath ?? customWallpaperPath
        let opacity = override?.wallpaperOpacity ?? wallpaperOpacity
        let blur = override?.wallpaperBlur ?? wallpaperBlur

        return ResolvedChatTheme(
            preset: preset,
            accentColorHex: accent,
            outgoingBubbleHexLight: outgoingLight,
            outgoingBubbleHexDark: outgoingDark,
            incomingBubbleHexLight: incomingLight,
            incomingBubbleHexDark: incomingDark,
            wallpaper: wallpaper,
            customWallpaperPath: customPath,
            wallpaperOpacity: opacity,
            wallpaperBlur: blur,
            isOverriddenForRoom: override != nil
        )
    }

    public func setChatTheme(_ override: ChatThemeOverride, for roomID: String) {
        guard AppLockGate.shared.canPerform(.settingsChange) else { return }
        let trimmed = roomID.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        chatThemes[trimmed] = override
        persistChatThemes()
    }

    public func resetChatTheme(for roomID: String) {
        guard AppLockGate.shared.canPerform(.settingsChange) else { return }
        chatThemes.removeValue(forKey: roomID)
        persistChatThemes()
    }

    public func resetAllChatThemes() {
        guard AppLockGate.shared.canPerform(.settingsChange) else { return }
        chatThemes.removeAll()
        persistChatThemes()
    }

    private func persistChatThemes() {
        if let encoded = try? JSONEncoder().encode(chatThemes) {
            defaults.set(encoded, forKey: Keys.chatThemes)
        }
    }

    /// Puts the saved app icon on the Dock; the app delegate calls it once, at launch (until then the Dock shows the
    /// bundle's icon). A custom image wins; one that can no longer be read falls back to the chosen variant. With no
    /// icon ever chosen, the bundle's icon stays.
    public func applySavedAppIcon() {
        if let path = customAppIconPath {
            do {
                try appIconApplier.applyCustomImage(at: path)
                return
            } catch {
                appIconApplier.apply(variant: selectedAppIcon)
                return
            }
        }
        if defaults.string(forKey: Keys.selectedAppIcon) != nil {
            appIconApplier.apply(variant: selectedAppIcon)
        }
    }

    /// The zoom level as a multiplier: 1.25 at 125%.
    public var zoomMultiplier: CGFloat { CGFloat(zoomPercent) / 100 }

    /// Message text size: the font size setting times the zoom level, to the half point.
    public var messageBodyPointSize: CGFloat { round(13.0 * fontSizeScale.multiplier * zoomMultiplier * 2) / 2 }

    public func zoomIn() {
        guard AppLockGate.shared.canPerform(.settingsChange) else { return }
        if let next = Self.zoomSteps.first(where: { $0 > zoomPercent }) {
            zoomPercent = next
        } else {
            zoomPercent = Self.zoomSteps.last ?? 150
        }
    }

    public func zoomOut() {
        guard AppLockGate.shared.canPerform(.settingsChange) else { return }
        if let prev = Self.zoomSteps.last(where: { $0 < zoomPercent }) {
            zoomPercent = prev
        } else {
            zoomPercent = Self.zoomSteps.first ?? 75
        }
    }

    public func resetZoom() {
        guard AppLockGate.shared.canPerform(.settingsChange) else { return }
        zoomPercent = 100
    }

    public func increaseFontSize() {
        guard AppLockGate.shared.canPerform(.settingsChange) else { return }
        let all = FontSizeScale.allCases
        if let idx = all.firstIndex(of: fontSizeScale), idx + 1 < all.count {
            fontSizeScale = all[idx + 1]
        }
    }

    public func decreaseFontSize() {
        guard AppLockGate.shared.canPerform(.settingsChange) else { return }
        let all = FontSizeScale.allCases
        if let idx = all.firstIndex(of: fontSizeScale), idx > 0 {
            fontSizeScale = all[idx - 1]
        }
    }

    public func resetFontSize() {
        guard AppLockGate.shared.canPerform(.settingsChange) else { return }
        fontSizeScale = .default
    }

    public func fireConfetti() {
        guard AppLockGate.shared.canPerform(.settingsChange) else { return }
        confettiTriggerCount += 1
    }

    @discardableResult
    public func attemptLoadCustomThemeFile(at url: URL) -> ThemeFileLoaderDisposition {
        guard AppLockGate.shared.canPerform(.settingsChange) else {
            return .unavailable(reason: themeFileLoader.unavailableReason)
        }
        let disposition = themeFileLoader.loadThemeFile(at: url)
        if case .unavailable(let reason) = disposition {
            lastThemeFileNotice = reason
        } else {
            lastThemeFileNotice = nil
        }
        return disposition
    }

    @discardableResult
    public func reloadCustomThemeFile() -> ThemeFileLoaderDisposition {
        guard AppLockGate.shared.canPerform(.settingsChange) else {
            return .unavailable(reason: themeFileLoader.unavailableReason)
        }
        let disposition = themeFileLoader.reload()
        if case .unavailable(let reason) = disposition {
            lastThemeFileNotice = reason
        } else {
            lastThemeFileNotice = nil
        }
        return disposition
    }

    nonisolated public static func redactedText(_ original: String, kind: RedactedTextKind = .name) -> String {
        let trimmed = original.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            switch kind {
            case .name: return "Person #000"
            case .chatTitle: return "Chat #000"
            case .handle: return "@user000"
            }
        }
        // FNV-1a 32-bit deterministic hash so pseudonyms never vary across runs or platforms.
        var hash: UInt32 = 2_166_136_261
        for byte in trimmed.utf8 {
            hash ^= UInt32(byte)
            hash &*= 16_777_619
        }
        let number = Int(hash % 900) + 100
        switch kind {
        case .name:
            return "Person #\(number)"
        case .chatTitle:
            return "Chat #\(number)"
        case .handle:
            return "@user\(number)"
        }
    }

    /// A bright, legible colour for a sender's name inside an incoming bubble: the same sender always gets the same one.
    /// Dark mode uses light pastel-bright tones on the neutral dark bubble, light mode uses deeper tones on the pale one;
    /// every entry keeps at least 4.5:1 contrast against its bubble (CourierThemeContrastTests).
    nonisolated public static func senderNameColorHex(for senderID: String, isDark: Bool) -> String {
        let darkPalette = [
            "#FF8A80", "#FFB454", "#E6D44F", "#7EE081",
            "#5FD7C8", "#6FC3FF", "#A9A4FF", "#F59BDC",
        ]
        let lightPalette = [
            "#C62828", "#A34A06", "#7A6000", "#2A722E",
            "#00796B", "#0B63B8", "#5646D6", "#B0268F",
        ]
        var hash: UInt32 = 2_166_136_261
        for byte in senderID.utf8 {
            hash ^= UInt32(byte)
            hash &*= 16_777_619
        }
        let index = Int(hash % UInt32(darkPalette.count))
        return isDark ? darkPalette[index] : lightPalette[index]
    }

    public static func participantBubbleColorHex(for senderID: String, isDark: Bool) -> String {
        let lightPalette = [
            "#DBEAFE", "#FCE7F3", "#D1FAE5", "#FEF3C7",
            "#EDE9FE", "#FFEDD5", "#E0F2FE", "#F3E8FF",
        ]
        let darkPalette = [
            "#1E3A8A", "#500724", "#064E3B", "#451A03",
            "#2E1065", "#431407", "#0C4A6E", "#3B0764",
        ]
        var hash: UInt32 = 2_166_136_261
        for byte in senderID.utf8 {
            hash ^= UInt32(byte)
            hash &*= 16_777_619
        }
        let index = Int(hash % UInt32(lightPalette.count))
        return isDark ? darkPalette[index] : lightPalette[index]
    }
}

/// Colour maths on `#RRGGBB` strings, for checking that bubble colours stay legible and clearly different.
public enum HexColorMetrics {
    public static func rgb(_ hex: String) -> (r: Double, g: Double, b: Double)? {
        var text = hex.trimmingCharacters(in: .whitespaces)
        if text.hasPrefix("#") { text.removeFirst() }
        guard text.count == 6, let value = UInt32(text, radix: 16) else { return nil }
        return (Double((value >> 16) & 0xFF) / 255, Double((value >> 8) & 0xFF) / 255, Double(value & 0xFF) / 255)
    }

    /// WCAG relative luminance, 0 (black) to 1 (white).
    public static func luminance(_ hex: String) -> Double {
        guard let c = rgb(hex) else { return 0 }
        func lin(_ v: Double) -> Double { v <= 0.03928 ? v / 12.92 : pow((v + 0.055) / 1.055, 2.4) }
        return 0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
    }

    /// WCAG contrast ratio between two colours, 1 to 21.
    public static func contrast(_ a: String, _ b: String) -> Double {
        let la = luminance(a), lb = luminance(b)
        return (max(la, lb) + 0.05) / (min(la, lb) + 0.05)
    }

    /// HSV saturation, 0 (grey) to 1 (fully vivid).
    public static func saturation(_ hex: String) -> Double {
        guard let c = rgb(hex) else { return 0 }
        let hi = max(c.r, c.g, c.b), lo = min(c.r, c.g, c.b)
        return hi == 0 ? 0 : (hi - lo) / hi
    }
}

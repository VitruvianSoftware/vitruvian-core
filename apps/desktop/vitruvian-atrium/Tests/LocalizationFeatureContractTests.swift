// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Vorssaint

import AppKit
import Carbon.HIToolbox
import Combine
import CoreAudio
import CoreGraphics
import Darwin
import Foundation
import ImageIO
import VMStatisticsCompat
import VitruvianAtriumCore
import VitruvianAtriumDesign
import VitruvianAtriumServices
import VitruvianAtriumUI

enum LocalizationFeatureContractTests {
    static func run(_ suite: TestSuite) {
        // MARK: Localization contracts
        //
        // Every field being present, free of em dashes and carrying the same
        // format arguments as English is checked for every language by
        // LocalizationTests; this file keeps the rules that check is blind to.

        let localizedStrings = LocalizationTests.languages
        // Quotation marks are part of looking native and each language has its
        // own. Checked against what the system itself ships on this Mac: French,
        // Russian and Ukrainian use the angled pair, German pairs a low opening mark with
        // a high closing one, and every other language here uses the curly
        // pair. Spanish, Italian, Portuguese and Turkish had picked up the
        // angled pair, which reads as a translation from somewhere else.
        // A label that says work is under way ends with the ellipsis character,
        // the way the system's own do, not with three periods. Earlier catalogs
        // differed on this, so it was not an intentional language choice.
        for (language, strings) in localizedStrings {
            let working = [strings.homebrewOperationPreparing, strings.homebrewOperationDownloading,
                           strings.homebrewOperationInstalling, strings.homebrewOperationUninstalling,
                           strings.homebrewOperationUpgrading, strings.homebrewOperationFinalizing,
                           strings.homebrewOperationRefreshing]
            suite.expect(working.allSatisfy { !$0.contains("...") && $0.contains("…") },
                   "work in progress ends with the ellipsis character in \(language.rawValue)")
        }
        for (language, strings) in localizedStrings {
            let values = Mirror(reflecting: strings).children.compactMap { $0.value as? String }
            let anglesUsed = values.contains { $0.contains("«") || $0.contains("»") }
            suite.expect(anglesUsed == (language == .fr || language == .ru || language == .uk),
                   "only French, Russian and Ukrainian quote with angled marks (\(language.rawValue))")
            let lowOpenUsed = values.contains { $0.contains("„") }
            suite.expect(lowOpenUsed == (language == .de || language == .sk),
                   "only German and Slovak open a quote with the low mark (\(language.rawValue))")
        }
        for (language, strings) in localizedStrings {
            let prefix = "localization \(language.rawValue)"
            // macOS records the app that was active when secure input turned
            // on, never the one holding it, so the switcher page gives the
            // typing pages' advice for the same state and offers that app in
            // the same words.
            let advice = { (text: String) -> String in
                text.components(separatedBy: CharacterSet(charactersIn: ".。"))
                    .map { $0.trimmingCharacters(in: .whitespaces) }
                    .last { !$0.isEmpty } ?? ""
            }
            suite.expect(!advice(strings.secureInputHeldFormat).isEmpty
                   && !advice(strings.secureInputUnattributed).isEmpty
                   && strings.secureInputSwitcherHeldFormat.contains(advice(strings.secureInputHeldFormat))
                   && strings.secureInputSwitcherUnattributed.contains(advice(strings.secureInputUnattributed)),
                   "\(prefix) switcher secure input captions give the typing captions' advice")
            if language == .enUS {
                let attribution = strings.secureInputHeldFormat.components(separatedBy: ", so ").first ?? ""
                suite.expect(attribution.contains("was the active app")
                       && strings.secureInputSwitcherHeldFormat.hasPrefix(attribution),
                       "the switcher page offers the recorded app as a lead, never as the holder")
            }
            suite.expect(strings.quickToolsTab == strings.launcherName,
                   "\(prefix) Quick panel keeps the same name in Settings")
            suite.expect(strings.dockPreviewBackgroundOpacityGlassCaption != strings.dockPreviewBackgroundOpacityCaption,
                   "\(prefix) Dock Preview background explains why Liquid Glass turns it off")
            suite.expect(strings.dockPreviewCurrentSpaceOnlyCaption != strings.switcherCurrentSpaceOnlyCaption,
                   "\(prefix) Dock Preview explains its own desktop scope")
            suite.expect(GlobalShortcutRole.switcher.title(strings) != strings.switcherSection,
                   "\(prefix) the cross-app switcher shortcut is named for apps, not after the window switcher")
            suite.expect(!ShortcutRecordingCaption.text(strings, canClear: false).isEmpty
                   && !ShortcutRecordingCaption.text(strings, canClear: false)
                       .contains(strings.shortcutDeleteHint),
                   "\(prefix) a field that cannot clear never promises that Delete clears")
            suite.expect(ShortcutRecordingCaption.text(strings, canClear: true)
                       .contains(strings.shortcutDeleteHint),
                   "\(prefix) a field that can clear says so")
            suite.expect(strings.shortcutPressKeys.count <= 16,
                   "\(prefix) the waiting cap stays short enough for the field")
            suite.expect(strings.discordIntroMessage.count <= 320,
                   "\(prefix) Discord introduction stays concise")
            suite.expect(strings.communityIntroMessage.count <= 320,
                   "\(prefix) community intro stays concise")
        }
        // macOS reads the permission prompts from Info.plist and, in each
        // language, from that language's InfoPlist.strings, both as tables of
        // keys and values. They are read here the same way.
        let infoPlist = ShippedResource.dictionary("Resources/Info.plist") ?? [:]
        let bundleLocalizations = infoPlist["CFBundleLocalizations"] as? [String] ?? []
        let organizerFolderPromptKeys = [
            "NSDesktopFolderUsageDescription", "NSDocumentsFolderUsageDescription",
            "NSNetworkVolumesUsageDescription", "NSRemovableVolumesUsageDescription",
        ]
        suite.expect(organizerFolderPromptKeys.allSatisfy {
                   !(infoPlist[$0] as? String ?? "").isEmpty
               },
               "the organizer declares every supported custom destination permission")
        let localizedInfoPlists = (try? FileManager.default.contentsOfDirectory(
            atPath: "Resources"))?.filter { $0.hasSuffix(".lproj") } ?? []
        // A prompt that a language leaves out, or leaves in English, reaches
        // someone who chose that language in English.
        for folder in localizedInfoPlists.sorted() {
            let table = ShippedResource.dictionary("Resources/\(folder)/InfoPlist.strings") ?? [:]
            func translates(_ key: String) -> Bool {
                let value = table[key] as? String ?? ""
                return !value.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                    && value != infoPlist[key] as? String
            }
            suite.expect(organizerFolderPromptKeys.allSatisfy(translates),
                   "every localization explains custom organizer folder access (\(folder))")
        }
        // What the bundle says it speaks and what it ships have to be the same
        // list: a language declared without its folder makes the system offer
        // the app in it and then show every permission prompt in English.
        let shippedFolders = Set(localizedInfoPlists.map {
            $0.replacingOccurrences(of: ".lproj", with: "")
        })
        let declared = Set(bundleLocalizations).subtracting(["en"])
        suite.expect(declared == shippedFolders,
               "the bundle ships a folder for every language it claims "
               + "(claimed only: \(declared.subtracting(shippedFolders).sorted()), "
               + "shipped only: \(shippedFolders.subtracting(declared).sorted()))")
        // The fan helper's launchd plist names the service the app connects
        // to and the helper listens on (FanControlIdentifiers), as its label,
        // its program and its Mach service.
        let releaseHelperID = FanControlIdentifiers.helperID
        let helperTemplatePath = "Resources/com.vitruviansoftware.vitruvian.fan-control.plist"
        let helperTemplate = ShippedResource.dictionary(helperTemplatePath) ?? [:]
        let templateLabel = helperTemplate["Label"] as? String
        let templateProgram = helperTemplate["BundleProgram"] as? String
        let templateServices = helperTemplate["MachServices"] as? [String: Bool]
        suite.expect(templateLabel == releaseHelperID
                     && templateProgram == "Contents/Library/LaunchServices/\(releaseHelperID)"
                     && templateServices == [releaseHelperID: true],
               "the helper template names the release service the app connects to")
        // The Developer build renames each of them so the two apps can run
        // side by side. A mention it missed would leave the Developer build
        // asking launchd for a service registered under the other name, and
        // fan control would just never answer. Its rename (build.sh) runs here
        // on a copy of the shipped plist, written out rather than copied: in
        // the test's runfiles the shipped file is a link into the checkout.
        let developerHelperID = "com.vitruviansoftware.vitruvian.dev.fan-control"
        let renameFolder = FileManager.default.temporaryDirectory
            .appendingPathComponent("vitru-helper-rename-\(UUID().uuidString)")
        let renamedPlist = renameFolder.appendingPathComponent("helper.plist")
        try? FileManager.default.createDirectory(at: renameFolder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: renameFolder) }
        let staged = (try? Data(contentsOf: URL(fileURLWithPath: helperTemplatePath)).write(to: renamedPlist)) != nil
        let rename = BoundedProcessRunner.run(
            "/bin/zsh",
            ["-c", #"source <(sed -n '/^rename_fan_helper() {$/,/^}$/p' build.sh) && rename_fan_helper "$1" "$2""#,
             "zsh", renamedPlist.path, developerHelperID],
            timeout: 10, maxOutputBytes: 4_096)
        let renamed = ShippedResource.dictionary(renamedPlist.path) ?? [:]
        suite.expect(staged && rename.status == 0,
               "the Developer build's rename runs on the shipped helper plist: "
               + String(decoding: rename.output, as: UTF8.self))
        let renamedLabel = renamed["Label"] as? String
        let renamedProgram = renamed["BundleProgram"] as? String
        let renamedServices = renamed["MachServices"] as? [String: Bool]
        suite.expect(renamedLabel == developerHelperID
                     && renamedProgram == "Contents/Library/LaunchServices/\(developerHelperID)"
                     && renamedServices == [developerHelperID: true],
               "the Developer build renames the helper's label, program and Mach service")
        let missedMentions = ShippedResource.strings(in: renamed).filter { $0.contains(releaseHelperID) }
        suite.expect(!renamed.isEmpty && missedMentions.isEmpty,
               "the Developer build leaves no mention of the release service in the helper plist (\(missedMentions))")
        // Every shortcut the app ships with is written to disk as a string and
        // read back on the next launch. One that does not survive the trip
        // would leave that feature with no shortcut at all, on a fresh install,
        // with nothing to show for it.
        let defaultShortcuts: [(String, GlobalShortcut)] = [
            ("cameraPreviewDefault", GlobalShortcut.cameraPreviewDefault),
            ("clipboardDefault", GlobalShortcut.clipboardDefault),
            ("colorPickerDefault", GlobalShortcut.colorPickerDefault),
            ("commandBarDefault", GlobalShortcut.commandBarDefault),
            ("finderRenameDefault", GlobalShortcut.finderRenameDefault),
            ("keepAwakeDefault", GlobalShortcut.keepAwakeDefault),
            ("micMuteDefault", GlobalShortcut.micMuteDefault),
            ("notchDefault", GlobalShortcut.notchDefault),
            ("pastePlainDefault", GlobalShortcut.pastePlainDefault),
            ("pointerNextDisplayDefault", GlobalShortcut.pointerNextDisplayDefault),
            ("quickLauncherDefault", GlobalShortcut.quickLauncherDefault),
            ("radialMenuDefault", GlobalShortcut.radialMenuDefault),
            ("scratchpadDefault", GlobalShortcut.scratchpadDefault),
            ("screenOCRDefault", GlobalShortcut.screenOCRDefault),
            ("screenRecorderDefault", GlobalShortcut.screenRecorderDefault),
            ("screenshotClipboardDefault", GlobalShortcut.screenshotClipboardDefault),
            ("screenshotDefault", GlobalShortcut.screenshotDefault),
            ("screenshotFullScreenDefault", GlobalShortcut.screenshotFullScreenDefault),
            ("screenshotLastCaptureDefault", GlobalShortcut.screenshotLastCaptureDefault),
            ("shelfDefault", GlobalShortcut.shelfDefault),
            ("snippetLibraryDefault", GlobalShortcut.snippetLibraryDefault),
            ("soundOutputSwitcherDefault", GlobalShortcut.soundOutputSwitcherDefault),
            ("switcherDefault", GlobalShortcut.switcherDefault),
            ("switcherWindowDefault", GlobalShortcut.switcherWindowDefault),
            ("windowDirectionalDefault", GlobalShortcut.windowDirectionalDefault),
            ("windowLayoutBottomDefault", GlobalShortcut.windowLayoutBottomDefault),
            ("windowLayoutBottomLeftDefault", GlobalShortcut.windowLayoutBottomLeftDefault),
            ("windowLayoutBottomRightDefault", GlobalShortcut.windowLayoutBottomRightDefault),
            ("windowLayoutCenterDefault", GlobalShortcut.windowLayoutCenterDefault),
            ("windowLayoutCenterThirdDefault", GlobalShortcut.windowLayoutCenterThirdDefault),
            ("windowLayoutLeftDefault", GlobalShortcut.windowLayoutLeftDefault),
            ("windowLayoutLeftThirdDefault", GlobalShortcut.windowLayoutLeftThirdDefault),
            ("windowLayoutLeftTwoThirdsDefault", GlobalShortcut.windowLayoutLeftTwoThirdsDefault),
            ("windowLayoutMaximizeDefault", GlobalShortcut.windowLayoutMaximizeDefault),
            ("windowLayoutNextDisplayDefault", GlobalShortcut.windowLayoutNextDisplayDefault),
            ("windowLayoutRestoreDefault", GlobalShortcut.windowLayoutRestoreDefault),
            ("windowLayoutRightDefault", GlobalShortcut.windowLayoutRightDefault),
            ("windowLayoutRightThirdDefault", GlobalShortcut.windowLayoutRightThirdDefault),
            ("windowLayoutRightTwoThirdsDefault", GlobalShortcut.windowLayoutRightTwoThirdsDefault),
            ("windowLayoutTopDefault", GlobalShortcut.windowLayoutTopDefault),
            ("windowLayoutTopLeftDefault", GlobalShortcut.windowLayoutTopLeftDefault),
            ("windowLayoutTopRightDefault", GlobalShortcut.windowLayoutTopRightDefault),
        ]
        var brokenShortcuts: [String] = []
        for (name, shortcut) in defaultShortcuts {
            guard let restored = GlobalShortcut(storageValue: shortcut.storageValue),
                  restored.storageValue == shortcut.storageValue else {
                brokenShortcuts.append(name)
                continue
            }
        }
        suite.expect(brokenShortcuts.isEmpty,
               "a default shortcut survives being written and read back (\(brokenShortcuts.joined(separator: ", ")))")
        // A restored backup is filtered by valueLooksRight, so a setting whose
        // own registered default fails that filter would be dropped on import
        // and come back at its factory value with nothing said. The app's own
        // defaults are the one set guaranteed to be valid, so they are the
        // honest fixture for it.
        var rejectedByOwnFilter: [String] = []
        for key in SettingsBackupSupport.exportKeys().sorted() {
            guard let value = Defaults.registeredDefaults[key] else { continue }
            if !SettingsBackupSupport.valueLooksRight(key, value) {
                rejectedByOwnFilter.append(key)
            }
        }
        suite.expect(rejectedByOwnFilter.isEmpty,
               "a restored backup keeps every setting the app itself ships (\(rejectedByOwnFilter.prefix(6).joined(separator: ", ")))")
    }
}

/// The app's resource files as macOS reads them: property lists (Info.plist,
/// the entitlements, the fan helper's launchd plist) and `.strings` tables,
/// parsed into keys and values, so that a check is never on their text.
enum ShippedResource {
    static func dictionary(_ path: String) -> [String: Any]? {
        guard let data = try? Data(contentsOf: URL(fileURLWithPath: path)) else { return nil }
        return (try? PropertyListSerialization.propertyList(from: data, format: nil)) as? [String: Any]
    }

    /// Every key and string value in a parsed property list, at any depth.
    static func strings(in value: Any) -> [String] {
        switch value {
        case let table as [String: Any]:
            return table.flatMap { [$0.key] + strings(in: $0.value) }
        case let list as [Any]:
            return list.flatMap { strings(in: $0) }
        case let text as String:
            return [text]
        default:
            return []
        }
    }
}

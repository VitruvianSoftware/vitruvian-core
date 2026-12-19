// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 VitruvianSoftware

import Foundation
import VitruvianAtriumCore
import VitruvianToolProtocol

/// The app's own words about tools from outside, in all fifteen languages.
/// A language that is missing does not compile. These checks hold what the
/// compiler cannot: that each text is there, is a translation, and fills its
/// format the way the English one does.
enum ExternalToolStringsTests {
    static func run(_ suite: TestSuite) {
        let english = FeatureStrings.externalTools(.enUS).all
        suite.expect(!english.isEmpty && Set(english.map(\.key)).count == english.count,
                     "every text the screens for tools from outside add is under its own name (\(english.count))")

        for language in AppLanguage.allCases {
            let texts = FeatureStrings.externalTools(language).all
            let blank = texts.filter { $0.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }.map(\.key)
            let dashed = texts.filter { $0.text.contains("\u{2014}") || $0.text.contains("...") }.map(\.key)
            suite.expect(texts.map(\.key) == english.map(\.key) && blank.isEmpty && dashed.isEmpty,
                         "every text about tools from outside is written, with no em-dash and no three periods, "
                             + "in \(language.rawValue) (\((blank + dashed).joined(separator: ", ")))")

            var misfilled: [String] = []
            for (base, mine) in zip(english, texts) where base.key.hasSuffix("Format") {
                let wanted = TestFormat.parse(base.text)
                if wanted == nil || wanted?.arguments.isEmpty == true
                    || wanted?.arguments != TestFormat.parse(mine.text)?.arguments {
                    misfilled.append(mine.key)
                }
            }
            suite.expect(misfilled.isEmpty,
                         "every format about tools from outside is filled the same way in \(language.rawValue) "
                             + "(\(misfilled.joined(separator: ", ")))")
            let stray = texts.filter { !$0.key.hasSuffix("Format") && $0.text.contains("%") }.map(\.key)
            suite.expect(stray.isEmpty,
                         "a text that is no format holds no percent sign in \(language.rawValue) "
                             + "(\(stray.joined(separator: ", ")))")

            guard language != .enUS else { continue }
            // The app's name is the same in every language.
            let names: Set = ["vitruvianSection"]
            let untranslated = zip(english, texts).filter { $0.text == $1.text && !names.contains($0.key) }.map(\.0.key)
            suite.expect(untranslated.isEmpty,
                         "no text about tools from outside is left in English in \(language.rawValue) "
                             + "(\(untranslated.joined(separator: ", ")))")
        }
        let strings = FeatureStrings.externalTools(.enUS)
        suite.expect(AppLanguage.allCases.allSatisfy {
                         FeatureStrings.externalTools($0).vitruvianSection == strings.vitruvianSection
                     },
                     "the heading of Vitruvian Atrium's own rows on an extension's settings sheet is the app's name, "
                         + "untranslated, in every language")
        // Which argument lands where, without pinning the English copy: the
        // per-language format check above cannot see a wrapper that hands its
        // arguments to the format in the wrong order.
        func names(_ text: String, _ first: String, before second: String) -> Bool {
            guard let one = text.range(of: first), let two = text.range(of: second) else { return false }
            return one.lowerBound < two.lowerBound
        }
        suite.expect(names(strings.updateVersions(agreed: "1.2.0", offered: "1.3.0"), "1.2.0", before: "1.3.0")
                         && names(strings.updateVersionsFromCatalog(agreed: "1.2.0", offered: "1.3.0"), "1.2.0", before: "1.3.0")
                         && names(strings.refusalTooBig(size: "256 MB", items: "10,000"), "256 MB", before: "10,000")
                         && [strings.agreeTitle("Deploys"), strings.stopped("Deploys"), strings.removeKeptTitle("Deploys"),
                             strings.removeUndeletedTitle("Deploys"), strings.installRefused("Deploys")]
                             .allSatisfy { $0.contains("Deploys") },
                     "a format is filled with what it is handed, in the order the sentence names it")
        let maxTree = ByteCountFormatter.string(fromByteCount: Int64(UILimits.maxTreeBytes), countStyle: .memory)
        suite.expect(names(strings.panelRefused("Vitruvian Speaker", .notWellFormed("blocks[76].id")),
                           "Vitruvian Speaker", before: "blocks[76].id")
                         && names(strings.panelRefused("Vitruvian Speaker", .tooLarge(bytes: 300_000)),
                                  "Vitruvian Speaker", before: maxTree),
                     "a refused page names the extension and why")
        let worded = Capability.allCases.compactMap(strings.use)
        suite.expect(!worded.isEmpty && Set(worded).count == worded.count,
                     "each service a tool from outside may list has its own plain words")
        suite.expect(strings.checkUpdates(1) == "1 update available" && strings.checkUpdates(3) == "3 updates available"
                         && FeatureStrings.externalTools(.ru).checkUpdates(12) == "Доступно обновлений: 12",
                     "the Extensions page's check says how many updates it found, one in the singular")
        let sameKind = AppLanguage.allCases.filter {
            let local = FeatureStrings.externalTools($0)
            return local.kindExtension == local.kindTool
        }
        suite.expect(sameKind.isEmpty,
                     "the two badges read differently in every language (\(sameKind.map(\.rawValue).joined(separator: ", ")))")
    }
}

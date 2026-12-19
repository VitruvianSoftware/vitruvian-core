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

import Foundation
import PilotToolCore
import XCTest

final class CompanionDesignerTests: XCTestCase {
    func testOfflineKeywordDesignerProducesRichVariedProfiles() {
        let owl = CompanionDesigner.designOffline(
            prompt: "a sleepy purple cosmic owl named Luna with golden stardust wings"
        )
        XCTAssertEqual(owl.mode, .living)
        XCTAssertEqual(owl.name, "Luna")
        XCTAssertEqual(owl.living?.silhouette, .owl)
        XCTAssertEqual(owl.living?.mouth, .beak)
        XCTAssertEqual(owl.living?.eyes, .starry)
        XCTAssertEqual(owl.living?.flair, .wings)
        XCTAssertEqual(owl.trailStyle, .sparkles)
        XCTAssertEqual(owl.palette.primary, CompanionPalette.cosmicPurple.primary)
        XCTAssertEqual(owl.palette.accent, CompanionPalette.solarGold.primary)
        XCTAssertFalse(owl.tone.isEmpty)

        let bot = CompanionDesigner.designOffline(
            prompt: "neon cyber robot named Byte wearing headphones"
        )
        XCTAssertEqual(bot.name, "Byte")
        XCTAssertEqual(bot.living?.silhouette, .robot)
        XCTAssertEqual(bot.living?.eyes, .visor)
        XCTAssertEqual(bot.living?.mouth, .visor)
        XCTAssertEqual(bot.living?.headgear, .headphones)
        XCTAssertEqual(bot.trailStyle, .neon)

        let dragon = CompanionDesigner.designOffline(
            prompt: "tiny emerald dragon with horns and flame"
        )
        XCTAssertEqual(dragon.name, CompanionProfile.defaultName)
        XCTAssertEqual(dragon.living?.silhouette, .dragon)
        XCTAssertEqual(dragon.living?.headgear, .horns)
        XCTAssertEqual(dragon.living?.flair, .flame)
        XCTAssertEqual(dragon.trailStyle, .embers)
        XCTAssertEqual(dragon.palette.primary, CompanionPalette.mintPlush.primary)

        let customHexFox = CompanionDesigner.designOffline(
            prompt: "clever #33AAFF fox called 'Sir Kitsune' with glasses and scarf"
        )
        XCTAssertEqual(customHexFox.name, "Sir Kitsune")
        XCTAssertEqual(customHexFox.living?.silhouette, .fox)
        XCTAssertEqual(customHexFox.palette.primary, "#33AAFF")
        XCTAssertEqual(customHexFox.living?.flair, .glasses)

        let pirateGhost = CompanionDesigner.designOffline(
            prompt: "pirate ghost with a wizard hat"
        )
        XCTAssertEqual(pirateGhost.living?.silhouette, .ghost)
        XCTAssertEqual(pirateGhost.living?.headgear, .wizardHat)
        XCTAssertTrue(pirateGhost.tone.lowercased().contains("pirate"))
    }

    func testOfflineVariationExploresFreshAlternativesWhileHonoringExplicitTraits() {
        let v0 = CompanionDesigner.designOffline(prompt: "cute purple owl", variation: 0)
        let v1 = CompanionDesigner.designOffline(prompt: "cute purple owl", variation: 1)
        let v2 = CompanionDesigner.designOffline(prompt: "cute purple owl", variation: 2)

        XCTAssertEqual(v0.living?.silhouette, .owl)
        XCTAssertEqual(v1.living?.silhouette, .owl)
        XCTAssertEqual(v2.living?.silhouette, .owl)
        XCTAssertNotEqual(v0, v1)
        XCTAssertNotEqual(v1, v2)
    }

    func testExtractJSONHandlesRawMarkdownFencesAndThinkTags() {
        let fenced = """
        <think>Thinking about a great owl design with {nested} thoughts.</think>
        Sure! Here is your companion:
        ```json
        {
          "name": "Luna",
          "tone": "Warm {and} playful.",
          "palette": {
            "primary": "#7C5CFF",
            "highlight": "#C4B5FD",
            "shadow": "#3B1D8F",
            "accent": "#FBBF24",
            "trail": "#A78BFA"
          },
          "living": {
            "silhouette": "owl",
            "eyes": "starry",
            "mouth": "beak",
            "headgear": "halo",
            "flair": "wings"
          },
          "trailStyle": "sparkles"
        }
        ```
        Enjoy!
        """

        let parsed = CompanionDesigner.parseSynthesizedProfile(from: fenced, originalPrompt: "purple owl named Luna")
        XCTAssertNotNil(parsed)
        XCTAssertEqual(parsed?.name, "Luna")
        XCTAssertEqual(parsed?.living?.silhouette, .owl)
        XCTAssertEqual(parsed?.living?.headgear, .halo)
        XCTAssertEqual(parsed?.palette.primary, "#7C5CFF")
    }

    func testCascadePrefersAppleIntelligenceThenConfiguredModelThenOffline() async {
        // 1. Apple Intelligence wins when enabled and returning valid JSON.
        let aiJSON = """
        {"name":"Nova","tone":"Bright and concise.","living":{"silhouette":"star","eyes":"starry","mouth":"smile","headgear":"halo","flair":"sparkles"},"trailStyle":"sparkles"}
        """
        let modelCounter = CounterBox()
        let designerAI = CompanionDesigner(
            enableAppleIntelligence: true,
            llmHandler: { _, _ in
                modelCounter.increment()
                return "{}"
            },
            appleIntelligenceHandler: { _, _ in aiJSON }
        )
        let resAI = await designerAI.synthesize(prompt: "golden star named Nova")
        XCTAssertEqual(resAI.source, .appleIntelligence)
        XCTAssertEqual(resAI.profile.name, "Nova")
        XCTAssertEqual(resAI.profile.living?.silhouette, .star)
        XCTAssertEqual(modelCounter.value, 0, "Configured model must not be called when Apple Intelligence succeeds")

        // 2. Falls through to configured model when Apple Intelligence fails or returns non-JSON.
        let modelJSON = """
        ```json
        {"name":"Cobalt","tone":"Sharp and calm.","palette":{"primary":"#2563EB","highlight":"#93C5FD","shadow":"#1E3A8A","accent":"#38BDF8","trail":"#60A5FA"},"living":{"silhouette":"robot","eyes":"visor","mouth":"visor","headgear":"antenna","flair":"cyberRings"},"trailStyle":"neon"}
        ```
        """
        let designerModel = CompanionDesigner(
            enableAppleIntelligence: true,
            llmHandler: { _, _ in modelJSON },
            appleIntelligenceHandler: { _, _ in "Sorry, I cannot comply." }
        )
        let resModel = await designerModel.synthesize(prompt: "blue robot")
        XCTAssertEqual(resModel.source, .configuredModel)
        XCTAssertEqual(resModel.profile.name, "Cobalt")
        XCTAssertEqual(resModel.profile.living?.silhouette, .robot)
        XCTAssertEqual(resModel.profile.palette.primary, "#2563EB")

        // 3. Falls through to deterministic offline designer when both fail.
        let designerOffline = CompanionDesigner(
            enableAppleIntelligence: false,
            llmHandler: { _, _ in throw NSError(domain: "test", code: 1) }
        )
        let resOffline = await designerOffline.synthesize(prompt: "cute mint plush named Mochi with a crown")
        XCTAssertEqual(resOffline.source, .offline)
        XCTAssertEqual(resOffline.profile.name, "Mochi")
        XCTAssertEqual(resOffline.profile.living?.silhouette, .plush)
        XCTAssertEqual(resOffline.profile.living?.headgear, .crown)
    }

    func testStickerImagePromptIsCleanAndIsolated() {
        let prompt = CompanionDesigner.stickerImagePrompt(for: "a tiny purple owl\nwith golden wings")
        XCTAssertTrue(prompt.contains("a tiny purple owl with golden wings"))
        XCTAssertTrue(prompt.contains("transparent"))
        XCTAssertTrue(prompt.contains("no text, no watermark, no frame"))
        XCTAssertFalse(prompt.contains("\n"))
    }
}

private final class CounterBox: @unchecked Sendable {
    private let lock = NSLock()
    private var count = 0
    func increment() {
        lock.lock()
        count += 1
        lock.unlock()
    }
    var value: Int {
        lock.lock()
        defer { lock.unlock() }
        return count
    }
}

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

import PilotToolCore
import XCTest

final class CompanionIntentTests: XCTestCase {
    func testCustomizePromptsMatchAndExtractCleanDescriptions() {
        let cases: [(String, String)] = [
            ("customize your companion to a sleepy purple cosmic owl named Luna", "a sleepy purple cosmic owl named Luna"),
            ("Customize my companion as a neon cyber fox!", "a neon cyber fox"),
            ("Hey Pilot, please change your look to a cozy mint plush with a crown.", "a cozy mint plush with a crown"),
            ("Can you change your avatar to a pixel robot named Byte?", "a pixel robot named Byte"),
            ("turn yourself into a tiny golden dragon with wings", "a tiny golden dragon with wings"),
            ("make your companion a glowing friendly ghost", "a glowing friendly ghost"),
            ("make yourself look like a starry wizard cat", "a starry wizard cat"),
            ("Pilot, change pilot’s appearance to a calm ocean droplet", "a calm ocean droplet"),
            ("New companion: royal owl wearing glasses", "royal owl wearing glasses"),
            ("design a companion named Spark with electric rings", "named Spark with electric rings"),
            ("become a cheerful red fox named Ember", "a cheerful red fox named Ember"),
            ("change your name to Luna", "named Luna"),
            ("rename yourself to Byte", "named Byte"),
            ("customize your companion to a fox in a wizard hat", "a fox in a wizard hat"),
        ]

        for (input, expected) in cases {
            XCTAssertEqual(
                CompanionIntent.classify(input),
                .customize(prompt: expected),
                "Expected customize intent for: \(input)"
            )
        }
    }

    func testResetPromptsMatchExplicitCompanionResets() {
        let inputs = [
            "reset your companion",
            "reset my companion",
            "reset companion",
            "reset your avatar",
            "reset your look",
            "reset pilot's appearance",
            "reset yourself",
            "go back to your default companion",
            "go back to the default avatar",
            "go back to your default look",
            "go back to the orange droplet",
            "switch back to default companion",
            "restore the default companion",
            "use the default avatar",
            "remove custom companion",
            "Hey Pilot, please reset your companion!",
        ]

        for input in inputs {
            XCTAssertEqual(
                CompanionIntent.classify(input),
                .reset,
                "Expected reset intent for: \(input)"
            )
        }
    }

    func testOrdinaryDesktopTasksNeverHijacked() {
        let screenTasks = [
            "",
            "   ",
            "open Chrome and draw a fox",
            "change my avatar in Slack",
            "change my avatar on GitHub to fox.png",
            "update my profile picture in Discord",
            "change the avatar in Figma",
            "click reset",
            "reset the form",
            "reset my password",
            "reset git branch",
            "reset filters in Linear",
            "reset my avatar in Slack to default",
            "open Settings and change the appearance to dark mode",
            "change the look of this slide in Keynote",
            "make this button look like a pill",
            "turn this document into a PDF",
            "turn the volume up",
            "search Google for purple owl avatar",
            "download a fox avatar from Unsplash",
            "ask Claude to customize my avatar",
            "rename the folder to Luna",
            "change my name in Zoom to James",
            "customize the toolbar in Finder",
            "customize my Chrome theme",
            "go back to Chrome",
            "go back to the previous page",
            "customize your companion",
        ]

        for task in screenTasks {
            XCTAssertEqual(
                CompanionIntent.classify(task),
                .none,
                "Ordinary screen task was wrongly intercepted: \(task)"
            )
        }
    }
}

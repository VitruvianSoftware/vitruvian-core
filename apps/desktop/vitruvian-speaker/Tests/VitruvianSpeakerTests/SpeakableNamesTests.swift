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
import Testing
@testable import VitruvianSpeakerCore

// Agents' replies are full of package names, versions, paths and model tags.
// Read as written, the AI voice mangles them ("vitruvian-slack-mcp@1.27.0"
// came out as "Vitruvian Slack MixP at one twenty seven. zero"), so the
// cleaned text says them the way a person would.

@Suite struct SpeakableNamesTests {
    private func said(_ text: String) -> String { SpeakableNames.rewrite(text) }

    @Test func aPinnedVersionIsSaidAsAVersion() {
        #expect(said("vitruvian-slack-mcp@1.27.0 is live") == "vitruvian slack MCP version 1.27.0 is live")
        #expect(said("pinned to ruff@v0.16.2.") == "pinned to ruff version 0.16.2.")
        #expect(said("Speaker v1.48.5 shipped") == "Speaker version 1.48.5 shipped")
        #expect(said("Released version v1.48.5 today.") == "Released version 1.48.5 today.")
        #expect(said("Released version (v1.48.5) today.") == "Released version (1.48.5) today.")
    }

    @Test func aScopedPackageIsSaidByItsName() {
        #expect(said("npm (@vitruviansoftware/opencode-vitruvian-orchestrator)")
                == "npm (opencode vitruvian orchestrator)")
    }

    @Test func aPathIsSaidByItsLastPart() {
        #expect(said("your marketplace (vitruviansoftware.dev/.claude-plugin/marketplace.json).")
                == "your marketplace (marketplace.json).")
        #expect(said("edit apps/desktop/vitruvian-speaker/README.md now") == "edit README.md now")
        #expect(said("Edit src/my-lib/tests/a.test.ts") == "Edit a.test.ts")
        #expect(said("Edit apps/desktop/vitruvian-speaker/app.entitlements and apps/desktop/vitruvian-speaker/.gitignore.")
                == "Edit app.entitlements and .gitignore.")
    }

    // Found on 2026-12-07: a reply naming a scratchpad file read the whole
    // absolute path aloud, and the AI voice stuttered through it for 40
    // seconds. A path that starts at "/" or "~/" is unmistakably one, capitals
    // ("/Users/…") and an ID folder included.
    @Test func anAbsolutePathIsSaidByItsLastPart() {
        let scratch = "/private/tmp/claude-501/-Users-me-Workspace-my-project"
            + "/f09ced1e-cf22-419a-80cf-6e4c66bab984/scratchpad/claude_desktop_config.before-restore.json"
        #expect(said("I saved a copy of the file from before at \(scratch). Extension: gone.")
                == "I saved a copy of the file from before at claude_desktop_config.before-restore.json. Extension: gone.")
        #expect(said("edit ~/.claude/settings.json now") == "edit settings.json now")
        #expect(said("see (/Users/me/Library/Logs/speaker.log)") == "see (speaker.log)")
        #expect(said("config at /etc/nginx/nginx.conf.") == "config at nginx.conf.")
        // A long one too: scratchpad paths run past 200 characters.
        let long = "/private/tmp/" + String(repeating: "a-long-folder-name/", count: 12) + "notes.md"
        #expect(long.count > 200)
        #expect(said("wrote \(long)") == "wrote notes.md")
    }

    @Test func anAbsoluteFolderIsSaidByItsLastPart() {
        #expect(said("in /Users/me/Workspace/gh/my-project now")
                == "in my-project now")
        #expect(said("in /private/tmp/claude-501/f09ced1e-cf22-419a-80cf-6e4c66bab984/scratchpad/.")
                == "in scratchpad.")
        #expect(said("under ~/Workspace/gh/application, then") == "under application, then")
        #expect(said("in /private/tmp/scratchpad/ now") == "in scratchpad now")
    }

    // Found in review: a path with a space ("Application Support") was cut
    // at the space, and one over 400 bytes was read whole.
    @Test func anAbsolutePathWithSpacesOrGreatLengthIsSaidByItsLastPart() {
        #expect(said("saved to /Users/me/Library/Application Support/Claude/config.json now")
                == "saved to config.json now")
        // A lowercase word after a space is prose, never a folder: read whole.
        #expect(said("see /Users/me/Workspace/my project/notes.json.") == "see my project/notes.json.")
        #expect(said("see /Users/me/Workspace/My Project/notes.json.") == "see notes.json.")
        #expect(said("kept /Users/me/My Files/notes.json.bak here") == "kept notes.json.bak here")
        #expect(said("in ~/Library/Group Containers/team.app/data.sqlite, then") == "in data.sqlite, then")
        // Found in the second review: real Mac folder names.
        #expect(said("see ~/Library/Mobile Documents/com~apple~CloudDocs/notes/plan.md now") == "see plan.md now")
        #expect(said("open /Users/me/My Dir (old)/a.json now") == "open a.json now")
        #expect(said("open /Users/me/Pat's Notes/a.json now") == "open a.json now")
        #expect(said("see /Users/me/Résumé/cv.pdf now") == "see cv.pdf now")
        #expect(said("open /Users/me/Workspace/My Stuff/ now") == "open My Stuff now")
        // Found in the third review: a dot folder after a folder.
        #expect(said("x /Users/me/Dev/.config/settings.json now") == "x settings.json now")
        #expect(said("see ~/Workspace/My App/.github/workflows/ci.yaml.") == "see ci.yaml.")
        #expect(said("open /Users/me/Stuff/. now") == "open Stuff. now")
        // Found in the fourth review: possessive folders and long names
        // in letters that take more than one byte.
        #expect(said("see /Users/me/Dev/Parents’ Files/x.md now") == "see x.md now")
        #expect(said("see /Users/me/Dev/Dogs' Photos/x.md now") == "see x.md now")
        #expect(said("see /Users/me/\(String(repeating: "é", count: 70)) B/x.md now") == "see x.md now")
        #expect(said("see /Users/me/\(String(repeating: "日", count: 60)) 本/x.md now") == "see x.md now")
        // Found in the fifth review: a single-quoted path took in the
        // words after it once an apostrophe stopped ending a path.
        #expect(said("Copy '/Users/me/a.json' and then b/c.json now") == "Copy 'a.json' and then b/c.json now")
        #expect(said("Copy ‘/Users/me/a.json’ and then b/c.json now") == "Copy ‘a.json’ and then b/c.json now")
        #expect(said("Copy /Users/me/a.json’ and then b/c.json now") == "Copy a.json’ and then b/c.json now")
        #expect(said("Open '/Users/me/My Dir' and then b/c.json now") == "Open '/Users/me/My Dir' and then b/c.json now")
        // Inside single quotes an apostrophe and a space close the quote:
        // a possessive folder there is not shortened, but no word is lost.
        #expect(said("Open ‘/Users/me/Dev/Parents’ Files/x.md’ now").contains("Files/x.md’ now"))
        // Found in the sixth review: words between a path and a later slash
        // were dropped. A path must never take in prose.
        for text in [
            "I went to /Users/me/Dev and then updated the spec/plan.md",
            "Look in /Users/me/Dev and then b/c.json",
            "open /Users/me/Dev/README and then b/c.json",
            "I'm at /Users/me/Dev and then it's a/b.json",
            "the file /Users/me/Dev/Dogs’ Photos and then b/c.json now",
            "open /Users/me/Dev and then/file.txt now",
            "see /Users/me/x.json and a/b.md",
        ] {
            #expect(said(text).contains("and then") || said(text).contains("and a/b.md"), "lost words: \(said(text))")
        }
        // The words after a path stay out of it.
        #expect(said("see /Users/me/x.json and a/b.md") == "see x.json and a/b.md")
        #expect(said("at /Users/me, and then go to a/b.json") == "at /Users/me, and then go to a/b.json")
        #expect(said("open (/Users/me/My Dir/a.json), then") == "open (a.json), then")
        let huge = "/private/tmp/" + String(repeating: "scratch-folder-name-x/", count: 21) + "notes.md"
        #expect(huge.utf8.count > 400)
        #expect(said("wrote \(huge).") == "wrote notes.md.")
    }

    @Test func aSlashWordThatIsNotAFilePathStaysAsWritten() {
        for text in [
            "run /plan now",
            "call /v1/speaker today",
            "GET /api/v1/users/profile",
            "GET /v1/speaker.json",
            "read /tmp/x.json",
            "ran /usr/bin/true and /opt/homebrew",
            "ran /usr/local/bin/gh",
            "in ~/Workspace/gh",
            "open https://github.com/Owner/Repo/blob/main/README.md",
            "a/b and /a//b.json",
            // Found in review: routes that start like a disk folder, and
            // routes ending in a file name.
            "open /home/settings/billing/plans now",
            "fetch /tmp/admin/users/42 here",
            "hit /var/reports/q3/summary here",
            "fetch /api/v2/reports/summary.json today",
            "GET /api/users/export.csv now",
            "see /Users/me/a and more",
        ] {
            #expect(said(text) == text, "rewrote: \(text)")
        }
    }

    @Test func aModelTagIsSaidInWords() {
        #expect(said("models: gemma4:e4b-it-q4_K_M and gemma4:26b")
                == "models: gemma4 e4b it q4 K M and gemma4 26b")
        #expect(said("image postgres:16 and nginx:latest") == "image postgres 16 and nginx:latest")
        #expect(said("Ports:8080 and ports:8080.") == "Ports 8080 and ports 8080.")
        #expect(said("Listening on api:8080 and mcp:3000.") == "Listening on API 8080 and MCP 3000.")
        #expect(said("Models: gemma4:26b: fast, postgres:16: ready.") == "Models: gemma4 26b: fast, postgres 16: ready.")
        #expect(said("Model llama-3-8b:q4_0 and gemma4:v1.2.") == "Model llama 3 8b q4 0 and gemma4 version 1.2.")
        #expect(said("the web_search tool") == "the web search tool")
        #expect(said("the web_search tool and q4_K_M.") == "the web search tool and q4 K M.")
    }

    @Test func anAmpersandIsSaidAsAnd() {
        #expect(said("Already live & set up") == "Already live and set up")
    }

    @Test func aScopedPackageWithAVersionIsSaidByItsName() {
        #expect(said("pin @types/node@22.1.0 now") == "pin node version 22.1.0 now")
        #expect(said("@scope/pkg@1.2 and @types/node@22.1.") == "pkg version 1.2 and node version 22.1.")
    }

    @Test func rewritingTwiceChangesNothingMore() {
        // The Stop hook cleans text twice; a second pass must not change it.
        for text in [
            "models: gemma4:e4b-it-q4_K_M and gemma4:api-v2",
            "vitruvian-slack-mcp@1.27.0 and @vitruviansoftware/opencode-vitruvian-orchestrator",
            "the mcp-server, web_search and q4_K_M",
            "edit apps/desktop/vitruvian-speaker/README.md",
            // Found in the seventh review.
            "Listening on api:8080 and mcp:3000.",
            "Model llama-3-8b:q4_0 and gemma4:v1.2.",
            "at /private/tmp/claude-501/-Users-me/f09ced1e-cf22-419a-80cf-6e4c66bab984/scratchpad/a_b.before-c.json.",
            "in /Users/me/Workspace/gh/vitruvian-core/ now",
        ] {
            #expect(said(said(text)) == said(text), "second pass changed: \(text)")
            if text.contains("/private/") || text.contains("/Users/") {
                #expect(!said(text).contains("/"), "path not shortened: \(text)")
            }
        }
    }

    @Test func cleaningTwiceChangesNothingMore() {
        // Found in the eighth review: names split across lines, and a slash a
        // stripped link leaves behind, changed on the second clean.
        for text in [
            "Already live &\nset up.",
            "GHCR /\nGitHub Releases.",
            "See https://example.com / GitHub now.",
            "Updated __init_subclass__, my_helper, and __class_getitem__.",
            "Released version\nv1.48.5 today.",
            "vitruvian-slack-mcp@\n1.27.0 and gemma4:api-v2",
        ] {
            let once = GoogleHomeClient.cleanForSpeech(text, length: .full)
            #expect(GoogleHomeClient.cleanForSpeech(once, length: .full) == once, "second clean changed: \(text)")
        }
        #expect(GoogleHomeClient.cleanForSpeech("Released version\nv1.48.5 today.", length: .full) == "Released version 1.48.5 today.")
        #expect(GoogleHomeClient.cleanForSpeech("Already live &\nset up.", length: .full) == "Already live and set up.")
        // The announcement that stuttered, through the whole clean.
        let flagged = "I saved a copy of the file from before at /private/tmp/claude-501/"
            + "-Users-me-Workspace-my-project/f09ced1e-cf22-419a-80cf-6e4c66bab984/"
            + "scratchpad/claude_desktop_config.before-restore.json. Extension: gone."
        let cleaned = GoogleHomeClient.cleanForSpeech(flagged, length: .full)
        #expect(!cleaned.contains("/"), "path still spoken: \(cleaned)")
        #expect(!cleaned.contains("f09ced1e"), "ID still spoken: \(cleaned)")
        #expect(GoogleHomeClient.cleanForSpeech(cleaned, length: .full) == cleaned)
    }

    @Test func aSpacedSlashIsAPauseNotDivide() {
        #expect(said("GHCR / GitHub Releases") == "GHCR, GitHub Releases")
    }

    @Test func lowercaseAcronymsAreSpelled() {
        #expect(said("the mcp server and cli") == "the MCP server and CLI")
        #expect(said("mcpserver stays") == "mcpserver stays")
        #expect(said("the mcp-server and agents-sdk") == "the MCP-server and agents-SDK")
        #expect(said("Use built-in-mcp and add-to-cli.") == "Use built-in-MCP and add-to-CLI.")
    }

    @Test func ordinaryWritingIsLeftAlone() {
        for text in [
            "TCP/IP read/write",
            "on 12/04/2026 at 10:45 PM",
            "pages 10-20 of 2026-12-04",
            "Live now: Official MCP Registry",
            "Speaker 1.48.5 is out.",
            // Found in review: writing that looks a little like code.
            "This costs $1.50/month.",
            "Node.js/TypeScript is our stack.",
            "Front-end/back-end developers ship it.",
            "Score is 10 / 2 = 5.",
            "Vote yes/no.",
            "Team handle @platform/infra pinged.",
            "uses @types/node",
            "Runs Mon-Fri, 9-5.",
            "We run well-known co-founder re-run checks.",
            "released on 2026-12-04 after COVID-19",
            "alongside VitruvianSoftware/vitruvian-code",
            "through mlx-audio",
            // Found in the second review.
            "Q1-Q2 plan",
            "Reminder:meeting at noon.",
            "Note:see the log.",
            // Found in the third review.
            "Q1-Q2-Q3 and Mon-Fri-Sat.",
            "Front-end/back-end/full-stack developers",
            "Save 20%/year on Pro.",
            "Protocol tls-v1.3",
            "Time 9:00-17:00.",
            // Found in the fourth review.
            "Available in the U.S./U.K. at 9 a.m./p.m.",
            "TypeScript/Node.js is our stack.",
            "Compare claude.ai/openai.com today.",
            // Found in the fifth review.
            "Stack is deno/node.js and react/vue.js.",
            "Compare chatgpt/claude.ai and vercel/fly.io.",
            "Price is 10/fl.oz. or 50/sq.ft. today.",
            "Supports .jpg/.png and .ts/.tsx files.",
            "Edit .yml/.yaml or .cjs/.mjs configs.",
            "SSH to james@192.168.1.50 or root@10.0.0.1.",
            "Use /plan or /swarm to start.",
            "see docs/setup.md and lib/a.ts.",
            // Found in the sixth review, and the shapes this round stopped rewriting.
            "Stack is bun/deno/node.js today.",
            "Units in/ft/sq.ft. and am/noon/p.m.",
            "Check GET /v1/speaker and /api/health.",
            "Offset UTC-08:00 and GMT-05:00.",
            "Ticket p1:urgent and s3:GetObject.",
            "lunch@12 or coffee@3?",
            "Deployed v2:tada:",
            "change .claude/kube-setup.sh",
            "ran /usr/bin/true",
            "Edit src/lib/a.test.ts",
            // Found in the seventh review.
            "Hours noon-2:30pm and midnight-6:00am and utc-08:00.",
            "Compare react-router/remix/next.js and in-lb/ft-lb/sq.ft.",
            "Bought 3@1.50 and lunch@12.30.",
            "Keep docs up-to-date for end-to-end and state-of-the-art tests.",
            "Edit src/my-lib/a.test.ts",
            // Found in the eighth review.
            "Hours noon-2:30PM and midnight-6:00AM.",
            "Deployed :tada: and :100: now.",
            // Found in the ninth review.
            "Join stand-up@9.30 or check-in@12.30.",
            "Meet for kick-off@10.30 or sync-up@2.30 or t-shirt@19.99.",
            "Supports .jpg/.png/.webp files and .ts/.tsx/.js modules and .yml/.yaml/.json configs.",
            "Hours noon-2:30p.m. and midnight-6:00a.m. and mon-9:00a.m.",
            "Hours mon-9:00-5pm and noon-2:30-4pm.",
            "Node.js/TypeScript/Go",
            "It costs $5 + tax.",
        ] {
            #expect(said(text) == text, "changed: \(text)")
        }
    }

    @Test func cleanForSpeechSaysTonightsMangledReplyInWords() {
        let reply = """
        Already live & set up: Official MCP Registry (vitruvian-slack-mcp@1.27.0 and \
        vitruvian-roborock-mcp@0.2.0), npm (@vitruviansoftware/opencode-vitruvian-orchestrator), \
        and your self-hosted marketplace (vitruviansoftware.dev/.claude-plugin/marketplace.json).
        """
        #expect(GoogleHomeClient.cleanForSpeech(reply, length: .full) == """
        Already live and set up: Official MCP Registry (vitruvian slack MCP version 1.27.0 and \
        vitruvian roborock MCP version 0.2.0), npm (opencode vitruvian orchestrator), \
        and your self-hosted marketplace (marketplace.json).
        """)
    }

    @Test func aVeryLongTokenIsRewrittenQuickly() {
        // Found in review: patterns that tried every start inside a long
        // token took seconds on 20,000 characters.
        let long = ["a.", "a-", "1.", "a:", "a_", "a/"].map { String(repeating: $0, count: 10_000) }
            + ["v" + String(repeating: "1.", count: 10_000) + "x", "a" + String(repeating: "1", count: 19_997) + ":!",
               "a" + String(repeating: ".", count: 19_999)]
        // Processor time, not the wall clock: a busy Mac that kept this
        // thread waiting for a core failed it at 0.55 s (`cpuTime`).
        for text in long {
            let unit = String(text.prefix(3))
            let took = cpuTime { _ = said(text) }
            #expect(took < .milliseconds(500), "slow on \(unit): \(took)")
        }
    }

    @Test func manyPathStartsAreRewrittenQuickly() {
        // Found in the second review: a pattern for spaced paths took time
        // growing with the square of the text (1.7 s on 20,000 characters).
        let texts = [
            "/Users/" + String(repeating: "a b/", count: 10_000) + "x",
            "~/" + String(repeating: "a b/", count: 10_000) + "x",
            String(repeating: "/Users/a b", count: 4_000),
            String(repeating: "/Users/a b/", count: 4_000) + "x.json",
            // Found in the third review: each start followed a long way.
            // Each ends in a name that is no file, so no start succeeds and
            // every one is followed as far as the limits allow.
            String(repeating: "(/Users/a/", count: 4_000) + "x",
            String(repeating: "(/Users/", count: 5_000) + "x",
            String(repeating: "(/Users/" + String(repeating: "a", count: 79) + "/", count: 450) + "x",
            String(repeating: "(/Users/a b c/", count: 3_000) + "x",
        ]
        // Counted, not timed, so a busy machine cannot fail it: the path
        // pass looks at no more than a fixed multiple of the bytes. (The
        // regex it replaced did about 2,500 times the bytes on these.)
        for text in texts {
            var steps = 0
            _ = SpeakableNames.shortenMacPaths(text, steps: &steps)
            #expect(steps <= 40 * text.utf8.count, "\(steps / text.utf8.count) steps a byte on \(text.prefix(12))")
        }
    }

    // Found on 2026-12-09 (flagged clips 832, 866 and 734): each of these
    // tokens sent the AI voice into babble until its part's length limit,
    // and the words after it were never said.

    @Test func aHomeFolderIsSaidAsYourFolder() {
        #expect(said("If you download both to ~/Downloads first, I can check.")
                == "If you download both to your Downloads folder first, I can check.")
        #expect(said("(or that it is in ~/Downloads) and") == "(or that it is in your Downloads folder) and")
        #expect(said("open ~/Desktop/ now") == "open your Desktop folder now")
        // Deeper paths keep the rules they had.
        #expect(said("in ~/Workspace/gh") == "in ~/Workspace/gh")
        #expect(said("edit ~/.claude/settings.json now") == "edit settings.json now")
    }

    @Test func anUnderscoredFileNameIsSaidWithSpaces() {
        #expect(said("signed Abrial_HRS1_Background_Check_Management_Representation_UNSIGNED.pdf, let me know")
                == "signed Abrial HRS1 Background Check Management Representation UNSIGNED.pdf, let me know")
        #expect(said("open ~/Downloads/Q4_Board_Deck.key now") == "open Q4 Board Deck.key now")
        // A name with more dots than its extension keeps its shape.
        #expect(said("saved claude_desktop_config.before-restore.json") == "saved claude_desktop_config.before-restore.json")
    }

    @Test func anEmailAddressIsSaidAsAPersonSaysIt() {
        #expect(said("Sent your reply to Greg (greg@constellationgrc.com, CC'ing louis@abrial.ai, with Nathan)")
                == "Sent your reply to Greg (greg at constellationgrc dot com, CC'ing louis at abrial dot ai, with Nathan)")
        #expect(said("mail first.last@example.co.uk today") == "mail first dot last at example dot co dot uk today")
        #expect(said("mail first_last@example.com") == "mail first underscore last at example dot com")
        // Not a version: the address is said whole.
        #expect(said("Email version v1.2@example.com and compare version v1.2/v1.3.")
                == "Email version v1 dot 2 at example dot com and compare version v1.2/v1.3.")
        // Emails that were once listed as left alone: never read as a
        // package or a version, now said as a person says them.
        #expect(said("mail james@example.com today") == "mail james at example dot com today")
        #expect(said("Email dev@42.works about it today.") == "Email dev at 42 dot works about it today.")
        #expect(said("mail admin@3d-print.com or admin@my-cool-site.com")
                == "mail admin at 3d-print dot com or admin at my cool site dot com")
        #expect(said("ops@v2-prod.io and admin@123-print.com") == "ops at v2-prod dot io and admin at 123-print dot com")
        // An IP address after "@" is no email.
        #expect(said("SSH to james@192.168.1.50 or root@10.0.0.1.") == "SSH to james@192.168.1.50 or root@10.0.0.1.")
    }

    @Test func aMenuPathIsSaidStepByStep() {
        #expect(said("export a copy via File > Print > Save as PDF before signing")
                == "export a copy via File, then Print, then Save as PDF before signing")
        #expect(said("Open Vitruvian Atrium -> Settings -> Extensions and update")
                == "Open Vitruvian Atrium, then Settings, then Extensions and update")
        #expect(said("Open Settings → Privacy now") == "Open Settings, then Privacy now")
        // Comparisons stay.
        #expect(said("when count > 5 and x->y") == "when count > 5 and x->y")
    }

    @Test func aKeyboardShortcutIsSaidInWords() {
        #expect(said("or press Shift + Cmd + A.") == "or press Shift Command A.")
        #expect(said("Save with Cmd + S (or File > Export).") == "Save with Command S (or File, then Export).")
        #expect(said("press Cmd+Opt+Esc or Ctrl + C") == "press Command Option Esc or Control C")
        #expect(said("hold ⌘ + ⇧ + 4") == "hold Command Shift 4")
        // "Opt" outside a shortcut is a word.
        #expect(said("Opt in to updates.") == "Opt in to updates.")
    }

    @Test func aLeadingEllipsisOnANameIsDropped() {
        #expect(said("if ...Signed.pdf is locked, use ...LS Executed.pdf instead.")
                == "if Signed.pdf is locked, use LS Executed.pdf instead.")
        #expect(said("or File > Export as PDF... to flatten") == "or File, then Export as PDF... to flatten")
        #expect(said("wait...what") == "wait...what")
    }

    @Test func roughNumbersFlagsAndCountsAreSaidInWords() {
        #expect(said("takes ~30 seconds in Preview") == "takes about 30 seconds in Preview")
        #expect(said("(~5 min)") == "(about 5 min)")
        #expect(said("Whenever you and/or Louis have signed") == "Whenever you and or Louis have signed")
        #expect(said("send-file in --help, and worktree --prune dry run")
                == "send-file in help, and worktree prune dry run")
        #expect(said("run it with --dry-run.") == "run it with dry-run.")
        #expect(said("(PR #6182, 19/19 post-merge checks)") == "(PR six one eight two, 19 of 19 post-merge checks)")
        #expect(said("12/40 tests passed") == "12 of 40 tests passed")
        #expect(said("an exact SHA-256 match and AES-256") == "an exact SHA 256 match and AES 256")
        // Dates, fractions and dashes stay.
        #expect(said("on 12/04/2026, 1/2 cup and 3/4 done, 10 -- 12") == "on 12/04/2026, 1/2 cup and 3/4 done, 10 -- 12")
        #expect(said("after COVID-19 and ~/Workspace/gh") == "after COVID-19 and ~/Workspace/gh")
    }

    @Test func aBundleIDIsSaidWithSpaces() {
        #expect(said("now points dev.vitruvian.remote to 0.1.77") == "now points dev vitruvian remote to 0.1.77")
        #expect(said("in com.apple.Safari, then") == "in com apple Safari, then")
        // Files and two-part names stay.
        #expect(said("edit tools.json and foo.test.ts on vitruviansoftware.dev")
                == "edit tools.json and foo.test.ts on vitruviansoftware.dev")
    }

    @Test func theFlaggedRepliesAreSaidInWordsAndSettle() {
        let replies = [
            "If you download both to ~/Downloads first, press Shift + Cmd + A (takes ~30 seconds) via File > Print > Save as PDF.",
            "Sent to Greg (greg@constellationgrc.com). Whenever you and/or Louis have signed Abrial_HRS1_Background_Check_Management_Representation_UNSIGNED.pdf, let me know.",
            "The signed catalog now points dev.vitruvian.remote to 0.1.77 (19/19 checks), SHA-256 match, --help OK. Open Atrium -> Settings.",
        ]
        for reply in replies {
            let once = GoogleHomeClient.cleanForSpeech(reply, length: .full)
            for token in ["~/", "_", "@", " > ", " -> ", "Cmd", "--", "/19", "SHA-", "dev.vitruvian", "and/or"] {
                #expect(!once.contains(token), "\(token) still in: \(once)")
            }
            #expect(GoogleHomeClient.cleanForSpeech(once, length: .full) == once, "second clean changed: \(once)")
        }
    }

    // Found on 2026-12-09 (clip 939): figures said wrong with no babble at
    // all. "#6277" came out as "six two seven six", another PR; "-34" as
    // "19 is 34"; "51.4s" as "514 seconds"; "94s/107s" lost the 107.
    @Test func prNumbersAreSaidAsNumbers() {
        #expect(said("6 PRs (#6269, #6270, #6271) landed, and the remaining 2 PRs (#6277 and #6294) await approval.")
                == "6 PRs (number six two six nine, number six two seven zero, number six two seven one) landed, "
                + "and the remaining 2 PRs (number six two seven seven and number six two nine four) await approval.")
        #expect(said("Merged PR #6182 and issue #12; see pull request #7.") == "Merged PR six one eight two and issue one two; see pull request seven.")
        // Once listed as left alone; now said digit by digit too.
        #expect(said("Approve PR #5896 on GitHub.") == "Approve PR five eight nine six on GitHub.")
        #expect(said("ranked #1 today") == "ranked number one today")
        // Not inside a word, an HTML entity, a channel name or a colour.
        #expect(said("C#7 and &#39; and #general and #6292abc") == "C#7 and &#39; and #general and #6292abc")
        #expect(said("set color #333 and background: #000000, fill=#123; issue #333") == "set color #333 and background: #000000, fill=#123; issue three three three")
        #expect(said("the page to #000 and #0a0, text #123456") == "the page to #000 and #0a0, text #123456")
        // Digits from other scripts are left as written, never a crash.
        #expect(said("Fixed in #٣٠١.") == "Fixed in #٣٠١.")
    }

    @Test func aSignedFigureIsSaidWithItsSign() {
        #expect(said("(#6271, -34 Go lines), -45 net lines, +162 lines of tests (-1.5%)")
                == "(number six two seven one, minus 34 Go lines), minus 45 net lines, plus 162 lines of tests (minus 1.5%)")
        #expect(said("-6 hubs; down -5% and up +2.5%") == "minus 6 hubs; down minus 5% and up plus 2.5%")
        // Ranges, dates, time zones, dashes and a command's options stay.
        #expect(said("pages 5-10 on 2026-12-09 at UTC-08:00, 10 -- 12, x-1 and a - 3")
                == "pages 5-10 on 2026-12-09 at UTC-08:00, 10 -- 12, x-1 and a - 3")
        #expect(said("The diff was -34 lines. Errors fell -12%, then +3.") == "The diff was minus 34 lines. Errors fell minus 12%, then plus 3.")
        #expect(said("run tail -20 app.log or head -n 5, then sort -k2, kill -9 1234, head -5 notes, ls -1 dir")
                == "run tail -20 app.log or head -n 5, then sort -k2, kill -9 1234, head -5 notes, ls -1 dir")
    }

    @Test func secondsAreSaidAsSeconds() {
        #expect(said("roughly halved from 94s/107s to 40s/53s") == "roughly halved from 94 and 107 seconds to 40 and 53 seconds")
        #expect(said("mean down 72.2s to 51.4s, 9s each, p99 120ms (94s / 107s wall)")
                == "mean down 72.2 seconds to 51.4 seconds, 9 seconds each, p99 120 milliseconds (94 and 107 seconds wall)")
        // A whole ten may be a decade or an age; versions and names stay.
        #expect(said("back in the 90s and 1990s, in her 40s, on 0.1.5s, x86s, an iPhone 15s") == "back in the 90s and 1990s, in her 40s, on 0.1.5s, x86s, an iPhone 15s")
    }

    @Test func aRepositoryOrPackageAfterASlashIsSaidAsWords() {
        #expect(said("from the public GitHub mirror (VitruvianSoftware/vitruvian-pagerduty-mcp), the job")
                == "from the public GitHub mirror (VitruvianSoftware/vitruvian pagerduty MCP), the job")
        #expect(said("shared packages/mcp-server (#6276)") == "shared packages/MCP-server (number six two seven six)")
        #expect(said("see anthropics/claude_code today") == "see anthropics/claude code today")
        // Pairs and lists stay.
        #expect(said("TCP/IP read/write bun/deno react-router/remix input/output") == "TCP/IP read/write bun/deno react-router/remix input/output")
    }

    @Test func theNumberDenseReplyIsSaidInWords() {
        // Clip 939's reply, cleaned: no "#", no sign or "s" on a figure, no
        // raw repository name is left, and cleaning again changes nothing.
        let reply = """
            6 PRs (`#6269`, `#6270`) have already landed green on `main`, and the remaining 2 PRs \
            ([#6277](https://github.com/o/r/pull/6277) and [#6294](https://github.com/o/r/pull/6294)) await your approval.
            - **CI batching:** extracted shared HTTP helpers ([#6269](https://github.com/o/r/pull/6269), -45 net lines), \
            shared `packages/mcp-server` ([#6276](https://github.com/o/r/pull/6276)), halved from 94s/107s to 40s/53s, mean 72.2s to 51.4s.
            """
        let once = GoogleHomeClient.cleanForSpeech(reply, length: .full)
        for token in ["#", "-45", "94s", "107s", "40s/", "72.2s", "51.4s", "mcp-server"] {
            #expect(!once.contains(token), "\(token) still in: \(once)")
        }
        #expect(once.contains("number six two seven seven and number six two nine four"))
        #expect(GoogleHomeClient.cleanForSpeech(once, length: .full) == once)
    }

    @Test func aSpelledOutNumberCountsAsWrittenForTheSpeechLength() {
        // Clip 939: spelling out nine PR numbers made the reply 190
        // characters longer, and its last paragraph no longer fitted the
        // "Full reply" length. The cap counts the number as it was written.
        let first = "Landed " + (6200..<6260).map { "#\($0)" }.joined(separator: ", ") + "."
        let second = "CI batching and deduplication: " + String(repeating: "more words here ", count: 60) + "done."
        #expect(first.count + 1 + second.count <= SpeechLength.full.maxCharacters)
        let once = GoogleHomeClient.cleanForSpeech(first + " " + second, length: .full)
        #expect(once.count > SpeechLength.full.maxCharacters)
        #expect(once.hasSuffix("more words here done."))
        #expect(GoogleHomeClient.cleanForSpeech(once, length: .full) == once)
        // Ordinary words that happen to be digit names count as they are.
        let prose = String(repeating: "one two ", count: 400) + "done."
        #expect(GoogleHomeClient.cleanForSpeech(prose, length: .full).count <= SpeechLength.full.maxCharacters)
    }

    @Test func inlineCodeIsSaidInWordsToo() {
        // A Bazel label is said by its package and target (`SayableStrings`).
        #expect(GoogleHomeClient.cleanForSpeech("Run `bazel run //tools/git:push` first.", length: .full)
                == "Run bazel run git push first.")
    }
}

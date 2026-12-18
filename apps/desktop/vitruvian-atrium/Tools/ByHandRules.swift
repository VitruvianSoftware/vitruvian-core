// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 VitruvianSoftware

import Foundation

/// The choices `Tools/ByHand.swift` makes before it presses anything in the
/// running app, as plain functions over text so the unit tests can hold
/// them. Each one is a lesson from doing the checks by hand on 2026-10-12.
/// Nothing here touches the app.
enum ByHandRules {
    /// A control's two names, as the Accessibility API gives them.
    struct Names: Equatable {
        var title: String
        var description: String

        init(title: String = "", description: String = "") {
            self.title = title
            self.description = description
        }
    }

    /// One entry macOS lists for the app: its process id, and whether a
    /// program is running behind it.
    struct Listed: Equatable {
        var pid: Int32
        var hasProgram: Bool
        var isTerminated: Bool = false
        /// Whether the program is the bundle's own, in its Contents/MacOS.
        var isBundleProgram: Bool = true
    }

    /// Which of the entries macOS lists under the app's bundle id is the app
    /// that runs. After the app updated itself into a bundle of a new name
    /// (3.89.0 to 3.90.1, on 2026-11-12) macOS kept an entry for it with no
    /// program behind it, listed first and marked as the app in front, so
    /// taking the first entry found no windows and no menu. And each
    /// extension's `tool` the app starts is listed under the app's bundle id
    /// and bundle too, with its own program (`Tools/<id>/bin/tool`), often
    /// before the app (seen 2026-11-15 on 3.99.0): taking it found no
    /// Settings window and no "Settings…". So the app's own program wins,
    /// and only without one does any running program do.
    static func running(among listed: [Listed]) -> Int? {
        let alive = { (l: Listed) in l.pid > 0 && l.hasProgram && !l.isTerminated }
        return listed.firstIndex { alive($0) && $0.isBundleProgram } ?? listed.firstIndex(where: alive)
    }

    /// Whether a program is its bundle's own: inside the bundle's
    /// Contents/MacOS folder, not a helper the app started from elsewhere.
    static func isBundleProgram(executable: String?, bundle: String?) -> Bool {
        guard let executable, let bundle, !bundle.isEmpty else { return false }
        let macOS = (bundle.hasSuffix("/") ? bundle : bundle + "/") + "Contents/MacOS/"
        return executable.hasPrefix(macOS)
    }

    /// What a control is called on a page: its value, else its title, else
    /// its description. SwiftUI gives some buttons only a description:
    /// Extensions' "Add from Folder…" (3.99.0) has no title or value, so a
    /// label without the description never found the page.
    static func label(value: String, title: String, description: String) -> String {
        if !value.isEmpty { return value }
        if !title.isEmpty { return title }
        return description
    }

    /// Which control to press for a name: one whose title or description IS
    /// the name, and of several the last, because a sheet's controls come
    /// after its window's. Never one that merely contains the name: a loose
    /// match for a button once turned an unrelated feature off.
    static func exact(_ wanted: String, among controls: [Names]) -> Int? {
        guard !wanted.isEmpty else { return nil }
        return controls.lastIndex { $0.title == wanted || $0.description == wanted }
    }

    /// Where the Extensions page starts among the controls of the Settings
    /// window, each by its value or else its title: at the page's title, the
    /// last control named `title` before its first `button`. The sidebar's
    /// row has the same name and comes earlier, so it is never taken. At the
    /// button when no title is before it; nil when the button is not there,
    /// so the page is not showing.
    static func pageStart(_ title: String, button: String, among labels: [String]) -> Int? {
        guard let at = labels.firstIndex(of: button) else { return nil }
        return labels[..<at].lastIndex(of: title) ?? at
    }

    /// The rows of the Extensions page that are one tool's. A row is labelled
    /// with the tool's name, then its badge, publisher and how it stands, joined
    /// by ". ", so the name is the whole label or everything before the
    /// first ". ". The caller presses a row only when exactly one is found.
    static func toolRows(_ name: String, among labels: [String]) -> [Int] {
        guard !name.isEmpty else { return [] }
        return labels.indices.filter { labels[$0] == name || labels[$0].hasPrefix(name + ". ") }
    }

    /// Where a command is in the command bar's results, counted from 0 at
    /// the top, or nil when the bar does not offer it. A result is described
    /// as its title, then ", " and what it is filed under. Return runs the
    /// TOP result, so the caller presses Down this many times first; the
    /// result that merely starts with the same words is not the command.
    static func resultRow(_ title: String, among descriptions: [String]) -> Int? {
        guard !title.isEmpty else { return nil }
        return descriptions.firstIndex { $0 == title || $0.hasPrefix(title + ", ") }
    }

    /// The app's short on-screen message, read as the text seen most often
    /// over a few looks: the message comes and goes, and other text is on
    /// screen with it. Each look is the texts on screen at one moment. The
    /// most seen first, at most `limit` of them; of two seen as often, the
    /// one seen first.
    static func mostSeen(in looks: [[String]], limit: Int = 3) -> [(text: String, times: Int)] {
        var times: [String: Int] = [:]
        var order: [String] = []
        for text in looks.joined() where !text.isEmpty {
            if times[text] == nil { order.append(text) }
            times[text, default: 0] += 1
        }
        let ranked = order.enumerated().sorted {
            let (a, b) = (times[$0.element] ?? 0, times[$1.element] ?? 0)
            return a != b ? a > b : $0.offset < $1.offset
        }
        return ranked.prefix(max(0, limit)).map { ($0.element, times[$0.element] ?? 0) }
    }

    /// What the app said to a press.
    enum PressAnswer: Equatable {
        case pressed
        /// The app did not answer in time (`kAXErrorCannotComplete`). A
        /// button that opens a folder picker, an alert or a sheet holds the
        /// app there, so the press that worked is answered like this. It
        /// counts as pressed; what appears next says whether it worked.
        case noAnswer
        case refused(Int32)

        var wasPressed: Bool {
            if case .refused = self { return false }
            return true
        }
    }

    static func answer(toPress error: Int32) -> PressAnswer {
        switch error {
        case 0: return .pressed
        case -25204: return .noAnswer
        default: return .refused(error)
        }
    }

    /// A control as the question "where is the keyboard?" sees it.
    struct Seen: Equatable {
        var role: String
        var isFocused: Bool

        init(_ role: String, _ isFocused: Bool) {
            self.role = role
            self.isFocused = isFocused
        }
    }

    /// The kinds of control a key acts on. Every cell and row of a list
    /// says it is focused too, by the hundred, and none is one of these.
    static let keyRoles: Set<String> = ["AXButton", "AXTextField", "AXTextArea", "AXCheckBox", "AXRadioButton",
                                        "AXPopUpButton", "AXSlider"]

    /// Which controls the keyboard is on, of all the app's in the order
    /// `dump` lists them: those a key acts on that say they are focused,
    /// and with a sheet open only the ones in the last sheet, because that
    /// is where a key goes.
    static func keyTargets(in controls: [Seen]) -> [Int] {
        let start = controls.lastIndex { $0.role == "AXSheet" } ?? 0
        return controls.indices.filter { $0 >= start && controls[$0].isFocused && keyRoles.contains(controls[$0].role) }
    }

    /// What writing into a field came to.
    enum Typed: Equatable {
        /// The field shows the text, and the button beside it, if any, is
        /// enabled.
        case taken
        /// The field does not show the text: it shows this.
        case notShown(String)
        /// The field shows the text but the button beside it, named this, is
        /// still disabled: the app's own copy of the text is still empty.
        case notTaken(button: String)
    }

    /// Whether the app took text written into a field. A SwiftUI field keeps
    /// its own copy of the text, and its submit button (a tool's `field` with
    /// a `submitTitle`, Pilot's Run) is enabled from that copy, not from what
    /// the field shows. On 2026-12-18 `set-value` made Pilot's task box show
    /// the task while Run stayed disabled: the field had changed under
    /// SwiftUI, which never heard of it. So the field showing the text is not
    /// enough; a button beside it that is still disabled says the app did not
    /// take it. Only a text with more than spaces is expected to enable one.
    static func typed(_ wanted: String, shows value: String,
                      buttonBeside: (name: String, isEnabled: Bool)?) -> Typed {
        guard value == wanted else { return .notShown(value) }
        if let buttonBeside, !buttonBeside.isEnabled,
           !wanted.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            return .notTaken(button: buttonBeside.name)
        }
        return .taken
    }

    /// The lines of a `dump` there after a step and not before it, in order,
    /// each once: what the step changed on screen. Empty when nothing did.
    static func appeared(before: [String], after: [String]) -> [String] {
        var seen = Set(before)
        return after.filter { seen.insert($0).inserted }
    }

    /// Where a submit stands, read from the field itself after Return.
    enum Sent: Equatable {
        /// The field no longer holds the text: the app took it away to send.
        case sent
        /// The text is still there and the button beside it, named this, is
        /// enabled: press it, once.
        case press(String)
        /// The text is still there and nothing is left to press.
        case stuck
        /// The field is gone: the panel was drawn again, and this command
        /// cannot tell what happened to the text.
        case gone
    }

    /// Whether Return sent the text, from what the field shows after it
    /// (nil when the field is gone) and the button beside it. Something on
    /// screen changing is not enough: on 2026-12-18, after Pilot's Mode or
    /// App was changed and its panel drawn again, Return sometimes did
    /// nothing while the redraw itself changed the window, so `submit`
    /// reported a task sent that sat in the box. Pressing Run then sent it.
    /// So the field is read: a text that is gone was sent; one still there
    /// with its button enabled gets the button pressed (`mayPress`, once);
    /// one still there otherwise was not sent.
    static func sent(_ wanted: String, shows value: String?,
                     buttonBeside: (name: String, isEnabled: Bool)?, mayPress: Bool) -> Sent {
        guard let value else { return .gone }
        guard value == wanted else { return .sent }
        if mayPress, let buttonBeside, buttonBeside.isEnabled { return .press(buttonBeside.name) }
        return .stuck
    }

    /// What was asked for on the command line.
    enum Command: Equatable {
        case windows
        case dump(from: Int, window: String?)
        case find(String, window: String?)
        case focused(window: String?)
        case press(String, window: String?)
        case select(Int, window: String?)
        case setValue(Int, String, window: String?)
        case focusField(Int, window: String?)
        case typeInto(Int, String, submit: Bool, window: String?)
        case choose(menu: String, item: String, window: String?)
        case scrollEnd(window: String?)
        case openSettings
        case page(String)
        case tools(lines: Int)
        case addTool(folder: String, agreeWith: String?)
        case removeTool(String, deleteData: Bool)
        case runCommand(String)
        case message
        case quit
        case launch
    }

    /// The app's own English words this command presses or looks for. The
    /// checks by hand are done with the app in English.
    enum Words {
        static let settingsWindow = "Vitruvian Atrium Settings"
        static let settingsMenuItem = "Settings…"
        static let quitMenuItem = "Quit Vitruvian Atrium"
        /// The Settings page of the tools from outside, and its title.
        static let extensionsPage = "Extensions"
        static let addTool = "Add from Folder…"
        static let agreeToAdd = "Add Tool"
        static let remove = "Remove"
        static let removeKeepingData = "Remove, Keep What It Saved"
        static let removeDeletingData = "Remove and Delete What It Saved"
        static let commandBarPage = "Command Bar"
        static let openCommandBar = "Open the bar now"
        /// The title of the folder picker's window.
        static let folderPicker = "Open"
    }

    static let usage = """
        by-hand: look at, and press, the controls of the running Vitruvian Atrium app
        from the shell, to do the checks by hand of
        docs/superpowers/specs/2026-10-10-vitruvian-external-tools-design.md.

          bazel run --config=macos-app //apps/desktop/vitruvian-atrium:by-hand -- [--bundle-id ID] <command>

        With --bundle-id it drives the running app with that bundle id instead,
        such as a test copy of another menu-bar app.

        It drives the app that is running, the person's own: say so before you
        start. It finds the app by its bundle id, needs the terminal it runs
        in to have Accessibility already, and never asks for, grants or
        changes a permission. The app must be in English.

        Look (changes nothing):
          windows                       the app's windows
          dump [--from N] [--window W]  every control: number, kind, names, value
          find TEXT [--window W]        the controls whose names or value hold TEXT
          focused [--window W]          the control the keyboard is on: a button,
                                        field, switch, pop-up or slider, and
                                        with a sheet open, one in the sheet
          message                       the short on-screen message, watched for 2 s

        Press one thing:
          press NAME [--window W]       the button or switch named exactly NAME;
                                        of several, the last: a sheet's come last
          select N [--window W]         select the row numbered N in `dump`
          set-value N VALUE [--window W]
                                        set control N to a number or a text
          focus-field N [--window W]    put the keyboard on field N of the last sheet
          type-into N TEXT [--window W] write TEXT into text field N of `dump`, in
                                        any window, so the app takes it as typed;
                                        no key is sent, no app is brought forward
          submit N TEXT [--window W]    type-into, then Return in that field; when
                                        the text is still there, press the button
                                        beside it; fail when it is still there
          choose MENU ITEM [--window W] open the pop-up described MENU, pick ITEM
          scroll-end [--window W]       scroll every list to its end

        Do one step of a check (these send keys, and only while Vitruvian Atrium is
        the app the keyboard is on):
          open-settings                 Settings…, from the app's menu
          page TITLE                    the Settings page with that sidebar title
          tools [--lines N]             the Extensions page, from its title: Add
                                        from Folder…, the Installed rows and
                                        the catalog's
          add-tool FOLDER [--agree | --agree-with BUTTON]
                                        Add from Folder…, pick FOLDER (its path is
                                        typed as it is, spaces and all), and
                                        leave the sheet open, saying where the
                                        keyboard is; with --agree press
                                        "Add Tool" on the sheet too
          remove-tool NAME [--delete-data]
                                        open the tool's row, Remove, and keep
                                        or delete what it saved
          run-command TITLE             open Settings on Command Bar, open the
                                        bar, type TITLE, move to the row that
                                        IS that command, Return, close the bar
          quit | launch                 quit the app from its menu; start it again

        W is part of a window's title. Exit status: 0 done; 1 not found, not
        offered, or the app refused; 2 Vitruvian Atrium is not running; 3 this
        terminal has no Accessibility; 64 the command line is wrong.
        """

    /// The app this command drives: Vitruvian Atrium unless the command line
    /// starts with `--bundle-id ID`, so the same command can drive a test copy
    /// of another menu-bar app (Vitruvian Code's click-through, 2026-11-23,
    /// runs a copy under its own bundle id, which the screen tools cannot see).
    /// Returns the bundle id and the words that are left. Nil when
    /// `--bundle-id` has no id after it.
    static let defaultBundleID = "com.vitruviansoftware.vitruvian"

    static func target(_ arguments: [String]) -> (bundleID: String, words: [String])? {
        guard arguments.first == "--bundle-id" else { return (defaultBundleID, arguments) }
        guard arguments.count >= 2, !arguments[1].isEmpty, !arguments[1].hasPrefix("--") else { return nil }
        return (arguments[1], Array(arguments.dropFirst(2)))
    }

    /// Reads the command line, without the program's own name. Nil when it
    /// is not one of the commands above, or has a word too many or too few.
    static func parse(_ arguments: [String]) -> Command? {
        var words = arguments
        guard !words.isEmpty else { return nil }
        let name = words.removeFirst()

        /// Takes `--flag VALUE` out of the words. Nil when it is not there;
        /// a flag with no value leaves a word behind, which fails the count.
        func value(of flag: String) -> String? {
            guard let at = words.firstIndex(of: flag), at + 1 < words.count else { return nil }
            defer { words.removeSubrange(at...at + 1) }
            return words[at + 1]
        }
        func has(_ flag: String) -> Bool {
            guard let at = words.firstIndex(of: flag) else { return false }
            words.remove(at: at)
            return true
        }
        /// The command, when exactly `count` plain words are left.
        func with(_ count: Int, _ make: ([String]) -> Command?) -> Command? {
            guard words.count == count, !words.contains(where: { $0.hasPrefix("--") }) else { return nil }
            return make(words)
        }

        switch name {
        case "windows": return with(0) { _ in .windows }
        case "dump":
            let from = value(of: "--from")
            let window = value(of: "--window")
            guard let start = Int(from ?? "0"), start >= 0 else { return nil }
            return with(0) { _ in .dump(from: start, window: window) }
        case "find":
            let window = value(of: "--window")
            return with(1) { .find($0[0], window: window) }
        case "focused":
            let window = value(of: "--window")
            return with(0) { _ in .focused(window: window) }
        case "press":
            let window = value(of: "--window")
            return with(1) { .press($0[0], window: window) }
        case "select":
            let window = value(of: "--window")
            return with(1) { words in Int(words[0]).map { Command.select($0, window: window) } }
        case "set-value":
            let window = value(of: "--window")
            return with(2) { words in Int(words[0]).map { Command.setValue($0, words[1], window: window) } }
        case "focus-field":
            let window = value(of: "--window")
            return with(1) { words in Int(words[0]).map { Command.focusField($0, window: window) } }
        case "type-into", "submit":
            let window = value(of: "--window")
            return with(2) { words in
                Int(words[0]).map { Command.typeInto($0, words[1], submit: name == "submit", window: window) }
            }
        case "choose":
            let window = value(of: "--window")
            return with(2) { .choose(menu: $0[0], item: $0[1], window: window) }
        case "scroll-end":
            let window = value(of: "--window")
            return with(0) { _ in .scrollEnd(window: window) }
        case "open-settings": return with(0) { _ in .openSettings }
        case "page": return with(1) { .page($0[0]) }
        case "tools":
            guard let lines = Int(value(of: "--lines") ?? "10"), lines > 0 else { return nil }
            return with(0) { _ in .tools(lines: lines) }
        case "add-tool":
            let named = value(of: "--agree-with")
            let agree = has("--agree")
            guard !(agree && named != nil) else { return nil }
            return with(1) { .addTool(folder: $0[0], agreeWith: named ?? (agree ? Words.agreeToAdd : nil)) }
        case "remove-tool":
            let delete = has("--delete-data")
            return with(1) { .removeTool($0[0], deleteData: delete) }
        case "run-command": return with(1) { .runCommand($0[0]) }
        case "message": return with(0) { _ in .message }
        case "quit": return with(0) { _ in .quit }
        case "launch": return with(0) { _ in .launch }
        default: return nil
        }
    }
}

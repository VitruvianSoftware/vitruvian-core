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

import XCTest

import VitruvianToolKit

/// A tool's link, made of two files: what the app will have sent, written
/// before the tool starts, and what the tool writes. A file never blocks,
/// and its end is the end of the link, so no test here can wait for long.
private final class Bench {
    let folder: URL
    private var sent = ""

    init() {
        folder = FileManager.default.temporaryDirectory
            .appendingPathComponent("vitruvian-tool-kit-\(UUID().uuidString)", isDirectory: true)
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    }

    deinit {
        try? FileManager.default.removeItem(at: folder)
    }

    /// One line the app sends.
    @discardableResult
    func app(_ line: String) -> Bench {
        sent += line + "\n"
        return self
    }

    /// `features` is what the app says it has, as JSON; nil is an app from
    /// before the field, which says nothing.
    func hello(versions: String = #"["1"]"#, features: String? = nil) -> Bench {
        let said = features.map { #","features":\#($0)"# } ?? ""
        return app(#"{"jsonrpc":"2.0","id":"hello","method":"initialize","params":{"protocolVersions":\#(versions),"language":"de-DE","dataFolder":"/tmp/kit-data"\#(said)}}"#)
    }

    func run(_ command: String, id: Int) -> Bench {
        app(#"{"jsonrpc":"2.0","id":\#(id),"method":"command/run","params":{"command":"\#(command)"}}"#)
    }

    func goodbye() -> Bench {
        app(#"{"jsonrpc":"2.0","method":"shutdown"}"#)
    }

    /// Makes the tool over the two files. `build` adds its commands.
    func tool(_ build: (Tool) -> Void = { _ in }) throws -> Tool {
        let input = folder.appendingPathComponent("from-app")
        let output = folder.appendingPathComponent("to-app")
        try Data(sent.utf8).write(to: input)
        try Data().write(to: output)
        let tool = Tool(version: "9.9.9", input: try FileHandle(forReadingFrom: input),
                        output: try FileHandle(forWritingTo: output))
        build(tool)
        return tool
    }

    /// What the tool wrote, a message a line.
    func written() throws -> [RPCMessage] {
        let text = try String(contentsOf: folder.appendingPathComponent("to-app"), encoding: .utf8)
        return try text.split(separator: "\n").map { try LineFraming.message(from: Data($0.utf8)) }
    }
}

final class ToolTests: XCTestCase {
    private let done = JSONValue.object([:])

    func testEveryRequestAToolMaySendHasAType() {
        let wanted = ToolMethod.allCases.filter { $0.sender == .tool && $0.isAnswered }
        XCTAssertEqual(Set(AppRequests.methods), Set(wanted))
        XCTAssertEqual(AppRequests.methods.count, 14, "each request once")
    }

    func testHelloACommandAndGoodbye() throws {
        let bench = Bench().hello().run("hello", id: 2).goodbye()
        var ran = 0
        var seen: [String] = []
        let tool = try bench.tool { tool in
            tool.command("hello") { app in
                ran += 1
                seen = [app.language, app.dataFolder.path]
            }
        }
        XCTAssertEqual(tool.serve(), 0)
        XCTAssertEqual(ran, 1)
        XCTAssertEqual(seen, ["de-DE", "/tmp/kit-data"], "what the app said at hello is the handler's to read")
        XCTAssertEqual(try bench.written(), [
            .result(id: .string("hello"), value: .object(["protocolVersion": .string("1"),
                                                           "toolVersion": .string("9.9.9")])),
            .result(id: .number(2), value: done),
        ])
    }

    func testAHandlerCallsTheAppAndReadsTheAnswer() throws {
        let bench = Bench().hello().run("copy", id: 2)
            .app(#"{"jsonrpc":"2.0","id":1,"result":{"text":"from the clipboard"}}"#)
            .app(#"{"jsonrpc":"2.0","id":2,"result":{}}"#)
            .goodbye()
        var read: String?
        let tool = try bench.tool { tool in
            tool.command("copy") { app in
                read = try app.clipboardText()
                try app.showMessage("Read it", icon: "doc.on.clipboard")
            }
        }
        XCTAssertEqual(tool.serve(), 0)
        XCTAssertEqual(read, "from the clipboard")
        let written = try bench.written()
        XCTAssertEqual(written.count, 4)
        XCTAssertEqual(written[1], .request(id: .number(1), method: "clipboard/readText", params: done))
        XCTAssertEqual(written[2], .request(id: .number(2), method: "notify/hud",
                                            params: .object(["icon": .string("doc.on.clipboard"),
                                                             "message": .string("Read it")])))
        XCTAssertEqual(written[3], .result(id: .number(2), value: done), "the command is answered last")
    }

    func testAnAnswerToAnotherRequestIsNotTakenForThisOne() throws {
        // Two answers nobody waits for, as a call that gave up would leave
        // behind, come before the one the handler waits for.
        let bench = Bench().hello().run("copy", id: 2)
            .app(#"{"jsonrpc":"2.0","id":98,"error":{"code":-32004,"message":"not available right now"}}"#)
            .app(#"{"jsonrpc":"2.0","id":99,"result":{"text":"somebody else's"}}"#)
            .app(#"{"jsonrpc":"2.0","id":1,"result":{"text":"mine"}}"#)
            .goodbye()
        var read: String?
        let tool = try bench.tool { $0.command("copy") { read = try $0.clipboardText() } }
        XCTAssertEqual(tool.serve(), 0)
        XCTAssertEqual(read, "mine")
        XCTAssertEqual(try bench.written().last, .result(id: .number(2), value: done))
    }

    func testARefusalTheHandlerLetsThroughRefusesTheCommand() throws {
        let bench = Bench().hello().run("hello", id: 7)
            .app(#"{"jsonrpc":"2.0","id":1,"error":{"code":-32001,"message":"not listed in uses","data":{"service":"notify"}}}"#)
            .goodbye()
        let tool = try bench.tool { $0.command("hello") { try $0.showMessage("Hello") } }
        XCTAssertEqual(tool.serve(), 0)
        guard case .failure(let id, let error)? = try bench.written().last else { return XCTFail("no failure") }
        XCTAssertEqual(id, .number(7))
        XCTAssertEqual(error.code, -32010)
        XCTAssertEqual(error.data?["code"], .number(-32001), "the app's reason goes with it, for the log")
    }

    func testAHandlerMayCatchARefusalAndCarryOn() throws {
        let bench = Bench().hello().run("hello", id: 7)
            .app(#"{"jsonrpc":"2.0","id":1,"error":{"code":-32004,"message":"not available right now"}}"#)
            .goodbye()
        var why: RefusalCode?
        let tool = try bench.tool { tool in
            tool.command("hello") { app in
                do {
                    try app.beep()
                } catch let error as RPCErrorObject {
                    why = RefusalCode(error)
                }
            }
        }
        XCTAssertEqual(tool.serve(), 0)
        XCTAssertEqual(why, .unavailable)
        XCTAssertEqual(try bench.written().last, .result(id: .number(7), value: done))
    }

    func testACommandThatWillNotRunSaysWhy() throws {
        let bench = Bench().hello().run("hello", id: 3).run("missing", id: 4)
            .app(#"{"jsonrpc":"2.0","id":5,"method":"island/draw"}"#)
            .goodbye()
        let tool = try bench.tool { $0.command("hello") { _ in throw CommandRefused("nothing is selected") } }
        XCTAssertEqual(tool.serve(), 0)
        XCTAssertEqual(Array(try bench.written().dropFirst()), [
            .failure(id: .number(3), error: RPCErrorObject(code: -32010, message: "nothing is selected")),
            .failure(id: .number(4), error: RPCErrorObject(code: -32602, message: "no such command")),
            .failure(id: .number(5), error: RPCErrorObject(code: -32601, message: "method not found")),
        ])
    }

    func testWhatComesWhileAHandlerWaitsIsHandledAfterIt() throws {
        let bench = Bench().hello().run("first", id: 2)
            .app(#"{"jsonrpc":"2.0","method":"language/changed","params":{"language":"fr"}}"#)
            .run("second", id: 3)
            .app(#"{"jsonrpc":"2.0","id":1,"result":{}}"#)
            .app(#"{"jsonrpc":"2.0","id":2,"result":{}}"#)
            .goodbye()
        var order: [String] = []
        let tool = try bench.tool { tool in
            tool.command("first") { app in
                try app.beep()
                order.append("first in \(app.language)")
            }
            tool.command("second") { app in
                try app.beep()
                order.append("second in \(app.language)")
            }
        }
        XCTAssertEqual(tool.serve(), 0)
        XCTAssertEqual(order, ["first in de-DE", "second in fr"], "kept in the order it came")
        let answers = try bench.written().compactMap { message -> RPCID? in
            if case .result(let id, _) = message { return id }
            return nil
        }
        XCTAssertEqual(answers, [.string("hello"), .number(2), .number(3)])
    }

    func testGoodbyeWhileAHandlerWaitsEndsTheWait() throws {
        let bench = Bench().hello().run("hello", id: 2).goodbye()
        var thrown: AppUnreachable?
        let tool = try bench.tool { tool in
            tool.command("hello") { app in
                do {
                    try app.beep()
                } catch let error as AppUnreachable {
                    thrown = error
                    throw error
                }
            }
        }
        XCTAssertEqual(tool.serve(), 0)
        XCTAssertEqual(thrown, .linkClosed)
        guard case .failure(.number(2)?, let error)? = try bench.written().last else { return XCTFail("no failure") }
        XCTAssertEqual(error.code, -32010)
    }

    func testTheLinkEndingEndsTheWaitAndTheLoop() throws {
        let bench = Bench().hello().run("hello", id: 2)
        var thrown: AppUnreachable?
        let tool = try bench.tool { tool in
            tool.command("hello") { app in
                do {
                    try app.beep()
                } catch let error as AppUnreachable {
                    thrown = error
                }
            }
        }
        XCTAssertEqual(tool.serve(), 0, "the app going away is not the tool's failure")
        XCTAssertEqual(thrown, .linkClosed)
    }

    func testACallGivesUpWhenNoAnswerComes() throws {
        // A pipe, so that the link stays open with nothing on it.
        var ends: [Int32] = [0, 0]
        XCTAssertEqual(pipe(&ends), 0)
        let bench = Bench()
        let output = bench.folder.appendingPathComponent("to-app")
        try Data().write(to: output)
        let lines = #"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersions":["1"],"language":"en","dataFolder":"/tmp"}}"#
            + "\n" + #"{"jsonrpc":"2.0","id":2,"method":"command/run","params":{"command":"hello"}}"# + "\n"
        XCTAssertEqual(write(ends[1], lines, lines.utf8.count), lines.utf8.count)
        let tool = Tool(version: "1", input: FileHandle(fileDescriptor: ends[0], closeOnDealloc: true),
                        output: try FileHandle(forWritingTo: output))
        tool.answerSeconds = 0.05
        var thrown: AppUnreachable?
        tool.command("hello") { app in
            do {
                try app.beep()
            } catch let error as AppUnreachable {
                thrown = error
            }
            // The app goes away, which ends the loop.
            close(ends[1])
        }
        let started = Date()
        XCTAssertEqual(tool.serve(), 0)
        XCTAssertEqual(thrown, .noAnswer(seconds: 0.05))
        XCTAssertLessThan(Date().timeIntervalSince(started), 5)
    }

    func testTheNewestVersionBothSpeakIsPicked() throws {
        for (offered, picked) in [(#"["1","2"]"#, "2"), (#"["1"]"#, "1"), (#"["2","1"]"#, "2"), (#"["2","3"]"#, "2")] {
            let bench = Bench().hello(versions: offered).goodbye()
            XCTAssertEqual(try bench.tool().serve(), 0)
            XCTAssertEqual(try bench.written().first?.answer?["protocolVersion"], .string(picked), offered)
        }
    }

    func testAVersionTheToolDoesNotSpeakIsRefused() throws {
        let bench = Bench().hello(versions: #"["3"]"#).run("hello", id: 2).goodbye()
        var ran = false
        let tool = try bench.tool { $0.command("hello") { _ in ran = true } }
        XCTAssertEqual(tool.serve(), 0)
        XCTAssertFalse(ran)
        XCTAssertEqual(try bench.written(), [
            .failure(id: .string("hello"), error: RPCErrorObject(code: -32602,
                                                                  message: "this tool speaks protocols 1 and 2 only")),
            .failure(id: .number(2), error: RPCErrorObject(code: -32600, message: "initialize comes first")),
        ])
    }

    func testNoticesReachTheirHandlersAndTheToolsOwnAreWritten() throws {
        let bench = Bench().hello()
            .app("this line is not a message")
            .app(#"{"jsonrpc":"2.0","method":"preferences/changed","params":{"values":{"project":"web"}}}"#)
            .app(#"{"jsonrpc":"2.0","method":"language/changed","params":{"language":"ja"}}"#)
            .goodbye()
        var changed: [String: JSONValue] = [:]
        var language = ""
        let tool = try bench.tool { tool in
            tool.onStart = { app in
                app.setRunnable(["hello"])
                app.log("started")
            }
            tool.onPreferencesChanged = { _, values in changed = values }
            tool.onLanguageChanged = { app in language = app.language }
        }
        XCTAssertEqual(tool.serve(), 0)
        XCTAssertEqual(changed, ["project": .string("web")])
        XCTAssertEqual(language, "ja")
        XCTAssertEqual(Array(try bench.written().dropFirst()), [
            .notice(method: "commands/state", params: .object(["runnable": .array([.string("hello")])])),
            .notice(method: "log", params: .object(["message": .string("started")])),
        ], "after the answer to initialize, never before it")
    }

    #if canImport(ObjectiveC)
    func testServeDrainsAutoreleasePoolBetweenTurns() throws {
        let bench = Bench().hello().run("first", id: 2).run("second", id: 3).goodbye()
        weak var weakProbe: NSObject?
        var releasedBeforeNextTurn: Bool?
        let tool = try bench.tool { tool in
            tool.command("first") { _ in
                let probe = NSObject()
                weakProbe = probe
                _ = Unmanaged.passRetained(probe).autorelease()
            }
            tool.command("second") { _ in
                releasedBeforeNextTurn = (weakProbe == nil)
            }
        }
        // Run on a dedicated Thread without an outer XCTest autoreleasepool
        // so only `Tool.serve()`'s own pool can drain `probe` before `second`.
        let done = DispatchSemaphore(value: 0)
        var exitCode: Int32 = -1
        let thread = Thread {
            exitCode = tool.serve()
            done.signal()
        }
        thread.start()
        XCTAssertEqual(done.wait(timeout: .now() + 5), .success)
        XCTAssertEqual(exitCode, 0)
        XCTAssertEqual(releasedBeforeNextTurn, true)
    }
    #endif
}

extension RPCMessage {
    /// A result's value; nil for anything else.
    var answer: JSONValue? {
        if case .result(_, let value) = self { return value }
        return nil
    }
}

/// A tool that draws: its panels opened, acted in, rendered to and closed,
/// and a web panel's calls, against the same link of two files.
final class PanelTests: XCTestCase {
    private let done = JSONValue.object([:])

    private func open(_ panel: String, id: Int) -> String {
        #"{"jsonrpc":"2.0","id":\#(id),"method":"ui/open","params":{"panel":"\#(panel)"}}"#
    }

    private func tap(_ panel: String, _ block: String, id: Int) -> String {
        #"{"jsonrpc":"2.0","id":\#(id),"method":"ui/event","params":{"panel":"\#(panel)","block":"\#(block)","event":"tap"}}"#
    }

    private func tree(_ message: RPCMessage?) -> JSONValue? {
        if case .result(_, let value)? = message { return value["tree"] }
        return nil
    }

    func testAPanelIsOpenedActedInAndClosed() throws {
        let bench = Bench().hello(versions: #"["1","2"]"#)
            .app(open("counter", id: 2))
            .app(tap("counter", "add", id: 3))
            .app(tap("counter", "nothing", id: 4))
            .app(#"{"jsonrpc":"2.0","method":"ui/close","params":{"panel":"counter"}}"#)
            .goodbye()
        var count = 0
        var seen: [PanelEvent] = []
        var handle: Panel?
        let tool = try bench.tool { tool in
            handle = tool.panel("counter", onOpen: { _, _ in UITree { text("Pressed \(count) times") } },
                                   onEvent: { _, _, event in
                                       seen.append(event)
                                       guard event.block == "add" else { return .keep }
                                       count += 1
                                       return .page(UITree { text("Pressed \(count) times") })
                                   })
        }
        XCTAssertEqual(tool.serve(), 0)
        let written = try bench.written()
        XCTAssertEqual(written.first?.answer?["protocolVersion"], .string("2"), "a tool of the kit speaks protocol 2")
        XCTAssertEqual(tree(written[1]), .object(["blocks": .array([.object(["type": .string("text"),
                                                                            "text": .string("Pressed 0 times")])])]))
        XCTAssertEqual(tree(written[2]), .object(["blocks": .array([.object(["type": .string("text"),
                                                                            "text": .string("Pressed 1 times")])])]))
        XCTAssertEqual(written[3], .result(id: .number(4), value: .object(["keep": .bool(true)])))
        XCTAssertEqual(seen, [PanelEvent(block: "add", kind: .tap), PanelEvent(block: "nothing", kind: .tap)])
        XCTAssertEqual(handle?.isOpen, false, "ui/close closes it")
    }

    func testAPageIsSentUnpromptedOnlyWhileThePanelIsOpen() throws {
        let bench = Bench().hello(versions: #"["1","2"]"#)
            .run("refresh", id: 2)
            .app(open("counter", id: 3))
            .run("refresh", id: 4)
            .app(#"{"jsonrpc":"2.0","method":"ui/close","params":{"panel":"counter"}}"#)
            .run("refresh", id: 5)
            .goodbye()
        var sent: [Bool] = []
        let tool = try bench.tool { tool in
            let panel = tool.panel("counter", onOpen: { _, _ in UITree { heading("Counter") } })
            tool.command("refresh") { _ in sent.append(panel.render(UITree { text("Later") })) }
        }
        XCTAssertEqual(tool.serve(), 0)
        XCTAssertEqual(sent, [false, true, false], "render sends nothing for a panel that is not open")
        let renders = try bench.written().filter {
            if case .notice("ui/render", _) = $0 { return true }
            return false
        }
        XCTAssertEqual(renders, [.notice(method: "ui/render", params: .object([
            "panel": .string("counter"),
            "tree": .object(["blocks": .array([.object(["type": .string("text"), "text": .string("Later")])])]),
        ]))])
    }

    func testWhatIsNotAPanelOfTheToolsIsRefused() throws {
        let bench = Bench().hello(versions: #"["1","2"]"#)
            .app(open("nowhere", id: 2))
            .app(tap("counter", "add", id: 3))
            .goodbye()
        let tool = try bench.tool { $0.panel("counter", onOpen: { _, _ in nil }) }
        XCTAssertEqual(tool.serve(), 0)
        XCTAssertEqual(Array(try bench.written().dropFirst()), [
            .failure(id: .number(2), error: RPCErrorObject(code: -32602, message: "no such panel")),
            .failure(id: .number(3), error: RPCErrorObject(code: -32602, message: "the panel is not open")),
        ])
    }

    func testAnAnswerMayOpenAWindowOrReplyAndTheBadgeIsARequest() throws {
        let bench = Bench().hello(versions: #"["1","2"]"#)
            .app(open("deploys", id: 2))
            .app(tap("deploys", "log", id: 3))
            .app(#"{"jsonrpc":"2.0","id":1,"result":{}}"#)
            .goodbye()
        let tool = try bench.tool { tool in
            tool.panel("deploys", onOpen: { _, panel in
                try panel.badge(count: 2)
                return nil
            }, onEvent: { _, _, _ in .open("log") })
        }
        XCTAssertEqual(tool.serve(), 0)
        let written = try bench.written()
        XCTAssertEqual(written[1], .request(id: .number(1), method: "ui/badge", params: .object(["count": .number(2)])))
        XCTAssertEqual(written[2], .result(id: .number(2), value: done), "a page given as none is no tree")
        XCTAssertEqual(written[3], .result(id: .number(3), value: .object(["open": .string("log")])))
    }

    func testAWebPanelsCallsAreTheToolsOwnOrPassedToTheApp() throws {
        func bridge(_ id: Int, _ call: String) -> String {
            #"{"jsonrpc":"2.0","id":\#(id),"method":"ui/event","params":{"panel":"dashboard","event":"bridge","value":\#(call)}}"#
        }
        let bench = Bench().hello(versions: #"["1","2"]"#)
            .app(open("dashboard", id: 2))
            .app(bridge(3, #"{"method":"notify/hud","params":{"icon":"checkmark","message":"Saved"}}"#))
            .app(#"{"jsonrpc":"2.0","id":1,"result":{}}"#)
            .app(bridge(4, #"{"method":"tool/count","params":{"by":2}}"#))
            .app(bridge(5, #"{"method":"tool/other"}"#))
            .app(bridge(6, #"{"method":"initialize"}"#))
            .goodbye()
        let tool = try bench.tool { tool in
            let panel = tool.panel("dashboard", onOpen: { _, _ in nil })
            panel.onCall = { _, method, params in
                guard method == "tool/count" else { throw RPCErrorObject(code: -32601, message: "method not found") }
                return .object(["count": params?["by"] ?? .null])
            }
        }
        XCTAssertEqual(tool.serve(), 0)
        let written = Array(try bench.written().dropFirst(2))
        XCTAssertEqual(written, [
            .request(id: .number(1), method: "notify/hud",
                     params: .object(["icon": .string("checkmark"), "message": .string("Saved")])),
            .result(id: .number(3), value: .object(["reply": done])),
            .result(id: .number(4), value: .object(["reply": .object(["count": .number(2)])])),
            .failure(id: .number(5), error: RPCErrorObject(code: -32601, message: "method not found")),
            .failure(id: .number(6), error: RPCErrorObject(code: -32601, message: "method not found")),
        ], "a request of the app's is asked of the app as the tool's own; a method of the tool's goes to onCall")
    }

    func testAStatusIsSentToAnAppThatHasIt() throws {
        let bench = Bench().hello(versions: #"["1","2"]"#, features: #"["ui.status","ui.later"]"#).run("check", id: 2)
            .app(#"{"jsonrpc":"2.0","id":1,"result":{}}"#)
            .app(#"{"jsonrpc":"2.0","id":2,"result":{}}"#)
            .goodbye()
        var shown: [Bool] = []
        let tool = try bench.tool { tool in
            tool.command("check") { app in
                shown.append(try app.status(.busy, text: "Checks are running", icon: "arrow.triangle.branch"))
                shown.append(try app.status(.none))
            }
        }
        XCTAssertEqual(tool.serve(), 0)
        XCTAssertEqual(shown, [true, true])
        let written = try bench.written()
        XCTAssertEqual(written.count, 4, "the hello's answer, two requests, and the command's answer")
        XCTAssertEqual(written[1], .request(id: .number(1), method: "ui/status",
                                            params: .object(["state": .string("busy"),
                                                             "text": .string("Checks are running"),
                                                             "icon": .string("arrow.triangle.branch")])))
        XCTAssertEqual(written[2], .request(id: .number(2), method: "ui/status",
                                            params: .object(["state": .string("none")])))
    }

    func testAStatusSendsItsWordsToAnAppThatDrawsThem() throws {
        let bench = Bench().hello(versions: #"["2"]"#, features: #"["ui.status","ui.status.activity"]"#)
            .run("check", id: 2)
            .app(#"{"jsonrpc":"2.0","id":1,"result":{}}"#)
            .goodbye()
        var shown: Bool?
        let tool = try bench.tool { tool in
            tool.command("check") { app in
                shown = try app.status(.busy, text: "Checks are running", activity: "3",
                                       since: Date(timeIntervalSince1970: 1_760_450_400.5))
            }
        }
        XCTAssertEqual(tool.serve(), 0)
        XCTAssertEqual(shown, true)
        XCTAssertEqual(try bench.written()[1], .request(id: .number(1), method: "ui/status",
                                                        params: .object(["state": .string("busy"),
                                                                         "text": .string("Checks are running"),
                                                                         "activity": .string("3"),
                                                                         "since": .number(1_760_450_400.5)])),
                       "the words, and the start time in Unix seconds")
    }

    func testAStatusSendsNoWordsToAnAppFrom348() throws {
        // 3.48 and 3.49 name `ui.status` and not its words: the status goes,
        // without them.
        let bench = Bench().hello(versions: #"["2"]"#, features: #"["ui.status","ui.choice","preferences.options"]"#)
            .run("check", id: 2)
            .app(#"{"jsonrpc":"2.0","id":1,"result":{}}"#)
            .goodbye()
        var shown: Bool?
        let tool = try bench.tool { tool in
            tool.command("check") { app in
                shown = try app.status(.busy, text: "Checks are running", activity: "3", since: Date())
            }
        }
        XCTAssertEqual(tool.serve(), 0)
        XCTAssertEqual(shown, true, "the mark is shown")
        XCTAssertEqual(try bench.written()[1], .request(id: .number(1), method: "ui/status",
                                                        params: .object(["state": .string("busy"),
                                                                         "text": .string("Checks are running")])),
                       "sends no words to an app from 3.48")
    }

    func testAStatusWithWordsWritesNothingForAnAppWithoutAStatus() throws {
        let bench = Bench().hello(versions: #"["1","2"]"#).run("check", id: 2).goodbye()
        var shown: Bool?
        let tool = try bench.tool { tool in
            tool.answerSeconds = 0.2
            tool.command("check") { app in shown = try app.status(.busy, activity: "3", since: Date()) }
        }
        XCTAssertEqual(tool.serve(), 0)
        XCTAssertEqual(shown, false)
        XCTAssertEqual(try bench.written().count, 2, "only the two answers are on the link")
    }

    func testAStatusWritesNothingForAnOlderApp() throws {
        // An app before 3.48: its hello has no `features`. No answer is
        // scripted, so a request sent here would wait and then fail.
        let bench = Bench().hello(versions: #"["1","2"]"#).run("check", id: 2).goodbye()
        var shown: Bool?
        let tool = try bench.tool { tool in
            tool.answerSeconds = 0.2
            tool.command("check") { app in shown = try app.status(.failure, text: "main is red") }
        }
        XCTAssertEqual(tool.serve(), 0)
        XCTAssertEqual(shown, false, "the call says the status is not shown")
        XCTAssertEqual(try bench.written(), [
            .result(id: .string("hello"), value: .object(["protocolVersion": .string("2"),
                                                           "toolVersion": .string("9.9.9")])),
            .result(id: .number(2), value: done),
        ], "and nothing was sent for it: only the two answers are on the link")

        // The same for an app that says what it has, and does not have this.
        let other = Bench().hello(versions: #"["2"]"#, features: #"["ui.choice"]"#).run("check", id: 2).goodbye()
        var again: Bool?
        let second = try other.tool { $0.command("check") { again = try $0.status(.ok) } }
        XCTAssertEqual(second.serve(), 0)
        XCTAssertEqual(again, false)
        XCTAssertEqual(try other.written().count, 2)
    }

    func testANoticeIsSentToAnAppThatHasItAndAMessageToOneWithout() throws {
        let bench = Bench().hello(versions: #"["2"]"#, features: #"["notify.notice"]"#).run("tell", id: 2)
            .app(#"{"jsonrpc":"2.0","id":1,"result":{}}"#)
            .app(#"{"jsonrpc":"2.0","id":2,"result":{}}"#)
            .goodbye()
        let tool = try bench.tool { tool in
            tool.command("tell") { app in
                try app.showNotice("Claude finished", detail: "the tests pass", icon: "checkmark.circle", system: true)
                try app.showNotice("Waiting", icon: "bell")
            }
        }
        XCTAssertEqual(tool.serve(), 0)
        let written = try bench.written()
        XCTAssertEqual(written[1], .request(id: .number(1), method: "notify/notice",
                                            params: .object(["icon": .string("checkmark.circle"),
                                                             "title": .string("Claude finished"),
                                                             "detail": .string("the tests pass"),
                                                             "system": .bool(true)])))
        XCTAssertEqual(written[2], .request(id: .number(2), method: "notify/notice",
                                            params: .object(["icon": .string("bell"), "title": .string("Waiting")])),
                       "no detail and no system: neither is written")

        // An app without the feature is sent the short message instead.
        let older = Bench().hello(versions: #"["2"]"#, features: #"["ui.status"]"#).run("tell", id: 2)
            .app(#"{"jsonrpc":"2.0","id":1,"result":{}}"#)
            .goodbye()
        let second = try older.tool { tool in
            tool.command("tell") { try $0.showNotice("Claude finished", detail: "ignored", icon: "bell", system: true) }
        }
        XCTAssertEqual(second.serve(), 0)
        XCTAssertEqual(try older.written()[1], .request(id: .number(1), method: "notify/hud",
                                                        params: .object(["icon": .string("bell"),
                                                                         "message": .string("Claude finished")])))
    }

    func testDockingWritesNothingForAnAppWithoutASlot() throws {
        let bench = Bench().hello(versions: #"["2"]"#, features: #"["ui.status"]"#).run("dock", id: 2).goodbye()
        var docked: Bool?
        let tool = try bench.tool { tool in
            tool.answerSeconds = 0.2
            tool.command("dock") { docked = try $0.dockToSlot() }
        }
        XCTAssertEqual(tool.serve(), 0)
        XCTAssertEqual(docked, false)
        XCTAssertEqual(try bench.written().count, 2, "only the hello's answer and the command's")

        let newer = Bench().hello(versions: #"["2"]"#, features: #"["ui.slot"]"#).run("dock", id: 2)
            .app(#"{"jsonrpc":"2.0","id":1,"result":{}}"#)
            .goodbye()
        var again: Bool?
        let second = try newer.tool { $0.command("dock") { again = try $0.dockToSlot() } }
        XCTAssertEqual(second.serve(), 0)
        XCTAssertEqual(again, true)
        XCTAssertEqual(try newer.written()[1], .request(id: .number(1), method: "ui/dock", params: .object([:])))
    }

    func testTheSlotAndAPanelsCloseReachTheirHandlers() throws {
        let bench = Bench().hello(versions: #"["2"]"#, features: #"["ui.slot"]"#)
            .app(#"{"jsonrpc":"2.0","method":"ui/slot","params":{"visible":true,"x":10,"y":20,"width":300,"height":200}}"#)
            .app(#"{"jsonrpc":"2.0","method":"ui/slot","params":{"visible":false,"popOut":true}}"#)
            .app(open("counter", id: 2))
            .app(#"{"jsonrpc":"2.0","method":"ui/close","params":{"panel":"counter"}}"#)
            .app(#"{"jsonrpc":"2.0","method":"ui/close","params":{"panel":"counter"}}"#)
            .goodbye()
        var slots: [UISlotParams] = []
        var closed = 0
        let tool = try bench.tool { tool in
            tool.onSlot = { _, slot in slots.append(slot) }
            let panel = tool.panel("counter", onOpen: { _, _ in UITree { text("hi") } })
            panel.onClose = { _ in closed += 1 }
        }
        XCTAssertEqual(tool.serve(), 0)
        XCTAssertEqual(slots, [UISlotParams(visible: true, x: 10, y: 20, width: 300, height: 200),
                               UISlotParams(visible: false, popOut: true)])
        XCTAssertEqual(closed, 1, "a second close of a closed panel is not passed on")
    }

    func testSupportsIsTrueOnlyForWhatTheHelloListed() throws {
        let bench = Bench().hello(features: #"["ui.choice","preferences.options","ui.later","ui.chips"]"#)
            .run("ask", id: 2).goodbye()
        var has: [Bool] = []
        let tool = try bench.tool { tool in
            tool.command("ask") { app in
                has = [app.supports(.choice), app.supports(.preferenceOptions), app.supports(.status),
                       app.supports("ui.later"), app.supports("ui.never"), app.supports(.chips),
                       app.supports(.sections)]
            }
        }
        XCTAssertEqual(tool.serve(), 0)
        XCTAssertEqual(has, [true, true, false, true, false, true, false])

        let old = Bench().hello().run("ask", id: 2).goodbye()
        var none: [Bool] = []
        let before = try old.tool { tool in
            tool.command("ask") { app in none = ProtocolFeature.allCases.map(app.supports) }
        }
        XCTAssertEqual(before.serve(), 0)
        XCTAssertEqual(none, Array(repeating: false, count: ProtocolFeature.allCases.count), "an app that says nothing has none of them")
    }

    func testAChoiceIsBuiltAsTheProtocolsExample() throws {
        let options = [UIChoiceOption(value: "green", title: "Green"),
                       UIChoiceOption(value: "breathe green",
                                      title: .languages(LocalizedText(["en": "Pulsing green",
                                                                       "de": "Pulsierendes Grün"])))]
        let built = choice("light", title: "Mouse when green", value: "green", options: options, enabled: true,
                           fallback: "Mouse when green: Green")
        let example = #"""
            {"type":"choice","id":"light","title":"Mouse when green","value":"green",
             "options":[{"value":"green","title":"Green"},
                        {"value":"breathe green","title":{"en":"Pulsing green","de":"Pulsierendes Grün"}}],
             "enabled":true,"fallback":"Mouse when green: Green"}
            """#
        XCTAssertEqual(try JSONValue(encoding: built), try JSONDecoder().decode(JSONValue.self, from: Data(example.utf8)),
                       "the example of protocol/examples/messages.json")

        // With no fallback given, the builder writes one: an app before
        // 3.48 draws it in the menu's place.
        XCTAssertEqual(choice("light", title: "Mouse when green", value: "green", options: options).fallback,
                       "Mouse when green: Green")
        XCTAssertEqual(choice("light", value: "green", options: options).fallback, "Green",
                       "with no title, the selected option's title alone")
        XCTAssertEqual(choice("light", title: "Mouse when green", value: "breathe green", options: options).fallback,
                       .languages(LocalizedText(["en": "Mouse when green: Pulsing green",
                                                 "de": "Mouse when green: Pulsierendes Grün"])),
                       "in every language either text has")
        XCTAssertEqual(choice("light", title: "Light", value: "typed by hand", options: options).fallback,
                       "Light: typed by hand", "a value that is no option's is written as it is")
        XCTAssertEqual(UIBlock.choice("light", value: "green", options: options),
                       choice("light", value: "green", options: options))
        XCTAssertEqual(PanelEvent(block: "light", kind: .change, value: .string("breathe green")).text, "breathe green",
                       "a pick arrives as the event a field's change is, with the option's value")
    }

    func testChipsAreBuiltAsTheProtocolsExample() throws {
        let options = [UIChipOption(value: "whatsapp", title: "WhatsApp", on: true),
                       UIChipOption(value: "signal", title: .languages(LocalizedText(["en": "Signal", "de": "Signal"])),
                                    on: false, enabled: true),
                       UIChipOption(value: "slack", title: "Slack", on: false, enabled: false,
                                    reason: "Slack has its own switch")]
        let built = chips("networks", title: "Networks", options: options, enabled: true,
                          help: "Messages from a muted network are not announced.", fallback: "Networks: WhatsApp")
        let example = #"""
            {"type":"chips","id":"networks","title":"Networks",
             "options":[{"value":"whatsapp","title":"WhatsApp","on":true},
                        {"value":"signal","title":{"en":"Signal","de":"Signal"},"on":false,"enabled":true},
                        {"value":"slack","title":"Slack","on":false,"enabled":false,
                         "reason":"Slack has its own switch"}],
             "enabled":true,"help":"Messages from a muted network are not announced.",
             "fallback":"Networks: WhatsApp"}
            """#
        XCTAssertEqual(try JSONValue(encoding: built), try JSONDecoder().decode(JSONValue.self, from: Data(example.utf8)),
                       "the example of protocol/examples/messages.json")

        // With no fallback given, the builder writes one: an app without
        // ui.chips draws it in their place.
        XCTAssertEqual(chips("networks", title: "Networks", options: options).fallback, "Networks: WhatsApp",
                       "the title, a colon and the titles of the options that are on")
        let two = [UIChipOption(value: "whatsapp", title: "WhatsApp", on: true),
                   UIChipOption(value: "sms", title: .languages(LocalizedText(["en": "Text messages", "de": "SMS"])),
                                on: true),
                   UIChipOption(value: "signal", title: "Signal", on: false)]
        XCTAssertEqual(chips("networks", options: [options[0], UIChipOption(value: "signal", title: "Signal", on: true)])
                        .fallback, "WhatsApp, Signal", "with no title, the titles alone")
        XCTAssertEqual(chips("networks", title: "Networks", options: two).fallback,
                       .languages(LocalizedText(["en": "Networks: WhatsApp, Text messages",
                                                 "de": "Networks: WhatsApp, SMS"])),
                       "in every language any of the texts has")
        let off = [UIChipOption(value: "whatsapp", title: "WhatsApp", on: false)]
        XCTAssertEqual(chips("networks", title: "Networks", options: off).fallback, "Networks: \u{2014}",
                       "a dash when none is on")
        XCTAssertEqual(chips("networks", options: off).fallback, "\u{2014}")
        XCTAssertEqual(UIBlock.chips("networks", options: off), chips("networks", options: off))

        // Turning a chip is the event change, with the values of every
        // option then on.
        XCTAssertEqual(PanelEvent(block: "networks", kind: .change, value: .array([.string("whatsapp")])).values,
                       ["whatsapp"])
        XCTAssertEqual(PanelEvent(block: "networks", kind: .change, value: .array([])).values, [],
                       "the last chip turned off")
        XCTAssertNil(PanelEvent(block: "networks", kind: .change, value: .array([])).text)
        XCTAssertNil(PanelEvent(block: "light", kind: .change, value: .string("green")).values)
        XCTAssertNil(PanelEvent(block: "networks", kind: .tap, value: .array([.string("whatsapp")])).values)
        XCTAssertNil(PanelEvent(block: "networks", kind: .change, value: .array([.number(1)])).values,
                     "an array that is not all text")
    }

    func testSectionsAndHelpAreBuiltAsTheProtocolsExamples() throws {
        func same(_ blocks: [UIBlock], _ json: String, _ why: String) throws {
            XCTAssertEqual(try JSONValue(encoding: UITree(blocks: blocks)),
                           try JSONDecoder().decode(JSONValue.self, from: Data(json.utf8)), why)
        }
        try same([heading("Chats", section: true), heading("Beeper", section: false)],
                 #"{"blocks":[{"type":"heading","text":"Chats","section":true},"#
                    + #"{"type":"heading","text":"Beeper","section":false}]}"#,
                 "a heading that starts a section")
        try same([toggle("pause", "Pause media", isOn: true,
                         help: "Pauses what is playing while a message is spoken.")],
                 #"{"blocks":[{"type":"toggle","id":"pause","title":"Pause media","value":true,"#
                    + #""help":"Pauses what is playing while a message is spoken."}]}"#,
                 "a toggle with help")
        try same([choice("voice", title: "Voice", value: "calm", options: [UIChoiceOption(value: "calm", title: "Calm")],
                         fallback: nil, help: "The voice messages are spoken in."),
                  field("token", title: "Access token", kind: .secret,
                        help: .languages(LocalizedText(["en": "From Beeper's settings.",
                                                        "de": "Aus Beepers Einstellungen."])))],
                 #"{"blocks":[{"type":"choice","id":"voice","title":"Voice","value":"calm","#
                    + #""options":[{"value":"calm","title":"Calm"}],"help":"The voice messages are spoken in.","#
                    + #""fallback":"Voice: Calm"},"#
                    + #"{"type":"field","id":"token","title":"Access token","kind":"secret","#
                    + #""help":{"en":"From Beeper's settings.","de":"Aus Beepers Einstellungen."}}]}"#,
                 "a choice and a field with help, the choice with the fallback it writes")
        try same([heading("Counter"), toggle("notify", "Tell me", isOn: true), field("name")],
                 #"{"blocks":[{"type":"heading","text":"Counter"},"#
                    + #"{"type":"toggle","id":"notify","title":"Tell me","value":true},"#
                    + #"{"type":"field","id":"name"}]}"#,
                 "without them, nothing more is written")
        XCTAssertEqual(UIBlock.heading("Chats", section: true), heading("Chats", section: true))
        XCTAssertEqual(UIBlock.toggle("pause", "Pause", isOn: false, help: "Why"),
                       toggle("pause", "Pause", isOn: false, help: "Why"))
    }

    func testAPageIsWrittenAsTheBlocksItHolds() {
        let count = 12
        let rows = ["web", "api"]
        let page = UITree(scrollToBottom: true) {
            heading("Counter")
            text("Pressed \(count) times", style: .secondary)
            button("add", "Add one", style: .prominent)
            if count > 9 { text("That is a lot", style: .caption) }
            if count > 99 { divider() } else { spacer(4) }
            for name in rows { row(name, UIText.plain(name)) }
            list("deploys", [UIListRow(id: "web", title: "web 1.42.0", avatar: "a.png", badge: "1", emphasis: true)])
            toggle("notify", "Tell me", isOn: true)
            field("name", title: "Name", placeholder: "Type and press Return",
                  submitTitle: "Send", submitIcon: "paperplane.fill", clearOnSubmit: true)
            progress(0.5)
            image("ui/logo.png", alt: "Logo")
            link("Dashboard", url: "https://example.com")
            actions("bar", items: [UIAction(id: "back", title: "Back", icon: "chevron.left")])
            message(sender: "Alice", text: "Hello", timestamp: "3:20 PM", outgoing: false)
        }
        XCTAssertEqual(page.scrollToBottom, true)
        XCTAssertEqual(page.blocks.map { $0.type }, ["heading", "text", "button", "text", "spacer", "row", "row", "list",
                                                 "toggle", "field", "progress", "image", "link", "actions", "message"])
        XCTAssertEqual(page.blocks[2].id, "add")
        XCTAssertEqual(page.blocks.compactMap { $0.id }, ["add", "web", "api", "deploys", "notify", "name", "bar"])
        XCTAssertEqual(UIBlock.kinds.count, 16)
    }

    func testAPageMayPinAHeaderAndAFooterAndSayAMessageInMarkdown() {
        let page = UITree(scrollToBottom: true) {
            message(text: "**Hi**", markdown: true)
            message(text: "plain")
        } header: {
            heading("Thread")
        } footer: {
            field("reply", placeholder: "Reply", submitTitle: "Send")
        }
        XCTAssertEqual(page.header?.map { $0.type }, ["heading"])
        XCTAssertEqual(page.footer?.map { $0.type }, ["field"])
        XCTAssertEqual(page.blocks.map { $0.type }, ["message", "message"])
        guard case .message(let first) = page.blocks[0].content,
              case .message(let second) = page.blocks[1].content else { return XCTFail("messages") }
        XCTAssertEqual(first.markdown, true)
        XCTAssertNil(second.markdown)
        let bare = UITree(scrollToBottom: nil) { text("x") } header: {} footer: {}
        XCTAssertNil(bare.header, "an empty header is left out")
        XCTAssertNil(bare.footer)
    }

    func testAMessageMayCarryAPictureAndAPressOnItIsAnsweredWithAPreview() throws {
        let page = UITree {
            message(id: "msg-42", sender: "Alice", text: "Look", image: "data:image/png;base64,iVBORw0KGgo=",
                    imageAlt: "A chart")
            message(text: "plain")
            image("chart.png", alt: "Deploys", id: "chart")
        }
        guard case .message(let first) = page.blocks[0].content,
              case .message(let second) = page.blocks[1].content else { return XCTFail("messages") }
        XCTAssertEqual(page.blocks[0].id, "msg-42", "a message may name itself, so its picture can be pressed")
        XCTAssertEqual(first.image, "data:image/png;base64,iVBORw0KGgo=")
        XCTAssertEqual(first.imageAlt, "A chart")
        XCTAssertNil(page.blocks[1].id, "a message without an id has none")
        XCTAssertNil(second.image)
        XCTAssertNil(second.imageAlt)
        XCTAssertEqual(page.blocks[2].id, "chart")

        let bench = Bench().hello(versions: #"["1","2"]"#)
            .app(open("deploys", id: 2))
            .app(tap("deploys", "msg-42", id: 3))
            .goodbye()
        let tool = try bench.tool { tool in
            tool.panel("deploys", onOpen: { _, _ in page }, onEvent: { _, _, event in
                XCTAssertEqual(event.block, "msg-42")
                return .preview(UIImagePreview(source: "data:image/png;base64,iVBORw0KGgo=", title: "chart.png",
                                               caption: "Alice"))
            })
        }
        XCTAssertEqual(tool.serve(), 0)
        let written = try bench.written()
        guard case .result(_, let opened) = written[1] else { return XCTFail("the page") }
        XCTAssertEqual(try opened["tree"]?.decode(UITree.self), page)
        XCTAssertEqual(written[2], .result(id: .number(3), value: .object(["preview": .object([
            "source": .string("data:image/png;base64,iVBORw0KGgo="), "title": .string("chart.png"),
            "caption": .string("Alice"),
        ])])))
    }
}

// MARK: - Timers

/// A link of two pipes, which stay open until the test closes them, so a
/// timer has time to run. The tool serves on a thread of its own; the test
/// is the app.
private final class LiveBench {
    private let fromApp = Pipe()
    private let toApp = Pipe()
    private var read = Data()
    private let lock = NSLock()
    private var status: Int32?

    let tool: Tool

    init(_ build: (Tool) -> Void) {
        tool = Tool(version: "9.9.9", input: fromApp.fileHandleForReading, output: toApp.fileHandleForWriting)
        build(tool)
        // What the tool writes is read as it comes, so a full pipe never
        // holds the tool.
        let handle = toApp.fileHandleForReading
        Thread.detachNewThread { [self] in
            while true {
                let piece = handle.availableData
                if piece.isEmpty { return }
                lock.withLock { read.append(piece) }
            }
        }
    }

    func serve() {
        Thread.detachNewThread { [self] in
            let ended = tool.serve()
            lock.withLock { status = ended }
        }
    }

    func app(_ line: String) {
        fromApp.fileHandleForWriting.write(Data((line + "\n").utf8))
    }

    func hello() {
        app(#"{"jsonrpc":"2.0","id":"hello","method":"initialize","params":{"protocolVersions":["1","2"],"language":"en-US","dataFolder":"/tmp/kit-data"}}"#)
    }

    /// Says goodbye, closes the link, and waits for the tool to stop.
    func goodbye() -> Int32? {
        app(#"{"jsonrpc":"2.0","method":"shutdown"}"#)
        try? fromApp.fileHandleForWriting.close()
        let until = Date().addingTimeInterval(5)
        while Date() < until {
            if let status = lock.withLock({ status }) {
                try? toApp.fileHandleForWriting.close()
                Thread.sleep(forTimeInterval: 0.05)
                return status
            }
            Thread.sleep(forTimeInterval: 0.01)
        }
        return nil
    }

    func written() throws -> [RPCMessage] {
        let text = String(decoding: lock.withLock { read }, as: UTF8.self)
        return try text.split(separator: "\n").map { try LineFraming.message(from: Data($0.utf8)) }
    }
}

extension ToolTests {
    private func logs(_ messages: [RPCMessage]) -> [String] {
        messages.compactMap { message in
            guard case .notice("log", let params) = message else { return nil }
            return params?["message"]?.stringValue
        }
    }

    func testATimerRunsBetweenMessagesAndCountsFromTheHello() throws {
        // Guarded by the tool's one thread: read after serve() has returned.
        nonisolated(unsafe) var ticks = 0
        let bench = LiveBench { tool in
            tool.every(seconds: 0.05) { app in
                ticks += 1
                app.log("tick \(ticks)")
            }
        }
        bench.serve()
        // Before the hello the timer is not running.
        Thread.sleep(forTimeInterval: 0.2)
        bench.hello()
        Thread.sleep(forTimeInterval: 0.3)
        XCTAssertEqual(bench.goodbye(), 0)
        let written = try bench.written()
        XCTAssertEqual(ticks, logs(written).count, "each run of the timer wrote its line")
        XCTAssertTrue((3...8).contains(ticks), "a timer of 50 ms ran about six times in 300 ms, not \(ticks)")
        guard case .result(id: .string("hello"), _)? = written.first else {
            return XCTFail("the hello is answered before any timer runs: \(written.first.map(String.init(describing:)) ?? "nothing")")
        }
    }

    func testATimerDoesNotRunWhileAHandlerWaitsForTheApp() throws {
        nonisolated(unsafe) var ticks = 0
        nonisolated(unsafe) var ticksWhenTheCommandRan = -1
        let bench = LiveBench { tool in
            tool.every(seconds: 0.05) { app in
                ticks += 1
                app.log("tick")
            }
            tool.command("copy") { app in
                _ = try app.clipboardText()
                ticksWhenTheCommandRan = ticks
            }
        }
        bench.serve()
        bench.hello()
        bench.app(#"{"jsonrpc":"2.0","id":2,"method":"command/run","params":{"command":"copy"}}"#)
        // The handler waits for the clipboard for 300 ms: six timer runs' worth.
        Thread.sleep(forTimeInterval: 0.3)
        bench.app(#"{"jsonrpc":"2.0","id":1,"result":{"text":"x"}}"#)
        Thread.sleep(forTimeInterval: 0.2)
        XCTAssertEqual(bench.goodbye(), 0)
        let written = try bench.written()
        XCTAssertEqual(ticksWhenTheCommandRan, 0, "no timer ran while the handler waited for its answer")
        XCTAssertGreaterThanOrEqual(ticks, 1, "the timer ran once the handler had returned")
        let answered = written.firstIndex { if case .result(id: .number(2), _) = $0 { return true } else { return false } }
        let firstLog = written.firstIndex { if case .notice("log", _) = $0 { return true } else { return false } }
        XCTAssertNotNil(answered)
        XCTAssertTrue(firstLog.map { $0 > (answered ?? .max) } ?? false, "every line of the timer came after the command's answer")
    }

    func testATimersErrorIsLoggedAndTheTimerGoesOn() throws {
        nonisolated(unsafe) var ticks = 0
        let bench = LiveBench { tool in
            tool.every(seconds: 0.05) { _ in
                ticks += 1
                throw CommandRefused("not now")
            }
        }
        bench.serve()
        bench.hello()
        Thread.sleep(forTimeInterval: 0.3)
        XCTAssertEqual(bench.goodbye(), 0)
        let lines = logs(try bench.written())
        XCTAssertEqual(lines.count, ticks)
        XCTAssertTrue(ticks >= 2 && lines.allSatisfy { $0.contains("not now") }, "\(lines)")
    }
}

// MARK: - Work handed from another thread

extension ToolTests {
    func testWorkHandedFromAnotherThreadRunsOnTheToolsThreadAfterTheHello() throws {
        // Written on the tool's one thread; read after serve() has returned.
        nonisolated(unsafe) var commandThread: Thread?
        nonisolated(unsafe) var handedThread: Thread?
        nonisolated(unsafe) var waker: ToolWaker?
        let bench = LiveBench { tool in
            waker = tool.waker
            tool.command("mark") { app in
                commandThread = Thread.current
                app.log("mark")
            }
        }
        bench.serve()
        // Handed before the hello: held until the app has said it.
        waker?.later { app in
            handedThread = Thread.current
            app.log("handed")
        }
        Thread.sleep(forTimeInterval: 0.2)
        XCTAssertEqual(logs(try bench.written()).count, 0, "nothing handed over runs before the hello")
        bench.hello()
        bench.app(#"{"jsonrpc":"2.0","id":2,"method":"command/run","params":{"command":"mark"}}"#)
        Thread.sleep(forTimeInterval: 0.2)
        waker?.later { app in app.log("handed again") }
        Thread.sleep(forTimeInterval: 0.2)
        XCTAssertEqual(bench.goodbye(), 0)
        XCTAssertEqual(logs(try bench.written()), ["handed", "mark", "handed again"])
        XCTAssertNotNil(handedThread)
        XCTAssertTrue(handedThread === commandThread, "handed work runs on the thread the handlers run on")
        XCTAssertFalse(handedThread === Thread.current, "and not on the thread that handed it")
    }

    func testWorkHandedWhileAHandlerWaitsRunsAfterTheHandler() throws {
        nonisolated(unsafe) var waker: ToolWaker?
        let bench = LiveBench { tool in
            waker = tool.waker
            tool.command("copy") { app in
                _ = try app.clipboardText()
                app.log("command done")
            }
        }
        bench.serve()
        bench.hello()
        bench.app(#"{"jsonrpc":"2.0","id":2,"method":"command/run","params":{"command":"copy"}}"#)
        Thread.sleep(forTimeInterval: 0.1)
        // The handler is waiting for the clipboard: this must not cut in.
        waker?.later { app in app.log("handed") }
        Thread.sleep(forTimeInterval: 0.2)
        bench.app(#"{"jsonrpc":"2.0","id":1,"result":{"text":"x"}}"#)
        Thread.sleep(forTimeInterval: 0.2)
        XCTAssertEqual(bench.goodbye(), 0)
        let written = try bench.written()
        XCTAssertEqual(logs(written), ["command done", "handed"], "the handler finishes first")
        let answered = written.firstIndex { if case .result(id: .number(2), _) = $0 { return true } else { return false } }
        let handed = written.firstIndex { if case .notice("log", let params) = $0 { return params?["message"]?.stringValue == "handed" } else { return false } }
        XCTAssertTrue((answered ?? .max) < (handed ?? .min), "the command's answer goes out before the handed work runs")
    }

    func testWhatComesWhileHandedWorkWaitsIsAnsweredWhenItIsDone() throws {
        nonisolated(unsafe) var waker: ToolWaker?
        let bench = LiveBench { tool in
            waker = tool.waker
            tool.command("mark") { app in app.log("mark") }
        }
        bench.serve()
        bench.hello()
        Thread.sleep(forTimeInterval: 0.1)
        waker?.later { app in _ = try app.clipboardText() }
        Thread.sleep(forTimeInterval: 0.1)
        // The handed work is waiting for the clipboard. A command comes
        // first, then the clipboard's answer, and then nothing more: the
        // command must be answered without another message to wake the tool.
        bench.app(#"{"jsonrpc":"2.0","id":2,"method":"command/run","params":{"command":"mark"}}"#)
        bench.app(#"{"jsonrpc":"2.0","id":1,"result":{"text":"x"}}"#)
        Thread.sleep(forTimeInterval: 0.3)
        let written = try bench.written()
        XCTAssertEqual(logs(written), ["mark"], "the command ran once the handed work was done")
        XCTAssertTrue(written.contains(.result(id: .number(2), value: .object([:]))), "and was answered: \(written)")
        XCTAssertEqual(bench.goodbye(), 0)
    }

    func testAnErrorInHandedWorkIsLoggedAndTheRestStillRuns() throws {
        nonisolated(unsafe) var waker: ToolWaker?
        let bench = LiveBench { tool in waker = tool.waker }
        bench.serve()
        bench.hello()
        Thread.sleep(forTimeInterval: 0.1)
        waker?.later { _ in throw CommandRefused("not now") }
        waker?.later { app in app.log("after") }
        Thread.sleep(forTimeInterval: 0.2)
        XCTAssertEqual(bench.goodbye(), 0)
        let lines = logs(try bench.written())
        XCTAssertEqual(lines.count, 2)
        XCTAssertTrue(lines.first?.contains("not now") == true && lines.last == "after", "\(lines)")
    }
}

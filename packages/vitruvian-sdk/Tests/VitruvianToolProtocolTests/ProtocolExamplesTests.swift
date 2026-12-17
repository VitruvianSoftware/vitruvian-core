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

import VitruvianToolProtocol

/// The Swift types, held to the schemas. `protocol/protocol_examples_test.py`
/// checks the same example files against the schemas themselves, so an
/// example both sides agree on is a message they read alike.
final class ProtocolExamplesTests: XCTestCase {
    /// Reads `value` as `type` and writes it back.
    private static func again<Shape: Codable>(_ value: JSONValue, as type: Shape.Type) throws -> JSONValue {
        try JSONValue(encoding: value.decode(type))
    }

    /// A message's params, read as the type that message carries.
    private static func params(_ method: ToolMethod, _ value: JSONValue) throws -> JSONValue {
        switch method {
        case .initialize: return try again(value, as: InitializeParams.self)
        case .commandRun: return try again(value, as: CommandRunParams.self)
        case .preferencesChanged: return try again(value, as: PreferencesChangedParams.self)
        case .languageChanged: return try again(value, as: LanguageChangedParams.self)
        case .commandsState: return try again(value, as: CommandsStateParams.self)
        case .notifyHUD: return try again(value, as: NotifyHUDParams.self)
        case .openURL: return try again(value, as: OpenURLParams.self)
        case .clipboardWriteText: return try again(value, as: ClipboardWriteTextParams.self)
        case .keystrokesPaste: return try again(value, as: KeystrokesPasteParams.self)
        case .keystrokesPressMenuItem: return try again(value, as: KeystrokesPressMenuItemParams.self)
        case .processesTerminate: return try again(value, as: ProcessesTerminateParams.self)
        case .storageGet: return try again(value, as: StorageGetParams.self)
        case .storageSet: return try again(value, as: StorageSetParams.self)
        case .log: return try again(value, as: LogParams.self)
        case .uiOpen: return try again(value, as: UIOpenParams.self)
        case .uiEvent: return try again(value, as: UIEventParams.self)
        case .uiClose: return try again(value, as: UICloseParams.self)
        case .uiRender: return try again(value, as: UIRenderParams.self)
        case .uiBadge: return try again(value, as: UIBadgeParams.self)
        case .uiStatus: return try again(value, as: UIStatusParams.self)
        case .notifyNotice: return try again(value, as: NotifyNoticeParams.self)
        case .uiSlot: return try again(value, as: UISlotParams.self)
        case .shutdown, .notifyBeep, .clipboardReadText, .uiDock: return try again(value, as: EmptyObject.self)
        }
    }

    /// A request's result, read as the type that request is answered with.
    /// Nil for a notice, which has no answer.
    private static func result(_ method: ToolMethod, _ value: JSONValue) throws -> JSONValue? {
        switch method {
        case .initialize: return try again(value, as: InitializeResult.self)
        case .openURL: return try again(value, as: OpenURLResult.self)
        case .clipboardReadText: return try again(value, as: ClipboardReadTextResult.self)
        case .clipboardWriteText: return try again(value, as: ClipboardWriteTextResult.self)
        case .keystrokesPressMenuItem: return try again(value, as: KeystrokesPressMenuItemResult.self)
        case .storageGet: return try again(value, as: StorageGetResult.self)
        case .uiOpen: return try again(value, as: UIOpenResult.self)
        case .uiEvent: return try again(value, as: UIEventResult.self)
        case .commandRun, .notifyHUD, .notifyBeep, .keystrokesPaste, .processesTerminate, .storageSet, .uiBadge,
             .uiStatus, .notifyNotice, .uiDock:
            return try again(value, as: EmptyObject.self)
        case .preferencesChanged, .languageChanged, .shutdown, .commandsState, .log, .uiClose, .uiRender, .uiSlot:
            return nil
        }
    }

    /// One value of each type a message carries, under the name of its
    /// definition in `messages.schema.json`.
    private static let shapes: [(String, Any)] = [
        ("error", RPCErrorObject(code: 0, message: "")),
        ("refusalData", RefusalData()),
        ("empty", EmptyObject()),
        ("initializeParams", InitializeParams(protocolVersions: [], language: "", dataFolder: "")),
        ("initializeResult", InitializeResult(protocolVersion: "", toolVersion: "")),
        ("commandRunParams", CommandRunParams(command: "")),
        ("preferencesChangedParams", PreferencesChangedParams(values: [:])),
        ("languageChangedParams", LanguageChangedParams(language: "")),
        ("commandsStateParams", CommandsStateParams(runnable: [])),
        ("notifyHUDParams", NotifyHUDParams(icon: "", message: "")),
        ("notifyNoticeParams", NotifyNoticeParams(icon: "", title: "")),
        ("noticeTap", NoticeTap(panel: "", block: "")),
        ("openURLParams", OpenURLParams(url: "")),
        ("openURLResult", OpenURLResult(opened: false)),
        ("clipboardReadTextResult", ClipboardReadTextResult(text: nil)),
        ("clipboardWriteTextParams", ClipboardWriteTextParams(text: "")),
        ("clipboardWriteTextResult", ClipboardWriteTextResult(written: false)),
        ("keystrokesPasteParams", KeystrokesPasteParams(text: "")),
        ("keystrokesPressMenuItemParams", KeystrokesPressMenuItemParams(equivalents: [])),
        ("keyEquivalent", KeyEquivalent(character: "", modifiers: [])),
        ("keystrokesPressMenuItemResult", KeystrokesPressMenuItemResult(pressed: false)),
        ("processesTerminateParams", ProcessesTerminateParams(pid: 0, name: "", force: false)),
        ("storageGetParams", StorageGetParams(key: "")),
        ("storageGetResult", StorageGetResult(value: .null)),
        ("storageSetParams", StorageSetParams(key: "", value: .null)),
        ("logParams", LogParams(message: "")),
        ("uiOpenParams", UIOpenParams(panel: "")),
        ("uiOpenResult", UIOpenResult()),
        ("uiEventParams", UIEventParams(panel: "", event: .tap)),
        ("uiEventResult", UIEventResult()),
        ("uiImagePreview", UIImagePreview(source: "")),
        ("uiCloseParams", UICloseParams(panel: "")),
        ("uiRenderParams", UIRenderParams(panel: "", tree: UITree(blocks: []))),
        ("uiBadgeParams", UIBadgeParams()),
        ("uiStatusParams", UIStatusParams(state: .none)),
        ("uiSlotParams", UISlotParams(visible: false)),
        ("uiTree", UITree(blocks: [])),
        ("uiListRow", UIListRow(id: "", title: "")),
        ("textBlock", TextBlock(text: "")),
        ("headingBlock", HeadingBlock(text: "")),
        ("rowBlock", RowBlock(title: "")),
        ("buttonBlock", ButtonBlock(title: "")),
        ("toggleBlock", ToggleBlock(title: "", value: false)),
        ("fieldBlock", FieldBlock()),
        ("listBlock", ListBlock(rows: [])),
        ("progressBlock", ProgressBlock()),
        ("imageBlock", ImageBlock(source: "")),
        ("dividerBlock", DividerBlock()),
        ("linkBlock", LinkBlock(title: "", url: "")),
        ("spacerBlock", SpacerBlock()),
        ("uiChoiceOption", UIChoiceOption(value: "", title: "")),
        ("choiceBlock", ChoiceBlock(value: "", options: [])),
        ("uiChipOption", UIChipOption(value: "", title: "", on: false)),
        ("chipsBlock", ChipsBlock(options: [])),
        ("uiAction", UIAction(id: "", title: "")),
        ("actionsBlock", ActionsBlock(items: [])),
        ("messageBlock", MessageBlock(text: "")),
    ]

    /// The definitions that are the message itself, read by `RPCMessage`.
    private static let envelopes: Set<String> = ["id", "request", "notice", "result", "failure"]

    /// The definitions that are no object with fields of its own: text, one
    /// way or another, and a block, whose fields are its kind's and whose
    /// own three are held by `testABlockIsItsKindAndItsThreeFields`.
    private static let notStructs: Set<String> = ["uiText", "localizedText", "uiBlock"]

    func testTheMethodTableIsTheSchemasTable() {
        let rows = ProtocolFiles.json("protocol/methods.json")["methods"]?.arrayValue ?? []
        XCTAssertEqual(rows.compactMap { $0["method"]?.stringValue }, ToolMethod.allCases.map(\.rawValue),
                       "the same messages, in the same order")
        for row in rows {
            guard let name = row["method"]?.stringValue, let method = ToolMethod(rawValue: name) else { continue }
            XCTAssertEqual(row["sender"]?.stringValue, method.sender.rawValue, name)
            XCTAssertEqual(row["kind"]?.stringValue, method.isAnswered ? "request" : "notice", name)
            XCTAssertEqual(row["uses"]?.stringValue, method.service?.rawValue, name)
        }
        XCTAssertEqual(ProtocolFiles.json("protocol/methods.json")["protocol"]?.stringValue, ProtocolVersion.current)
    }

    func testEachTypeHasTheFieldsItsDefinitionDeclares() {
        let definitions = ProtocolFiles.json("protocol/messages.schema.json")["$defs"]
        for (name, value) in Self.shapes {
            XCTAssertEqual(ProtocolFiles.fields(of: value), ProtocolFiles.fields(declaredBy: definitions?[name]), name)
        }
        XCTAssertEqual(Set(Self.shapes.map(\.0)).union(Self.envelopes).union(Self.notStructs),
                       Set((definitions?.objectValue ?? [:]).keys),
                       "every definition has a Swift type, and every type a definition")
        let modifiers = definitions?["keyEquivalent"]?["properties"]?["modifiers"]?["items"]?["enum"]?.arrayValue
        XCTAssertEqual(modifiers?.compactMap(\.stringValue), KeyEquivalent.Modifier.allCases.map(\.rawValue))
    }

    func testEveryExampleIsReadAsTheSchemaReadsIt() throws {
        let examples = ProtocolFiles.json("protocol/examples/messages.json")["examples"]?.arrayValue ?? []
        XCTAssertFalse(examples.isEmpty)
        for example in examples {
            let about = example["about"]?.stringValue ?? "?"
            let valid = example["valid"]?.boolValue ?? false
            do {
                try Self.read(example)
                XCTAssertTrue(valid, "\(about): the schema refuses it and the Swift types read it")
            } catch let changed as Changed {
                // Reading a value as something else is not refusing it. For
                // an example the schema refuses, it means a type took what
                // the schema does not allow and made something of it.
                XCTFail("\(about): the Swift types read it and wrote back something else: \(changed)")
            } catch {
                XCTAssertFalse(valid, "\(about): the schema accepts it and the Swift types do not: \(error)")
            }
        }
    }

    /// What a type wrote back, when it is not what the type was given.
    private struct Changed: Error {
        let from: JSONValue
        let to: JSONValue
    }

    /// Reads one example as the app or a tool would, and throws where it
    /// cannot be read. Whatever is read must also come back as it went in;
    /// if it does not, the error is `Changed`.
    private static func read(_ example: JSONValue) throws {
        // What a type reads and writes back is what it was given, unless
        // the example carries a field version 1 does not have.
        func same(_ written: JSONValue, _ given: JSONValue) throws {
            if example["unknownFields"]?.boolValue != true, written != given {
                throw Changed(from: given, to: written)
            }
        }
        let original = example["message"] ?? .null
        let message = try LineFraming.message(from: JSONEncoder().encode(original))
        let written = try JSONValue(encoding: message)
        if written != original { throw Changed(from: original, to: written) }
        switch message {
        case .request(_, let name, let params), .notice(let name, let params):
            // A method version 1 does not have is still a message.
            guard let method = ToolMethod(rawValue: name) else { return }
            let carried = params ?? .object([:])
            try same(Self.params(method, carried), carried)
        case .result(_, let value):
            guard let method = (example["answers"]?.stringValue).flatMap(ToolMethod.init(rawValue:)),
                  let answered = try Self.result(method, value) else { return }
            try same(answered, value)
        case .failure(_, let error):
            guard let refusal = RefusalCode(error), refusal == .notInUses || refusal == .permissionMissing,
                  let data = error.data else { return }
            // The message was read, so its data was taken. Data that is
            // not what a refusal carries is a message the envelope should
            // have refused: the test's own reading of it is no refusal.
            guard let read = try? Self.again(data, as: RefusalData.self) else {
                throw Changed(from: data, to: .null)
            }
            try same(read, data)
        }
    }

    func testARefusalIsAFailureWithItsCode() {
        XCTAssertEqual(RefusalCode.allCases.map(\.rawValue), [-32001, -32002, -32003, -32004, -32010])
        let missing = RefusalCode.permissionMissing.error(permission: "accessibility")
        XCTAssertEqual(missing.code, -32003)
        XCTAssertEqual(missing.data, .object(["permission": .string("accessibility")]))
        XCTAssertEqual(RefusalCode(missing), .permissionMissing)
        XCTAssertEqual(RefusalCode.notInUses.error(service: .clipboardWrite).data,
                       .object(["service": .string("clipboard.write")]))
        XCTAssertNil(RefusalCode.unavailable.error().data)
        XCTAssertNil(RefusalCode(RPCErrorObject(code: RPCErrorCode.methodNotFound, message: "method not found")))
        XCTAssertEqual(Set(RefusalCode.allCases.map(\.message)).count, RefusalCode.allCases.count)
    }

    func testEveryServiceAMessageNeedsIsOneAManifestMayList() {
        XCTAssertEqual(Set(ToolMethod.allCases.compactMap(\.service)), Set(AppService.allCases))
        XCTAssertEqual(ToolMethod.allCases.filter { $0.sender == .app }.map(\.rawValue),
                       ["initialize", "command/run", "preferences/changed", "language/changed", "shutdown",
                        "ui/open", "ui/event", "ui/close", "ui/slot"])
    }

    func testABlockIsItsKindAndItsThreeFields() {
        let definitions = ProtocolFiles.json("protocol/messages.schema.json")["$defs"]
        let block = definitions?["uiBlock"]
        XCTAssertEqual(ProtocolFiles.fields(declaredBy: block), ["type", "id", "fallback"])
        // Each kind picks the definition of its own fields, and the fourteen
        // are the kinds the Swift type reads.
        let picked = (block?["allOf"]?.arrayValue ?? []).compactMap { branch -> (String, String)? in
            guard let kind = branch["if"]?["properties"]?["type"]?["const"]?.stringValue,
                  let target = branch["then"]?["$ref"]?.stringValue else { return nil }
            return (kind, target)
        }
        XCTAssertEqual(picked.map(\.0), UIBlock.kinds)
        XCTAssertEqual(picked.map(\.1), UIBlock.kinds.map { "#/$defs/\($0)Block" })
        let needingID = (block?["allOf"]?.arrayValue ?? []).compactMap {
            $0["if"]?["properties"]?["type"]?["enum"]?.arrayValue?.compactMap(\.stringValue)
        }
        XCTAssertEqual(needingID.map(Set.init), [UIBlock.kindsWithID])
        let tree = definitions?["uiTree"]?["properties"]?["blocks"]?["maxItems"]?.numberValue
        XCTAssertEqual(tree, Double(UILimits.maxBlocks))
        XCTAssertEqual(definitions?["listBlock"]?["properties"]?["rows"]?["maxItems"]?.numberValue,
                       Double(UILimits.maxListRows))
        XCTAssertEqual(definitions?["textBlock"]?["properties"]?["lines"]?["maximum"]?.numberValue,
                       Double(UILimits.maxTextLines))
        XCTAssertEqual(definitions?["spacerBlock"]?["properties"]?["size"]?["maximum"]?.numberValue, UILimits.maxSpacer)
        XCTAssertEqual(definitions?["imageBlock"]?["properties"]?["height"]?["maximum"]?.numberValue,
                       UILimits.maxImageHeight)
        let events = definitions?["uiEventParams"]?["properties"]?["event"]?["enum"]?.arrayValue
        XCTAssertEqual(events?.compactMap(\.stringValue), UIEventKind.allCases.map(\.rawValue))
        func listed(_ name: String, _ field: String) -> [String] {
            (definitions?[name]?["properties"]?[field]?["enum"]?.arrayValue ?? []).compactMap(\.stringValue)
        }
        XCTAssertEqual(listed("textBlock", "style"), TextBlock.Style.allCases.map(\.rawValue))
        XCTAssertEqual(listed("buttonBlock", "style"), ButtonBlock.Style.allCases.map(\.rawValue))
        XCTAssertEqual(listed("fieldBlock", "kind"), FieldBlock.Kind.allCases.map(\.rawValue))
        let said = definitions?["uiTree"]?["description"]?.stringValue ?? ""
        XCTAssertTrue(said.contains("262,144 bytes"), "the schema says the number the code holds: \(said)")
        XCTAssertEqual(UIBlock.kinds.count, 16)
        XCTAssertEqual(UIBlock.kinds.last, "message")
        let choice = definitions?["choiceBlock"]?["properties"]
        XCTAssertEqual(choice?["options"]?["maxItems"]?.numberValue, Double(UILimits.maxChoiceOptions))
        XCTAssertEqual(choice?["options"]?["minItems"]?.numberValue, 1)
        XCTAssertEqual(choice?["value"]?["maxLength"]?.numberValue, Double(UILimits.maxChoiceValueLength))
        XCTAssertEqual(definitions?["uiChoiceOption"]?["properties"]?["value"]?["maxLength"]?.numberValue,
                       Double(UILimits.maxChoiceValueLength))
        // Chips hold to the limits of a choice.
        let chips = definitions?["chipsBlock"]?["properties"]
        XCTAssertEqual(chips?["options"]?["maxItems"]?.numberValue, Double(UILimits.maxChoiceOptions))
        XCTAssertEqual(chips?["options"]?["minItems"]?.numberValue, 1)
        XCTAssertEqual(definitions?["uiChipOption"]?["properties"]?["value"]?["maxLength"]?.numberValue,
                       Double(UILimits.maxChoiceValueLength))
        XCTAssertTrue(UIBlock.kindsWithID.contains("chips"), "its event names it")
    }

    func testAStatusIsOneOfFiveStatesAndNeedsNoService() {
        let definitions = ProtocolFiles.json("protocol/messages.schema.json")["$defs"]
        let states = definitions?["uiStatusParams"]?["properties"]?["state"]?["enum"]?.arrayValue
        XCTAssertEqual(states?.compactMap(\.stringValue), StatusState.allCases.map(\.rawValue))
        XCTAssertEqual(StatusState.allCases.map(\.rawValue), ["none", "ok", "busy", "attention", "failure"])
        XCTAssertEqual(ToolMethod.uiStatus.rawValue, "ui/status")
        XCTAssertEqual(ToolMethod.uiStatus.sender, .tool)
        XCTAssertTrue(ToolMethod.uiStatus.isAnswered, "a request, so a tool with no kit learns from -32601")
        XCTAssertNil(ToolMethod.uiStatus.service, "the manifest's declaration is the permission")
        XCTAssertEqual(ToolMethod.allCases.last, .uiDock)
    }

    func testANoticeASlotAndADock() throws {
        XCTAssertEqual(ToolMethod.notifyNotice.rawValue, "notify/notice")
        XCTAssertEqual(ToolMethod.notifyNotice.sender, .tool)
        XCTAssertTrue(ToolMethod.notifyNotice.isAnswered)
        XCTAssertEqual(ToolMethod.notifyNotice.service, .notify)
        XCTAssertEqual(ToolMethod.uiSlot.rawValue, "ui/slot")
        XCTAssertEqual(ToolMethod.uiSlot.sender, .app)
        XCTAssertFalse(ToolMethod.uiSlot.isAnswered)
        XCTAssertNil(ToolMethod.uiSlot.service)
        XCTAssertEqual(ToolMethod.uiDock.rawValue, "ui/dock")
        XCTAssertEqual(ToolMethod.uiDock.sender, .tool)
        XCTAssertTrue(ToolMethod.uiDock.isAnswered, "a request, so a tool learns from -32601 that there is no slot")
        XCTAssertNil(ToolMethod.uiDock.service, "the manifest's slot is the permission")
        // A notice with no detail and no system is written as just its two
        // fields, so an app reads it as it was sent.
        XCTAssertEqual(try JSONValue(encoding: NotifyNoticeParams(icon: "bell", title: "Hi")),
                       .object(["icon": .string("bell"), "title": .string("Hi")]))
        let shown = try JSONDecoder().decode(JSONValue.self, from: Data(
            #"{"visible":true,"x":10,"y":20.5,"width":300,"height":200}"#.utf8)).decode(UISlotParams.self)
        XCTAssertEqual(shown, UISlotParams(visible: true, x: 10, y: 20.5, width: 300, height: 200))
        XCTAssertThrowsError(try JSONDecoder().decode(JSONValue.self, from: Data(
            #"{"visible":true,"width":-1}"#.utf8)).decode(UISlotParams.self), "a negative width is refused")
        XCTAssertEqual(SlotPlacement.allCases.map(\.rawValue), ["agents"])
        XCTAssertEqual(PreferencePicker.allCases.map(\.rawValue), ["folder"])
    }

    func testTheHelloMaySayWhatTheAppHas() throws {
        // An app before 3.48 sends no such field, and its hello is read
        // and written back exactly as it was.
        let old = InitializeParams(protocolVersions: ["1", "2"], language: "en", dataFolder: "/d")
        XCTAssertNil(old.features)
        XCTAssertEqual(try JSONValue(encoding: old),
                       .object(["protocolVersions": .array([.string("1"), .string("2")]), "language": .string("en"),
                                "dataFolder": .string("/d")]),
                       "no features key at all when there is none")
        let new = InitializeParams(protocolVersions: ["2"], language: "en", dataFolder: "/d",
                                   features: ProtocolFeature.allCases.map(\.rawValue) + ["ui.later"])
        let read = try JSONValue(encoding: new).decode(InitializeParams.self)
        XCTAssertEqual(read.features, ["ui.status", "ui.choice", "preferences.options", "ui.status.activity",
                                       "ui.open.settings", "ui.chips", "ui.sections", "notify.notice", "ui.slot",
                                       "preferences.folder", "ui.actions", "ui.messages", "ui.richRows",
                                       "ui.composer", "ui.pinnedBars", "ui.messageMarkdown", "ui.imagePreview",
                                       "notify.notice.tap", "ui.later"],
                       "a name nobody knows is kept, not refused")
        let said = ProtocolFiles.json("protocol/messages.schema.json")["$defs"]?["initializeParams"]?["properties"]?[
            "features"]?["description"]?.stringValue ?? ""
        for feature in ProtocolFeature.allCases {
            XCTAssertTrue(said.contains(feature.rawValue), "the schema names \(feature.rawValue): \(said)")
        }
    }

    func testAStatusMayCarryWordsAndAStartTime() throws {
        func read(_ json: String) throws -> UIStatusParams {
            try JSONDecoder().decode(JSONValue.self, from: Data(json.utf8)).decode(UIStatusParams.self)
        }
        let words = try read(#"{"state":"busy","text":"Checks are running","activity":"3"}"#)
        XCTAssertEqual(words, UIStatusParams(state: .busy, text: "Checks are running", activity: "3"))
        XCTAssertNil(words.since)
        let two = try read(#"{"state":"busy","activity":{"en":"3 run","fr":"3 en cours"}}"#)
        XCTAssertEqual(two.activity?.text(for: "fr"), "3 en cours")
        let counting = try read(#"{"state":"busy","since":1760450400.5}"#)
        XCTAssertEqual(counting.since, 1_760_450_400.5)
        XCTAssertNil(counting.activity)
        XCTAssertEqual(try read(#"{"state":"ok","since":0}"#).since, 0, "the start of 1970 is a start time")
        XCTAssertThrowsError(try read(#"{"state":"busy","since":-1}"#), "a start before 1970 is refused")
        XCTAssertThrowsError(try read(#"{"state":"busy","since":"not a number"}"#))
        XCTAssertThrowsError(try read(#"{"state":"busy","activity":3}"#))
        // A status with neither is written as it was before they existed.
        XCTAssertEqual(try JSONValue(encoding: UIStatusParams(state: .ok)), .object(["state": .string("ok")]))
        let both = UIStatusParams(state: .busy, text: "Deploying", icon: "bolt", activity: "push", since: 12.5)
        XCTAssertEqual(try JSONValue(encoding: both).decode(UIStatusParams.self), both)
        XCTAssertEqual(try JSONValue(encoding: both)["since"], .number(12.5))
        let definition = ProtocolFiles.json("protocol/messages.schema.json")["$defs"]?["uiStatusParams"]
        XCTAssertEqual(definition?["properties"]?["since"]?["minimum"], .number(0))
        XCTAssertEqual(definition?["properties"]?["activity"]?["$ref"]?.stringValue, "#/$defs/uiText")
    }

    func testTheAppMayHaveTenFeatures() {
        XCTAssertEqual(ProtocolFeature.allCases.map(\.rawValue),
                       ["ui.status", "ui.choice", "preferences.options", "ui.status.activity", "ui.open.settings",
                        "ui.chips", "ui.sections", "notify.notice", "ui.slot", "preferences.folder",
                        "ui.actions", "ui.messages", "ui.richRows", "ui.composer", "ui.pinnedBars",
                        "ui.messageMarkdown", "ui.imagePreview", "notify.notice.tap"])
        XCTAssertEqual(ProtocolFeature.statusActivity.rawValue, "ui.status.activity")
        XCTAssertEqual(ProtocolFeature.openSettings.rawValue, "ui.open.settings")
        XCTAssertEqual(ProtocolFeature.chips.rawValue, "ui.chips")
        XCTAssertEqual(ProtocolFeature.sections.rawValue, "ui.sections")
        XCTAssertEqual(ProtocolFeature.actions.rawValue, "ui.actions")
        XCTAssertEqual(ProtocolFeature.messages.rawValue, "ui.messages")
        XCTAssertEqual(ProtocolFeature.richRows.rawValue, "ui.richRows")
        XCTAssertEqual(ProtocolFeature.composer.rawValue, "ui.composer")
        XCTAssertEqual(ProtocolFeature.pinnedBars.rawValue, "ui.pinnedBars")
        XCTAssertEqual(ProtocolFeature.messageMarkdown.rawValue, "ui.messageMarkdown")
        XCTAssertEqual(ProtocolFeature.imagePreview.rawValue, "ui.imagePreview")
        XCTAssertEqual(ProtocolFeature.noticeTap.rawValue, "notify.notice.tap")
    }

    func testANoticeMayNameTheBlockItsClickTaps() throws {
        func read(_ json: String) throws -> NotifyNoticeParams {
            try JSONDecoder().decode(JSONValue.self, from: Data(json.utf8)).decode(NotifyNoticeParams.self)
        }
        let tapped = try read(#"{"icon":"bell","title":"Messages","system":true,"tap":{"panel":"remote","block":"open:1"}}"#)
        XCTAssertEqual(tapped.tap, NoticeTap(panel: "remote", block: "open:1"))
        XCTAssertNil(try read(#"{"icon":"bell","title":"Done"}"#).tap, "a notice without it has none")
        XCTAssertThrowsError(try read(#"{"icon":"bell","title":"x","tap":{"panel":"remote"}}"#), "a tap names both")
        // A notice without one is written as it was before tap existed.
        XCTAssertEqual(try JSONValue(encoding: NotifyNoticeParams(icon: "bell", title: "Done")),
                       .object(["icon": .string("bell"), "title": .string("Done")]))
        let defs = ProtocolFiles.json("protocol/messages.schema.json")["$defs"]
        XCTAssertEqual(defs?["notifyNoticeParams"]?["properties"]?["tap"]?["$ref"]?.stringValue, "#/$defs/noticeTap")
        XCTAssertEqual(defs?["noticeTap"]?["required"], .array([.string("panel"), .string("block")]))
    }

    func testAChoiceIsHeldToItsRules() throws {
        func choice(value: String = "a", _ options: [(String, String)]) -> JSONValue {
            .object(["type": .string("choice"), "id": .string("pick"), "value": .string(value),
                     "options": .array(options.map { .object(["value": .string($0.0), "title": .string($0.1)]) })])
        }
        func reads(_ block: JSONValue) -> Bool { (try? block.decode(UIBlock.self)) != nil }
        XCTAssertTrue(reads(choice([("a", "A"), ("b", "B")])))
        XCTAssertTrue(reads(choice(value: "typed by hand", [("a", "A")])), "a value that is no option's is read")
        XCTAssertTrue(reads(choice(value: "", [("", "Nothing")])), "an empty value is a value")
        XCTAssertFalse(reads(choice([])), "no option")
        let many = (0..<UILimits.maxChoiceOptions).map { ("v\($0)", "V\($0)") }
        XCTAssertTrue(reads(choice(many)))
        XCTAssertFalse(reads(choice(many + [("more", "More")])), "sixty-five options")
        XCTAssertFalse(reads(choice([("a", "A"), ("a", "A again")])), "two options with one value")
        let longest = String(repeating: "\u{1F680}", count: UILimits.maxChoiceValueLength)
        XCTAssertTrue(reads(choice(value: longest, [(longest, "Long")])))
        XCTAssertFalse(reads(choice([("a", "A"), (longest + "a", "Too long")])))
        XCTAssertFalse(reads(choice(value: longest + "a", [("a", "A")])))
        var noID = choice([("a", "A")]).objectValue ?? [:]
        noID["id"] = nil
        XCTAssertFalse(reads(.object(noID)), "its event names it, so it needs an id")
        let block = try choice([("a", "A"), ("b", "B")]).decode(UIBlock.self)
        XCTAssertEqual(block.type, "choice")
        XCTAssertEqual(block.content, .choice(ChoiceBlock(value: "a", options: [UIChoiceOption(value: "a", title: "A"),
                                                                                UIChoiceOption(value: "b", title: "B")])))
        XCTAssertEqual(try JSONValue(encoding: block), choice([("a", "A"), ("b", "B")]))
    }
    func testChipsAreHeldToTheirRules() throws {
        func option(_ value: String, _ title: String, on: Bool = false) -> JSONValue {
            .object(["value": .string(value), "title": .string(title), "on": .bool(on)])
        }
        func chips(_ options: [JSONValue]) -> JSONValue {
            .object(["type": .string("chips"), "id": .string("networks"), "options": .array(options)])
        }
        func reads(_ block: JSONValue) -> Bool { (try? block.decode(UIBlock.self)) != nil }
        XCTAssertTrue(reads(chips([option("a", "A", on: true), option("b", "B")])))
        XCTAssertTrue(reads(chips([option("", "Nothing")])), "an empty value is a value")
        XCTAssertFalse(reads(chips([])), "no option")
        XCTAssertFalse(reads(.object(["type": .string("chips"), "id": .string("networks")])), "no options at all")
        let many = (0..<UILimits.maxChoiceOptions).map { option("v\($0)", "V\($0)") }
        XCTAssertTrue(reads(chips(many)))
        XCTAssertFalse(reads(chips(many + [option("more", "More")])), "sixty-five options")
        XCTAssertFalse(reads(chips([option("a", "A"), option("a", "A again", on: true)])), "two options with one value")
        let longest = String(repeating: "\u{1F680}", count: UILimits.maxChoiceValueLength)
        XCTAssertTrue(reads(chips([option(longest, "Long")])))
        XCTAssertFalse(reads(chips([option(longest + "a", "Too long")])))
        XCTAssertFalse(reads(chips([.object(["value": .string("a"), "title": .string("A")])])),
                       "an option that does not say whether it is on")
        var noID = chips([option("a", "A")]).objectValue ?? [:]
        noID["id"] = nil
        XCTAssertFalse(reads(.object(noID)), "its event names it, so it needs an id")

        // Everything a block of chips may say is read and written back as it was.
        let whole: JSONValue = .object([
            "type": .string("chips"), "id": .string("networks"), "title": .string("Networks"),
            "enabled": .bool(true), "help": .string("Muted networks are not announced."),
            "options": .array([
                option("whatsapp", "WhatsApp", on: true),
                .object(["value": .string("slack"), "title": .string("Slack"), "on": .bool(false),
                         "enabled": .bool(false), "reason": .string("Slack has its own switch")]),
            ]),
        ])
        let block = try whole.decode(UIBlock.self)
        XCTAssertEqual(block.type, "chips")
        XCTAssertEqual(block.content, .chips(ChipsBlock(
            title: "Networks",
            options: [UIChipOption(value: "whatsapp", title: "WhatsApp", on: true),
                      UIChipOption(value: "slack", title: "Slack", on: false, enabled: false,
                                   reason: "Slack has its own switch")],
            enabled: true, help: "Muted networks are not announced.")))
        XCTAssertEqual(try JSONValue(encoding: block), whole)
        // With only what is required, nothing else is written.
        let least = try chips([option("a", "A")]).decode(UIBlock.self)
        XCTAssertEqual(try JSONValue(encoding: least), chips([option("a", "A")]))
    }

    /// A heading as an app before `ui.sections` read it.
    private struct HeadingBeforeSections: Codable, Equatable {
        let text: UIText
    }

    /// A switch as an app before `ui.sections` read it.
    private struct ToggleBeforeHelp: Codable, Equatable {
        let title: UIText
        let value: Bool
        let enabled: Bool?
    }

    func testAHeadingMayStartASection() throws {
        let section: JSONValue = .object(["type": .string("heading"), "text": .string("Chats"), "section": .bool(true)])
        let block = try section.decode(UIBlock.self)
        XCTAssertEqual(block.content, .heading(HeadingBlock(text: "Chats", section: true)))
        XCTAssertEqual(try JSONValue(encoding: block), section)
        // An app from before reads the same heading, and draws it plain.
        XCTAssertEqual(try section.decode(HeadingBeforeSections.self), HeadingBeforeSections(text: "Chats"))
        // A heading that says nothing of sections is written as it was before.
        XCTAssertEqual(try JSONValue(encoding: UIBlock(.heading(HeadingBlock(text: "Beeper")))),
                       .object(["type": .string("heading"), "text": .string("Beeper")]))
        XCTAssertNil(try JSONValue.object(["type": .string("heading"), "text": .string("Beeper")])
            .decode(HeadingBlock.self).section)
        let said = ProtocolFiles.json("protocol/messages.schema.json")["$defs"]?["headingBlock"]?["properties"]?[
            "section"]?["type"]?.stringValue
        XCTAssertEqual(said, "boolean")
    }

    func testAControlMayCarryHelp() throws {
        let help: UIText = "Pauses what is playing while a message is spoken."
        let toggle: JSONValue = .object(["type": .string("toggle"), "id": .string("pause"),
                                         "title": .string("Pause media"), "value": .bool(true),
                                         "help": .string("Pauses what is playing while a message is spoken.")])
        let block = try toggle.decode(UIBlock.self)
        XCTAssertEqual(block.content, .toggle(ToggleBlock(title: "Pause media", value: true, help: help)))
        XCTAssertEqual(try JSONValue(encoding: block), toggle)
        XCTAssertEqual(try toggle.decode(ToggleBeforeHelp.self),
                       ToggleBeforeHelp(title: "Pause media", value: true, enabled: nil),
                       "an app from before reads the switch, and leaves its help out")
        let choice = UIBlock(id: "voice", .choice(ChoiceBlock(value: "a", options: [UIChoiceOption(value: "a", title: "A")],
                                                             help: help)))
        XCTAssertEqual(try JSONValue(encoding: choice).decode(UIBlock.self), choice)
        XCTAssertEqual(try JSONValue(encoding: choice)["help"], .string("Pauses what is playing while a message is spoken."))
        let field = UIBlock(id: "token", .field(FieldBlock(kind: .secret, help: help)))
        XCTAssertEqual(try JSONValue(encoding: field).decode(UIBlock.self), field)
        // With no help, none is written.
        XCTAssertNil(try JSONValue(encoding: UIBlock(id: "pause", .toggle(ToggleBlock(title: "P", value: false))))["help"])
        XCTAssertNil(try JSONValue(encoding: UIBlock(id: "voice", .choice(ChoiceBlock(
            value: "a", options: [UIChoiceOption(value: "a", title: "A")]))))["help"])
        XCTAssertNil(try JSONValue(encoding: UIBlock(id: "token", .field(FieldBlock())))["help"])
        let definitions = ProtocolFiles.json("protocol/messages.schema.json")["$defs"]
        for name in ["toggleBlock", "choiceBlock", "fieldBlock", "chipsBlock"] {
            XCTAssertEqual(definitions?[name]?["properties"]?["help"]?["$ref"]?.stringValue, "#/$defs/uiText", name)
        }
    }

    func testRichNativeBlocksAreHeldToTheirRules() throws {
        func reads(_ block: JSONValue) -> Bool { (try? block.decode(UIBlock.self)) != nil }
        let validActions: JSONValue = .object([
            "type": .string("actions"), "id": .string("bar"),
            "items": .array([
                .object(["id": .string("back"), "title": .string("Back"), "icon": .string("chevron.left")]),
                .object(["id": .string("archive"), "title": .string("Archive"), "style": .string("destructive")]),
            ]),
        ])
        XCTAssertTrue(reads(validActions))
        XCTAssertFalse(reads(.object(["type": .string("actions"), "items": .array([.object(["id": .string("ok"), "title": .string("OK")])])]) ),
                       "actions requires an id")
        XCTAssertFalse(reads(.object(["type": .string("actions"), "id": .string("bar"), "items": .array([])])),
                       "actions requires at least one item")
        XCTAssertFalse(reads(.object(["type": .string("actions"), "id": .string("bar"), "items": .array([
            .object(["id": .string("ok"), "title": .string("A")]),
            .object(["id": .string("ok"), "title": .string("B")]),
        ])])), "actions rejects duplicate item ids")
        let msg: JSONValue = .object([
            "type": .string("message"), "sender": .string("Alice"), "text": .string("Hello"),
            "timestamp": .string("3:20 PM"), "outgoing": .bool(false), "caption": .string("Delivered"),
        ])
        XCTAssertTrue(reads(msg))
        XCTAssertFalse(reads(.object(["type": .string("message"), "sender": .string("Alice")])), "message requires text")
        let tree = try JSONValue.object([
            "scrollToBottom": .bool(true),
            "blocks": .array([validActions, msg]),
        ]).decode(UITree.self)
        XCTAssertEqual(tree.scrollToBottom, true)
    }

    func testPinnedBarsAndMessageMarkdownAreHeldToTheirRules() throws {
        let heading: JSONValue = .object(["type": .string("heading"), "text": .string("Thread")])
        let message: JSONValue = .object(["type": .string("message"), "text": .string("**Hi**"),
                                          "markdown": .bool(true)])
        let field: JSONValue = .object(["type": .string("field"), "id": .string("reply")])
        let tree = try JSONValue.object([
            "header": .array([heading]), "blocks": .array([message]), "footer": .array([field]),
        ]).decode(UITree.self)
        XCTAssertEqual(tree.header?.count, 1)
        XCTAssertEqual(tree.footer?.count, 1)
        guard case .message(let bubble) = tree.blocks.first?.content else { return XCTFail("a message") }
        XCTAssertEqual(bubble.markdown, true)
        XCTAssertEqual(try JSONValue(encoding: tree).decode(UITree.self), tree)

        // Without them, nothing more is written.
        let plain = UITree(blocks: [UIBlock(.message(MessageBlock(text: "Hi")))])
        XCTAssertEqual(try JSONValue(encoding: plain)["header"], nil)
        XCTAssertEqual(try JSONValue(encoding: plain)["footer"], nil)
        guard case .array(let written)? = try JSONValue(encoding: plain)["blocks"] else { return XCTFail("blocks") }
        XCTAssertEqual(written.first?["markdown"], nil)

        // Header, blocks and footer together hold at most 200 blocks.
        let spacer: JSONValue = .object(["type": .string("spacer")])
        let full = try JSONValue.object([
            "header": .array([spacer]), "blocks": .array(Array(repeating: spacer, count: 198)),
            "footer": .array([spacer]),
        ]).decode(UITree.self)
        XCTAssertEqual(full.blocks.count, 198)
        XCTAssertThrowsError(try JSONValue.object([
            "header": .array([spacer]), "blocks": .array(Array(repeating: spacer, count: 199)),
            "footer": .array([spacer]),
        ]).decode(UITree.self), "201 blocks in all is refused")
        XCTAssertThrowsError(try JSONValue.object([
            "blocks": .array([]), "header": heading,
        ]).decode(UITree.self), "a header that is not a list is refused")
        XCTAssertThrowsError(try JSONValue.object([
            "blocks": .array([.object(["type": .string("message"), "text": .string("x"),
                                       "markdown": .string("yes")])]),
        ]).decode(UITree.self), "markdown that is not a flag is refused")
    }

    func testMessagePicturesAndPreviewsAreHeldToTheirRules() throws {
        let picture = "data:image/png;base64,iVBORw0KGgo="
        let message: JSONValue = .object(["type": .string("message"), "id": .string("msg-42"),
                                          "text": .string("Look"), "image": .string(picture),
                                          "imageAlt": .string("A chart")])
        let block = try message.decode(UIBlock.self)
        XCTAssertEqual(block.id, "msg-42", "a message may carry an id, so its picture can be pressed")
        guard case .message(let bubble) = block.content else { return XCTFail("a message") }
        XCTAssertEqual(bubble.image, picture)
        XCTAssertEqual(bubble.imageAlt, "A chart")
        XCTAssertEqual(try JSONValue(encoding: block).decode(UIBlock.self), block)
        XCTAssertFalse(UIBlock.kindsWithID.contains("message"), "a message's id stays optional")
        XCTAssertFalse(UIBlock.kindsWithID.contains("image"), "an image's id stays optional")
        XCTAssertNoThrow(try JSONValue.object(["type": .string("image"), "id": .string("chart"),
                                               "source": .string("chart.png")]).decode(UIBlock.self))
        XCTAssertNoThrow(try JSONValue.object(["type": .string("image"), "source": .string("chart.png")])
            .decode(UIBlock.self))
        XCTAssertThrowsError(try JSONValue.object(["type": .string("message"), "id": .string("not an id"),
                                                   "text": .string("x"), "image": .string(picture)])
            .decode(UIBlock.self), "an id must be well formed")
        XCTAssertThrowsError(try JSONValue.object(["type": .string("message"), "text": .string("x"),
                                                   "image": .object(["source": .string("a.png")])])
            .decode(UIBlock.self), "an image that is not a string is refused")

        // Without them, nothing more is written.
        let plain = try JSONValue(encoding: UIBlock(.message(MessageBlock(text: "Hi"))))
        XCTAssertEqual(plain["image"], nil)
        XCTAssertEqual(plain["imageAlt"], nil)
        XCTAssertEqual(try JSONValue(encoding: UIEventResult())["preview"], nil)

        let answer = UIEventResult(preview: UIImagePreview(source: picture, title: "chart.png", caption: "Alice"))
        XCTAssertEqual(try JSONValue(encoding: answer),
                       .object(["preview": .object(["source": .string(picture), "title": .string("chart.png"),
                                                    "caption": .string("Alice")])]))
        XCTAssertEqual(try JSONValue(encoding: answer).decode(UIEventResult.self), answer)
        XCTAssertThrowsError(try JSONValue.object(["preview": .object(["title": .string("x")])])
            .decode(UIEventResult.self), "a preview with no source is refused")
    }
}

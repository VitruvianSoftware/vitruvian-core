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
@testable import VitruvianCodeCore

final class VitruvianA2UICatalogTests: XCTestCase {

    func testAll14TrustCatalogComponentsValidateWhenRequiredPropsPresent() {
        let components: [VitruvianA2UIComponent] = [
            VitruvianA2UIComponent(id: "root", component: "VColumn", props: [
                "children": .array([.string("row"), .string("card"), .string("txt"), .string("st"),
                                    .string("mt"), .string("meter"), .string("seg"), .string("tag"),
                                    .string("ban"), .string("kv"), .string("code"), .string("term"), .string("acts")])
            ]),
            VitruvianA2UIComponent(id: "row", component: "VRow", props: ["children": .array([.string("tag")])]),
            VitruvianA2UIComponent(id: "card", component: "VCard", props: ["title": .string("Entity"), "child": .string("txt")]),
            VitruvianA2UIComponent(id: "txt", component: "VText", props: ["text": .string("Hello")]),
            VitruvianA2UIComponent(id: "st", component: "VStatus", props: ["signal": .string("ok"), "text": .string("Healthy")]),
            VitruvianA2UIComponent(id: "mt", component: "VMetric", props: ["label": .string("Latency"), "value": .string("12ms")]),
            VitruvianA2UIComponent(id: "meter", component: "VMeter", props: ["value": .double(0.75)]),
            VitruvianA2UIComponent(id: "seg", component: "VSegBar", props: ["total": .int(5), "filled": .int(3)]),
            VitruvianA2UIComponent(id: "tag", component: "VTag", props: ["text": .string("L2")]),
            VitruvianA2UIComponent(id: "ban", component: "VBanner", props: ["label": .string("Policy"), "body": .string("Passing")]),
            VitruvianA2UIComponent(id: "kv", component: "VKeyValue", props: ["items": .array([])]),
            VitruvianA2UIComponent(id: "code", component: "VCode", props: ["code": .string("bazel test //...")]),
            VitruvianA2UIComponent(id: "term", component: "VTerminal", props: ["lines": .array([])]),
            VitruvianA2UIComponent(id: "acts", component: "VActionRow", props: ["actions": .array([])]),
        ]
        XCTAssertEqual(VitruvianA2UICatalog.supportedComponents.count, 14)

        let surface = VitruvianA2UISurface(surfaceId: "valid-14", components: components)
        XCTAssertEqual(VitruvianA2UICatalog.validateSurface(surface), [])
    }

    func testFailsClosedOnUnknownCatalogUnknownComponentMissingPropsAndCycles() {
        let badCatalog = VitruvianA2UISurface(
            surfaceId: "bad-cat",
            catalogId: "https://untrusted.example/catalog.json",
            components: [VitruvianA2UIComponent(id: "root", component: "VText", props: ["text": .string("hi")])]
        )
        XCTAssertTrue(VitruvianA2UICatalog.validateSurface(badCatalog).contains { $0.contains("Unsupported A2UI catalog") })

        let unknownType = VitruvianA2UISurface(
            surfaceId: "bad-type",
            components: [
                VitruvianA2UIComponent(id: "root", component: "VColumn", props: ["children": .array([.string("evil")])]),
                VitruvianA2UIComponent(id: "evil", component: "RawHtml", props: ["html": .string("<script>alert(1)</script>")]),
            ]
        )
        XCTAssertTrue(VitruvianA2UICatalog.validateSurface(unknownType).contains { $0.contains("Unsupported A2UI component type") })

        let missingProp = VitruvianA2UISurface(
            surfaceId: "missing-prop",
            components: [VitruvianA2UIComponent(id: "root", component: "VStatus", props: ["signal": .string("ok")])]
        )
        XCTAssertTrue(VitruvianA2UICatalog.validateSurface(missingProp).contains { $0.contains("missing required prop \"text\"") })

        let cyclic = VitruvianA2UISurface(
            surfaceId: "cyclic",
            components: [VitruvianA2UIComponent(id: "root", component: "VColumn", props: ["children": .array([.string("root")])])]
        )
        XCTAssertTrue(VitruvianA2UICatalog.validateSurface(cyclic).contains { $0.contains("Cyclic A2UI reference") })
    }

    func testResolvePathEscapesAndBlocksPrototypePollution() {
        let model: [String: ACPJSONValue] = [
            "pr": .object([
                "title": .string("Add GenUI"),
                "checks": .array([.object(["status": .string("passed")])]),
            ]),
            "a/b": .object(["c~d": .string("unescaped")]),
        ]

        XCTAssertEqual(VitruvianA2UICatalog.resolvePath("/pr/title", in: model), .string("Add GenUI"))
        XCTAssertEqual(VitruvianA2UICatalog.resolvePath("/pr/checks/0/status", in: model), .string("passed"))
        XCTAssertEqual(VitruvianA2UICatalog.resolvePath("/a~1b/c~0d", in: model), .string("unescaped"))

        XCTAssertNil(VitruvianA2UICatalog.resolvePath("relative/path", in: model))
        XCTAssertNil(VitruvianA2UICatalog.resolvePath("/pr/checks/99/status", in: model))
        XCTAssertNil(VitruvianA2UICatalog.resolvePath("/__proto__/polluted", in: model))
        XCTAssertNil(VitruvianA2UICatalog.resolvePath("/constructor/name", in: model))
        XCTAssertNil(VitruvianA2UICatalog.resolvePath("/prototype", in: model))

        let ctx = VitruvianA2UICatalog.resolveActionContext([
            "title": .object(["path": .string("/pr/title")]),
            "num": .object(["literal": .int(42)]),
            "__proto__": .string("bad"),
            "constructor": .string("bad"),
        ], in: model)
        XCTAssertEqual(ctx["title"], .string("Add GenUI"))
        XCTAssertEqual(ctx["num"], .int(42))
        XCTAssertNil(ctx["__proto__"])
        XCTAssertNil(ctx["constructor"])
    }

    func testParsesCanonicalBackstageWrapperAndMessageStream() {
        // 1. Canonical surface JSON
        let canonical = """
        {
          "surfaceId": "svc-1",
          "catalogId": "https://vitruviansoftware.dev/a2ui/catalog/v1",
          "a2uiVersion": "0.9",
          "rootId": "root",
          "dataModel": {"name": "backstage"},
          "components": [{"id": "root", "component": "VTag", "text": {"path": "/name"}, "tone": "ok"}]
        }
        """
        let s1 = VitruvianA2UICatalog.parseSurface(from: canonical)
        XCTAssertEqual(s1?.surfaceId, "svc-1")
        XCTAssertEqual(VitruvianA2UICatalog.validateSurface(s1!), [])

        // 2. Backstage get_entity_a2ui_surface wrapper output
        let wrapper = """
        {
          "entity_ref": "component:default/vitruvian-slack-mcp",
          "mcp_app_uri": "ui://backstage/entity",
          "mcp_app_mime_type": "text/html;profile=mcp-app",
          "surface": \(canonical)
        }
        """
        let s2 = VitruvianA2UICatalog.parseSurface(from: wrapper)
        XCTAssertEqual(s2?.surfaceId, "svc-1")

        // 3. A2UI v0.9 message stream array (Orchestrator / Hub / macagent)
        let stream = """
        [
          {"version": "v0.9", "createSurface": {"surfaceId": "hub-1", "catalogId": "https://vitruviansoftware.dev/a2ui/catalog/v1"}},
          {"version": "v0.9", "updateDataModel": {"surfaceId": "hub-1", "path": "/", "value": {"msg": "Streamed"}}},
          {"version": "v0.9", "updateComponents": {"surfaceId": "hub-1", "components": [{"id": "root", "component": "VText", "text": {"path": "/msg"}}]}}
        ]
        """
        let s3 = VitruvianA2UICatalog.parseSurface(from: stream)
        XCTAssertEqual(s3?.surfaceId, "hub-1")
        XCTAssertEqual(VitruvianA2UICatalog.resolveString(s3?.components.first?.prop("text"), in: s3?.dataModel ?? [:]), "Streamed")

        // 4. DeleteSurface invalidates stream
        let deleted = """
        [
          {"version": "v0.9", "createSurface": {"surfaceId": "hub-2", "catalogId": "https://vitruviansoftware.dev/a2ui/catalog/v1"}},
          {"version": "v0.9", "deleteSurface": {"surfaceId": "hub-2"}}
        ]
        """
        XCTAssertNil(VitruvianA2UICatalog.parseSurface(from: deleted))

        // 5. Ordinary JSON must return nil
        XCTAssertNil(VitruvianA2UICatalog.parseSurface(from: "{\"ok\":true,\"items\":[1,2,3]}"))
    }
}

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
//
// Shared by the standalone Vitruvian Code app and the Code feature of the
// Vitruvian desktop app. Written for Vitruvian and released under MIT by its
// copyright holder on 2026-10-09 (apps/desktop/vitruvian-atrium/UPSTREAM.md).

import Foundation

/// A single component node inside a Vitruvian A2UI v0.9 trust-catalog surface.
public struct VitruvianA2UIComponent: Identifiable, Equatable, Sendable, Codable {
    public let id: String
    public let component: String
    public let props: [String: ACPJSONValue]

    public init(id: String, component: String, props: [String: ACPJSONValue] = [:]) {
        self.id = id
        self.component = component
        self.props = props
    }

    public init(from decoder: any Decoder) throws {
        let raw = try ACPJSONValue(from: decoder)
        guard case .object(var obj) = raw,
              let id = obj.removeValue(forKey: "id")?.stringValue,
              !id.isEmpty,
              let component = obj.removeValue(forKey: "component")?.stringValue,
              !component.isEmpty else {
            throw DecodingError.dataCorrupted(
                DecodingError.Context(
                    codingPath: decoder.codingPath,
                    debugDescription: "A2UI component requires non-empty 'id' and 'component' strings"
                )
            )
        }
        self.id = id
        self.component = component
        self.props = obj
    }

    public func encode(to encoder: any Encoder) throws {
        var obj = props
        obj["id"] = .string(id)
        obj["component"] = .string(component)
        try ACPJSONValue.object(obj).encode(to: encoder)
    }

    public func prop(_ key: String) -> ACPJSONValue? {
        props[key]
    }
}

/// Canonical representation of a parsed Vitruvian A2UI v0.9 surface.
public struct VitruvianA2UISurface: Identifiable, Equatable, Sendable, Codable {
    public var id: String { surfaceId }
    public let surfaceId: String
    public let catalogId: String
    public let a2uiVersion: String
    public let rootId: String
    public let dataModel: [String: ACPJSONValue]
    public let components: [VitruvianA2UIComponent]

    public init(
        surfaceId: String,
        catalogId: String = VitruvianA2UICatalog.catalogID,
        a2uiVersion: String = VitruvianA2UICatalog.a2uiVersion,
        rootId: String = "root",
        dataModel: [String: ACPJSONValue] = [:],
        components: [VitruvianA2UIComponent] = []
    ) {
        self.surfaceId = surfaceId
        self.catalogId = catalogId
        self.a2uiVersion = a2uiVersion
        self.rootId = rootId
        self.dataModel = dataModel
        self.components = components
    }

    private enum CodingKeys: String, CodingKey {
        case surfaceId
        case catalogId
        case a2uiVersion
        case rootId
        case dataModel
        case components
    }

    public init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        let surfaceId = try container.decode(String.self, forKey: .surfaceId)
        let catalogId = try container.decode(String.self, forKey: .catalogId)
        let a2uiVersion = try container.decodeIfPresent(String.self, forKey: .a2uiVersion)
            ?? VitruvianA2UICatalog.a2uiVersion
        let rootId = try container.decodeIfPresent(String.self, forKey: .rootId) ?? "root"
        let dataModel = try container.decodeIfPresent([String: ACPJSONValue].self, forKey: .dataModel) ?? [:]
        let components = try container.decodeIfPresent([VitruvianA2UIComponent].self, forKey: .components) ?? []
        self.init(
            surfaceId: surfaceId,
            catalogId: catalogId,
            a2uiVersion: a2uiVersion,
            rootId: rootId,
            dataModel: dataModel,
            components: components
        )
    }

    /// Pretty-printed JSON representation for diagnostics and copy actions.
    public var formattedJSONString: String {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        guard let data = try? encoder.encode(self),
              let text = String(data: data, encoding: .utf8) else {
            return "{}"
        }
        return text
    }
}

/// User action dispatched from a rendered `VActionRow` button inside an A2UI surface.
public struct VitruvianA2UIActionEvent: Equatable, Sendable {
    public let surfaceId: String
    public let componentId: String
    public let action: String
    public let context: [String: ACPJSONValue]

    public init(
        surfaceId: String,
        componentId: String,
        action: String,
        context: [String: ACPJSONValue] = [:]
    ) {
        self.surfaceId = surfaceId
        self.componentId = componentId
        self.action = action
        self.context = context
    }
}

/// Strict allowlist specification, RFC 6901 pointer resolver, and parser for the
/// Vitruvian custom A2UI trust catalog (matching `packages/design-system/android/.../VitruvianCatalogSpec.kt`
/// and `packages/design-system/web/src/a2ui/catalog.json`).
public enum VitruvianA2UICatalog {
    public static let catalogID = "https://vitruviansoftware.dev/a2ui/catalog/v1"
    public static let a2uiVersion = "0.9"
    public static let confirmTapWindowMs: Int = 4_000

    public struct ComponentSpec: Equatable, Sendable {
        public let name: String
        public let category: String
        public let requiredProps: [String]
        public let optionalProps: [String]

        public init(name: String, category: String, requiredProps: [String], optionalProps: [String]) {
            self.name = name
            self.category = category
            self.requiredProps = requiredProps
            self.optionalProps = optionalProps
        }
    }

    public static let componentSpecs: [String: ComponentSpec] = [
        "VColumn": ComponentSpec(
            name: "VColumn",
            category: "layout",
            requiredProps: ["children"],
            optionalProps: ["gap", "align"]
        ),
        "VRow": ComponentSpec(
            name: "VRow",
            category: "layout",
            requiredProps: ["children"],
            optionalProps: ["gap", "align", "wrap"]
        ),
        "VCard": ComponentSpec(
            name: "VCard",
            category: "layout",
            requiredProps: [],
            optionalProps: ["child", "children", "kicker", "title", "meta", "surface", "live"]
        ),
        "VText": ComponentSpec(
            name: "VText",
            category: "layout",
            requiredProps: ["text"],
            optionalProps: ["variant", "dim"]
        ),
        "VStatus": ComponentSpec(
            name: "VStatus",
            category: "trust",
            requiredProps: ["signal", "text"],
            optionalProps: ["label"]
        ),
        "VMetric": ComponentSpec(
            name: "VMetric",
            category: "trust",
            requiredProps: ["label", "value"],
            optionalProps: ["delta", "down"]
        ),
        "VMeter": ComponentSpec(
            name: "VMeter",
            category: "trust",
            requiredProps: ["value"],
            optionalProps: ["tone", "label"]
        ),
        "VSegBar": ComponentSpec(
            name: "VSegBar",
            category: "trust",
            requiredProps: ["total", "filled"],
            optionalProps: ["warn"]
        ),
        "VTag": ComponentSpec(
            name: "VTag",
            category: "trust",
            requiredProps: ["text"],
            optionalProps: ["tone"]
        ),
        "VBanner": ComponentSpec(
            name: "VBanner",
            category: "trust",
            requiredProps: ["label", "body"],
            optionalProps: ["tone"]
        ),
        "VKeyValue": ComponentSpec(
            name: "VKeyValue",
            category: "trust",
            requiredProps: ["items"],
            optionalProps: []
        ),
        "VCode": ComponentSpec(
            name: "VCode",
            category: "trust",
            requiredProps: ["code"],
            optionalProps: ["title", "copyable"]
        ),
        "VTerminal": ComponentSpec(
            name: "VTerminal",
            category: "trust",
            requiredProps: ["lines"],
            optionalProps: ["title", "framed", "cursor"]
        ),
        "VActionRow": ComponentSpec(
            name: "VActionRow",
            category: "trust",
            requiredProps: ["actions"],
            optionalProps: ["gap"]
        ),
    ]

    public static let supportedComponents: Set<String> = Set(componentSpecs.keys)
    private static let forbiddenSegments: Set<String> = ["__proto__", "constructor", "prototype"]

    // MARK: - Validation (fail closed)

    public static func validateComponentType(_ type: String) -> Bool {
        supportedComponents.contains(type)
    }

    public static func validateComponent(type: String, props: [String: ACPJSONValue]) -> [String] {
        guard let spec = componentSpecs[type] else {
            return ["Unsupported A2UI component type: \"\(type)\""]
        }
        var errors: [String] = []
        for req in spec.requiredProps {
            guard let value = props[req], value != .null else {
                errors.append("Component \"\(type)\" is missing required prop \"\(req)\"")
                continue
            }
        }
        return errors
    }

    /// Validates catalog ID, component allowlist, required properties, root presence, and acyclicity.
    public static func validateSurface(_ surface: VitruvianA2UISurface) -> [String] {
        var errors: [String] = []
        if surface.catalogId != catalogID {
            errors.append("Unsupported A2UI catalog: \"\(surface.catalogId)\"")
        }
        if surface.components.isEmpty {
            errors.append("A2UI surface \"\(surface.surfaceId)\" contains no components")
            return errors
        }

        var byID: [String: VitruvianA2UIComponent] = [:]
        for component in surface.components {
            if byID[component.id] != nil {
                errors.append("Duplicate A2UI component id: \"\(component.id)\"")
            } else {
                byID[component.id] = component
            }
            errors.append(contentsOf: validateComponent(type: component.component, props: component.props))
        }

        guard let root = byID[surface.rootId] else {
            errors.append("Missing root component \"\(surface.rootId)\"")
            return errors
        }

        var visiting: Set<String> = []
        var visited: Set<String> = []
        func walk(_ node: VitruvianA2UIComponent) {
            if visiting.contains(node.id) {
                errors.append("Cyclic A2UI reference at component \"\(node.id)\"")
                return
            }
            if visited.contains(node.id) { return }
            visiting.insert(node.id)
            for childID in childIdentifiers(of: node) {
                if let child = byID[childID] {
                    walk(child)
                } else {
                    errors.append("Missing A2UI child component \"\(childID)\"")
                }
            }
            visiting.remove(node.id)
            visited.insert(node.id)
        }
        walk(root)
        return errors
    }

    public static func childIdentifiers(of component: VitruvianA2UIComponent) -> [String] {
        var ids: [String] = []
        if let single = component.prop("child")?.stringValue, !single.isEmpty {
            ids.append(single)
        }
        if let list = component.prop("children")?.arrayValue {
            for item in list {
                if let id = item.stringValue, !id.isEmpty {
                    ids.append(id)
                }
            }
        }
        return ids
    }

    // MARK: - RFC 6901 JSON Pointer & bound-value resolution

    /// Resolves an RFC 6901 JSON pointer (e.g. `"/checks/0/status"`) against `dataModel`.
    /// Rejects non-pointer strings, out-of-range indices, and prototype-pollution keys.
    public static func resolvePath(_ path: String, in dataModel: [String: ACPJSONValue]) -> ACPJSONValue? {
        if path.isEmpty || path == "/" {
            return .object(dataModel)
        }
        guard path.hasPrefix("/") else { return nil }
        let segments = path.dropFirst().split(separator: "/", omittingEmptySubsequences: false).map { raw in
            String(raw)
                .replacingOccurrences(of: "~1", with: "/")
                .replacingOccurrences(of: "~0", with: "~")
        }

        var current: ACPJSONValue = .object(dataModel)
        for segment in segments {
            if forbiddenSegments.contains(segment) {
                return nil
            }
            switch current {
            case .object(let dict):
                guard let next = dict[segment] else { return nil }
                current = next
            case .array(let arr):
                guard let index = Int(segment), index >= 0, index < arr.count else { return nil }
                current = arr[index]
            default:
                return nil
            }
        }
        return current
    }

    /// Resolves `{ "path": ... }`, `{ "literal": ... }`, `{ "literalString": ... }`, or inline literal.
    public static func resolveValue(_ raw: ACPJSONValue?, in dataModel: [String: ACPJSONValue]) -> ACPJSONValue? {
        guard let raw else { return nil }
        if case .object(let dict) = raw {
            if let path = dict["path"]?.stringValue {
                return resolvePath(path, in: dataModel)
            }
            if let lit = dict["literal"] {
                return lit
            }
            if let litStr = dict["literalString"] {
                return litStr
            }
            if let litNum = dict["literalNumber"] {
                return litNum
            }
            if let litBool = dict["literalBoolean"] {
                return litBool
            }
        }
        return raw
    }

    public static func resolveString(_ raw: ACPJSONValue?, in dataModel: [String: ACPJSONValue]) -> String? {
        guard let resolved = resolveValue(raw, in: dataModel) else { return nil }
        switch resolved {
        case .string(let s): return s
        case .int(let i): return String(i)
        case .double(let d): return String(d)
        case .bool(let b): return b ? "true" : "false"
        case .null, .array, .object: return nil
        }
    }

    public static func resolveDouble(_ raw: ACPJSONValue?, in dataModel: [String: ACPJSONValue]) -> Double? {
        resolveValue(raw, in: dataModel)?.doubleValue
    }

    public static func resolveInt(_ raw: ACPJSONValue?, in dataModel: [String: ACPJSONValue]) -> Int? {
        resolveValue(raw, in: dataModel)?.intValue
    }

    public static func resolveBool(_ raw: ACPJSONValue?, in dataModel: [String: ACPJSONValue]) -> Bool? {
        resolveValue(raw, in: dataModel)?.boolValue
    }

    /// Recursively resolves `{ "path": ... }` / `{ "literal": ... }` entries inside an action context map.
    public static func resolveActionContext(
        _ rawContext: [String: ACPJSONValue]?,
        in dataModel: [String: ACPJSONValue]
    ) -> [String: ACPJSONValue] {
        guard let rawContext else { return [:] }
        var resolved: [String: ACPJSONValue] = [:]
        for (key, value) in rawContext where !forbiddenSegments.contains(key) {
            if let val = resolveContextNode(value, in: dataModel) {
                resolved[key] = val
            }
        }
        return resolved
    }

    private static func resolveContextNode(_ raw: ACPJSONValue, in dataModel: [String: ACPJSONValue]) -> ACPJSONValue? {
        switch raw {
        case .object(let dict):
            if dict["path"] != nil || dict["literal"] != nil || dict["literalString"] != nil {
                return resolveValue(raw, in: dataModel)
            }
            var nested: [String: ACPJSONValue] = [:]
            for (k, v) in dict where !forbiddenSegments.contains(k) {
                if let resolvedChild = resolveContextNode(v, in: dataModel) {
                    nested[k] = resolvedChild
                }
            }
            return .object(nested)
        case .array(let items):
            return .array(items.compactMap { resolveContextNode($0, in: dataModel) })
        default:
            return raw
        }
    }

    // MARK: - Surface Parsing

    /// Attempts to parse a Vitruvian A2UI surface from raw JSON text in three forms:
    /// 1) Canonical surface JSON (`{ surfaceId, catalogId, components, ... }`)
    /// 2) Tool wrapper object containing `"surface": { ... }` (e.g. Backstage `get_entity_a2ui_surface`)
    /// 3) A2UI v0.9 message stream array (`createSurface`, `updateDataModel`, `updateComponents`)
    public static func parseSurface(from jsonString: String) -> VitruvianA2UISurface? {
        let trimmed = jsonString.trimmingCharacters(in: .whitespacesAndNewlines)
        guard (trimmed.hasPrefix("{") || trimmed.hasPrefix("[")),
              let data = trimmed.data(using: .utf8),
              let value = try? JSONDecoder().decode(ACPJSONValue.self, from: data) else {
            return nil
        }
        return parseSurface(from: value)
    }

    /// Attempts to extract a Vitruvian A2UI surface from an already-decoded `ACPJSONValue`.
    public static func parseSurface(from value: ACPJSONValue) -> VitruvianA2UISurface? {
        switch value {
        case .object(let obj):
            if let nested = obj["surface"], let parsedNested = parseCanonicalObject(nested) {
                return parsedNested
            }
            if let msgs = obj["messages"], case .array(let arr) = msgs {
                return parseMessageStream(arr)
            }
            return parseCanonicalObject(value)
        case .array(let arr):
            return parseMessageStream(arr)
        default:
            return nil
        }
    }

    private static func parseCanonicalObject(_ value: ACPJSONValue) -> VitruvianA2UISurface? {
        guard case .object(let obj) = value,
              obj["catalogId"]?.stringValue != nil,
              obj["surfaceId"]?.stringValue != nil,
              obj["components"]?.arrayValue != nil,
              let surface = try? value.decode(VitruvianA2UISurface.self) else {
            return nil
        }
        return surface
    }

    private static func parseMessageStream(_ messages: [ACPJSONValue]) -> VitruvianA2UISurface? {
        var surfaceId: String?
        var catalogId: String?
        var version: String = a2uiVersion
        var rootId: String = "root"
        var dataModel: [String: ACPJSONValue] = [:]
        var components: [VitruvianA2UIComponent] = []
        var deleted = false

        for item in messages {
            guard case .object(let msg) = item else { continue }
            if let v = msg["version"]?.stringValue, !v.isEmpty {
                version = v.hasPrefix("v") ? String(v.dropFirst()) : v
            }
            if case .object(let create)? = msg["createSurface"],
               let sid = create["surfaceId"]?.stringValue,
               let cid = create["catalogId"]?.stringValue {
                surfaceId = sid
                catalogId = cid
                if let explicitRoot = create["rootId"]?.stringValue, !explicitRoot.isEmpty {
                    rootId = explicitRoot
                }
                deleted = false
            } else if case .object(let updateData)? = msg["updateDataModel"] {
                let sid = updateData["surfaceId"]?.stringValue
                if surfaceId == nil || sid == surfaceId {
                    let path = updateData["path"]?.stringValue ?? "/"
                    if path == "/" || path.isEmpty, case .object(let rootObj)? = updateData["value"] {
                        for (k, v) in rootObj where !forbiddenSegments.contains(k) {
                            dataModel[k] = v
                        }
                    } else if path.hasPrefix("/") {
                        let key = String(path.dropFirst())
                        if !key.isEmpty, !key.contains("/"), !forbiddenSegments.contains(key), let v = updateData["value"] {
                            dataModel[key] = v
                        }
                    }
                }
            } else if case .object(let updateComp)? = msg["updateComponents"],
                      let compList = updateComp["components"]?.arrayValue {
                let sid = updateComp["surfaceId"]?.stringValue
                if surfaceId == nil || sid == surfaceId {
                    var parsed: [VitruvianA2UIComponent] = []
                    for compVal in compList {
                        if let comp = try? compVal.decode(VitruvianA2UIComponent.self) {
                            parsed.append(comp)
                        }
                    }
                    if !parsed.isEmpty {
                        components = parsed
                    }
                }
            } else if case .object(let del)? = msg["deleteSurface"],
                      del["surfaceId"]?.stringValue == surfaceId {
                deleted = true
            }
        }

        guard !deleted, let sid = surfaceId, let cid = catalogId else {
            return nil
        }
        return VitruvianA2UISurface(
            surfaceId: sid,
            catalogId: cid,
            a2uiVersion: version,
            rootId: rootId,
            dataModel: dataModel,
            components: components
        )
    }
}

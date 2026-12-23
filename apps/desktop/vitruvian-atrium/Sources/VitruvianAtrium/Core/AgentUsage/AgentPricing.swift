// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Vorssaint

import Foundation

/// US dollars per million tokens, from each provider's published API list.
package struct AgentPrice: Equatable {
    package let input: Double
    package let output: Double
    package let cacheRead: Double
    /// Short-lived cache writes. Providers that do not bill writes separately
    /// charge the input price.
    package let cacheWrite: Double
    /// One-hour cache writes.
    package let cacheWriteLong: Double
    /// Premium for the fast tier, on every token category, where it is sold.
    package var fastMultiplier: Double = 1
    /// A premium on the whole request once the prompt passes a threshold,
    /// for the models that charge one.
    package var longContext: AgentLongContext?

    // Spelled out because a memberwise initializer never leaves its module.
    package init(input: Double, output: Double, cacheRead: Double, cacheWrite: Double, cacheWriteLong: Double, fastMultiplier: Double = 1, longContext: AgentLongContext? = nil) {
        self.input = input
        self.output = output
        self.cacheRead = cacheRead
        self.cacheWrite = cacheWrite
        self.cacheWriteLong = cacheWriteLong
        self.fastMultiplier = fastMultiplier
        self.longContext = longContext
    }
}

/// Past `above` prompt tokens, input and cache rates are multiplied by
/// `input` and output by `output`, on top of any fast tier.
package struct AgentLongContext: Equatable {
    package let above: Int
    package let input: Double
    package let output: Double

    // Spelled out because a memberwise initializer never leaves its module.
    package init(above: Int, input: Double, output: Double) {
        self.above = above
        self.input = input
        self.output = output
    }
}

/// What one response bills, beyond its model.
package struct AgentBillable: Equatable {
    package var tokens = AgentTokens()
    /// Session totals do not reveal individual prompt sizes. Price these at
    /// base rates instead of inferring a long-context request from their sum.
    package var isAggregate = false
    /// The part of `tokens.cacheWrite` kept for an hour.
    package var longCacheWrite = 0
    package var fast = false
    /// Inference pinned to the United States.
    package var domestic = false
    package var webSearches = 0

    // Spelled out because a memberwise initializer never leaves its module.
    package init(tokens: AgentTokens = AgentTokens(), isAggregate: Bool = false, longCacheWrite: Int = 0, fast: Bool = false, domestic: Bool = false, webSearches: Int = 0) {
        self.tokens = tokens
        self.isAggregate = isAggregate
        self.longCacheWrite = longCacheWrite
        self.fast = fast
        self.domestic = domestic
        self.webSearches = webSearches
    }
}

/// Every price the island knows, kept out of the code: a copy ships with the
/// app, and a newer one published with the project replaces it, so a model
/// launched after a release gets its API value without an update. Fields a
/// later list adds are ignored; a list that breaks these rules is refused as a
/// whole, and the last good one stays.
package struct AgentPriceList: Equatable {
    package struct Model: Equatable {
        package let id: String
        package let price: AgentPrice

        // Spelled out because a memberwise initializer never leaves its module.
        package init(id: String, price: AgentPrice) {
            self.id = id
            self.price = price
        }
    }

    package struct Plan: Equatable {
        /// Found inside the plan the agents record, like "max_20x".
        package let match: String
        package let name: String
        package let monthly: Double?

        // Spelled out because a memberwise initializer never leaves its module.
        package init(match: String, name: String, monthly: Double?) {
            self.match = match
            self.name = name
            self.monthly = monthly
        }
    }

    /// Only a list written for this reader is used; a later, incompatible
    /// one waits for an app that understands it.
    package static let schema = 1
    package static let maximumSize = 256 << 10

    package static let defaultGeminiModels: [Model] = [
        Model(id: "gemini-3.8-flash", price: AgentPrice(input: 0.15, output: 0.60, cacheRead: 0.0375, cacheWrite: 0.15, cacheWriteLong: 0.15)),
        Model(id: "gemini-3.7-flash", price: AgentPrice(input: 0.15, output: 0.60, cacheRead: 0.0375, cacheWrite: 0.15, cacheWriteLong: 0.15)),
        Model(id: "gemini-3.5-flash", price: AgentPrice(input: 0.15, output: 0.60, cacheRead: 0.0375, cacheWrite: 0.15, cacheWriteLong: 0.15)),
        Model(id: "gemini-3-pro", price: AgentPrice(input: 1.25, output: 5.00, cacheRead: 0.3125, cacheWrite: 1.25, cacheWriteLong: 1.25)),
        Model(id: "gemini-3.5-pro", price: AgentPrice(input: 1.25, output: 5.00, cacheRead: 0.3125, cacheWrite: 1.25, cacheWriteLong: 1.25)),
    ]

    /// The day the list was last reviewed; the newer of two lists wins.
    package let updated: Date
    package let claude: [Model]
    package let codex: [Model]
    package let gemini: [Model]
    package let claudePlans: [Plan]
    package let codexPlans: [Plan]
    package let webSearch: Double
    package let usOnlyMultiplier: Double

    package static let empty = AgentPriceList(updated: .distantPast, claude: [], codex: [], gemini: defaultGeminiModels,
                                              claudePlans: [], codexPlans: [], webSearch: 0, usOnlyMultiplier: 1)

    package init(updated: Date, claude: [Model], codex: [Model], gemini: [Model] = defaultGeminiModels,
                 claudePlans: [Plan], codexPlans: [Plan], webSearch: Double, usOnlyMultiplier: Double) {
        self.updated = updated
        self.claude = claude
        self.codex = codex
        self.gemini = gemini
        self.claudePlans = claudePlans
        self.codexPlans = codexPlans
        self.webSearch = webSearch
        self.usOnlyMultiplier = usOnlyMultiplier
    }

    package static func decode(_ data: Data) -> AgentPriceList? {
        guard data.count <= maximumSize,
              let json = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any],
              number(json["schema"], in: 1...1_000) == Double(schema),
              let updated = (json["updated"] as? String).flatMap(day),
              let claude = json["claude"] as? [String: Any], let codex = json["codex"] as? [String: Any],
              let claudeModels = models(claude["models"], prefix: "claude-"),
              let codexModels = models(codex["models"], prefix: nil),
              let claudePlans = plans(claude["plans"]), let codexPlans = plans(codex["plans"]),
              let webSearch = number(claude["webSearch"], in: 0...1),
              let usOnly = number(claude["usOnlyMultiplier"], in: 1...3) else { return nil }
        let geminiModels = (json["gemini"] as? [String: Any]).flatMap { models($0["models"], prefix: "gemini-") } ?? defaultGeminiModels
        return AgentPriceList(updated: updated, claude: claudeModels, codex: codexModels, gemini: geminiModels,
                              claudePlans: claudePlans, codexPlans: codexPlans, webSearch: webSearch,
                              usOnlyMultiplier: usOnly)
    }

    /// The newer of the list inside the app and the last one downloaded. On
    /// the same day the download wins, since it may carry a correction.
    package static func newer(_ shipped: AgentPriceList?, _ downloaded: AgentPriceList?) -> AgentPriceList? {
        guard let downloaded else { return shipped }
        guard let shipped else { return downloaded }
        return downloaded.updated >= shipped.updated ? downloaded : shipped
    }

    private static func models(_ value: Any?, prefix: String?) -> [Model]? {
        guard let entries = value as? [[String: Any]], (1...500).contains(entries.count) else { return nil }
        var result: [Model] = []
        var seen = Set<String>()
        for entry in entries {
            guard let id = entry["id"] as? String, identifier(id, length: 64), seen.insert(id).inserted,
                  prefix.map(id.hasPrefix) ?? !id.hasPrefix("claude-"),
                  let input = number(entry["input"], in: 0...1_000),
                  let output = number(entry["output"], in: 0...1_000),
                  let cacheRead = number(entry["cacheRead"], in: 0...1_000) else { return nil }
            // Fields left out fall back to plain input pricing, the way
            // providers without separate cache writes bill them.
            let cacheWrite = entry["cacheWrite"] == nil ? input : number(entry["cacheWrite"], in: 0...1_000)
            let cacheWriteLong = entry["cacheWriteLong"] == nil ? cacheWrite : number(entry["cacheWriteLong"], in: 0...1_000)
            let fast = entry["fastMultiplier"] == nil ? 1 : number(entry["fastMultiplier"], in: 1...10)
            guard let cacheWrite, let cacheWriteLong, let fast else { return nil }
            var long: AgentLongContext?
            if let value = entry["longContext"] {
                guard let object = value as? [String: Any],
                      let above = number(object["above"], in: 1_000...10_000_000),
                      let longInput = number(object["inputMultiplier"], in: 1...10),
                      let longOutput = number(object["outputMultiplier"], in: 1...10) else { return nil }
                long = AgentLongContext(above: Int(above), input: longInput, output: longOutput)
            }
            result.append(Model(id: id, price: AgentPrice(input: input, output: output, cacheRead: cacheRead,
                                                          cacheWrite: cacheWrite, cacheWriteLong: cacheWriteLong,
                                                          fastMultiplier: fast, longContext: long)))
        }
        return result
    }

    private static func plans(_ value: Any?) -> [Plan]? {
        guard let entries = value as? [[String: Any]], entries.count <= 50 else { return nil }
        var result: [Plan] = []
        for entry in entries {
            guard let match = entry["match"] as? String, identifier(match, length: 40),
                  let name = (entry["name"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines),
                  (1...24).contains(name.count) else { return nil }
            let monthly = entry["monthly"] == nil ? nil : number(entry["monthly"], in: 0...100_000)
            guard entry["monthly"] == nil || monthly != nil else { return nil }
            result.append(Plan(match: match, name: name, monthly: monthly))
        }
        return result
    }

    /// Lowercase letters, digits, dots, dashes and underscores: the shape of
    /// every model and plan the agents record.
    private static func identifier(_ text: String, length: Int) -> Bool {
        (1...length).contains(text.count) && text.unicodeScalars.allSatisfy {
            ("a"..."z").contains($0) || ("0"..."9").contains($0) || $0 == "." || $0 == "-" || $0 == "_"
        }
    }

    /// A finite number inside `range`; a JSON true or false is not one.
    private static func number(_ value: Any?, in range: ClosedRange<Double>) -> Double? {
        guard let number = value as? NSNumber, CFGetTypeID(number) != CFBooleanGetTypeID() else { return nil }
        let double = number.doubleValue
        return double.isFinite && range.contains(double) ? double : nil
    }

    /// "2026-09-22", read as that day in UTC.
    private static func day(_ text: String) -> Date? {
        let parts = text.split(separator: "-").compactMap { Int($0) }
        guard parts.count == 3, (2024...2100).contains(parts[0]) else { return nil }
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(identifier: "UTC") ?? .gmt
        let components = DateComponents(year: parts[0], month: parts[1], day: parts[2])
        guard components.isValidDate(in: calendar) else { return nil }
        return calendar.date(from: components)
    }

    // Spelled out because a memberwise initializer never leaves its module.
    package init(updated: Date, claude: [Model], codex: [Model], claudePlans: [Plan], codexPlans: [Plan], webSearch: Double, usOnlyMultiplier: Double) {
        self.init(updated: updated, claude: claude, codex: codex, gemini: Self.defaultGeminiModels,
                  claudePlans: claudePlans, codexPlans: codexPlans, webSearch: webSearch, usOnlyMultiplier: usOnlyMultiplier)
    }
}

/// Costs are what the same traffic would bill through the API. A plan pays a
/// flat price instead, so the island presents them as API value.
package enum AgentPricing {
    private static let lock = NSLock()
    /// Read and written only under `lock`.
    nonisolated(unsafe) private static var installed = AgentPriceList.empty
    /// Read and written only under `lock`.
    nonisolated(unsafe) private static var priceCache: [String: AgentPrice?] = [:]

    /// The list prices come from, safe to read from any thread.
    package static var list: AgentPriceList { lock.withLock { installed } }

    /// Makes `list` the one prices come from; false when nothing changes.
    @discardableResult
    package static func install(_ list: AgentPriceList) -> Bool {
        lock.withLock {
            guard installed != list else { return false }
            installed = list
            priceCache.removeAll(keepingCapacity: true)
            return true
        }
    }

    private static func cachedPricing(for model: String) -> (price: AgentPrice?, webSearch: Double, usOnlyMultiplier: Double) {
        lock.withLock {
            let resolved: AgentPrice?
            if let hit = priceCache[model] {
                resolved = hit
            } else {
                resolved = price(for: model, in: installed)
                priceCache[model] = resolved
            }
            return (resolved, installed.webSearch, installed.usOnlyMultiplier)
        }
    }

    /// Provider prefixes, snapshot dates and context tags vary by where the
    /// model runs; the family name in the middle does not.
    package static func normalized(_ model: String) -> String {
        var id = model.lowercased().trimmingCharacters(in: .whitespacesAndNewlines)
        if let range = id.range(of: "claude-") { id = String(id[range.lowerBound...]) }
        // Copilot names Claude point releases with a dot where Anthropic's
        // own logs and the public price list use a dash.
        if id.hasPrefix("claude-") { id = id.replacingOccurrences(of: ".", with: "-") }
        if let slash = id.lastIndex(of: "/") { id = String(id[id.index(after: slash)...]) }
        for marker in ["@", "["] {
            if let index = id.firstIndex(of: Character(marker)) { id = String(id[..<index]) }
        }
        return id
    }

    /// Words that make a variant a model of its own, with its own price.
    package static let siblings = ["mini", "nano", "pro", "lite", "research", "search", "audio", "realtime",
                           "transcribe", "tts", "cyber", "image"]

    /// The longest matching family wins, so a point release the list names
    /// never inherits the price of the version it extends.
    package static func price(for model: String, in list: AgentPriceList = AgentPricing.list) -> AgentPrice? {
        let id = normalized(model)
        let table: [AgentPriceList.Model]
        if id.hasPrefix("claude-") {
            table = list.claude
        } else if id.hasPrefix("gemini-") {
            table = list.gemini
        } else {
            table = list.codex
        }
        guard let match = table.filter({ matches(id, family: $0.id) })
            .max(by: { $0.id.count < $1.id.count }) else { return nil }
        // A smaller, larger or specialized sibling the list does not name is
        // priced very differently from its family; better no figure than a
        // wrong one.
        let rest = id.dropFirst(match.id.count)
        if siblings.contains(where: { rest.contains($0) }) { return nil }
        return match.price
    }

    /// A family matches at a word boundary: "gpt-5" is not "gpt-5.1", and a
    /// number after it names another version, so "claude-opus-5" is not a
    /// later "claude-opus-5-6". A snapshot date after it is the same model.
    private static func matches(_ id: String, family: String) -> Bool {
        guard id.hasPrefix(family) else { return false }
        let rest = id.dropFirst(family.count)
        guard let next = rest.first else { return true }
        guard next == "-" || next == "_" || next == ":" else { return false }
        let number = rest.dropFirst().prefix { $0.isNumber }
        return number.isEmpty || number.count >= 4
    }

    private static let localProviderIDs: Set<String> = [
        "omlx", "o-mlx", "o_mlx", "ollama", "lmstudio", "lm-studio", "lm_studio",
    ]

    private static let qwenPackagingTags: Set<String> = [
        "latest", "mlx", "omlx", "gguf", "awq", "gptq", "dwq", "mtp",
        "bf16", "fp16", "fp8", "fp4", "int8", "int4", "mxfp4", "mxfp8", "nvfp4",
    ]

    /// Whether the upstream provider (or a provider prefix on `model` when
    /// `providerID` is empty) is a local inference runtime with zero API cost.
    package static func isLocalProvider(_ providerID: String, model: String = "") -> Bool {
        let raw = providerID.lowercased().trimmingCharacters(in: .whitespacesAndNewlines)
        if !raw.isEmpty {
            return localProviderIDs.contains(raw)
        }
        let lowerModel = model.lowercased().trimmingCharacters(in: .whitespacesAndNewlines)
        guard let slash = lowerModel.firstIndex(of: "/") else { return false }
        return localProviderIDs.contains(String(lowerModel[..<slash]))
    }

    package static func cost(_ billable: AgentBillable, model: String, upstreamProvider: String = "") -> (cost: Double?, savings: Double) {
        if isLocalProvider(upstreamProvider, model: model) { return (0, 0) }
        // Activity-only records establish a date, not unpriced token usage.
        if billable.isAggregate && billable.tokens.total == 0 { return (0, 0) }
        let (resolvedPrice, webSearchRate, usOnlyMultiplier) = cachedPricing(for: model)
        guard let price = resolvedPrice else { return (nil, 0) }
        let tokens = billable.tokens
        let long = min(max(0, billable.longCacheWrite), tokens.cacheWrite)
        var multiplier = billable.fast ? price.fastMultiplier : 1
        if billable.domestic { multiplier *= usOnlyMultiplier }
        var inputRate = multiplier
        var outputRate = multiplier
        if !billable.isAggregate, let long = price.longContext, tokens.prompt > long.above {
            inputRate *= long.input
            outputRate *= long.output
        }
        let cost = (Double(tokens.input) * price.input * inputRate
                    + Double(tokens.cacheWrite - long) * price.cacheWrite * inputRate
                    + Double(long) * price.cacheWriteLong * inputRate
                    + Double(tokens.cacheRead) * price.cacheRead * inputRate
                    + Double(tokens.output) * price.output * outputRate) / 1_000_000
            + Double(max(0, billable.webSearches)) * webSearchRate
        let savings = Double(tokens.cacheRead) * max(0, price.input - price.cacheRead) * inputRate / 1_000_000
        return (cost, savings)
    }

    /// Readable model names: "claude-opus-5-5" reads "Opus 5.5" and
    /// "gpt-6-astra" reads "GPT-6 Astra". Built from the name itself, so a
    /// model no list knows yet still reads well.
    package static func displayName(_ model: String) -> String {
        let id = normalized(model)
        guard !id.isEmpty else { return "" }
        if id.hasPrefix("gemini-") {
            var parts = id.dropFirst(7).split(separator: "-").map(String.init)
            parts.removeAll { $0 == "latest" }
            parts.removeAll { $0.count >= 6 && $0.allSatisfy(\.isNumber) }
            return (["Gemini"] + parts.map(\.capitalized)).joined(separator: " ")
        }
        if id.hasPrefix("claude-") {
            // A router's tag after a colon, like ":thinking", is a mode of the same model.
            let family = id.split(separator: ":", maxSplits: 1).first.map(String.init) ?? id
            var parts = family.dropFirst(7).split(separator: "-").map(String.init)
            // Snapshot dates and version suffixes add nothing to a name.
            parts.removeAll { $0.count >= 6 && $0.allSatisfy(\.isNumber) }
            parts.removeAll { $0.hasPrefix("v") && $0.dropFirst().first?.isNumber == true }
            parts.removeAll { $0 == "latest" }
            let words = parts.filter { !$0.allSatisfy({ $0.isNumber || $0 == "." }) }
            let versions = parts.filter { $0.allSatisfy({ $0.isNumber || $0 == "." }) }
            let version = versions.joined(separator: ".")
            let name = [words.first?.capitalized ?? "", version] + words.dropFirst().map(\.capitalized)
            return name.filter { !$0.isEmpty }.joined(separator: " ")
        }
        if isQwenModel(id) {
            return formatQwenDisplayName(id)
        }
        guard id.hasPrefix("gpt-") else { return id }
        var parts = id.dropFirst(4).split(separator: "-").map(String.init)
        // An alias names whatever it points to today.
        parts.removeAll { $0 == "latest" }
        // A dated snapshot, "-2026-10-01" or "-20261001", is the same model.
        parts.removeAll { $0.count >= 6 && $0.allSatisfy(\.isNumber) }
        if parts.count >= 4, let year = Int(parts[parts.count - 3]), (2000...2100).contains(year),
           parts.suffix(2).allSatisfy({ $0.count == 2 && $0.allSatisfy(\.isNumber) }) {
            parts.removeLast(3)
        }
        guard let first = parts.first else { return "GPT" }
        let head = first.first?.isNumber == true ? "GPT-" + first : "GPT " + first.capitalized
        return ([head] + parts.dropFirst().map(\.capitalized)).joined(separator: " ")
    }

    private static func isQwenModel(_ id: String) -> Bool {
        guard id.hasPrefix("qwen") else { return false }
        guard let next = id.dropFirst(4).first else { return true }
        return next.isNumber || next == "-" || next == ":" || next == "."
    }

    private static func isParameterSize(_ part: String) -> Bool {
        guard part.hasSuffix("b") else { return false }
        let digits = part.dropLast()
        guard !digits.isEmpty, digits.first?.isNumber == true, digits.last?.isNumber == true else { return false }
        return digits.allSatisfy { $0.isNumber || $0 == "." }
    }

    private static func isActiveParameterSize(_ part: String) -> Bool {
        part.hasPrefix("a") && isParameterSize(String(part.dropFirst()))
    }

    private static func isQwenPackagingTag(_ part: String) -> Bool {
        if qwenPackagingTags.contains(part) { return true }
        if part.count >= 6 && part.allSatisfy(\.isNumber) { return true }
        if part.hasSuffix("bit") {
            let width = part.dropLast(3)
            if !width.isEmpty && width.allSatisfy(\.isNumber) { return true }
        }
        if part.hasPrefix("oq") && part.dropFirst(2).first?.isNumber == true { return true }
        if part.hasPrefix("iq") && part.dropFirst(2).first?.isNumber == true { return true }
        if part.hasPrefix("dwq") && part.dropFirst(3).first?.isNumber == true { return true }
        if part.hasPrefix("q") && part.dropFirst().first?.isNumber == true { return true }
        return false
    }

    private static func formatQwenDisplayName(_ id: String) -> String {
        var parts = id.split(whereSeparator: { $0 == "-" || $0 == ":" }).map(String.init)
        guard let rawHead = parts.first else { return "Qwen" }
        parts.removeFirst()
        // A trailing YYYY-MM-DD snapshot date is the same model.
        if parts.count >= 3, let year = Int(parts[parts.count - 3]), (2000...2100).contains(year),
           parts.suffix(2).allSatisfy({ $0.count == 2 && $0.allSatisfy(\.isNumber) }) {
            parts.removeLast(3)
        }
        parts.removeAll(where: isQwenPackagingTag)
        let head = "Qwen" + rawHead.dropFirst(4)
        var formatted: [String] = [head]
        var previousWasSize = false
        for part in parts {
            if isParameterSize(part) {
                formatted.append(part.uppercased())
                previousWasSize = true
            } else if isActiveParameterSize(part) {
                let active = part.uppercased()
                if previousWasSize, let last = formatted.popLast() {
                    formatted.append("\(last)-\(active)")
                } else {
                    formatted.append(active)
                }
                previousWasSize = false
            } else {
                formatted.append(part == "vl" ? "VL" : part.capitalized)
                previousWasSize = false
            }
        }
        return formatted.joined(separator: " ")
    }

    /// Readable upstream provider names for multi-backend routers like OpenCode.
    package static func upstreamDisplayName(providerID: String, model: String = "") -> String {
        let raw = providerID.lowercased().trimmingCharacters(in: .whitespacesAndNewlines)
        switch raw {
        case "anthropic": return "Anthropic"
        case "google", "gemini", "google-vertex", "vertex": return "Google"
        case "opencode": return "OpenCode Zen"
        case "github-copilot", "copilot": return "GitHub Copilot"
        case "lmstudio", "lm-studio", "lm_studio": return "LM Studio"
        case "omlx", "o-mlx", "o_mlx": return "oMLX"
        case "openai": return "OpenAI"
        case "openrouter": return "OpenRouter"
        case "ollama": return "Ollama"
        case "qwen": return "Qwen"
        case "bedrock", "amazon-bedrock": return "AWS Bedrock"
        case "deepseek": return "DeepSeek"
        case "xai": return "xAI"
        case "":
            let lowerModel = model.lowercased().trimmingCharacters(in: .whitespacesAndNewlines)
            if lowerModel.hasPrefix("omlx/") || lowerModel.hasPrefix("o-mlx/") || lowerModel.hasPrefix("o_mlx/") {
                return "oMLX"
            }
            if lowerModel.hasPrefix("ollama/") { return "Ollama" }
            if lowerModel.hasPrefix("lmstudio/") || lowerModel.hasPrefix("lm-studio/") || lowerModel.hasPrefix("lm_studio/") {
                return "LM Studio"
            }
            if lowerModel.contains("claude") { return "Anthropic" }
            if lowerModel.contains("gemini") { return "Google" }
            if lowerModel.contains("gpt-") || lowerModel.hasPrefix("o1") || lowerModel.hasPrefix("o3") || lowerModel.hasPrefix("o4") {
                return "OpenAI"
            }
            if lowerModel.contains("deepseek") { return "DeepSeek" }
            if lowerModel.contains("qwen") { return "Qwen" }
            return "OpenCode Zen"
        default:
            return raw.replacingOccurrences(of: "-", with: " ")
                .replacingOccurrences(of: "_", with: " ")
                .split(separator: " ")
                .map(\.capitalized)
                .joined(separator: " ")
        }
    }
}

/// Subscriptions, recognized from what the agents keep on disk.
package enum AgentPlans {
    package static func claude(organizationType: String?, rateLimitTier: String?,
                       list: AgentPriceList = AgentPricing.list) -> AgentPlan? {
        let type = (organizationType ?? "").lowercased()
        let recorded = (rateLimitTier ?? "").lowercased() + " " + type
        if let plan = list.claudePlans.first(where: { recorded.contains($0.match) }) {
            return AgentPlan(name: plan.name, monthlyPrice: plan.monthly)
        }
        // A plan newer than the list still shows its own name.
        let name = type.replacingOccurrences(of: "claude_", with: "").replacingOccurrences(of: "_", with: " ")
            .trimmingCharacters(in: .whitespaces)
        return name.isEmpty ? nil : AgentPlan(name: name.capitalized, monthlyPrice: nil)
    }

    package static func codex(planType: String?, list: AgentPriceList = AgentPricing.list) -> AgentPlan? {
        guard let raw = planType?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased(),
              !raw.isEmpty else { return nil }
        if let plan = list.codexPlans.first(where: { $0.match == raw }) {
            return AgentPlan(name: plan.name, monthlyPrice: plan.monthly)
        }
        return AgentPlan(name: raw.prefix(1).uppercased() + raw.dropFirst(), monthlyPrice: nil)
    }
}

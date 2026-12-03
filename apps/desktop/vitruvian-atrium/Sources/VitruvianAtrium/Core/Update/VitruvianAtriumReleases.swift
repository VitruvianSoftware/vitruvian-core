// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 VitruvianSoftware

import Foundation

/// Where Vitruvian Atrium's own releases are published, and how the update check
/// reads them.
///
/// Releases are tags of the public monorepo, `vitruvian-atrium-v3.51.0` and so on.
/// That repository releases many products, so GitHub's "latest release" is
/// usually some other product's. The check lists the tags that start with
/// `vitruvian-atrium-v`, keeps those that name a version, and takes the newest.
///
/// None of it uses api.github.com. Without a token that API allows 60
/// requests an hour per network address, shared by every program on the
/// network, and something on a home network can spend them all (2026-10-15:
/// "Couldn't check: GitHub is limiting requests" while the app had made no
/// request). Instead the check asks:
/// - git itself for the tags (the request `git ls-remote` makes), which is
///   not counted against that limit and answers with every matching tag;
/// - the release's download link, with HEAD, for whether the universal disk
///   image is uploaded yet and how large it is;
/// - the changelog at the tag, as raw text, for the notes, and only when the
///   release will be offered.
///
/// GitHub's releases Atom feed is not used: it lists the newest ten releases
/// of every product in the repository, so a run of other products' releases
/// pushes Vitruvian Atrium's out of it.
package enum VitruvianAtriumReleases {
    package static let owner = "VitruvianSoftware"
    package static let repository = "vitruvian-core"
    package static let tagPrefix = "vitruvian-atrium-v"
    package static let betaTag = "vitruvian-atrium-beta-latest"
    package static let betaDiskImageName = "VitruvianAtrium-beta-universal.dmg"

    // MARK: - Where

    /// Git's own endpoint for listing a repository's refs.
    package static var tagListURL: URL {
        URL(string: "https://github.com/\(owner)/\(repository).git/git-upload-pack")!
    }

    /// The universal disk image of a release. A fixed address per tag, which
    /// GitHub redirects to the file; not an API call.
    package static func diskImageURL(tag: String, version: String) -> URL {
        URL(string: "https://github.com/\(owner)/\(repository)/releases/download/\(tag)/\(diskImageName(version: version))")!
    }

    /// The universal disk image of the rolling beta release.
    package static var betaDiskImageURL: URL {
        URL(string: "https://github.com/\(owner)/\(repository)/releases/download/\(betaTag)/\(betaDiskImageName)")!
    }

    /// The app's changelog as it was at the tag or commit. release-please writes
    /// the release's notes from the same section.
    package static func changelogURL(tag: String) -> URL {
        URL(string: "https://raw.githubusercontent.com/\(owner)/\(repository)/\(tag)/apps/desktop/vitruvian-atrium/CHANGELOG.md")!
    }

    /// The app's `Info.plist` at a git ref (commit SHA or tag), used to read
    /// the bundle marketing version shipped by a rolling beta build.
    package static func infoPlistURL(ref: String) -> URL {
        URL(string: "https://raw.githubusercontent.com/\(owner)/\(repository)/\(ref)/apps/desktop/vitruvian-atrium/Resources/Info.plist")!
    }

    /// The disk image the updater installs: the universal build, signed with
    /// the Developer ID and notarized, which runs on Apple silicon and Intel
    /// alike. Named exactly, because a release carries per-architecture
    /// images too.
    package static func diskImageName(version: String) -> String {
        "VitruvianAtrium-\(version)-universal.dmg"
    }

    // MARK: - The requests

    /// Git protocol version 2's `ls-refs`, asking only for tags that start
    /// with `tagPrefix`: the request `git ls-remote <repo> 'refs/tags/vitruvian-atrium-v*'`
    /// sends. Each line is a pkt-line (four hex digits giving its length,
    /// those four included); `0001` ends the command and `0000` the request.
    package static var tagListRequestBody: Data {
        pktLine("command=ls-refs\n") + Data("0001".utf8)
            + pktLine("ref-prefix refs/tags/\(tagPrefix)\n") + Data("0000".utf8)
    }

    /// When `includeBetas` is true, asks git for peeled commit SHAs and includes
    /// the rolling `vitruvian-atrium-beta-latest` tag alongside `vitruvian-atrium-v*`.
    package static func tagListRequestBody(includeBetas: Bool) -> Data {
        guard includeBetas else { return tagListRequestBody }
        return pktLine("command=ls-refs\n") + Data("0001".utf8)
            + pktLine("peel\n")
            + pktLine("ref-prefix refs/tags/\(tagPrefix)\n")
            + pktLine("ref-prefix refs/tags/\(betaTag)\n")
            + Data("0000".utf8)
    }

    private static func pktLine(_ text: String) -> Data {
        let payload = Data(text.utf8)
        return Data(String(format: "%04x", payload.count + 4).utf8) + payload
    }

    package static func tagListRequest() -> URLRequest {
        var request = request(tagListURL)
        request.httpMethod = "POST"
        request.setValue("version=2", forHTTPHeaderField: "Git-Protocol")
        request.setValue("application/x-git-upload-pack-request", forHTTPHeaderField: "Content-Type")
        request.setValue("application/x-git-upload-pack-result", forHTTPHeaderField: "Accept")
        request.httpBody = tagListRequestBody
        return request
    }

    package static func tagListRequest(includeBetas: Bool) -> URLRequest {
        guard includeBetas else { return tagListRequest() }
        var req = tagListRequest()
        req.httpBody = tagListRequestBody(includeBetas: true)
        return req
    }

    /// HEAD, so nothing is downloaded: the status says whether the image is
    /// there, and Content-Length its size.
    package static func diskImageRequest(tag: String, version: String) -> URLRequest {
        var request = request(diskImageURL(tag: tag, version: version))
        request.httpMethod = "HEAD"
        return request
    }

    package static func betaDiskImageRequest() -> URLRequest {
        var req = request(betaDiskImageURL)
        req.httpMethod = "HEAD"
        return req
    }

    package static func infoPlistRequest(ref: String) -> URLRequest {
        var req = request(infoPlistURL(ref: ref))
        req.cachePolicy = .useProtocolCachePolicy
        return req
    }

    package static func changelogRequest(tag: String) -> URLRequest {
        var request = request(changelogURL(tag: tag))
        // The changelog is long and changes only with a release; GitHub lets
        // it be reused for five minutes.
        request.cachePolicy = .useProtocolCachePolicy
        return request
    }

    private static func request(_ url: URL) -> URLRequest {
        var request = URLRequest(url: url)
        request.setValue("Vitruvian Atrium/\(AppInfo.version)", forHTTPHeaderField: "User-Agent")
        request.cachePolicy = .reloadIgnoringLocalCacheData
        request.timeoutInterval = 30
        return request
    }

    // MARK: - Reading the replies

    /// A tag name and its target commit SHA from git's `ls-refs` reply.
    package struct TagRef: Sendable, Equatable {
        package let tag: String
        package let sha: String

        package init(tag: String, sha: String) {
            self.tag = tag
            self.sha = sha
        }
    }

    /// The tag names and commit SHAs in an `ls-refs` reply, preferring any `peeled:<sha>`
    /// attribute for annotated tags. Nil for a reply that is not a valid pkt-line list.
    package static func tagRefs(fromRefList data: Data) -> [TagRef]? {
        let bytes = [UInt8](data)
        var index = 0
        var refs: [TagRef] = []
        while index + 4 <= bytes.count {
            let header = bytes[index..<(index + 4)]
            guard header.allSatisfy({ Character(UnicodeScalar($0)).isHexDigit }),
                  let length = Int(String(decoding: header, as: UTF8.self), radix: 16) else { return nil }
            if length == 0 { return refs }
            // `0001` and `0002` are separators with no payload.
            if length < 4 { index += 4; continue }
            guard index + length <= bytes.count else { return nil }
            let line = String(decoding: bytes[(index + 4)..<(index + length)], as: UTF8.self)
                .trimmingCharacters(in: .newlines)
            index += length
            if line.hasPrefix("ERR ") { return nil }
            // "<object id> <ref name>", then optional attributes such as "peeled:<oid>".
            let fields = line.split(separator: " ")
            guard fields.count >= 2 else { return nil }
            let ref = fields[1]
            if ref.hasPrefix("refs/tags/") {
                let peeled = fields.dropFirst(2).first(where: { $0.hasPrefix("peeled:") })
                    .map { String($0.dropFirst("peeled:".count)) }
                let sha = peeled ?? String(fields[0])
                refs.append(TagRef(tag: String(ref.dropFirst("refs/tags/".count)), sha: sha))
            }
        }
        return nil
    }

    /// The tag names in an `ls-refs` reply, in the order git sent them. Nil
    /// for a reply that is not one: an error line, a malformed length, or a
    /// reply cut short before its closing `0000`.
    package static func tags(fromRefList data: Data) -> [String]? {
        tagRefs(fromRefList: data)?.map(\.tag)
    }

    /// Reads `CFBundleShortVersionString` from a raw `Info.plist` payload.
    package static func shortVersion(fromInfoPlist data: Data) -> String? {
        guard let plist = try? PropertyListSerialization.propertyList(from: data, format: nil) as? [String: Any],
              let raw = (plist["CFBundleShortVersionString"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines),
              !raw.isEmpty else { return nil }
        return raw
    }

    /// The version a tag names, or nil when it is not a Vitruvian Atrium release:
    /// another product whose name happens to start the same way
    /// (`vitruvian-viewer-v1.0.0`), the rolling beta (`vitruvian-atrium-beta-latest`,
    /// whose version label sorts below the release it was built after), or
    /// anything malformed.
    package static func version(ofTag tag: String) -> String? {
        guard tag.hasPrefix(tagPrefix) else { return nil }
        let version = String(tag.dropFirst(tagPrefix.count))
        guard version.range(of: #"^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z]+(\.[0-9A-Za-z]+)*)?$"#,
                            options: .regularExpression) != nil else { return nil }
        return version
    }

    /// The newest release tag, by version, not by the order listed (which is
    /// alphabetical, so 3.9.0 comes after 3.52.1). Pre-releases count only
    /// when the person asked for betas. Nil when none names a release.
    package static func newestTag(in tags: [String], includeBetas: Bool) -> String? {
        var newest: (tag: String, version: UpdateServiceSupport.SemanticVersion)?
        for tag in tags {
            guard let raw = version(ofTag: tag),
                  let version = UpdateServiceSupport.SemanticVersion(raw: raw),
                  includeBetas || !version.isPrerelease else { continue }
            if newest.map({ version > $0.version }) ?? true {
                newest = (tag, version)
            }
        }
        return newest?.tag
    }

    // MARK: - The check

    /// One HTTP reply, with the parts the check reads.
    package struct Reply: Sendable {
        package let status: Int
        package let body: Data
        package let headers: [String: String]

        package init(status: Int, body: Data = Data(), headers: [String: String] = [:]) {
            self.status = status
            self.body = body
            self.headers = Dictionary(uniqueKeysWithValues: headers.map { ($0.key.lowercased(), $0.value) })
        }

        package func header(_ name: String) -> String? { headers[name.lowercased()] }
    }

    /// Sends one request. The app's is `live`; tests answer from fixtures.
    package typealias Transport = @Sendable (URLRequest) async throws -> Reply

    package static let live: Transport = { request in
        let (data, response) = try await URLSession.shared.data(for: request)
        guard let http = response as? HTTPURLResponse else { throw URLError(.badServerResponse) }
        var headers: [String: String] = [:]
        for (key, value) in http.allHeaderFields {
            if let key = key as? String, let value = value as? String { headers[key] = value }
        }
        return Reply(status: http.statusCode, body: data, headers: headers)
    }

    /// The newest Vitruvian Atrium release, as the check found it.
    package struct Found: Sendable, Equatable {
        package let tag: String
        package let version: String
        /// Nil when the release is tagged but its universal image is not
        /// uploaded yet (the release pipeline adds it after tagging).
        package let diskImageURL: URL?
        package let diskImageBytes: Int64?
        /// The `CFBundleShortVersionString` inside the bundle for rolling betas
        /// (e.g. `"3.105.0"` when `version` is `"3.105.0-beta.703e458"`).
        package let bundleVersion: String?
        /// The commit SHA for rolling beta builds, used to avoid reinstalling the same build.
        package let commit: String?

        package init(tag: String,
                     version: String,
                     diskImageURL: URL?,
                     diskImageBytes: Int64?,
                     bundleVersion: String? = nil,
                     commit: String? = nil) {
            self.tag = tag
            self.version = version
            self.diskImageURL = diskImageURL
            self.diskImageBytes = diskImageBytes
            self.bundleVersion = bundleVersion
            self.commit = commit
        }

        /// What the update selection weighs. The tag name is the bare version,
        /// which is what the installer expects inside the image.
        package func candidate(notes: String?) -> UpdateServiceSupport.ReleaseCandidate {
            let parsed = UpdateServiceSupport.SemanticVersion(raw: version)
            return UpdateServiceSupport.ReleaseCandidate(
                tagName: version,
                isPrerelease: commit != nil || (parsed?.isPrerelease ?? false),
                isDraft: false,
                dmgURL: diskImageURL,
                dmgExpectedBytes: diskImageBytes,
                body: notes,
                bundleVersion: bundleVersion,
                commit: commit)
        }
    }

    /// Why the check found nothing to offer or compare.
    package enum Failure: Error, Equatable, Sendable {
        /// GitHub refused for sending too many requests.
        case rateLimited
        case status(Int)
        /// No reply at all, in the system's words.
        case unreachable(String)
        /// The tag list names no Vitruvian Atrium release, or is not a tag list.
        case noRelease
    }

    /// Lists the release tags, takes the newest (checking the rolling beta tag when
    /// `includeBetas` is enabled and ahead of the newest release), and asks whether
    /// its universal image is uploaded and how large it is. Neither request hits api.github.com.
    package static func findNewest(includeBetas: Bool,
                                   currentVersion: String? = nil,
                                   currentCommit: String? = nil,
                                   transport: Transport) async -> Result<Found, Failure> {
        let list: Reply
        do {
            if includeBetas {
                list = try await transport(tagListRequest(includeBetas: true))
            } else {
                list = try await transport(tagListRequest())
            }
        } catch {
            return .failure(.unreachable(error.localizedDescription))
        }
        if let refused = refusal(of: list) { return .failure(refused) }
        guard let refs = tagRefs(fromRefList: list.body) else {
            return .failure(.noRelease)
        }
        let tags = refs.map(\.tag)
        let newestTagName = newestTag(in: tags, includeBetas: includeBetas)
        let newestVersion = newestTagName.flatMap(version(ofTag:))
        let newestRef = newestTagName.flatMap { name in refs.first(where: { $0.tag == name }) }

        if includeBetas,
           let betaRef = refs.first(where: { $0.tag == betaTag }),
           !betaRef.sha.isEmpty,
           betaRef.sha.lowercased() != newestRef?.sha.lowercased(),
           betaRef.sha.lowercased() != currentCommit?.lowercased(),
           let plistReply = try? await transport(infoPlistRequest(ref: betaRef.sha)),
           plistReply.status == 200,
           let betaAppVersion = shortVersion(fromInfoPlist: plistReply.body),
           newestVersion.map({ !UpdateServiceSupport.isNewer($0, than: betaAppVersion) }) ?? true,
           currentVersion.flatMap({ UpdateServiceSupport.SemanticVersion(raw: $0) })
               .map({ !UpdateServiceSupport.isNewer($0.description, than: betaAppVersion) }) ?? true {
            let betaImage: Reply
            do {
                betaImage = try await transport(betaDiskImageRequest())
            } catch {
                return .failure(.unreachable(error.localizedDescription))
            }
            if betaImage.status == 200 {
                let bytes = betaImage.header("Content-Length").flatMap { Int64($0) }.flatMap { $0 > 0 ? $0 : nil }
                return .success(Found(
                    tag: betaTag,
                    version: "\(betaAppVersion)-beta.\(betaRef.sha.prefix(7))",
                    diskImageURL: betaDiskImageURL,
                    diskImageBytes: bytes,
                    bundleVersion: betaAppVersion,
                    commit: betaRef.sha))
            }
            if let refused = refusal(of: betaImage), betaImage.status != 404 {
                return .failure(refused)
            }
        }

        guard let tag = newestTagName,
              let version = newestVersion else {
            return .failure(.noRelease)
        }

        let image: Reply
        do {
            image = try await transport(diskImageRequest(tag: tag, version: version))
        } catch {
            return .failure(.unreachable(error.localizedDescription))
        }
        let url: URL?
        let bytes: Int64?
        switch image.status {
        case 200:
            url = diskImageURL(tag: tag, version: version)
            bytes = image.header("Content-Length").flatMap { Int64($0) }.flatMap { $0 > 0 ? $0 : nil }
        case 404:
            // Tagged, but the pipeline has not uploaded the image yet.
            url = nil
            bytes = nil
        default:
            return .failure(refusal(of: image) ?? .status(image.status))
        }
        return .success(Found(tag: tag, version: version, diskImageURL: url, diskImageBytes: bytes))
    }

    /// The release's notes, from the changelog at its tag or commit: markdown, as the
    /// update preview shows it. Nil when it cannot be read, which leaves the
    /// offer without notes rather than failing the check.
    package static func releaseNotes(for found: Found, transport: Transport) async -> String? {
        if let commit = found.commit {
            let summary = "Rolling beta build from commit `\(commit.prefix(7))` on `main`."
            guard let reply = try? await transport(changelogRequest(tag: commit)), reply.status == 200 else {
                return summary
            }
            let version = found.bundleVersion ?? found.version
            let notes = ReleaseNotes.rawNotes(for: version, changelog: String(decoding: reply.body, as: UTF8.self))
            return notes.isEmpty ? summary : "\(summary)\n\n\(notes)"
        }
        guard let reply = try? await transport(changelogRequest(tag: found.tag)), reply.status == 200 else {
            return nil
        }
        let notes = ReleaseNotes.rawNotes(for: found.version, changelog: String(decoding: reply.body, as: UTF8.self))
        return notes.isEmpty ? nil : notes
    }

    private static func refusal(of reply: Reply) -> Failure? {
        switch refusal(status: reply.status, rateLimitRemaining: reply.header("x-ratelimit-remaining")) {
        case .none: return nil
        case .rateLimited: return .rateLimited
        case let .status(code): return .status(code)
        }
    }

    /// Why a reply cannot be read as an answer.
    package enum Refusal: Equatable {
        /// Too many requests, said with a 429, or with a 403 and no requests
        /// left.
        case rateLimited
        case status(Int)
    }

    /// Nil for a reply the check can read; otherwise why not.
    package static func refusal(status: Int, rateLimitRemaining: String?) -> Refusal? {
        switch status {
        case 200: return nil
        case 429: return .rateLimited
        case 403 where rateLimitRemaining == "0": return .rateLimited
        default: return .status(status)
        }
    }
}

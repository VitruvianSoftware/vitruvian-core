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

import AppKit
import SwiftUI
import VitruvianCodeCore
import WebKit

/// Sandboxed WebKit host helpers for `ui://` MCP Apps (`text/html;profile=mcp-app`).
/// Runs with zero network access (`default-src 'none'`) and injects the JSON-RPC
/// `window.parent.postMessage` bridge used by all first-party MCP Apps.
public enum VitruvianMCPAppPage {
    public static let messageHandlerName = "vitruvianMcpApp"

    public static let contentSecurityPolicy =
        "default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; img-src data:; font-src data:"

    public enum NavigationDecision: Equatable, Sendable {
        case allow
        case refuse
    }

    /// Only allows `about:blank` / blank document loads inside the sandboxed frame.
    public static func navigationDecision(for url: URL?) -> NavigationDecision {
        guard let scheme = url?.scheme?.lowercased() else { return .refuse }
        return scheme == "about" ? .allow : .refuse
    }

    /// Wraps raw MCP App HTML with our strict zero-network CSP meta tag and theme data attribute.
    public static func sandboxedHTML(from rawHTML: String, isDark: Bool) -> String {
        let cspMeta = "<meta http-equiv=\"Content-Security-Policy\" content=\"\(contentSecurityPolicy)\">"
        let themeAttr = isDark ? "dark" : "light"
        if rawHTML.range(of: "<head[^>]*>", options: [.regularExpression, .caseInsensitive]) != nil,
           let range = rawHTML.range(of: "<head[^>]*>", options: [.regularExpression, .caseInsensitive]) {
            var updated = rawHTML
            updated.insert(contentsOf: "\n\(cspMeta)", at: range.upperBound)
            return updated
        }
        return """
        <!DOCTYPE html>
        <html data-theme="\(themeAttr)">
        <head>
        <meta charset="utf-8">
        \(cspMeta)
        </head>
        <body>
        \(rawHTML)
        </body>
        </html>
        """
    }

    /// Document-start bridge script routing `window.parent.postMessage(...)` to WebKit's
    /// `vitruvianMcpApp` message handler and delivering host replies via `MessageEvent`.
    public static let bridgeScript = """
    (function () {
      if (window.__vitruvianMcpBridgeInstalled) { return; }
      window.__vitruvianMcpBridgeInstalled = true;
      var dispatchToHost = function (payload) {
        try {
          if (window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.\(messageHandlerName)) {
            window.webkit.messageHandlers.\(messageHandlerName).postMessage(payload);
          }
        } catch (_err) {}
      };
      window.parent = {
        postMessage: function (message, _targetOrigin) {
          dispatchToHost(message);
        }
      };
      window.__vitruvianMcpAppReceive = function (jsonText) {
        try {
          var parsed = typeof jsonText === 'string' ? JSON.parse(jsonText) : jsonText;
          window.dispatchEvent(new MessageEvent('message', { data: parsed, origin: 'about:blank' }));
        } catch (_err) {}
      };
    })();
    """

    @MainActor
    public static func makeWebView(coordinator: VitruvianMCPAppWebCoordinator) -> WKWebView {
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .nonPersistent()
        let controller = configuration.userContentController
        controller.add(coordinator, name: messageHandlerName)
        controller.addUserScript(
            WKUserScript(source: bridgeScript, injectionTime: .atDocumentStart, forMainFrameOnly: true)
        )
        let webView = WKWebView(frame: .zero, configuration: configuration)
        webView.setValue(false, forKey: "drawsBackground")
        webView.navigationDelegate = coordinator
        return webView
    }
}

/// Coordinates navigation confinement and MCP Apps JSON-RPC `postMessage` bridging for a card.
@MainActor
public final class VitruvianMCPAppWebCoordinator: NSObject, WKNavigationDelegate, WKScriptMessageHandler {
    var resource: VitruvianMCPAppResource
    var isDark: Bool
    var onHeightChange: @MainActor (Double) -> Void
    var onAppEvent: @MainActor (String) -> Void
    var lastLoadedSignature: String?

    init(
        resource: VitruvianMCPAppResource,
        isDark: Bool,
        onHeightChange: @escaping @MainActor (Double) -> Void,
        onAppEvent: @escaping @MainActor (String) -> Void
    ) {
        self.resource = resource
        self.isDark = isDark
        self.onHeightChange = onHeightChange
        self.onAppEvent = onAppEvent
    }

    func loadIfNeeded(in webView: WKWebView) {
        let signature = "\(resource.uri)|\(isDark)|\(resource.html.count)|\(resource.toolOutputJSON ?? "")"
        guard lastLoadedSignature != signature else { return }
        lastLoadedSignature = signature
        let html = VitruvianMCPAppPage.sandboxedHTML(from: resource.html, isDark: isDark)
        webView.loadHTMLString(html, baseURL: nil)
    }

    public func webView(
        _ webView: WKWebView,
        decidePolicyFor navigationAction: WKNavigationAction
    ) async -> WKNavigationActionPolicy {
        switch VitruvianMCPAppPage.navigationDecision(for: navigationAction.request.url) {
        case .allow:
            return .allow
        case .refuse:
            return .cancel
        }
    }

    public func userContentController(
        _ userContentController: WKUserContentController,
        didReceive message: WKScriptMessage
    ) {
        guard message.name == VitruvianMCPAppPage.messageHandlerName else { return }
        let webView = message.webView
        let actions = VitruvianMCPAppBridge.handleIncomingMessage(
            message.body,
            resource: resource,
            isDark: isDark
        )
        for action in actions {
            switch action {
            case .postToApp(let jsonText):
                if let escapedData = try? JSONEncoder().encode(jsonText),
                   let jsLiteral = String(data: escapedData, encoding: .utf8) {
                    webView?.evaluateJavaScript("window.__vitruvianMcpAppReceive(\(jsLiteral))", completionHandler: nil)
                }
            case .resize(let height):
                onHeightChange(height)
            case .openExternalURL(let url):
                NSWorkspace.shared.open(url)
            case .sendUserMessage(let text):
                onAppEvent(text)
            case .toolCallRequested(_, let name, _):
                onAppEvent("Requested tool: \(name)")
            }
        }
    }
}

private struct VitruvianMCPAppWebView: NSViewRepresentable {
    let resource: VitruvianMCPAppResource
    let isDark: Bool
    let onHeightChange: @MainActor (Double) -> Void
    let onAppEvent: @MainActor (String) -> Void

    func makeCoordinator() -> VitruvianMCPAppWebCoordinator {
        VitruvianMCPAppWebCoordinator(
            resource: resource,
            isDark: isDark,
            onHeightChange: onHeightChange,
            onAppEvent: onAppEvent
        )
    }

    func makeNSView(context: Context) -> WKWebView {
        let webView = VitruvianMCPAppPage.makeWebView(coordinator: context.coordinator)
        context.coordinator.loadIfNeeded(in: webView)
        return webView
    }

    func updateNSView(_ webView: WKWebView, context: Context) {
        context.coordinator.resource = resource
        context.coordinator.isDark = isDark
        context.coordinator.onHeightChange = onHeightChange
        context.coordinator.onAppEvent = onAppEvent
        context.coordinator.loadIfNeeded(in: webView)
    }

    static func dismantleNSView(_ webView: WKWebView, coordinator: VitruvianMCPAppWebCoordinator) {
        webView.configuration.userContentController.removeScriptMessageHandler(
            forName: VitruvianMCPAppPage.messageHandlerName
        )
    }
}

/// Interactive card rendering an embedded `ui://` MCP App inside chat messages or tool steps.
struct VitruvianCodeMCPAppCard: View {
    let resource: VitruvianMCPAppResource
    let strings: VitruvianCodeChatStrings
    @State private var mode: ViewMode = .app
    @State private var webHeight: Double = VitruvianMCPAppBridge.defaultHeight
    @State private var copied = false
    @State private var lastEventNote: String?
    @Environment(\.colorScheme) private var colorScheme

    private enum ViewMode: String, CaseIterable, Identifiable {
        case app = "App"
        case html = "HTML"
        var id: String { rawValue }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 8) {
                Image(systemName: "square.grid.2x2")
                    .font(.system(size: 12, weight: .medium))
                    .foregroundStyle(VitruvianCodeTheme.warmCoral)
                Text(resource.title ?? "MCP App")
                    .font(.system(size: 11, weight: .semibold))
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                Text(resource.uri)
                    .font(.system(size: 10, design: .monospaced))
                    .foregroundStyle(.tertiary)
                    .lineLimit(1)
                    .truncationMode(.middle)
                Spacer()
                Picker("", selection: $mode) {
                    ForEach(ViewMode.allCases) { item in
                        Text(item.rawValue).tag(item)
                    }
                }
                .pickerStyle(.segmented)
                .controlSize(.small)
                .frame(width: 120)

                Button {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(resource.html, forType: .string)
                    copied = true
                    DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) {
                        copied = false
                    }
                } label: {
                    Image(systemName: copied ? "checkmark" : "doc.on.doc")
                        .font(.system(size: 11))
                        .foregroundStyle(copied ? Color.green : Color.secondary)
                }
                .buttonStyle(.plain)
                .help(strings.copySource)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 6)
            .background(Color.primary.opacity(0.04))

            Divider().opacity(0.3)

            if !VitruvianMCPAppResource.isMCPApp(uri: resource.uri, mimeType: resource.mimeType) {
                HStack(spacing: 6) {
                    Image(systemName: "exclamationmark.triangle.fill")
                        .font(.system(size: 11))
                        .foregroundStyle(.orange)
                    Text("Blocked untrusted MCP App resource (\(resource.uri))")
                        .font(.system(size: 11))
                        .foregroundStyle(.secondary)
                }
                .padding(10)
            } else if mode == .app {
                VitruvianMCPAppWebView(
                    resource: resource,
                    isDark: colorScheme == .dark,
                    onHeightChange: { nextHeight in
                        webHeight = VitruvianMCPAppBridge.clampedHeight(nextHeight)
                    },
                    onAppEvent: { note in
                        lastEventNote = note
                    }
                )
                .frame(height: webHeight)
            } else {
                ScrollView([.horizontal, .vertical]) {
                    Text(resource.html)
                        .font(.system(size: 11, design: .monospaced))
                        .padding(8)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                .frame(maxHeight: 280)
            }

            if let lastEventNote, !lastEventNote.isEmpty {
                Divider().opacity(0.25)
                HStack(spacing: 5) {
                    Image(systemName: "bolt.circle")
                        .font(.system(size: 10))
                        .foregroundStyle(VitruvianCodeTheme.warmCoral)
                    Text(lastEventNote)
                        .font(.system(size: 10))
                        .foregroundStyle(.secondary)
                        .lineLimit(2)
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 5)
                .background(Color.primary.opacity(0.025))
            }
        }
        .background(
            RoundedRectangle(cornerRadius: 8, style: .continuous)
                .fill(Color.black.opacity(colorScheme == .dark ? 0.25 : 0.035))
        )
        .overlay(
            RoundedRectangle(cornerRadius: 8, style: .continuous)
                .strokeBorder(Color.primary.opacity(0.12), lineWidth: 0.5)
        )
        .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
    }
}

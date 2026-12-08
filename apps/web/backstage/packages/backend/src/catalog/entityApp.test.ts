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

import { readFileSync } from "fs";
import { resolve } from "path";
import {
  ENTITY_APP_HTML,
  ENTITY_APP_URI,
  MCP_APP_MIME_TYPE,
  createEntityMcpAppResource,
  renderEntityAppHtml,
  sendEntityMcpAppHtml,
} from "./entityApp";

describe("entityApp MCP App HTML and route handler", () => {
  it("exports canonical URI and MCP App MIME type", () => {
    expect(ENTITY_APP_URI).toBe("ui://backstage/entity");
    expect(MCP_APP_MIME_TYPE).toBe("text/html;profile=mcp-app");
    expect(renderEntityAppHtml()).toBe(ENTITY_APP_HTML);

    const resource = createEntityMcpAppResource();
    expect(resource.uri).toBe("ui://backstage/entity");
    expect(resource.mimeType).toBe("text/html;profile=mcp-app");
    expect(resource.text).toBe(ENTITY_APP_HTML);
  });

  it("is self-contained with zero network imports and safe textContent-only DOM rendering", () => {
    expect(ENTITY_APP_HTML.startsWith("<!doctype html>")).toBe(true);

    // Zero network imports or remote asset references
    expect(ENTITY_APP_HTML).not.toMatch(/<script[^>]+src=/i);
    expect(ENTITY_APP_HTML).not.toMatch(/<link[^>]+href=/i);
    expect(ENTITY_APP_HTML).not.toMatch(/@import\s+url\(/i);
    expect(ENTITY_APP_HTML).not.toMatch(/https?:\/\//i);

    // Zero unsafe HTML injection sinks
    expect(ENTITY_APP_HTML).not.toContain("innerHTML");
    expect(ENTITY_APP_HTML).not.toContain("outerHTML");
    expect(ENTITY_APP_HTML).not.toContain("insertAdjacentHTML");
    expect(ENTITY_APP_HTML).not.toContain("document.write");
    expect(ENTITY_APP_HTML).not.toMatch(/\beval\s*\(/);
    expect(ENTITY_APP_HTML).toContain("textContent");
  });

  it("implements MCP Apps postMessage lifecycle, scorecard meter, and refresh action", () => {
    for (const requiredToken of [
      "ui/initialize",
      "ui/notifications/initialized",
      "ui/notifications/tool-result",
      "ui/notifications/host-context-changed",
      "render_entity_a2ui_surface",
      "meter-fill",
      "btn-refresh",
    ]) {
      expect(ENTITY_APP_HTML).toContain(requiredToken);
    }
  });

  it("serves text/html;profile=mcp-app with nosniff header", () => {
    const headers: Record<string, string> = {};
    let sentStatus = 0;
    let sentBody = "";

    const mockRes = {
      setHeader(name: string, value: string) {
        headers[name] = value;
      },
      status(code: number) {
        sentStatus = code;
        return {
          send(body: string) {
            sentBody = body;
          },
        };
      },
    };

    sendEntityMcpAppHtml({}, mockRes);

    expect(sentStatus).toBe(200);
    expect(headers["Content-Type"]).toBe("text/html;profile=mcp-app");
    expect(headers["X-Content-Type-Options"]).toBe("nosniff");
    expect(sentBody).toBe(ENTITY_APP_HTML);
  });

  it("wires GET /api/mcp-apps/entity into backend index.ts", () => {
    const indexPath = resolve(__dirname, "../index.ts");
    const indexSource = readFileSync(indexPath, "utf8");
    expect(indexSource).toContain(
      'app.get("/api/mcp-apps/entity", sendEntityMcpAppHtml)',
    );
  });
});

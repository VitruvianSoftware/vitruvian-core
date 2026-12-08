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

import type { Entity } from "@backstage/catalog-model";
import type { EvaluatedScorecard } from "../scorecards/types";
import {
  VITRUVIAN_A2UI_CATALOG_ID,
  VITRUVIAN_A2UI_VERSION,
  buildEntityA2uiSurface,
} from "./a2uiSurface";

const sampleEntity: Entity = {
  apiVersion: "backstage.io/v1alpha1",
  kind: "Component",
  metadata: {
    name: "vitruvian-slack-mcp",
    namespace: "default",
    title: "Vitruvian Slack MCP",
    description: "Slack workspace MCP server and interactive thread app.",
    tags: ["mcp", "rust", "production"],
    annotations: {
      "github.com/project-slug": "VitruvianSoftware/vitruvian-core",
      "backstage.io/techdocs-ref": "dir:.",
    },
    links: [
      {
        url: "https://github.com/VitruvianSoftware/vitruvian-core",
        title: "Repository",
      },
    ],
  },
  spec: {
    type: "service",
    lifecycle: "production",
    owner: "group:default/platform-team",
    system: "developer-portal",
  },
};

const sampleScorecard: EvaluatedScorecard = {
  entityRef: "component:default/vitruvian-slack-mcp",
  name: "vitruvian-slack-mcp",
  archetype: "service",
  overallTier: "Gold",
  overallScore: 95,
  evaluatedAt: "2026-12-08T00:00:00Z",
  nextSteps: [],
  diagnostics: {
    uptimeHealth: { status: "up", responseTimeMs: 42 },
    ciHealth: {
      passRatePercent: 100,
      recentRunsCount: 10,
      lastConclusion: "success",
    },
    runbookHealth: { verified: true, sectionFound: true },
    securityHealth: {
      codeownersBound: true,
      ownerTeam: "platform-team",
      licenseCompliant: true,
    },
    runtimeHealth: { bound: true, provider: "kubernetes" },
  },
  tracks: {
    security: {
      id: "security",
      title: "Security & Governance",
      icon: "shield",
      scorePercent: 100,
      level: "Level 3",
      checks: [
        {
          id: "sec-owner",
          title: "Assigned Owner",
          trackId: "security",
          tierRequired: "Bronze",
          status: "passed",
          message: "Owner set",
        },
      ],
    },
    reliability: {
      id: "reliability",
      title: "Reliability & SRE",
      icon: "pulse",
      scorePercent: 100,
      level: "Level 3",
      checks: [
        {
          id: "rel-uptime",
          title: "Uptime",
          trackId: "reliability",
          tierRequired: "Gold",
          status: "passed",
          message: "Up",
        },
      ],
    },
    quality: {
      id: "quality",
      title: "Code Quality",
      icon: "check",
      scorePercent: 100,
      level: "Level 3",
      checks: [
        {
          id: "qual-api",
          title: "API",
          trackId: "quality",
          tierRequired: "Silver",
          status: "passed",
          message: "Valid",
        },
      ],
    },
    delivery: {
      id: "delivery",
      title: "Delivery",
      icon: "rocket",
      scorePercent: 80,
      level: "Level 2",
      checks: [
        {
          id: "del-env",
          title: "Environments",
          trackId: "delivery",
          tierRequired: "Silver",
          status: "failed",
          message: "Missing staging",
        },
      ],
    },
  },
};

describe("buildEntityA2uiSurface", () => {
  it("builds a canonical A2UI v0.9 trust-catalog surface with scorecard data", () => {
    const surface = buildEntityA2uiSurface(sampleEntity, sampleScorecard);

    expect(surface.catalogId).toBe(VITRUVIAN_A2UI_CATALOG_ID);
    expect(surface.a2uiVersion).toBe(VITRUVIAN_A2UI_VERSION);
    expect(surface.rootId).toBe("root");
    expect(surface.surfaceId).toBe(
      "backstage-entity-component-default-vitruvian-slack-mcp",
    );

    const byId = new Map(surface.components.map((c) => [c.id, c]));
    expect(byId.get("root")?.component).toBe("VCard");
    expect(byId.get("root")?.title).toBe("Vitruvian Slack MCP");
    expect(byId.get("root")?.live).toBe(true);

    expect(byId.get("entity-status")).toMatchObject({
      component: "VStatus",
      signal: "ok",
      text: "Gold Tier",
    });

    expect(byId.get("maturity-meter")).toMatchObject({
      component: "VMeter",
      value: 0.95,
      tone: "default",
    });

    expect(byId.get("metric-checks")).toMatchObject({
      component: "VMetric",
      label: "Checks Passed",
      value: "3/4",
    });

    expect(byId.get("summary-banner")).toMatchObject({
      component: "VBanner",
      tone: "info",
    });

    const ledger = byId.get("metadata-ledger");
    expect(ledger?.component).toBe("VKeyValue");
    expect(ledger?.items).toEqual(
      expect.arrayContaining([
        {
          key: "Entity Ref",
          value: "component:default/vitruvian-slack-mcp",
          mono: true,
        },
        { key: "Runtime", value: "kubernetes", mono: true },
      ]),
    );

    const types = new Set(surface.components.map((c) => c.component));
    for (const required of [
      "VCard",
      "VStatus",
      "VMetric",
      "VMeter",
      "VTag",
      "VKeyValue",
      "VBanner",
    ]) {
      expect(types.has(required)).toBe(true);
    }
  });

  it("builds a complete surface without a scorecard and clamps meter values", () => {
    const deprecatedEntity: Entity = {
      apiVersion: "backstage.io/v1alpha1",
      kind: "API",
      metadata: {
        name: "legacy-api",
      },
      spec: {
        type: "openapi",
        lifecycle: "deprecated",
        owner: "group:default/platform-team",
      },
    };

    const surface = buildEntityA2uiSurface(deprecatedEntity, null);
    expect(surface.catalogId).toBe(VITRUVIAN_A2UI_CATALOG_ID);
    expect(surface.dataModel.scorecard).toBeNull();

    const byId = new Map(surface.components.map((c) => [c.id, c]));
    expect(byId.get("entity-status")).toMatchObject({
      component: "VStatus",
      signal: "warn",
      text: "deprecated",
    });
    expect(byId.get("summary-banner")).toMatchObject({
      component: "VBanner",
      tone: "warn",
    });

    const meter = byId.get("maturity-meter");
    expect(meter?.component).toBe("VMeter");
    expect(typeof meter?.value).toBe("number");
    expect(meter?.value as number).toBeGreaterThanOrEqual(0);
    expect(meter?.value as number).toBeLessThanOrEqual(1);
  });
});

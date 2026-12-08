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
import type { EvaluatedScorecard, ScorecardTier } from "../scorecards/types";

export const VITRUVIAN_A2UI_CATALOG_ID =
  "https://vitruviansoftware.dev/a2ui/catalog/v1" as const;

export const VITRUVIAN_A2UI_VERSION = "0.9" as const;

export type A2uiSignal = "ok" | "warn" | "crit" | "run" | "idle";
export type A2uiTagTone =
  | "accent"
  | "sanguine"
  | "neutral"
  | "outline"
  | "ok"
  | "warn";
export type A2uiMeterTone = "default" | "warn" | "crit";
export type A2uiBannerTone = "info" | "warn" | "err";

export interface A2uiComponentNode {
  id: string;
  component: string;
  [key: string]: unknown;
}

export interface A2uiSurface {
  surfaceId: string;
  catalogId: typeof VITRUVIAN_A2UI_CATALOG_ID;
  a2uiVersion: typeof VITRUVIAN_A2UI_VERSION;
  rootId: string;
  dataModel: Record<string, unknown>;
  components: A2uiComponentNode[];
}

function clamp01(value: number): number {
  if (!Number.isFinite(value)) return 0;
  return Math.max(0, Math.min(1, value));
}

function lifecycleToSignal(lifecycle: string): A2uiSignal {
  switch (lifecycle.toLowerCase()) {
    case "production":
      return "ok";
    case "experimental":
      return "run";
    case "deprecated":
      return "warn";
    default:
      return "idle";
  }
}

function lifecycleToTagTone(lifecycle: string): A2uiTagTone {
  switch (lifecycle.toLowerCase()) {
    case "production":
      return "ok";
    case "deprecated":
      return "warn";
    case "experimental":
      return "accent";
    default:
      return "neutral";
  }
}

function tierToSignal(tier: ScorecardTier): A2uiSignal {
  switch (tier) {
    case "Gold":
    case "Silver":
      return "ok";
    case "Bronze":
      return "warn";
    case "Incomplete":
      return "crit";
  }
}

function tierToTagTone(tier: ScorecardTier): A2uiTagTone {
  switch (tier) {
    case "Gold":
      return "ok";
    case "Silver":
      return "accent";
    case "Bronze":
      return "warn";
    case "Incomplete":
      return "sanguine";
  }
}

function scoreToMeterTone(score01: number): A2uiMeterTone {
  if (score01 >= 0.8) return "default";
  if (score01 >= 0.5) return "warn";
  return "crit";
}

function computeCatalogCompleteness(
  entity: Entity,
  spec: Record<string, unknown>,
): number {
  const annotations = entity.metadata?.annotations ?? {};
  const links = Array.isArray(entity.metadata?.links)
    ? entity.metadata.links
    : [];
  const signals = [
    typeof entity.metadata?.description === "string" &&
      entity.metadata.description.trim().length > 0,
    typeof spec.owner === "string" && spec.owner.trim().length > 0,
    typeof spec.lifecycle === "string" && spec.lifecycle.trim().length > 0,
    typeof spec.type === "string" && spec.type.trim().length > 0,
    links.length > 0 || Boolean(annotations["backstage.io/techdocs-ref"]),
  ];
  const satisfied = signals.filter(Boolean).length;
  return Number((satisfied / signals.length).toFixed(2));
}

/**
 * Builds a canonical Vitruvian A2UI v0.9 trust-catalog surface
 * (`https://vitruviansoftware.dev/a2ui/catalog/v1`) from a Backstage catalog
 * entity and an optional Level 3 operational maturity scorecard result.
 */
export function buildEntityA2uiSurface(
  entity: Entity,
  scorecard?: EvaluatedScorecard | null,
): A2uiSurface {
  const kind = entity.kind || "Component";
  const namespace = entity.metadata?.namespace || "default";
  const name = entity.metadata?.name || "unknown";
  const entityRef = `${kind.toLowerCase()}:${namespace}/${name}`;
  const safeId = entityRef.replace(/[^a-zA-Z0-9_-]/g, "-");
  const title = entity.metadata?.title || name;
  const description =
    typeof entity.metadata?.description === "string"
      ? entity.metadata.description.trim()
      : "";

  const spec = (entity.spec ?? {}) as Record<string, unknown>;
  const specType =
    typeof spec.type === "string" && spec.type.trim()
      ? spec.type.trim()
      : "unspecified";
  const lifecycle =
    typeof spec.lifecycle === "string" && spec.lifecycle.trim()
      ? spec.lifecycle.trim()
      : "unspecified";
  const owner =
    typeof spec.owner === "string" && spec.owner.trim()
      ? spec.owner.trim()
      : "unassigned";
  const system =
    typeof spec.system === "string" && spec.system.trim()
      ? spec.system.trim()
      : "";

  const annotations = entity.metadata?.annotations ?? {};
  const githubSlug =
    typeof annotations["github.com/project-slug"] === "string"
      ? annotations["github.com/project-slug"]
      : "";
  const tags = Array.isArray(entity.metadata?.tags)
    ? entity.metadata.tags.filter(
        (tag): tag is string => typeof tag === "string" && tag.trim().length > 0,
      )
    : [];
  const links = Array.isArray(entity.metadata?.links)
    ? entity.metadata.links
    : [];

  const allChecks = scorecard
    ? Object.values(scorecard.tracks).flatMap((track) => track.checks)
    : [];
  const passedChecks = allChecks.filter(
    (check) => check.status === "passed",
  ).length;
  const totalChecks = allChecks.length;

  const statusSignal: A2uiSignal = scorecard
    ? tierToSignal(scorecard.overallTier)
    : lifecycleToSignal(lifecycle);
  const statusText = scorecard
    ? `${scorecard.overallTier} Tier`
    : lifecycle;

  const statusRowChildren: string[] = [
    "entity-status",
    "tag-kind",
    "tag-lifecycle",
  ];
  const components: A2uiComponentNode[] = [
    {
      id: "root",
      component: "VCard",
      kicker: `BACKSTAGE · ${kind.toUpperCase()}`,
      title,
      meta: entityRef,
      surface: "plate",
      live: lifecycle.toLowerCase() === "production",
      child: "body",
    },
    {
      id: "body",
      component: "VColumn",
      gap: "s4",
      children: [
        "status-row",
        "summary-banner",
        "metrics-row",
        "maturity-meter",
        "metadata-ledger",
      ],
    },
    {
      id: "status-row",
      component: "VRow",
      gap: "s3",
      wrap: true,
      children: statusRowChildren,
    },
    {
      id: "entity-status",
      component: "VStatus",
      signal: statusSignal,
      text: statusText,
      label: `Entity status: ${statusText}`,
    },
    {
      id: "tag-kind",
      component: "VTag",
      text: kind.toUpperCase(),
      tone: "accent",
    },
    {
      id: "tag-lifecycle",
      component: "VTag",
      text: lifecycle.toUpperCase(),
      tone: lifecycleToTagTone(lifecycle),
    },
  ];

  if (scorecard) {
    statusRowChildren.push("tag-tier");
    components.push({
      id: "tag-tier",
      component: "VTag",
      text: `${scorecard.overallTier.toUpperCase()} TIER`,
      tone: tierToTagTone(scorecard.overallTier),
    });
  }

  for (const [idx, tag] of tags.slice(0, 3).entries()) {
    const tagId = `tag-entity-${idx}`;
    statusRowChildren.push(tagId);
    components.push({
      id: tagId,
      component: "VTag",
      text: tag.toUpperCase(),
      tone: "outline",
    });
  }

  let bannerTone: A2uiBannerTone = "info";
  let bannerLabel = description ? "Entity Summary" : "Catalog Status";
  let bannerBody =
    description || `${entityRef} (${specType}) owned by ${owner}.`;

  if (scorecard) {
    if (scorecard.nextSteps.length > 0) {
      bannerTone =
        scorecard.overallTier === "Incomplete"
          ? "err"
          : scorecard.overallTier === "Gold"
            ? "info"
            : "warn";
      bannerLabel =
        scorecard.overallTier === "Gold"
          ? "Operational Maturity"
          : "Recommended Next Steps";
      bannerBody = scorecard.nextSteps[0];
    } else {
      bannerTone = "info";
      bannerLabel = "Operational Maturity";
      bannerBody =
        description ||
        `${entityRef} meets Level 3 operational maturity standards.`;
    }
  } else if (lifecycle.toLowerCase() === "deprecated") {
    bannerTone = "warn";
  }

  components.push({
    id: "summary-banner",
    component: "VBanner",
    tone: bannerTone,
    label: bannerLabel,
    body: bannerBody,
  });

  if (scorecard) {
    components.push(
      {
        id: "metrics-row",
        component: "VRow",
        gap: "s3",
        wrap: true,
        children: ["metric-score", "metric-checks", "metric-uptime"],
      },
      {
        id: "metric-score",
        component: "VMetric",
        label: "Maturity Score",
        value: `${scorecard.overallScore}%`,
        delta: scorecard.overallTier,
        down: scorecard.overallScore < 50,
      },
      {
        id: "metric-checks",
        component: "VMetric",
        label: "Checks Passed",
        value: `${passedChecks}/${totalChecks}`,
        delta: scorecard.archetype,
      },
      {
        id: "metric-uptime",
        component: "VMetric",
        label: "Uptime",
        value: scorecard.diagnostics.uptimeHealth.status,
        ...(scorecard.diagnostics.uptimeHealth.responseTimeMs != null
          ? { delta: `${scorecard.diagnostics.uptimeHealth.responseTimeMs}ms` }
          : {}),
      },
    );

    const meterValue = clamp01(scorecard.overallScore / 100);
    components.push({
      id: "maturity-meter",
      component: "VMeter",
      value: meterValue,
      tone: scoreToMeterTone(meterValue),
      label: `Operational maturity · ${scorecard.overallScore}% (${scorecard.overallTier})`,
    });
  } else {
    const relationCount = Array.isArray(entity.relations)
      ? entity.relations.length
      : 0;
    components.push(
      {
        id: "metrics-row",
        component: "VRow",
        gap: "s3",
        wrap: true,
        children: ["metric-kind", "metric-lifecycle", "metric-relations"],
      },
      {
        id: "metric-kind",
        component: "VMetric",
        label: "Kind",
        value: kind,
        delta: specType,
      },
      {
        id: "metric-lifecycle",
        component: "VMetric",
        label: "Lifecycle",
        value: lifecycle,
        delta: namespace,
      },
      {
        id: "metric-relations",
        component: "VMetric",
        label: "Relations",
        value: String(relationCount),
        delta: `${links.length} links`,
      },
    );

    const completeness = computeCatalogCompleteness(entity, spec);
    components.push({
      id: "maturity-meter",
      component: "VMeter",
      value: completeness,
      tone: scoreToMeterTone(completeness),
      label: `Catalog completeness · ${Math.round(completeness * 100)}%`,
    });
  }

  const ledgerItems: Array<{ key: string; value: string; mono: boolean }> = [
    { key: "Entity Ref", value: entityRef, mono: true },
    { key: "Kind / Type", value: `${kind} / ${specType}`, mono: true },
    { key: "Owner", value: owner, mono: true },
    { key: "Lifecycle", value: lifecycle, mono: true },
  ];
  if (system) {
    ledgerItems.push({ key: "System", value: system, mono: true });
  }
  if (githubSlug) {
    ledgerItems.push({ key: "Repository", value: githubSlug, mono: true });
  }
  if (scorecard) {
    ledgerItems.push({
      key: "Runtime",
      value: scorecard.diagnostics.runtimeHealth.provider,
      mono: true,
    });
  }

  components.push({
    id: "metadata-ledger",
    component: "VKeyValue",
    items: ledgerItems,
  });

  const dataModel: Record<string, unknown> = {
    entity: {
      entityRef,
      kind,
      namespace,
      name,
      title,
      description,
      type: specType,
      lifecycle,
      owner,
      system,
      tags,
      githubSlug,
      linksCount: links.length,
    },
    scorecard: scorecard
      ? {
          archetype: scorecard.archetype,
          overallTier: scorecard.overallTier,
          overallScore: scorecard.overallScore,
          passedChecks,
          totalChecks,
          evaluatedAt: scorecard.evaluatedAt,
          runtimeProvider: scorecard.diagnostics.runtimeHealth.provider,
          uptimeStatus: scorecard.diagnostics.uptimeHealth.status,
          nextSteps: scorecard.nextSteps,
          tracks: Object.values(scorecard.tracks).map((track) => ({
            id: track.id,
            title: track.title,
            level: track.level,
            scorePercent: track.scorePercent,
          })),
        }
      : null,
  };

  return {
    surfaceId: `backstage-entity-${safeId}`,
    catalogId: VITRUVIAN_A2UI_CATALOG_ID,
    a2uiVersion: VITRUVIAN_A2UI_VERSION,
    rootId: "root",
    dataModel,
    components,
  };
}

/**
 * Copyright (c) 2026 VitruvianSoftware
 *
 * Permission is hereby granted, free of charge, to any person obtaining a copy
 * of this software and associated documentation files (the "Software"), to deal
 * in the Software without restriction, including without limitation the rights
 * to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
 * copies of the Software, and to permit persons to whom the Software is
 * furnished to do so, subject to the following conditions:
 *
 * The above copyright notice and this permission notice shall be included in
 * all copies or substantial portions of the Software.
 *
 * THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
 * IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
 * FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
 * AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
 * LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
 * OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
 * SOFTWARE.
 */
import * as React from "react";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { VITRUVIAN_A2UI_CATALOG_ID, VitruvianA2uiSurface } from "./renderer.js";
import type { A2uiActionEvent, A2uiSurface } from "./types.js";

const prChecksSurface: A2uiSurface = {
  surfaceId: "pr-checks-6050",
  catalogId: VITRUVIAN_A2UI_CATALOG_ID,
  a2uiVersion: "0.9",
  rootId: "root",
  dataModel: {
    pr: {
      title: "feat(design-system): Vitruvian custom A2UI trust catalog",
      branch: "feat/design-system-a2ui-catalog",
      sha: "d0490e1d",
      checksPassed: "14 / 14",
      queueEta: "2m 10s",
    },
    telemetry: {
      commandTitle: "bazel test //packages/design-system/...",
    },
  },
  components: [
    {
      id: "root",
      component: "VCard",
      kicker: "MERGE QUEUE · PR #6065",
      title: { path: "/pr/title" },
      meta: { path: "/pr/sha" },
      live: true,
      child: "body",
    },
    {
      id: "body",
      component: "VColumn",
      gap: "s4",
      children: ["status-row", "banner", "kv", "meter", "terminal", "actions"],
    },
    {
      id: "status-row",
      component: "VRow",
      gap: "s3",
      wrap: true,
      children: ["status-ci", "tag-tier", "tag-parity"],
    },
    {
      id: "status-ci",
      component: "VStatus",
      signal: "ok",
      text: "all checks green",
    },
    {
      id: "tag-tier",
      component: "VTag",
      text: "L1 · FRONTEND",
      tone: "accent",
    },
    {
      id: "tag-parity",
      component: "VTag",
      text: "14 / 14 PARITY",
      tone: "ok",
    },
    {
      id: "banner",
      component: "VBanner",
      tone: "info",
      label: "Merge policy",
      body: "PR checks are green and branch protection is satisfied. Arming enqueue requires confirmation.",
    },
    {
      id: "kv",
      component: "VKeyValue",
      items: [
        { key: "Branch", value: { path: "/pr/branch" } },
        { key: "Checks", value: { path: "/pr/checksPassed" } },
        { key: "Queue ETA", value: { path: "/pr/queueEta" } },
      ],
    },
    {
      id: "meter",
      component: "VMeter",
      label: "Pipeline completion · 100%",
      value: 1,
    },
    {
      id: "terminal",
      component: "VTerminal",
      title: { path: "/telemetry/commandTitle" },
      lines: [
        {
          kind: "cmd",
          text: "bazel test //packages/design-system/web/... //packages/design-system/android/...",
        },
        {
          kind: "ok",
          text: "//packages/design-system/web:a2ui_catalog_test PASSED",
        },
        {
          kind: "ok",
          text: "//packages/design-system/android:a2ui_catalog_test PASSED",
        },
      ],
    },
    {
      id: "actions",
      component: "VActionRow",
      actions: [
        {
          id: "enqueue",
          label: "Enqueue PR",
          action: "pr.enqueue",
          variant: "primary",
          confirmTap: true,
          context: { branch: { path: "/pr/branch" } },
        },
        {
          id: "rerun",
          label: "Re-run Failed",
          action: "ci.rerun",
          variant: "secondary",
        },
      ],
    },
  ],
};

const clusterTelemetrySurface: A2uiSurface = {
  surfaceId: "cluster-edge-telemetry",
  catalogId: VITRUVIAN_A2UI_CATALOG_ID,
  a2uiVersion: "0.9",
  rootId: "root",
  dataModel: {
    cluster: {
      name: "homelab-k3s",
      cpuRatio: 0.62,
      memRatio: 0.84,
      nodesSummary: "3 / 3 ready",
      uptime: "99.98%",
      uptimeDelta: "+0.02% · 30d",
      p95: "48ms",
      p95Delta: "+9ms · 1h",
    },
  },
  components: [
    {
      id: "root",
      component: "VCard",
      kicker: "K3S TELEMETRY",
      title: { path: "/cluster/name" },
      meta: { path: "/cluster/nodesSummary" },
      surface: "fill",
      child: "stack",
    },
    {
      id: "stack",
      component: "VColumn",
      gap: "s4",
      children: [
        "warn-banner",
        "metrics-row",
        "cpu-meter",
        "mem-meter",
        "node-segbar",
        "manifest-code",
      ],
    },
    {
      id: "warn-banner",
      component: "VBanner",
      tone: "warn",
      label: "Memory pressure",
      body: "Node edge-02 memory utilization crossed 80% threshold.",
    },
    {
      id: "metrics-row",
      component: "VRow",
      gap: "s5",
      wrap: true,
      children: ["metric-uptime", "metric-p95", "status-sync"],
    },
    {
      id: "metric-uptime",
      component: "VMetric",
      label: "Cluster uptime",
      value: { path: "/cluster/uptime" },
      delta: { path: "/cluster/uptimeDelta" },
    },
    {
      id: "metric-p95",
      component: "VMetric",
      label: "API P95",
      value: { path: "/cluster/p95" },
      delta: { path: "/cluster/p95Delta" },
      down: true,
    },
    {
      id: "status-sync",
      component: "VStatus",
      signal: "run",
      text: "argocd reconciling",
    },
    {
      id: "cpu-meter",
      component: "VMeter",
      label: "CPU · 62%",
      value: { path: "/cluster/cpuRatio" },
    },
    {
      id: "mem-meter",
      component: "VMeter",
      label: "Memory · 84%",
      value: { path: "/cluster/memRatio" },
      tone: "warn",
    },
    {
      id: "node-segbar",
      component: "VSegBar",
      total: 16,
      filled: 11,
      warn: 3,
    },
    {
      id: "manifest-code",
      component: "VCode",
      title: "argocd-app.yaml",
      copyable: true,
      code: "syncPolicy:\n  automated:\n    prune: true\n    selfHeal: true",
    },
  ],
};

function InteractiveSurface({ surface }: { surface: A2uiSurface }) {
  const [lastAction, setLastAction] = React.useState<A2uiActionEvent | null>(
    null,
  );
  return (
    <div className="flex flex-col gap-4 max-w-[720px]">
      <VitruvianA2uiSurface
        surface={surface}
        onAction={(ev) => setLastAction(ev)}
      />
      {lastAction ? (
        <pre className="code">{JSON.stringify(lastAction, null, 2)}</pre>
      ) : null}
    </div>
  );
}

const meta: Meta<typeof VitruvianA2uiSurface> = {
  title: "A2UI/Trust Catalog",
  component: VitruvianA2uiSurface,
  parameters: { layout: "padded" },
};

export default meta;
type Story = StoryObj<typeof VitruvianA2uiSurface>;

export const PrChecks: Story = {
  render: () => <InteractiveSurface surface={prChecksSurface} />,
};

export const ClusterTelemetry: Story = {
  render: () => <InteractiveSurface surface={clusterTelemetrySurface} />,
};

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
import { Button } from "../Button.js";
import type { ButtonVariant } from "../Button.js";
import { Card } from "../Card.js";
import { cn } from "../cn.js";
import { Meter, Metric, SegBar, Status } from "../DataDisplay.js";
import type { Signal } from "../DataDisplay.js";
import { CopyButton } from "../Form.js";
import { KeyValue } from "../Layout.js";
import type { KeyValueEntry } from "../Layout.js";
import { Banner } from "../Overlay.js";
import { Label, Tag } from "../Tag.js";
import type { TagTone } from "../Tag.js";
import { Code, Terminal } from "../Terminal.js";
import type { TermLine } from "../Terminal.js";
import type {
  A2uiActionEvent,
  A2uiActionItem,
  A2uiBannerTone,
  A2uiComponentDescriptor,
  A2uiComponentNode,
  A2uiComponentType,
  A2uiKeyValueItem,
  A2uiMeterTone,
  A2uiSpaceToken,
  A2uiSurface,
  A2uiTerminalLineItem,
  A2uiTextVariant,
  A2uiValidationResult,
  BoundValue,
} from "./types.js";

export const VITRUVIAN_A2UI_CATALOG_ID =
  "https://vitruviansoftware.dev/a2ui/catalog/v1" as const;

export const VITRUVIAN_A2UI_VERSION = "0.9" as const;

export const VITRUVIAN_A2UI_COMPONENTS: Readonly<
  Record<A2uiComponentType, A2uiComponentDescriptor>
> = {
  VColumn: {
    name: "VColumn",
    category: "layout",
    description: "Vertical stack using Fibonacci spacing tokens.",
    requiredProps: ["children"],
    optionalProps: ["gap", "align"],
  },
  VRow: {
    name: "VRow",
    category: "layout",
    description: "Horizontal layout using Fibonacci spacing tokens.",
    requiredProps: ["children"],
    optionalProps: ["gap", "align", "wrap"],
  },
  VCard: {
    name: "VCard",
    category: "layout",
    description:
      "Vitruvian Card plate with optional kicker, title, meta, surface treatment, and live indicator.",
    requiredProps: [],
    optionalProps: [
      "child",
      "children",
      "kicker",
      "title",
      "meta",
      "surface",
      "live",
    ],
  },
  VText: {
    name: "VText",
    category: "layout",
    description: "Typography primitive mapped to the Vitruvian type ramp.",
    requiredProps: ["text"],
    optionalProps: ["variant", "dim"],
  },
  VStatus: {
    name: "VStatus",
    category: "trust",
    description: "7px status square paired with required state text.",
    requiredProps: ["signal", "text"],
    optionalProps: ["label"],
  },
  VMetric: {
    name: "VMetric",
    category: "trust",
    description:
      "KPI readout with label, tabular numeric value, and optional delta.",
    requiredProps: ["label", "value"],
    optionalProps: ["delta", "down"],
  },
  VMeter: {
    name: "VMeter",
    category: "trust",
    description:
      "Normalized 0-1 progress/utilization bar with optional tone and label.",
    requiredProps: ["value"],
    optionalProps: ["tone", "label"],
  },
  VSegBar: {
    name: "VSegBar",
    category: "trust",
    description: "Discrete segmented capacity/pressure bar.",
    requiredProps: ["total", "filled"],
    optionalProps: ["warn"],
  },
  VTag: {
    name: "VTag",
    category: "trust",
    description: "Uppercase mono badge with semantic tone.",
    requiredProps: ["text"],
    optionalProps: ["tone"],
  },
  VBanner: {
    name: "VBanner",
    category: "trust",
    description:
      "Bordered notice strip with leading severity rule, label, and body copy.",
    requiredProps: ["label", "body"],
    optionalProps: ["tone"],
  },
  VKeyValue: {
    name: "VKeyValue",
    category: "trust",
    description: "Two-column structured key-value technical ledger.",
    requiredProps: ["items"],
    optionalProps: [],
  },
  VCode: {
    name: "VCode",
    category: "trust",
    description: "Monospace snippet block with optional title header.",
    requiredProps: ["code"],
    optionalProps: ["title", "copyable"],
  },
  VTerminal: {
    name: "VTerminal",
    category: "trust",
    description:
      "Dark command transcript surface with prompt/outcome line kinds.",
    requiredProps: ["lines"],
    optionalProps: ["title", "framed", "cursor"],
  },
  VActionRow: {
    name: "VActionRow",
    category: "trust",
    description:
      "Row of Vitruvian action buttons with optional two-tap confirmTap arming.",
    requiredProps: ["actions"],
    optionalProps: ["gap"],
  },
};

const SPACE_CSS_MAP: Readonly<Record<A2uiSpaceToken, string>> = {
  s1: "var(--space-1, 3px)",
  s2: "var(--space-2, 5px)",
  s3: "var(--space-3, 8px)",
  s4: "var(--space-4, 13px)",
  s5: "var(--space-5, 21px)",
  s6: "var(--space-6, 34px)",
};

const VALID_SIGNALS = new Set<Signal>(["ok", "warn", "crit", "run", "idle"]);
const VALID_TAG_TONES = new Set<TagTone>([
  "accent",
  "sanguine",
  "neutral",
  "outline",
  "ok",
  "warn",
]);
const VALID_BANNER_TONES = new Set<A2uiBannerTone>(["info", "warn", "err"]);
const VALID_BUTTON_VARIANTS = new Set<ButtonVariant>([
  "primary",
  "secondary",
  "ghost",
  "danger",
]);
const VALID_TERM_KINDS = new Set<TermLine["kind"]>([
  "cmd",
  "out",
  "ok",
  "warn",
  "err",
]);
const FORBIDDEN_POINTER_SEGMENTS = new Set([
  "__proto__",
  "constructor",
  "prototype",
]);
const CONFIRM_TAP_WINDOW_MS = 4000;

function unescapeJsonPointerSegment(segment: string): string {
  return segment.replace(/~1/g, "/").replace(/~0/g, "~");
}

/**
 * Resolves an RFC 6901 JSON Pointer (e.g. `"/checks/0/status"`) against a
 * surface `dataModel`, rejecting prototype-pollution keys.
 */
export function resolveA2uiPath(
  path: string,
  dataModel?: Record<string, unknown>,
): unknown {
  if (!dataModel || typeof path !== "string") return undefined;
  if (path === "" || path === "/") return dataModel;
  if (!path.startsWith("/")) return undefined;

  const segments = path.slice(1).split("/").map(unescapeJsonPointerSegment);
  let current: unknown = dataModel;

  for (const segment of segments) {
    if (FORBIDDEN_POINTER_SEGMENTS.has(segment)) return undefined;
    if (current === null || typeof current !== "object") return undefined;

    if (Array.isArray(current)) {
      if (!/^\d+$/.test(segment)) return undefined;
      const idx = Number(segment);
      if (idx < 0 || idx >= current.length) return undefined;
      current = current[idx];
    } else {
      const record = current as Record<string, unknown>;
      if (!Object.prototype.hasOwnProperty.call(record, segment)) {
        return undefined;
      }
      current = record[segment];
    }
  }

  return current;
}

/**
 * Resolves an A2UI v0.9 `BoundValue<T>` (`literal`, `{ literal }`, or
 * `{ path }`) against `dataModel`.
 */
export function resolveA2uiValue<T>(
  value: BoundValue<T> | undefined,
  dataModel?: Record<string, unknown>,
): T | undefined;
export function resolveA2uiValue<T>(
  value: BoundValue<T> | undefined,
  dataModel: Record<string, unknown> | undefined,
  fallback: T,
): T;
export function resolveA2uiValue<T>(
  value: BoundValue<T> | undefined,
  dataModel?: Record<string, unknown>,
  fallback?: T,
): T | undefined {
  if (value === undefined || value === null) return fallback;
  if (typeof value === "object" && !Array.isArray(value)) {
    const obj = value as Record<string, unknown>;
    if ("path" in obj && typeof obj.path === "string") {
      const resolved = resolveA2uiPath(obj.path, dataModel);
      return resolved === undefined ? fallback : (resolved as T);
    }
    if ("literal" in obj) {
      return (obj.literal as T | undefined) ?? fallback;
    }
  }
  return value as T;
}

function getComponentType(node: A2uiComponentNode): string {
  if (typeof node.component === "string") return node.component;
  if (typeof node.type === "string") return node.type;
  return "";
}

function getComponentProps(node: A2uiComponentNode): Record<string, unknown> {
  if (
    node.props &&
    typeof node.props === "object" &&
    !Array.isArray(node.props)
  ) {
    return node.props;
  }
  const props: Record<string, unknown> = {};
  for (const [key, val] of Object.entries(node)) {
    if (key === "id" || key === "component" || key === "type") continue;
    props[key] = val;
  }
  return props;
}

/**
 * Strictly validates an A2UI component node against the Vitruvian trust catalog
 * allowlist (`catalog.json`). Rejects unknown component types and missing
 * required properties.
 */
export function validateCatalogComponent(
  node: A2uiComponentNode,
): A2uiValidationResult {
  const componentType = getComponentType(node);
  if (
    !componentType ||
    !Object.prototype.hasOwnProperty.call(
      VITRUVIAN_A2UI_COMPONENTS,
      componentType,
    )
  ) {
    return {
      valid: false,
      componentType,
      errors: [
        `Unsupported A2UI component type: "${componentType || "<missing>"}"`,
      ],
    };
  }

  const descriptor =
    VITRUVIAN_A2UI_COMPONENTS[componentType as A2uiComponentType];
  const props = getComponentProps(node);
  const errors: string[] = [];

  for (const requiredProp of descriptor.requiredProps) {
    if (
      !Object.prototype.hasOwnProperty.call(props, requiredProp) ||
      props[requiredProp] === undefined ||
      props[requiredProp] === null
    ) {
      errors.push(
        `Component "${componentType}" (id="${node.id}") is missing required prop "${requiredProp}"`,
      );
    }
  }

  return {
    valid: errors.length === 0,
    componentType,
    errors,
  };
}

function resolveSpace(token: unknown, fallback: A2uiSpaceToken = "s3"): string {
  if (
    typeof token === "string" &&
    Object.prototype.hasOwnProperty.call(SPACE_CSS_MAP, token)
  ) {
    return SPACE_CSS_MAP[token as A2uiSpaceToken];
  }
  return SPACE_CSS_MAP[fallback];
}

function resolveActionContext(
  value: unknown,
  dataModel?: Record<string, unknown>,
  depth = 0,
): unknown {
  if (depth > 16 || value === null || value === undefined) return value;
  if (Array.isArray(value)) {
    return value.map((item) =>
      resolveActionContext(item, dataModel, depth + 1),
    );
  }
  if (typeof value === "object") {
    const record = value as Record<string, unknown>;
    if ("path" in record && typeof record.path === "string") {
      return resolveA2uiPath(record.path, dataModel);
    }
    if ("literal" in record && Object.keys(record).length === 1) {
      return record.literal;
    }
    const out: Record<string, unknown> = {};
    for (const [k, v] of Object.entries(record)) {
      if (FORBIDDEN_POINTER_SEGMENTS.has(k)) continue;
      out[k] = resolveActionContext(v, dataModel, depth + 1);
    }
    return out;
  }
  return value;
}

function FailClosedNotice({ message }: { message: string }) {
  return (
    <Banner tone="warn" role="status">
      <div className="label">A2UI Notice</div>
      <div>{message}</div>
    </Banner>
  );
}

function VTextNode({
  text,
  variant = "body",
  dim = false,
}: {
  text: string;
  variant?: A2uiTextVariant;
  dim?: boolean;
}) {
  const dimStyle = dim ? { color: "var(--color-text-dim)" } : undefined;
  switch (variant) {
    case "h1":
      return (
        <h1
          style={{
            margin: 0,
            fontFamily: "var(--font-display)",
            fontSize: "29px",
            fontWeight: 500,
            letterSpacing: "-0.02em",
            lineHeight: 1.15,
            ...dimStyle,
          }}
        >
          {text}
        </h1>
      );
    case "h2":
      return (
        <h2
          style={{
            margin: 0,
            fontFamily: "var(--font-display)",
            fontSize: "22px",
            fontWeight: 500,
            letterSpacing: "-0.02em",
            lineHeight: 1.2,
            ...dimStyle,
          }}
        >
          {text}
        </h2>
      );
    case "h3":
      return (
        <h3
          style={{
            margin: 0,
            fontFamily: "var(--font-display)",
            fontSize: "17px",
            fontWeight: 500,
            letterSpacing: "-0.01em",
            lineHeight: 1.25,
            ...dimStyle,
          }}
        >
          {text}
        </h3>
      );
    case "label":
      return <Label style={dimStyle}>{text}</Label>;
    case "caption":
      return (
        <span
          style={{
            fontFamily: "var(--font-mono)",
            fontSize: "11px",
            color: "var(--color-text-dim)",
          }}
        >
          {text}
        </span>
      );
    case "mono":
      return (
        <span
          className="mono"
          style={{
            fontFamily: "var(--font-mono)",
            fontSize: "13px",
            ...dimStyle,
          }}
        >
          {text}
        </span>
      );
    case "body":
    default:
      return (
        <span
          style={{
            fontFamily: "var(--font-body)",
            fontSize: "14px",
            lineHeight: 1.5,
            ...(dim
              ? { color: "var(--color-text-dim)" }
              : { color: "var(--color-text)" }),
          }}
        >
          {text}
        </span>
      );
  }
}

function VActionRowNode({
  surfaceId,
  componentId,
  actions,
  gap,
  dataModel,
  onAction,
}: {
  surfaceId: string;
  componentId: string;
  actions: readonly A2uiActionItem[];
  gap: string;
  dataModel?: Record<string, unknown>;
  onAction?: (event: A2uiActionEvent) => void;
}) {
  const [armedKey, setArmedKey] = React.useState<string | null>(null);
  const timerRef = React.useRef<ReturnType<typeof setTimeout> | null>(null);

  const clearArmTimer = React.useCallback(() => {
    if (timerRef.current !== null) {
      clearTimeout(timerRef.current);
      timerRef.current = null;
    }
  }, []);

  React.useEffect(() => clearArmTimer, [clearArmTimer]);

  const handlePress = (key: string, item: A2uiActionItem) => {
    if (item.disabled) return;
    if (item.confirmTap) {
      if (armedKey !== key) {
        clearArmTimer();
        setArmedKey(key);
        timerRef.current = setTimeout(() => {
          setArmedKey((current) => (current === key ? null : current));
          timerRef.current = null;
        }, CONFIRM_TAP_WINDOW_MS);
        return;
      }
      clearArmTimer();
      setArmedKey(null);
    }

    const resolvedCtx = resolveActionContext(item.context ?? {}, dataModel);
    onAction?.({
      surfaceId,
      componentId,
      action: item.action,
      context:
        resolvedCtx &&
        typeof resolvedCtx === "object" &&
        !Array.isArray(resolvedCtx)
          ? (resolvedCtx as Record<string, unknown>)
          : {},
    });
  };

  return (
    <div
      style={{
        display: "flex",
        flexWrap: "wrap",
        alignItems: "center",
        gap,
      }}
    >
      {actions.map((item, idx) => {
        const key = item.id ?? `${item.action}-${idx}`;
        const label = resolveA2uiValue(item.label, dataModel, item.action);
        const isArmed = Boolean(item.confirmTap) && armedKey === key;
        const variant: ButtonVariant = isArmed
          ? "danger"
          : item.variant && VALID_BUTTON_VARIANTS.has(item.variant)
            ? item.variant
            : "secondary";

        return (
          <Button
            key={key}
            variant={variant}
            disabled={Boolean(item.disabled)}
            aria-pressed={item.confirmTap ? isArmed : undefined}
            onClick={() => handlePress(key, item)}
          >
            {isArmed ? `Confirm ${label}` : label}
          </Button>
        );
      })}
    </div>
  );
}

export interface VitruvianA2uiSurfaceProps {
  surface: A2uiSurface;
  onAction?: (event: A2uiActionEvent) => void;
  className?: string;
}

/**
 * Fail-closed React renderer for the Vitruvian custom A2UI trust catalog.
 * Unknown catalog IDs or unknown component types render safe non-interactive
 * notices without evaluating raw HTML.
 */
export function VitruvianA2uiSurface({
  surface,
  onAction,
  className,
}: VitruvianA2uiSurfaceProps) {
  if (surface.catalogId !== VITRUVIAN_A2UI_CATALOG_ID) {
    return (
      <div className={className}>
        <FailClosedNotice
          message={`Unsupported A2UI catalog: "${surface.catalogId}".`}
        />
      </div>
    );
  }

  const nodeMap = new Map<string, A2uiComponentNode>();
  for (const component of surface.components) {
    nodeMap.set(component.id, component);
  }

  const rootId =
    surface.rootId ??
    (nodeMap.has("root") ? "root" : surface.components[0]?.id);

  if (!rootId || !nodeMap.has(rootId)) {
    return (
      <div className={className}>
        <FailClosedNotice message="A2UI surface has no root component." />
      </div>
    );
  }

  const dataModel = surface.dataModel;

  const renderNode = (
    nodeId: string,
    ancestors: Set<string>,
  ): React.ReactNode => {
    if (ancestors.has(nodeId)) {
      return (
        <FailClosedNotice
          key={`cycle-${nodeId}`}
          message={`Cyclic A2UI reference detected at "${nodeId}".`}
        />
      );
    }
    const node = nodeMap.get(nodeId);
    if (!node) {
      return (
        <FailClosedNotice
          key={`missing-${nodeId}`}
          message={`Missing A2UI component "${nodeId}".`}
        />
      );
    }

    const validation = validateCatalogComponent(node);
    if (!validation.valid) {
      return (
        <FailClosedNotice
          key={`invalid-${node.id}`}
          message={validation.errors.join("; ")}
        />
      );
    }

    const nextAncestors = new Set(ancestors);
    nextAncestors.add(nodeId);
    const props = getComponentProps(node);
    const componentType = validation.componentType as A2uiComponentType;

    switch (componentType) {
      case "VColumn": {
        const childIds = Array.isArray(props.children)
          ? props.children.filter((c): c is string => typeof c === "string")
          : [];
        const alignItems =
          props.align === "start"
            ? "flex-start"
            : props.align === "center"
              ? "center"
              : props.align === "end"
                ? "flex-end"
                : "stretch";
        return (
          <div
            key={node.id}
            style={{
              display: "flex",
              flexDirection: "column",
              alignItems,
              gap: resolveSpace(props.gap, "s3"),
            }}
          >
            {childIds.map((cid) => renderNode(cid, nextAncestors))}
          </div>
        );
      }

      case "VRow": {
        const childIds = Array.isArray(props.children)
          ? props.children.filter((c): c is string => typeof c === "string")
          : [];
        const alignItems =
          props.align === "start"
            ? "flex-start"
            : props.align === "end"
              ? "flex-end"
              : props.align === "baseline"
                ? "baseline"
                : "center";
        return (
          <div
            key={node.id}
            style={{
              display: "flex",
              flexDirection: "row",
              flexWrap: props.wrap ? "wrap" : "nowrap",
              alignItems,
              gap: resolveSpace(props.gap, "s3"),
            }}
          >
            {childIds.map((cid) => renderNode(cid, nextAncestors))}
          </div>
        );
      }

      case "VCard": {
        const kicker = resolveA2uiValue<string>(
          props.kicker as BoundValue<string> | undefined,
          dataModel,
        );
        const title = resolveA2uiValue<string>(
          props.title as BoundValue<string> | undefined,
          dataModel,
        );
        const meta = resolveA2uiValue<string>(
          props.meta as BoundValue<string> | undefined,
          dataModel,
        );
        const surfaceKind =
          props.surface === "fill" || props.surface === "glass"
            ? props.surface
            : "plate";
        const live = Boolean(props.live);
        const childIds: string[] = [];
        if (typeof props.child === "string") childIds.push(props.child);
        if (Array.isArray(props.children)) {
          for (const cid of props.children) {
            if (typeof cid === "string") childIds.push(cid);
          }
        }
        const kickerNode =
          live || kicker ? (
            <span className="inline-flex items-center gap-2">
              {live ? <Status signal="run">live</Status> : null}
              {kicker}
            </span>
          ) : undefined;

        return (
          <Card
            key={node.id}
            kicker={kickerNode}
            title={title}
            meta={meta}
            surface={surfaceKind}
          >
            {childIds.length > 0 ? (
              <span
                style={{
                  display: "flex",
                  flexDirection: "column",
                  gap: SPACE_CSS_MAP.s3,
                }}
              >
                {childIds.map((cid) => renderNode(cid, nextAncestors))}
              </span>
            ) : null}
          </Card>
        );
      }

      case "VText": {
        const text = String(
          resolveA2uiValue(
            props.text as BoundValue<string> | undefined,
            dataModel,
            "",
          ),
        );
        const variant = (
          typeof props.variant === "string" ? props.variant : "body"
        ) as A2uiTextVariant;
        return (
          <VTextNode
            key={node.id}
            text={text}
            variant={variant}
            dim={Boolean(props.dim)}
          />
        );
      }

      case "VStatus": {
        const rawSignal = resolveA2uiValue<string>(
          props.signal as BoundValue<string> | undefined,
          dataModel,
          "idle",
        );
        const signal: Signal = VALID_SIGNALS.has(rawSignal as Signal)
          ? (rawSignal as Signal)
          : "idle";
        const text = String(
          resolveA2uiValue(
            props.text as BoundValue<string> | undefined,
            dataModel,
            signal,
          ),
        );
        return (
          <Status key={node.id} signal={signal}>
            {text}
          </Status>
        );
      }

      case "VMetric": {
        const label = String(
          resolveA2uiValue(
            props.label as BoundValue<string> | undefined,
            dataModel,
            "",
          ),
        );
        const value = String(
          resolveA2uiValue(
            props.value as BoundValue<string> | undefined,
            dataModel,
            "",
          ),
        );
        const delta = resolveA2uiValue<string>(
          props.delta as BoundValue<string> | undefined,
          dataModel,
        );
        const down = Boolean(
          resolveA2uiValue(
            props.down as BoundValue<boolean> | undefined,
            dataModel,
            false,
          ),
        );
        return (
          <Metric
            key={node.id}
            label={label}
            value={value}
            delta={delta}
            down={down}
          />
        );
      }

      case "VMeter": {
        const rawVal = Number(
          resolveA2uiValue(
            props.value as BoundValue<number> | undefined,
            dataModel,
            0,
          ),
        );
        const value = Number.isFinite(rawVal) ? rawVal : 0;
        const rawTone = resolveA2uiValue<A2uiMeterTone>(
          props.tone as BoundValue<A2uiMeterTone> | undefined,
          dataModel,
          "default",
        );
        const tone =
          rawTone === "warn" || rawTone === "crit" ? rawTone : undefined;
        const label = resolveA2uiValue<string>(
          props.label as BoundValue<string> | undefined,
          dataModel,
        );
        return (
          <div
            key={node.id}
            style={{
              display: "flex",
              flexDirection: "column",
              gap: SPACE_CSS_MAP.s1,
            }}
          >
            {label ? <Label>{label}</Label> : null}
            <Meter value={value} tone={tone} />
          </div>
        );
      }

      case "VSegBar": {
        const total = Math.max(
          1,
          Math.round(
            Number(
              resolveA2uiValue(
                props.total as BoundValue<number> | undefined,
                dataModel,
                1,
              ),
            ),
          ),
        );
        const filled = Math.max(
          0,
          Math.round(
            Number(
              resolveA2uiValue(
                props.filled as BoundValue<number> | undefined,
                dataModel,
                0,
              ),
            ),
          ),
        );
        const warn = Math.max(
          0,
          Math.round(
            Number(
              resolveA2uiValue(
                props.warn as BoundValue<number> | undefined,
                dataModel,
                0,
              ),
            ),
          ),
        );
        return (
          <SegBar key={node.id} total={total} filled={filled} warn={warn} />
        );
      }

      case "VTag": {
        const text = String(
          resolveA2uiValue(
            props.text as BoundValue<string> | undefined,
            dataModel,
            "",
          ),
        );
        const rawTone = resolveA2uiValue<string>(
          props.tone as BoundValue<string> | undefined,
          dataModel,
          "neutral",
        );
        const tone: TagTone = VALID_TAG_TONES.has(rawTone as TagTone)
          ? (rawTone as TagTone)
          : "neutral";
        return (
          <Tag key={node.id} tone={tone}>
            {text}
          </Tag>
        );
      }

      case "VBanner": {
        const rawTone = resolveA2uiValue<string>(
          props.tone as BoundValue<string> | undefined,
          dataModel,
          "info",
        );
        const tone: A2uiBannerTone = VALID_BANNER_TONES.has(
          rawTone as A2uiBannerTone,
        )
          ? (rawTone as A2uiBannerTone)
          : "info";
        const label = String(
          resolveA2uiValue(
            props.label as BoundValue<string> | undefined,
            dataModel,
            "",
          ),
        );
        const body = String(
          resolveA2uiValue(
            props.body as BoundValue<string> | undefined,
            dataModel,
            "",
          ),
        );
        return (
          <Banner key={node.id} tone={tone}>
            <div className="label">{label}</div>
            <div>{body}</div>
          </Banner>
        );
      }

      case "VKeyValue": {
        const rawItems = resolveA2uiValue<readonly A2uiKeyValueItem[]>(
          props.items as BoundValue<readonly A2uiKeyValueItem[]> | undefined,
          dataModel,
          [],
        );
        const entries: KeyValueEntry[] = Array.isArray(rawItems)
          ? rawItems.map((item) => ({
              key: String(resolveA2uiValue(item.key, dataModel, "")),
              value: String(resolveA2uiValue(item.value, dataModel, "")),
            }))
          : [];
        return <KeyValue key={node.id} items={entries} />;
      }

      case "VCode": {
        const code = String(
          resolveA2uiValue(
            props.code as BoundValue<string> | undefined,
            dataModel,
            "",
          ),
        );
        const title = resolveA2uiValue<string>(
          props.title as BoundValue<string> | undefined,
          dataModel,
        );
        const copyable = Boolean(props.copyable);
        if (!title && !copyable) {
          return <Code key={node.id}>{code}</Code>;
        }
        return (
          <div
            key={node.id}
            style={{
              border: "1px solid var(--color-divider)",
              background: "var(--color-surface)",
            }}
          >
            <div
              style={{
                display: "flex",
                alignItems: "center",
                justifyContent: "space-between",
                padding: `${SPACE_CSS_MAP.s2} ${SPACE_CSS_MAP.s4}`,
                borderBottom: "1px solid var(--color-line)",
              }}
            >
              <Label>{title ?? "SNIPPET"}</Label>
              {copyable ? <CopyButton value={code} /> : null}
            </div>
            <Code style={{ border: "none" }}>{code}</Code>
          </div>
        );
      }

      case "VTerminal": {
        const title = resolveA2uiValue<string>(
          props.title as BoundValue<string> | undefined,
          dataModel,
        );
        const rawLines = resolveA2uiValue<readonly A2uiTerminalLineItem[]>(
          props.lines as
            BoundValue<readonly A2uiTerminalLineItem[]> | undefined,
          dataModel,
          [],
        );
        const lines: TermLine[] = Array.isArray(rawLines)
          ? rawLines.map((line) => ({
              kind: VALID_TERM_KINDS.has(line.kind) ? line.kind : "out",
              text: String(resolveA2uiValue(line.text, dataModel, "")),
            }))
          : [];
        const framed =
          props.framed === undefined ? true : Boolean(props.framed);
        const cursor = Boolean(props.cursor);
        return (
          <Terminal
            key={node.id}
            title={title}
            lines={lines}
            framed={framed}
            cursor={cursor}
          />
        );
      }

      case "VActionRow": {
        const actions = Array.isArray(props.actions)
          ? (props.actions as readonly A2uiActionItem[])
          : [];
        return (
          <VActionRowNode
            key={node.id}
            surfaceId={surface.surfaceId}
            componentId={node.id}
            actions={actions}
            gap={resolveSpace(props.gap, "s3")}
            dataModel={dataModel}
            onAction={onAction}
          />
        );
      }
    }
  };

  return (
    <div className={cn("v-a2ui-surface", className)}>
      {renderNode(rootId, new Set())}
    </div>
  );
}

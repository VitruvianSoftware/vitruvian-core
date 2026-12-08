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
import type { ButtonVariant } from "../Button.js";
import type { Signal } from "../DataDisplay.js";
import type { TagTone } from "../Tag.js";
import type { TermLine } from "../Terminal.js";

export type A2uiVersion = "0.9";

export type A2uiSpaceToken = "s1" | "s2" | "s3" | "s4" | "s5" | "s6";

export type A2uiTextVariant =
  "h1" | "h2" | "h3" | "body" | "caption" | "label" | "mono";

export type A2uiBannerTone = "info" | "warn" | "err";

export type A2uiMeterTone = "default" | "warn" | "crit";

export type A2uiComponentType =
  | "VColumn"
  | "VRow"
  | "VCard"
  | "VText"
  | "VStatus"
  | "VMetric"
  | "VMeter"
  | "VSegBar"
  | "VTag"
  | "VBanner"
  | "VKeyValue"
  | "VCode"
  | "VTerminal"
  | "VActionRow";

/**
 * A2UI v0.9 bound value: either an inline literal, `{ literal: T }`, or a
 * JSON pointer reference `{ path: "/a/b" }` resolved against the surface dataModel.
 */
export type BoundValue<T> = T | { literal: T } | { path: string };

export interface A2uiComponentDescriptor {
  readonly name: A2uiComponentType;
  readonly category: "layout" | "trust";
  readonly description: string;
  readonly requiredProps: readonly string[];
  readonly optionalProps: readonly string[];
}

export interface A2uiComponentNode {
  id: string;
  /** Canonical A2UI v0.9 component type name. */
  component?: string;
  /** Alternative type field supported for programmatic callers. */
  type?: string;
  /** Optional nested props bag; flat A2UI v0.9 properties are also accepted. */
  props?: Record<string, unknown>;
  [key: string]: unknown;
}

export interface A2uiKeyValueItem {
  key: BoundValue<string>;
  value: BoundValue<string>;
  mono?: boolean;
}

export interface A2uiTerminalLineItem {
  kind: TermLine["kind"];
  text: BoundValue<string>;
}

export interface A2uiActionItem {
  id?: string;
  label: BoundValue<string>;
  action: string;
  variant?: ButtonVariant;
  confirmTap?: boolean;
  disabled?: boolean;
  context?: Record<string, unknown>;
}

export interface A2uiSurface {
  surfaceId: string;
  catalogId: string;
  a2uiVersion?: A2uiVersion | string;
  rootId?: string;
  dataModel?: Record<string, unknown>;
  components: readonly A2uiComponentNode[];
}

export interface A2uiActionEvent {
  surfaceId: string;
  componentId: string;
  action: string;
  context: Record<string, unknown>;
}

export interface A2uiValidationResult {
  valid: boolean;
  componentType: string;
  errors: string[];
}

export type A2uiSignalValue = Signal;
export type A2uiTagToneValue = TagTone;

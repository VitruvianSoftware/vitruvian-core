# openui

## What it gives you

A shared OpenUI Lang v0.5 tokenizer, AST resolver, HTML compilers, and DSL emitter helpers used across the Antigravity plugin sidecar panels:

- **Rust (`//packages/openui:vitruvian_openui`)**:
  - Crate root: semantic CSS (`openui-*`) HTML renderer (`parse_openui_lang`, `render_node_to_html`, `render_openui_fragment`, `compile_to_html`, `RenderOpts`, `ParsedOpenUI`) plus shared helpers (`escape_html`, `escape_html_opt`, `resolve_data_path`, `openui_literal`, `openui_str`, `openui_f64`, `call`, `list`, `as_num`, `is_truthy`).
  - `tailwind` module: Tailwind utility-class renderer and Antigravity `<agent-embed>` compiler (`RenderOptions`, `ParsedOpenUI`, `parse_openui_lang`, `render_node_to_html`, `render_openui_fragment`, `compile_to_html`, `escape_html`, `escape_html_str`, `openui_literal`, `openui_f64`, `resolve_data_path`, `call`, `list`, `as_num`, `is_truthy`).
- **JavaScript (`//packages/openui:js`)**:
  - Pure ESM runtime (`js/openui-runtime.mjs`) with `escapeHtml`, `resolveDataPath`, `parseOpenUILang`, `renderNodeToHtml`, `renderOpenUIFragment`, `compileToHtml`, `openuiLiteral`, `call`, `list`, `asArray`, and `asNumber`.

## When to use it

- Serialising plugin or panel state into OpenUI Lang v0.5 documents (`to_openui_lang` / `toOpenUILang`).
- Parsing OpenUI Lang v0.5 strings and compiling them to self-contained HTML fragments or full pages.

## When not to use it

- Plugin-specific state aggregation or domain formatting (`to_openui_lang` / `toOpenUILang` remain inside each plugin's `sidecars/panel/`).

## Depend on it

- Rust (Bazel): `//packages/openui:vitruvian_openui`
- JavaScript (Bazel): `//packages/openui:js`
- Plugin JS copies: vendored into each Antigravity plugin's `sidecars/panel/lib/openui-runtime.mjs` by `bazel run //apps/antigravity:hooks-gen -- --write` (drift-checked by `//apps/antigravity:hooks_drift_test`).

## Constraints

- The JavaScript runtime (`js/openui-runtime.mjs`) must remain zero-dependency ESM so each Antigravity plugin can install standalone and serve it directly to the panel browser UI.
- Any change to `js/openui-runtime.mjs` requires re-syncing plugin copies with `bazel run //apps/antigravity:hooks-gen -- --write`.

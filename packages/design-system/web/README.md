# @vitruviansoftware/design-system

## What it gives you

Vitruvian — the Vitruvian Software design language. A CSS token layer (`tokens.css`, `tokens.json`, `VitruvianTokens`) with self-hosted `IBM Plex Sans` and `JetBrains Mono` variable fonts, a React component library (`Card`, `Button`, `Tag`, `Form`, `DataDisplay`, `Nav`, `Overlay`, `States`), codex-inspired technical vector illustrations and icons, and the Storybook that documents all of them.

## When to use it

- Building any React or web frontend in the monorepo (`apps/web/*`, `apps/suites/vitruvian-tabs/web`, `apps/suites/vitruvian-tabs/extension`, or sidecar UIs) that shares the Vitruvian visual language.
- Reading `src/tokens.json` as the single source of truth for native design-token generation.

## When not to use it

- Android Jetpack Compose UI; use [`//packages/design-system/android`](../android/README.md) instead (which generates its Kotlin tokens from `src/tokens.json`).
- Standalone-exported apps whose Docker/mirror build cannot resolve monorepo workspace packages (for example `oauth-user-inspector`, which vendors its copy).

## Example

From `apps/suites/vitruvian-tabs/web/app/analytics/page.tsx:27-38`:

```tsx
import { Button, Card } from "@vitruviansoftware/design-system";
import { useWorkspaceStore } from "@/lib/store";
import { Section, Task } from "@/types";

interface MetricCardProps {
  title: string;
  value: number | string;
}

function MetricCard({ title, value }: MetricCardProps) {
  return <Card kicker={title} title={value} surface="fill" elevation="sm" />;
}
```

## Depend on it

- Bazel: `//packages/design-system/web:pkg` (or `src/tokens.json`, `src/Icons.tsx`, `src/Illustrations.tsx` for exported token/icon assets)
- Workspace npm dependency in `package.json`: `"@vitruviansoftware/design-system": "workspace:*"`

## Constraints

- **`.storybook/main.ts` names its framework and addons by absolute path.** The repo sets `hoist=false` in `.npmrc` (`rules_js` requires pnpm's on-disk layout to match Bazel), so Storybook config resolves plugins via `require.resolve(...)`.
- **`BUILD` is hand-authored (`# gazelle:ignore`)** so the co-located `ts_project` (`rootDir ./src`, `outDir ./dist`) and Storybook targets stay intact.
- Stories (`src/**/*.stories.tsx`) are dev-only and excluded from `:lib` and `dist/`.
- **Vitruvian Userkit ships `tokens.css`, the fonts and brand art** (`:css_assets`) inside its
  Chrome extension and pins them in `apps/extensions/chrome/vitruvian-userkit/design-system.lock`.
  Changing one fails `//apps/extensions/chrome/vitruvian-userkit:design_system_lock_test` until
  you run `bazel run //apps/extensions/chrome/vitruvian-userkit:design_system_lock` and commit the
  lock, with `Releases: vitruvian-userkit` in the pull request's description: the change then
  goes out as a Userkit release.

Unlike the per-app packages under `apps/suites/vitruvian-tabs/`, `apps/cli/vitruvian-devx/` and friends, this one is
platform-level: every app is meant to depend on it, so it lives in `packages/`
and its default visibility is `//:__subpackages__` — the whole monorepo, rather
than a single app. Only `:pkg` is `//visibility:public`, because rules_js roots
the virtual store at `//:node_modules` and the generated link targets reach it
from outside this package.

## Using it from an app

Add the workspace dependency and import the stylesheet once, at the app's entry
point:

```jsonc
// <app>/package.json
{ "dependencies": { "@vitruviansoftware/design-system": "workspace:*" } }
```

```ts
import "@vitruviansoftware/design-system/vitruvian.css";
import {
  Card,
  Button,
  Tag,
  VIcon,
  VitruvianIcons,
  PlateFigure,
  VitruvianTokens,
} from "@vitruviansoftware/design-system";
```

`vitruvian.css` pulls in Tailwind v4 plus `tokens.css` (which declares local
`@font-face` rules for the vendored `IBM Plex Sans` and `JetBrains Mono`
`.woff2` fonts in `src/fonts/`, with zero external CDN requests); import
`tokens.css` alone if the app only wants the custom properties and not the
component layer. Both stylesheets and `src/fonts/**` ship from `src/` — they
are not compiled, and the package's `exports` map points straight at them. Only
the JS and `.d.ts` live in `dist/`.

Themes are driven by `data-theme` on `<html>`:

| `data-theme`     | Ground                                                           |
| ---------------- | ---------------------------------------------------------------- |
| `system`         | Follows the operating system: board when it is dark, parchment when it is light |
| `dark` (or none) | The board, always                                                |
| `light`          | The parchment, always                                            |

New apps should start on `system` and offer `light` and `dark` as a pinned
override (the `Segmented` control, or `.seg` in plain HTML), remembering the
choice per user. `system` needs no script: the light overrides are repeated
under `@media (prefers-color-scheme: light)`, and `tokens_sync_test` keeps that
copy identical to the `[data-theme="light"]` block.

## Component families

| File                    | Exports                                                                                             |
| ----------------------- | --------------------------------------------------------------------------------------------------- |
| `src/tokens.ts`         | `VitruvianTokens` / `tokens` — typed programmatic access to colors, fonts, spacing, and motion      |
| `src/Plate.tsx`         | `Plate`, `Rule`, `VMark`, `BrandMark`, `BrandLogo`, `BrandMedallion`, `RegistrationMarks`, `Glass`  |
| `src/Card.tsx`          | `Card` (`plate` / `fill` / `glass` surfaces; `kicker`, `title`, `meta`, `elevation` props)          |
| `src/Button.tsx`        | `Button` (`primary` / `secondary` / `ghost` / `danger`, `sm` / `md`)                                |
| `src/Tag.tsx`           | `Tag`, `Label`, `Kbd`                                                                               |
| `src/Form.tsx`          | `Field`, `Input`, `Textarea`, `Select`, `Checkbox`, `Radio`, `Switch`, `Segmented`, `Slider`, `CopyButton` |
| `src/DataDisplay.tsx`   | `Status`, `Metric`, `Meter`, `SegBar`, `Spark`, `BarChart`, `LogStream`, `Table`                    |
| `src/Terminal.tsx`      | `Terminal`, `Code`, `BlinkingCursor`                                                                |
| `src/Layout.tsx`        | `ListItem`, `AutoGrid`, `KeyValue`, `Accordion`                                                     |
| `src/Nav.tsx`           | `Crumbs`, `Tabs`, `TopBar`, `HostChip`, `TabBar`, `Rail`, `Section`, `SectionHeader`, `MobileShell`, `Pagination`, `Avatar` |
| `src/Overlay.tsx`       | `Dialog`, `Banner`, `BottomSheet`, `Menu`, `MenuItem`, `MenuDivider`, `Tooltip`, `Popover`, `Toast`, `Drawer`, `CommandPalette` |
| `src/States.tsx`        | `EmptyState`, `Skeleton`, `Spinner`                                                                 |
| `src/Icons.tsx`         | `VIcon`, `VitruvianIcons` (34 technical 1.5px stroke icons on a 24×24 grid)                         |
| `src/Illustrations.tsx` | `VitruvianPlate` (8 codex plates), `PlateFigure`, `VitruvianStockImages`, `DuotoneImage`            |

## Layout

| Path                | What it is                                              |
| ------------------- | ------------------------------------------------------- |
| `src/tokens.css`    | The token layer: colour, type, space, motion, `@font-face` |
| `src/tokens.json`   | The same tokens in W3C Design Tokens format, for native |
| `src/tokens.ts`     | Typed TypeScript token constants (`VitruvianTokens`)    |
| `src/brand/`        | Official `vitruvian-mark.svg` & `vitruvian-medallion.png`, plus the icon variants below |
| `src/fonts/`        | Vendored `IBM Plex Sans` & `JetBrains Mono` `.woff2`    |
| `src/vitruvian.css` | The single stylesheet an app imports                    |
| `src/*.tsx`         | Components, one file per family (`Plate`, `Form`, …)    |
| `src/*.stories.tsx` | Stories — dev-only, never built into `dist/`            |
| `.storybook/`       | Storybook config (framework, addons, theme decorator)   |
| `ANDROID.md`        | Mapping the tokens and components onto Jetpack Compose  |

### Icon variants

All three are the Atrium app icon art
(`apps/desktop/vitruvian-atrium/Resources/Brand/AppIcon-Default.png`) cropped to
the dark tile, with no margin around it. Each is 822×822.

| File                         | Corners                     | Use it for |
| ---------------------------- | --------------------------- | ---------- |
| `vitruvian-icon-rounded.png` | Rounded and transparent     | Placing the tile on a page or slide that is already dark |
| `vitruvian-icon-square.png`  | Square, filled with the tile's own grey | A square avatar or profile picture anywhere that crops to its own shape. Lossless master. |
| `vitruvian-icon-square.jpg`  | Same as the square PNG      | The GitHub organisation avatar, exactly as uploaded. GitHub rejects pictures over 1 MB, and this one is 266 KB. |

Use a square version for avatars. Most sites put a light backing behind
avatars, so transparent corners show up as pale or white patches. For the same
reason, never turn the rounded PNG into a JPEG: the transparent corners become
white.

## Working on it

```sh
bazel run //packages/design-system/web:storybook          # devserver on :6006
bazel run //packages/design-system/web:doctor             # check the local toolchain
bazel build //packages/design-system/web:lib              # compile + typecheck the library
bazel build //packages/design-system/web:stories_typecheck # typecheck library + stories
bazel test //packages/design-system/web:tokens_sync_test  # verify tokens.css / tokens.json / tokens.ts / fonts parity
```

Or straight through pnpm from this directory:

```sh
pnpm storybook         # devserver
pnpm build-storybook   # static export to dist-storybook/
pnpm typecheck         # typecheck the library AND the stories
```

The static Storybook export is deliberately left to pnpm rather than modelled
in Bazel: Storybook's vite pipeline is a dev tool, and nothing in CI consumes
the export yet. `//packages/design-system/web:storybook` is a `js_binary` for the
same reason — it is run, never built into anything.

Two constraints are worth knowing before editing the build files:

- **`.storybook/main.ts` names its framework and addons by absolute path.** The
  repo sets `hoist=false` in `.npmrc` (rules_js needs pnpm's on-disk layout to
  match Bazel's), so the `storybook` CLI — which resolves from the root virtual
  store — cannot find this package's framework by bare name. Resolving through
  `require.resolve(...)` is Storybook's documented answer for strict layouts.
- **The BUILD file is hand-authored and `# gazelle:ignore`d,** like
  `//apps/mcp/vitruvian-slack-mcp` and `//apps/suites/vitruvian-tabs/shared`: gazelle would rewrite it with a broken
  empty `src` glob, split out a `src/BUILD`, and try to generate targets for
  `.storybook/`.

Stories are excluded from `:lib` — they must not land in `dist/` or in the
published package — and are typechecked in CI by `:stories_typecheck`
(`tsconfig.stories.json`).

## Subdirectories & Boundaries
- [src](./src/README.md): Component package providing implementation for packages/design-system/web/src.
- [tools](./tools/README.md): Subsystem blueprint grouping child modules under packages/design-system/web/tools.


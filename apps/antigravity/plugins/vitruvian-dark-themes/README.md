# Vitruvian Dark Themes

Antigravity UI theme plugin bundling three dark-mode presets that preserve the
`#101010` background, `#cccccc` foreground, and `#007acc` primary accent while
layering animated SVG wallpapers, Home glows, reading-column rails, and code
syntax palettes.

## Included Presets

| Preset | File | Highlights |
| --- | --- | --- |
| **Vitruvian Drafting** | `themes/vitruvian-drafting.json` | 1440px HD circular crop of Vitruvian Atrium's `AppIcon-Default.png` with precision-aligned rotating bezel sheen, degree-track scanner, 6 hex-bolt pulses, iris energy arc, holographic scanline, and animated `chatColumn` rails. |
| **Abrial Radar** | `themes/abrial-radar.json` | Sweeping ATC radar beam, flight-corridor waypoints (`TWR`, `JET`, `AVN`, `TRM`), and cyan/amber HUD syntax tokens. |
| **k3s Mesh** | `themes/k3s-mesh.json` | Animated `k8s-node` / `argocd` / `ridge` / `pulumi` telemetry graph with emerald Home glow and terminal syntax tokens. |

All SVG animations respect `@media (prefers-reduced-motion: reduce)` and stay
under Antigravity's 512 KiB per-SVG limit.

## Local Installation

Copy or symlink this directory to `~/.gemini/config/plugins/vitruvian-dark-themes`,
then open **Customizations > Vitruvian Dark Themes** and click **Apply** on any
theme card under **Themes** (or select it under **Settings > Appearance > Preset**).

## Verification

```bash
bazel test //apps/antigravity/plugins/vitruvian-dark-themes:themes_test
```

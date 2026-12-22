# Vitruvian Dark Themes

Antigravity UI theme plugin bundling three dark-mode presets, each with a v2, that preserve the
`#101010` background, `#cccccc` foreground, and `#007acc` primary accent while
layering animated SVG wallpapers, Home glows, reading-column rails, and code
syntax palettes.

## Included Presets

| Preset | File | Highlights |
| --- | --- | --- |
| **Vitruvian Drafting** | `themes/vitruvian-drafting.json` | 1440px HD circular crop of Vitruvian Atrium's `AppIcon-Default.png` with precision-aligned rotating bezel sheen, degree-track scanner, 6 hex-bolt pulses, iris energy arc, holographic scanline, and animated `chatColumn` rails. |
| **Abrial Radar** | `themes/abrial-radar.json` | Sweeping ATC radar beam, flight-corridor waypoints (`TWR`, `JET`, `AVN`, `TRM`), and cyan/amber HUD syntax tokens. |
| **k3s Mesh** | `themes/k3s-mesh.json` | Animated `k8s-node` / `argocd` / `ridge` / `pulumi` telemetry graph with emerald Home glow and terminal syntax tokens. |

### v2 presets

The originals stay as the baseline. Each v2 sits next to its original in the preset list.

| Preset | What drives the scene |
| --- | --- |
| **Vitruvian Drafting v2** | The medallion is the hub of a gear train where every gear moves one tooth per second. Around it, fifteen of Leonardo's machines take turns, each one working: three at a time in a wide window, one in a narrow one, twelve seconds each. |
| **Abrial Radar v2** | A scope rises behind the composer. Aircraft only move when the beam reaches them, and leave a trail of past positions. |
| **k3s Mesh v2** | A commit reaches Argo CD, fans out to six apps, and their pods are replaced one at a time. |

Antigravity fades Home art from top to bottom and covers the middle with the
greeting and composer, so v2 scenes keep their subject in the top 40%. The v2
themes also color the sidebar, cards, borders and links.

The v2 SVGs are generated. Edit `wallpapers_v2_gen.rs`, or `inventions.rs` for
Leonardo's machines, then run:

```bash
bazel run //apps/antigravity/plugins/vitruvian-dark-themes:wallpapers_v2_gen
```

All SVG animations respect `@media (prefers-reduced-motion: reduce)` and stay
under Antigravity's 512 KiB per-SVG limit.

## Local Installation

Copy or symlink this directory to `~/.gemini/config/plugins/vitruvian-dark-themes`,
then open **Customizations > Vitruvian Dark Themes** and click **Apply** on any
theme card under **Themes** (or select it under **Settings > Appearance > Preset**).

## Verification

```bash
bazel test //apps/antigravity/plugins/vitruvian-dark-themes/...
```

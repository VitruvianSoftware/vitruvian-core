# Changelog

## [0.1.9](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-pagerduty-mcp-v0.1.8...vitruvian-pagerduty-mcp-v0.1.9) (2026-12-15)


### Bug Fixes

* **pagerduty-mcp:** reload config.json on each MCP tool call ([#6618](https://github.com/VitruvianSoftware/vitruvian-core/issues/6618)) ([51b538a](https://github.com/VitruvianSoftware/vitruvian-core/commit/51b538a3b19e21c3a1b577ea5aa29ac8f1f01671))

## [0.1.8](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-pagerduty-mcp-v0.1.7...vitruvian-pagerduty-mcp-v0.1.8) (2026-12-14)


### Bug Fixes

* **vitruvian-pagerduty-mcp:** lock credentials during OAuth token refresh ([#6504](https://github.com/VitruvianSoftware/vitruvian-core/issues/6504)) ([d7e2736](https://github.com/VitruvianSoftware/vitruvian-core/commit/d7e27367f3e6e511416a5494c1f2e897b641b4ab))

## [0.1.7](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-pagerduty-mcp-v0.1.6...vitruvian-pagerduty-mcp-v0.1.7) (2026-12-10)


### Features

* **pagerduty:** add Copybara public mirror and standalone release artifacts ([#6248](https://github.com/VitruvianSoftware/vitruvian-core/issues/6248)) ([88e7011](https://github.com/VitruvianSoftware/vitruvian-core/commit/88e701166210f968a6229641e96e74a9bbc9d734))
* **pagerduty:** add marketplace manifests and upgradeable plugin installs ([#6281](https://github.com/VitruvianSoftware/vitruvian-core/issues/6281)) ([f49281d](https://github.com/VitruvianSoftware/vitruvian-core/commit/f49281d257a0a3eef2c1d0d61fa30f3879967fbb))

## [0.1.6](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-pagerduty-mcp-v0.1.5...vitruvian-pagerduty-mcp-v0.1.6) (2026-12-09)


### Bug Fixes

* **pagerduty-mcp:** make Gemini CLI pdctl install idempotent ([#6253](https://github.com/VitruvianSoftware/vitruvian-core/issues/6253)) ([ce4c7cb](https://github.com/VitruvianSoftware/vitruvian-core/commit/ce4c7cbd72d65204a2d9a957617152703979ef1c))

## [0.1.5](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-pagerduty-mcp-v0.1.4...vitruvian-pagerduty-mcp-v0.1.5) (2026-12-09)


### Features

* **pagerduty-mcp:** add pdctl watch cross-harness incident watcher ([#6249](https://github.com/VitruvianSoftware/vitruvian-core/issues/6249)) ([dfa1405](https://github.com/VitruvianSoftware/vitruvian-core/commit/dfa1405568d5ac969d06428b3a9727c0cba9e6cb))

## [0.1.4](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-pagerduty-mcp-v0.1.3...vitruvian-pagerduty-mcp-v0.1.4) (2026-12-09)


### Bug Fixes

* **vitruvian-pagerduty-mcp:** reopen running dashboard URL from Atrium and pdctl ([#6241](https://github.com/VitruvianSoftware/vitruvian-core/issues/6241)) ([15b47df](https://github.com/VitruvianSoftware/vitruvian-core/commit/15b47dfca88cd09baa4af7d32dda4c5398043b81))

## [0.1.3](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-pagerduty-mcp-v0.1.2...vitruvian-pagerduty-mcp-v0.1.3) (2026-12-09)


### Bug Fixes

* **vitruvian-pagerduty-mcp:** full General Access API key support and --from-email ([#6232](https://github.com/VitruvianSoftware/vitruvian-core/issues/6232)) ([95e1ee8](https://github.com/VitruvianSoftware/vitruvian-core/commit/95e1ee8271dce097f22b6c67b5d32a0a15d52aff))

## [0.1.2](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-pagerduty-mcp-v0.1.1...vitruvian-pagerduty-mcp-v0.1.2) (2026-12-09)


### Bug Fixes

* **vitruvian-pagerduty-mcp:** route API tokens to REST API v2 and fix OAuth 2.1 login ([#6227](https://github.com/VitruvianSoftware/vitruvian-core/issues/6227)) ([7fafb5b](https://github.com/VitruvianSoftware/vitruvian-core/commit/7fafb5bb0a14f08b6a6bf6c53444838592773218))

## [0.1.1](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-pagerduty-mcp-v0.1.0...vitruvian-pagerduty-mcp-v0.1.1) (2026-12-09)


### Features

* **vitruvian-sdk,vitruvian-atrium,vitruvian-courier:** add pinned header/footer bars, message markdown, and Courier UX upgrades ([#6200](https://github.com/VitruvianSoftware/vitruvian-core/issues/6200)) ([6ca4be2](https://github.com/VitruvianSoftware/vitruvian-core/commit/6ca4be2273a97f4b2ad88c6e81a935ae504f893e))


### Bug Fixes

* **vitruvian-pagerduty-mcp:** bump all plugin manifests in release-please-config ([#6222](https://github.com/VitruvianSoftware/vitruvian-core/issues/6222)) ([16ab564](https://github.com/VitruvianSoftware/vitruvian-core/commit/16ab564374359ece9b73b7c71cfbda4dd153044f))
* **vitruvian-pagerduty-mcp:** bump Cargo.lock in release-please-config ([#6217](https://github.com/VitruvianSoftware/vitruvian-core/issues/6217)) ([412716f](https://github.com/VitruvianSoftware/vitruvian-core/commit/412716f398c837a469cbd8a40b6dc9661faf1cd0))

## 0.1.0 (2026-12-09)


### Features

* **vitruvian-pagerduty-mcp:** add release-please and Atrium tool publish workflow ([#6171](https://github.com/VitruvianSoftware/vitruvian-core/issues/6171)) ([8f1477b](https://github.com/VitruvianSoftware/vitruvian-core/commit/8f1477b28780becbd105b85ff5382c359e903428))

## Changelog

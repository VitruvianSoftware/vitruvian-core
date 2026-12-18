# Changelog

## [0.1.2](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-telemetry-v0.1.1...vitruvian-telemetry-v0.1.2) (2026-12-18)


### Performance Improvements

* **telemetry:** batch OTLP metrics, skip clean state writes, and back off idle scans ([#6843](https://github.com/VitruvianSoftware/vitruvian-core/issues/6843)) ([be597d0](https://github.com/VitruvianSoftware/vitruvian-core/commit/be597d0b0f6369415661f8a1fab3bc68b5e8e8fb))

## [0.1.1](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-telemetry-v0.1.0...vitruvian-telemetry-v0.1.1) (2026-12-17)


### Features

* **vitruvian-telemetry:** add Atrium extension and harden Rust OTLP exporter ([#6809](https://github.com/VitruvianSoftware/vitruvian-core/issues/6809)) ([a38c6f3](https://github.com/VitruvianSoftware/vitruvian-core/commit/a38c6f37402ff77572e976bb9729da7e887c69eb))

## 0.1.0

- Initial release of the native Rust Vitruvian Telemetry extension (`dev.vitruvian.telemetry`) for Vitruvian Atrium, replacing the legacy Python `session_exporter.py` LaunchAgent.

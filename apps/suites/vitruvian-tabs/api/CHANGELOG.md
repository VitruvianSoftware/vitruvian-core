# Changelog

## [0.1.36](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-tabs-api-v0.1.35...vitruvian-tabs-api-v0.1.36) (2026-12-09)


### Bug Fixes

* **vitruvian-tabs:** retry prisma-cli exec on Linux ETXTBSY ([#6160](https://github.com/VitruvianSoftware/vitruvian-core/issues/6160)) ([f5b55f6](https://github.com/VitruvianSoftware/vitruvian-core/commit/f5b55f67f9becd14c6eb990029881ffd8df00fc0))

## [0.1.35](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-tabs-api-v0.1.34...vitruvian-tabs-api-v0.1.35) (2026-11-22)


### Bug Fixes

* **deps:** update url crate to 2.5.9 for RUSTSEC-2026-0592 ([#5377](https://github.com/VitruvianSoftware/vitruvian-core/issues/5377)) ([4bb66d8](https://github.com/VitruvianSoftware/vitruvian-core/commit/4bb66d886771125b7447a6860941871ce4b389dd))

## [0.1.34](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-tabs-api-v0.1.33...vitruvian-tabs-api-v0.1.34) (2026-11-14)


### Features

* **telemetry:** instrument Suites and MCP bridges with Sentry ([#4835](https://github.com/VitruvianSoftware/vitruvian-core/issues/4835)) ([6da38a7](https://github.com/VitruvianSoftware/vitruvian-core/commit/6da38a7a64e677f03c8ba248a41c4129374a0696))

## [0.1.33](https://github.com/VitruvianSoftware/vitruvian-core/compare/tabula-api-v0.1.32...tabula-api-v0.1.33) (2026-10-13)


### Bug Fixes

* **tabula:** the test Redis listens on loopback only, so it cannot lose its port to a stranger ([#3184](https://github.com/VitruvianSoftware/vitruvian-core/issues/3184)) ([69e555e](https://github.com/VitruvianSoftware/vitruvian-core/commit/69e555e8468744efdfb24265ee88fde8d1773da6))

## [0.1.32](https://github.com/VitruvianSoftware/vitruvian-core/compare/tabula-api-v0.1.31...tabula-api-v0.1.32) (2026-09-20)


### Features

* **tabula:** reduce dev api scaling costs with idle-aware sync, conflict dampening, and scanner fast-reject ([#2383](https://github.com/VitruvianSoftware/vitruvian-core/issues/2383)) ([e3a1cb6](https://github.com/VitruvianSoftware/vitruvian-core/commit/e3a1cb67b50a3e0277c982bceca0ce7aa3f8a6bf))

## [0.1.31](https://github.com/VitruvianSoftware/vitruvian-core/compare/tabula-api-v0.1.30...tabula-api-v0.1.31) (2026-09-02)


### Bug Fixes

* **security:** resolve fastify, fast-uri, and qs npm advisories ([#2165](https://github.com/VitruvianSoftware/vitruvian-core/issues/2165)) ([7e6c175](https://github.com/VitruvianSoftware/vitruvian-core/commit/7e6c175b22791880fa3a1bcc9724d47db8798782))

## [0.1.30](https://github.com/VitruvianSoftware/vitruvian-core/compare/tabula-api-v0.1.29...tabula-api-v0.1.30) (2026-09-02)


### Bug Fixes

* **toolchain:** upgrade Go to 1.26.6 and add OSV advisory exemptions ([#2127](https://github.com/VitruvianSoftware/vitruvian-core/issues/2127)) ([8d9a833](https://github.com/VitruvianSoftware/vitruvian-core/commit/8d9a83352bde094c48b07eef152421435d35271b))

## [0.1.29](https://github.com/VitruvianSoftware/vitruvian-core/compare/tabula-api-v0.1.28...tabula-api-v0.1.29) (2026-08-14)


### Bug Fixes

* **tabula:** fail-open isTombstoned on Redis connection errors ([#1647](https://github.com/VitruvianSoftware/vitruvian-core/issues/1647)) ([cf19287](https://github.com/VitruvianSoftware/vitruvian-core/commit/cf192878f7e7a2d5827f9df8b25eb206e3855d08))

## [0.1.28](https://github.com/VitruvianSoftware/vitruvian-core/compare/tabula-api-v0.1.27...tabula-api-v0.1.28) (2026-08-13)


### Bug Fixes

* **tabula:** defer Prisma client construction until first use ([#1604](https://github.com/VitruvianSoftware/vitruvian-core/issues/1604)) ([34f917b](https://github.com/VitruvianSoftware/vitruvian-core/commit/34f917b67d604c5b0899bccd1d06428af0334e03))

## [0.1.27](https://github.com/VitruvianSoftware/vitruvian-core/compare/tabula-api-v0.1.26...tabula-api-v0.1.27) (2026-08-13)


### Bug Fixes

* **tabula:** stop a Redis outage from taking down the whole API ([#1600](https://github.com/VitruvianSoftware/vitruvian-core/issues/1600)) ([ba8acf0](https://github.com/VitruvianSoftware/vitruvian-core/commit/ba8acf0d1e8461d1988aa6efc6594adc1307649d))

## [0.1.26](https://github.com/VitruvianSoftware/vitruvian-core/compare/tabula-api-v0.1.25...tabula-api-v0.1.26) (2026-08-13)


### Bug Fixes

* **tabula:** import pre-existing DomainMapping in Pulumi to prevent 409 creation conflicts ([#1590](https://github.com/VitruvianSoftware/vitruvian-core/issues/1590)) ([b69e502](https://github.com/VitruvianSoftware/vitruvian-core/commit/b69e50294145a00e23e1c286719ec1557749644f))
* **tabula:** limit ioredis connection retries and disable offline queue to prevent 504 Gateway Timeouts ([#1591](https://github.com/VitruvianSoftware/vitruvian-core/issues/1591)) ([9a10f0e](https://github.com/VitruvianSoftware/vitruvian-core/commit/9a10f0e08c1eee08cb9fae4a869106dd81a08bad))

## [0.1.25](https://github.com/VitruvianSoftware/vitruvian-core/compare/tabula-api-v0.1.24...tabula-api-v0.1.25) (2026-08-13)


### Bug Fixes

* **tabula:** support dynamic postMessage origin + fail-fast secret resolution in auth ([#1588](https://github.com/VitruvianSoftware/vitruvian-core/issues/1588)) ([1993e2f](https://github.com/VitruvianSoftware/vitruvian-core/commit/1993e2f14cfbf28bac6744d8992458baac87bf96))

## [0.1.24](https://github.com/VitruvianSoftware/vitruvian-core/compare/tabula-api-v0.1.23...tabula-api-v0.1.24) (2026-08-13)


### Bug Fixes

* **tabula:** support dynamic postMessage origin in auth callback for web app login ([#1585](https://github.com/VitruvianSoftware/vitruvian-core/issues/1585)) ([58ef515](https://github.com/VitruvianSoftware/vitruvian-core/commit/58ef5156fa3ea16969c18a7961a0bb6ec82c66a3))

## [0.1.23](https://github.com/VitruvianSoftware/vitruvian-core/compare/tabula-api-v0.1.22...tabula-api-v0.1.23) (2026-07-25)


### Features

* **devx:** dogfood devx.yaml, add local-dev index, fix agent-skill links ([#1154](https://github.com/VitruvianSoftware/vitruvian-core/issues/1154)) ([4e3d73d](https://github.com/VitruvianSoftware/vitruvian-core/commit/4e3d73da5270f30e538db165917c8403428cad4c))

## [0.1.22](https://github.com/VitruvianSoftware/vitruvian-core/compare/tabula-api-v0.1.21...tabula-api-v0.1.22) (2026-07-24)


### Features

* **gcp-bootstrap:** trigger release ([550e1df](https://github.com/VitruvianSoftware/vitruvian-core/commit/550e1dffdb3525781923eb4f3369050dd77c5aec))
* **gcp-org:** trigger release ([3bb4b9e](https://github.com/VitruvianSoftware/vitruvian-core/commit/3bb4b9efab7fa9a8c59a9d68966d6f4c252fa89f))
* **org-folders:** trigger release ([588230c](https://github.com/VitruvianSoftware/vitruvian-core/commit/588230c68cc864fa77efd6324dc40c511e1ba0c7))
* **tabula/api:** resolve secrets lazily behind SECRET_PREFIX ([#975](https://github.com/VitruvianSoftware/vitruvian-core/issues/975)) ([60ff4b1](https://github.com/VitruvianSoftware/vitruvian-core/commit/60ff4b1e25b12629d04a6ac8f4cd0fbbe86a6350))


### Bug Fixes

* **tabula/api:** resolve secrets BEFORE constructing the app ([#991](https://github.com/VitruvianSoftware/vitruvian-core/issues/991)) ([eb6cb52](https://github.com/VitruvianSoftware/vitruvian-core/commit/eb6cb52fc2b9cd43f726c839f274b313384fd3ca))
* **tabula:** jest 30 symlink-preserving resolver so mocks + coverage agree under Bazel ([#794](https://github.com/VitruvianSoftware/vitruvian-core/issues/794)) ([fb6dcaf](https://github.com/VitruvianSoftware/vitruvian-core/commit/fb6dcaf3dc20b30a173f1fd23c8b279c7311c426))

## [0.1.21](https://github.com/VitruvianSoftware/vitruvian-core/compare/tabula-api-v0.1.20...tabula-api-v0.1.21) (2026-06-14)


### Features

* **tabula:** one primary session per space (cross-device tab sync, Workona-style) ([#131](https://github.com/VitruvianSoftware/vitruvian-core/issues/131)) ([30d5a28](https://github.com/VitruvianSoftware/vitruvian-core/commit/30d5a285aed9633d63679afc9178153a06567503))

## [0.1.20](https://github.com/VitruvianSoftware/vitruvian-core/compare/tabula-api-v0.1.19...tabula-api-v0.1.20) (2026-06-14)


### Miscellaneous Chores

* **tabula-api:** Synchronize tabula versions

## [0.1.19](https://github.com/VitruvianSoftware/vitruvian-core/compare/tabula-api-v0.1.18...tabula-api-v0.1.19) (2026-06-14)


### Bug Fixes

* **tabula:** harden workspace PUT so a bad resource URL can't wedge sync ([#126](https://github.com/VitruvianSoftware/vitruvian-core/issues/126)) ([8432fbb](https://github.com/VitruvianSoftware/vitruvian-core/commit/8432fbb93e5c5a244e0a8704e51d3a04cee3ebbc))

## [0.1.18](https://github.com/VitruvianSoftware/vitruvian-core/compare/tabula-api-v0.1.17...tabula-api-v0.1.18) (2026-06-14)


### Bug Fixes

* **tabula:** stop sync sending null tab ids that 400 the workspace PUT ([#119](https://github.com/VitruvianSoftware/vitruvian-core/issues/119)) ([6512498](https://github.com/VitruvianSoftware/vitruvian-core/commit/6512498ef7fd42c7f84e0ab55453d4203d5bc1cf))

## [0.1.17](https://github.com/VitruvianSoftware/vitruvian-core/compare/tabula-api-v0.1.16...tabula-api-v0.1.17) (2026-06-14)


### Bug Fixes

* **tabula:** harden DB schema guard so it can't silently fail open ([#115](https://github.com/VitruvianSoftware/vitruvian-core/issues/115)) ([66743d1](https://github.com/VitruvianSoftware/vitruvian-core/commit/66743d17ad57bf41525509f1c7d7f11d27faf8de))
* **tabula:** repair migration to reconcile drifted sync/backup columns ([#112](https://github.com/VitruvianSoftware/vitruvian-core/issues/112)) ([9934315](https://github.com/VitruvianSoftware/vitruvian-core/commit/993431531d434e777f8f487415d30788c627d182))

## [0.1.16](https://github.com/VitruvianSoftware/vitruvian-core/compare/tabula-api-v0.1.15...tabula-api-v0.1.16) (2026-06-13)


### Miscellaneous Chores

* **tabula-api:** Synchronize tabula versions

## [0.1.15](https://github.com/VitruvianSoftware/vitruvian-core/compare/tabula-api-v0.1.14...tabula-api-v0.1.15) (2026-06-13)


### Miscellaneous Chores

* **tabula-api:** Synchronize tabula versions

## [0.1.14](https://github.com/VitruvianSoftware/vitruvian-core/compare/tabula-api-v0.1.13...tabula-api-v0.1.14) (2026-06-13)


### Bug Fixes

* **tabula:** fail fast on DB schema drift instead of breaking sync silently ([#94](https://github.com/VitruvianSoftware/vitruvian-core/issues/94)) ([28081fd](https://github.com/VitruvianSoftware/vitruvian-core/commit/28081fdc5917be5af2c701a9f086feb50d7dff82))

## [0.1.13](https://github.com/VitruvianSoftware/vitruvian-core/compare/tabula-api-v0.1.12...tabula-api-v0.1.13) (2026-06-13)


### Bug Fixes

* **tabula:** render Unicode user names instead of encoding mojibake ([#92](https://github.com/VitruvianSoftware/vitruvian-core/issues/92)) ([f7fcf29](https://github.com/VitruvianSoftware/vitruvian-core/commit/f7fcf29af7392cee0092d66fa421e2da56e83371))

## [0.1.12](https://github.com/VitruvianSoftware/vitruvian-core/compare/tabula-api-v0.1.11...tabula-api-v0.1.12) (2026-06-13)


### Miscellaneous Chores

* **tabula-api:** Synchronize tabula versions

## [0.1.11](https://github.com/VitruvianSoftware/vitruvian-core/compare/tabula-api-v0.1.10...tabula-api-v0.1.11) (2026-06-12)


### Miscellaneous Chores

* **tabula-api:** Synchronize tabula versions

## [0.1.10](https://github.com/VitruvianSoftware/vitruvian-core/compare/tabula-api-v0.1.9...tabula-api-v0.1.10) (2026-06-12)


### Miscellaneous Chores

* **tabula-api:** Synchronize tabula versions

## [0.1.9](https://github.com/VitruvianSoftware/vitruvian-core/compare/tabula-api-v0.1.8...tabula-api-v0.1.9) (2026-06-12)


### Miscellaneous Chores

* **tabula-api:** Synchronize tabula versions

## [0.1.8](https://github.com/VitruvianSoftware/vitruvian-core/compare/tabula-api-v0.1.7...tabula-api-v0.1.8) (2026-06-12)


### Miscellaneous Chores

* **tabula-api:** Synchronize tabula versions

## [0.1.7](https://github.com/VitruvianSoftware/vitruvian-core/compare/tabula-api-v0.1.6...tabula-api-v0.1.7) (2026-06-11)


### Miscellaneous Chores

* **tabula-api:** Synchronize tabula versions

## [0.1.6](https://github.com/VitruvianSoftware/vitruvian-core/compare/tabula-api-v0.1.5...tabula-api-v0.1.6) (2026-06-11)


### Miscellaneous Chores

* **tabula-api:** Synchronize tabula versions

## [0.1.5](https://github.com/VitruvianSoftware/vitruvian-core/compare/tabula-api-v0.1.4...tabula-api-v0.1.5) (2026-06-11)


### Miscellaneous Chores

* **tabula-api:** Synchronize tabula versions

## [0.1.4](https://github.com/VitruvianSoftware/vitruvian-core/compare/tabula-api-v0.1.3...tabula-api-v0.1.4) (2026-06-11)


### Features

* **tabula:** migrate Tabula into the monorepo as native Bazel packages ([#27](https://github.com/VitruvianSoftware/vitruvian-core/issues/27)) ([0e7557e](https://github.com/VitruvianSoftware/vitruvian-core/commit/0e7557e01d39ad9ceb30b6d211fa2fc0ffb2e34f))
* **tabula:** version/deploy provenance for API and extension ([#32](https://github.com/VitruvianSoftware/vitruvian-core/issues/32)) ([ba8e289](https://github.com/VitruvianSoftware/vitruvian-core/commit/ba8e289f8a0da61d7cabbf3f305f113b63401c79))
* trigger release for cluster refactor ([1d877df](https://github.com/VitruvianSoftware/vitruvian-core/commit/1d877df795fc082eb3c5733a8318b50763f9a7d5))


### Bug Fixes

* correct session resumption to use specific UUID ([824de2d](https://github.com/VitruvianSoftware/vitruvian-core/commit/824de2dcab601d277d996af1b3f3a58691f40061))
* resolve bot path resolution issues ([942c9b4](https://github.com/VitruvianSoftware/vitruvian-core/commit/942c9b457fda4e0cfa7b166c416e6a8c3eff8761))
* trigger release for homebrew configuration ([240da7d](https://github.com/VitruvianSoftware/vitruvian-core/commit/240da7d7f8073f05bab6d3c4c1706dd68388b6e3))
* trigger release for homebrew configuration ([57fad83](https://github.com/VitruvianSoftware/vitruvian-core/commit/57fad8399f5d5367c9430c9a8ccbca6afcb36cef))
* trigger release for homebrew configuration ([b0ba158](https://github.com/VitruvianSoftware/vitruvian-core/commit/b0ba15813424e5f006b6d1bbb1fc32a7fe49cee3))

## [0.1.3](https://github.com/BlueCentre/tabula/compare/api-v0.1.2...api-v0.1.3) (2026-06-11)


### Features

* Add account settings UI and user profile management endpoints ([#20](https://github.com/BlueCentre/tabula/issues/20)) ([29cb2d5](https://github.com/BlueCentre/tabula/commit/29cb2d5130cc547dd8c381e90e14e19cca406b79))
* Add comprehensive web app testing infrastructure, enhance extension dashboard tests, and improve CLI coverage reporting. ([22dc53e](https://github.com/BlueCentre/tabula/commit/22dc53ec92d83e57a2577bf36badbbcc23b2f10a))
* Add Section, Resource, Note, and Task models and associate them with Workspace, including a new group ID. ([545a47f](https://github.com/BlueCentre/tabula/commit/545a47faddaaefc67a1e864dd085d6f1a4a07366))
* add SpaceGroup model, implement a custom confirmation modal, and refine space group data synchronization and color handling. ([89ae4bc](https://github.com/BlueCentre/tabula/commit/89ae4bcfb03822e27a4f9e6701764303266d95be))
* Add WorkOS SDK, initialize client, and expose environment variables. ([2719b8b](https://github.com/BlueCentre/tabula/commit/2719b8bccf41b5a8143ad8562b4ec0c06af3211f))
* **api:** Implement WorkOS authentication with JWTs in the API, update auth middleware, and enhance dev CLI to start the API backend. ([e2d90e7](https://github.com/BlueCentre/tabula/commit/e2d90e7cfe80bba6053c044c3dcd1f6118fc3721))
* **api:** Introduce SpaceGroup management and enhance workspace synchronization with nested items. ([6ad5a3f](https://github.com/BlueCentre/tabula/commit/6ad5a3fe9315225e062f3087ae38899e31df7fe3))
* implement popup-based authentication, remove direct email/password login/signup, and update auth service, UI, and tests. ([d6ab3ee](https://github.com/BlueCentre/tabula/commit/d6ab3eec83da43638b5b336a82743d1aad8cd625))
* Implement space group upsert, allow custom IDs for workspace and space group creation, and migrate database ID types to VARCHAR. ([676a5e5](https://github.com/BlueCentre/tabula/commit/676a5e5e885b9e78c6d0c69a666f5810ff4a969a))
* include user profile picture from WorkOS in authentication response ([4450552](https://github.com/BlueCentre/tabula/commit/4450552593d3abf404409a717f16a6acd55d9ac1))
* **infra:** Automate Upstash Redis provisioning with a new Terraform module and integrate its secrets into the CLI and API. ([e82e902](https://github.com/BlueCentre/tabula/commit/e82e902514caece6cd29954ccb6254f29d09aeba))
* Introduce backup and synchronization functionality with dedicated routes, services, schemas, and tests ([1ee4d16](https://github.com/BlueCentre/tabula/commit/1ee4d16ca8521eee570454330c815de764ed0497))
* simplify database schema by removing SpaceGroup, Section, Resource, Note, and Task models, and update related UI components, data queries, and CSS variables. ([beceecb](https://github.com/BlueCentre/tabula/commit/beceecb596162ca612972f8ff6e41cd3fe3dc938))
* **tests:** Add unit and integration tests for space groups and expand workspace service tests to cover sub-entities. ([f022b34](https://github.com/BlueCentre/tabula/commit/f022b349ca80d71eb0f0993c5974cd2e9737c4b7))


### Bug Fixes

* **api:** use UPSTASH_REDIS_URL env var for cloud deployment ([edc0572](https://github.com/BlueCentre/tabula/commit/edc0572d7f8f4b89ce51e2f801509d0b4615c362))
* **auth:** remove duplicate /api/v1 from WorkOS redirect URI ([7ba9c85](https://github.com/BlueCentre/tabula/commit/7ba9c85c028256ac3ab7783f6ac522294bab7d32))
* harden concurrency and fix production-readiness bugs (extension + API) ([#43](https://github.com/BlueCentre/tabula/issues/43)) ([c9dbaa0](https://github.com/BlueCentre/tabula/commit/c9dbaa064d848344a68eafd5ce7ac551abce79ac))
* Implement optimistic UI updates for workspace actions, add notes and tasks features, and enhance tab syncing and drag-and-drop behavior. ([1728ee9](https://github.com/BlueCentre/tabula/commit/1728ee9eb53d8dc9415f73fd7cbc77fa9c88e94a))
* Implement sync API integration tests, add tab group support to workspace schemas, and introduce CLI coverage checks ([853abf2](https://github.com/BlueCentre/tabula/commit/853abf23a4c1c59dd1c08ed14ab25e1b07be36d4))
* **infra:** configure monorepo deployment for cloud run ([ebb43d4](https://github.com/BlueCentre/tabula/commit/ebb43d45440241cdfb37245c0873b7d4c9b72d55))
* **infra:** remove postinstall prisma generate to fix docker build ([e509eae](https://github.com/BlueCentre/tabula/commit/e509eae99888f21c7b4f39ba3a5a92d24ee6c260))
* **infra:** restore postinstall prisma generate for runner build ([7d3a17a](https://github.com/BlueCentre/tabula/commit/7d3a17a1eec6abed318abacb1f35f8d8b2ce2366))

## [0.1.2](https://github.com/BlueCentre/tabula/compare/api-v0.1.1...api-v0.1.2) (2025-12-22)


### Features

* MVP Workspace CRUD and Tab Management ([#18](https://github.com/BlueCentre/tabula/issues/18)) ([0cfa2f3](https://github.com/BlueCentre/tabula/commit/0cfa2f357482f8b806a886dd06654853cca03812))

## [0.1.1](https://github.com/BlueCentre/tabula/compare/api-v0.1.0...api-v0.1.1) (2025-12-22)


### Features

* Add `db list` CLI command to display database records for a model and update Prisma to v6.19.1. ([05515a0](https://github.com/BlueCentre/tabula/commit/05515a01b8003bdb79953c9f336dfff04c0cf293))
* Add `infra list` and `destroy` commands, enhance `dev check` with interactive lint auto-fix, and improve `infra` command initialization and authentication with updated documentation. ([a9016ce](https://github.com/BlueCentre/tabula/commit/a9016ce43a9544b74c9191638905267a7305332f))
* Add initial migration files for database schema updates ([1df4da9](https://github.com/BlueCentre/tabula/commit/1df4da9ea1143abf8bf346714082f8178a573865))
* add Redis client setup and comment out 'lib/' from .gitignore. ([a1c4516](https://github.com/BlueCentre/tabula/commit/a1c45163f60a59136ede4ea0875e35bfe83dfef8))
* Integrate Redis for rate limiting and health check status ([d854e5e](https://github.com/BlueCentre/tabula/commit/d854e5eac6bb0b39368f70a6f1b98e72bc3649c0))
* set up complete development infrastructure with CI/CD, testing, and documentation ([49201d4](https://github.com/BlueCentre/tabula/commit/49201d4f7e00539f0d4f61d68e9758fb66a0945e))
* update local config with database URL from Terraform output and reformat gcloud deploy commands ([70a545c](https://github.com/BlueCentre/tabula/commit/70a545c2bbaae8cba6976cea15c2b6406665d2f6))


### Bug Fixes

* add openssl to Docker alpine image for Prisma 6.x ([469c7fe](https://github.com/BlueCentre/tabula/commit/469c7fea83f959be81468ab70413f691f09702cf))
* resolve CI pipeline failures ([89b5e49](https://github.com/BlueCentre/tabula/commit/89b5e49004fa77ec9da0b1d1075d43f19abc141e))
* resolve linting issues and complete development setup ([27a951e](https://github.com/BlueCentre/tabula/commit/27a951e82ac907c2b6566eb0f455d16b9a67712d))
* revert to npm install since api has no package-lock.json ([2c26c7b](https://github.com/BlueCentre/tabula/commit/2c26c7b9fcd4a754d7f7ec5492913b039bde7258))
* switch to node:18-slim for Prisma 6.x compatibility ([922623d](https://github.com/BlueCentre/tabula/commit/922623d1a801087b614884fb6e4a33ce85cf3f92))
* Update @fastify/jwt dependency to version 9.0.4 in package.json and package-lock.json ([38c7dbb](https://github.com/BlueCentre/tabula/commit/38c7dbb2791fac5b8b5b08b468126ca7eb40e205))
* upgrade to Node 20 for fast-jwt and Prisma 6.x requirements ([f25e44d](https://github.com/BlueCentre/tabula/commit/f25e44da63e07bb8f64188c8e4677c4acf82282b))
* use full path to prisma to avoid .bin symlink WASM issues ([126d87f](https://github.com/BlueCentre/tabula/commit/126d87fd4160b5bd90edb4f7f4657d862239e6f7))
* use npx prisma generate for better binary resolution ([5775a24](https://github.com/BlueCentre/tabula/commit/5775a248bf5ad776e458dc216c3f0d4875c2f1f4))

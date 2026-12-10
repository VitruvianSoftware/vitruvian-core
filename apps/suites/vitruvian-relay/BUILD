# gazelle:ignore

# Inter-app boundary (#82): default targets to vitruvian-relay-internal
# visibility so other apps cannot depend on its internals.
package(default_visibility = ["//apps/suites/vitruvian-relay:__subpackages__"])

# Makes this folder a package that exports the cargo workspace files. Bazel
# itself builds the relay from the root @crates hub (tools/crates/hub/Cargo.toml).
exports_files([
    "Cargo.lock",
    "Cargo.toml",
])

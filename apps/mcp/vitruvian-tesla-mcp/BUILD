"""vitruvian-tesla-mcp: teslactl, a CLI and MCP server for a Tesla through the Fleet API."""

# gazelle:exclude plugin
# gazelle:exclude docs

load("@rules_go//go:def.bzl", "go_library")

# The inter-app boundary (#82): nothing outside this app depends on it.

package(default_visibility = ["//apps/mcp/vitruvian-tesla-mcp:__subpackages__"])

# The plugin manifests, for anything that packages or validates them.
filegroup(
    name = "plugin",
    srcs = glob(
        ["plugin/**"],
        exclude_directories = 1,
    ),
)

# The plugin folder, built into teslactl so `teslactl install` writes exactly
# what ships here.
go_library(
    name = "vitruviantesla",
    srcs = ["plugin.go"],
    embedsrcs = glob(
        ["plugin/**"],
        exclude_directories = 1,
    ),
    importpath = "github.com/VitruvianSoftware/vitruvian-core/apps/mcp/vitruvian-tesla-mcp",
)

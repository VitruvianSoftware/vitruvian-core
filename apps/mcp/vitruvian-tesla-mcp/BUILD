"""vitruvian-tesla-mcp: teslactl, a CLI and MCP server for a Tesla through the Fleet API."""

# gazelle:exclude plugin
# gazelle:exclude docs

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

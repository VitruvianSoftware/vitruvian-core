"""vitruvian-tesla-mcp: teslactl, a CLI and MCP server for a Tesla through the Fleet API."""

# Its own Go module (go.work lists it), so the import paths start here.
# gazelle:prefix github.com/VitruvianSoftware/vitruvian-core/apps/mcp/vitruvian-tesla-mcp
# gazelle:exclude plugin
# gazelle:exclude docs

# The plugin manifests, for anything that packages or validates them.
filegroup(
    name = "plugin",
    srcs = glob(
        ["plugin/**"],
        exclude_directories = 1,
    ),
    visibility = ["//apps/mcp/vitruvian-tesla-mcp:__subpackages__"],
)

exports_files([
    "go.mod",
    "go.sum",
])

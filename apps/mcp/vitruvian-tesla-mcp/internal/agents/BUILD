# Hand-written: //:gazelle excludes apps/mcp.

load("@rules_go//go:def.bzl", "go_library", "go_test")

go_library(
    name = "agents",
    srcs = [
        "agents.go",
        "jsonc.go",
    ],
    importpath = "github.com/VitruvianSoftware/vitruvian-core/apps/mcp/vitruvian-tesla-mcp/internal/agents",
    visibility = ["//apps/mcp/vitruvian-tesla-mcp:__subpackages__"],
)

go_test(
    name = "agents_test",
    size = "small",
    srcs = [
        "agents_test.go",
        "jsonc_test.go",
    ],
    embed = [":agents"],
)

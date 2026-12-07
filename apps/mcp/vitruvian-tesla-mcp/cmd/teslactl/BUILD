# Hand-written: //:gazelle excludes apps/mcp.

load("@rules_go//go:def.bzl", "go_binary", "go_library", "go_test")

go_library(
    name = "teslactl_lib",
    srcs = [
        "install.go",
        "main.go",
    ],
    importpath = "github.com/VitruvianSoftware/vitruvian-core/apps/mcp/vitruvian-tesla-mcp/cmd/teslactl",
    visibility = ["//visibility:private"],
    deps = [
        "//apps/mcp/vitruvian-tesla-mcp:vitruviantesla",
        "//apps/mcp/vitruvian-tesla-mcp/internal/agents",
        "//apps/mcp/vitruvian-tesla-mcp/internal/tesla",
        "@com_github_modelcontextprotocol_go_sdk//mcp",
        "@org_golang_x_term//:term",
    ],
)

# `bazel run //apps/mcp/vitruvian-tesla-mcp/cmd/teslactl -- doctor`
go_binary(
    name = "teslactl",
    embed = [":teslactl_lib"],
    visibility = ["//apps/mcp/vitruvian-tesla-mcp:__subpackages__"],
)

go_test(
    name = "teslactl_test",
    size = "small",
    srcs = [
        "install_test.go",
        "main_test.go",
        "toolnames_test.go",
    ],
    embed = [":teslactl_lib"],
    deps = [
        "//apps/mcp/vitruvian-tesla-mcp:vitruviantesla",
        "//apps/mcp/vitruvian-tesla-mcp/internal/agents",
        "//apps/mcp/vitruvian-tesla-mcp/internal/tesla",
        "@com_github_modelcontextprotocol_go_sdk//mcp",
    ],
)

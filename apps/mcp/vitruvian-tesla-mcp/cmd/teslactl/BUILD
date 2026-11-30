# Hand-written: //:gazelle excludes apps/mcp.

load("@rules_go//go:def.bzl", "go_binary", "go_library", "go_test")

go_library(
    name = "teslactl_lib",
    srcs = ["main.go"],
    importpath = "github.com/VitruvianSoftware/vitruvian-core/apps/mcp/vitruvian-tesla-mcp/cmd/teslactl",
    visibility = ["//visibility:private"],
    deps = [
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
    srcs = ["main_test.go"],
    embed = [":teslactl_lib"],
    deps = [
        "//apps/mcp/vitruvian-tesla-mcp/internal/tesla",
        "@com_github_modelcontextprotocol_go_sdk//mcp",
    ],
)

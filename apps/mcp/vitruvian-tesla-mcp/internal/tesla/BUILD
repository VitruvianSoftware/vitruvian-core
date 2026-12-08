# Hand-written: //:gazelle excludes apps/mcp.

load("@rules_go//go:def.bzl", "go_library", "go_test")

go_library(
    name = "tesla",
    srcs = [
        "app.go",
        "audit.go",
        "auth.go",
        "commands.go",
        "config.go",
        "fleet.go",
        "keys.go",
        "lock_other.go",
        "lock_unix.go",
        "server.go",
        "status.go",
    ],
    embedsrcs = ["app.html"],
    importpath = "github.com/VitruvianSoftware/vitruvian-tesla-mcp/internal/tesla",
    visibility = ["//apps/mcp/vitruvian-tesla-mcp:__subpackages__"],
    deps = [
        "@com_github_modelcontextprotocol_go_sdk//mcp",
        "@com_github_teslamotors_vehicle_command//pkg/account",
        "@com_github_teslamotors_vehicle_command//pkg/cache",
        "@com_github_teslamotors_vehicle_command//pkg/protocol",
    ],
)

go_test(
    name = "tesla_test",
    size = "small",
    srcs = [
        "auth_test.go",
        "config_test.go",
        "fleet_test.go",
        "keys_test.go",
        "server_test.go",
        "status_test.go",
    ],
    embed = [":tesla"],
    deps = [
        "@com_github_modelcontextprotocol_go_sdk//mcp",
        "@com_github_teslamotors_vehicle_command//pkg/protocol",
    ],
)

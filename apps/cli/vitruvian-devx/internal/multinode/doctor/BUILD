load("@rules_go//go:def.bzl", "go_library", "go_test")

go_library(
    name = "doctor",
    srcs = ["doctor.go"],
    importpath = "github.com/VitruvianSoftware/vitruvian-devx/internal/multinode/doctor",
    visibility = ["//apps/cli/vitruvian-devx:__subpackages__"],
    deps = [
        "//apps/cli/vitruvian-devx/internal/multinode/config",
        "//apps/cli/vitruvian-devx/internal/multinode/k3s",
        "//apps/cli/vitruvian-devx/internal/multinode/lima",
        "//apps/cli/vitruvian-devx/internal/multinode/remote",
        "//apps/cli/vitruvian-devx/internal/multinode/util",
    ],
)

go_test(
    name = "doctor_test",
    srcs = [
        "bridged_ip_test.go",
        "memory_budget_test.go",
    ],
    embed = [":doctor"],
)

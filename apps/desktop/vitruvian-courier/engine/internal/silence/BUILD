load("@rules_go//go:def.bzl", "go_library", "go_test")

go_library(
    name = "silence",
    srcs = ["silence.go"],
    importpath = "github.com/VitruvianSoftware/vitruvian-courier/engine/internal/silence",
    visibility = ["//apps/desktop/vitruvian-courier/engine:__subpackages__"],
    deps = [
        "@fi_mau_go_mautrix_slack//pkg/connector",
        "@fi_mau_go_mautrix_slack//pkg/slackid",
        "@net_maunium_go_mautrix//bridgev2",
        "@net_maunium_go_mautrix//bridgev2/database",
        "@net_maunium_go_mautrix//bridgev2/networkid",
    ],
)

go_test(
    name = "silence_test",
    srcs = ["silence_test.go"],
    embed = [":silence"],
    deps = [
        "@com_github_stretchr_testify//require",
        "@net_maunium_go_mautrix//bridgev2",
        "@net_maunium_go_mautrix//bridgev2/database",
    ],
)

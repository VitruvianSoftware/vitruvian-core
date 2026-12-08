# Hand-written: //:gazelle excludes apps/mcp.

load("@rules_go//go:def.bzl", "go_binary", "go_library", "go_test")

go_library(
    name = "atrium_extension_lib",
    srcs = [
        "extension.go",
        "main.go",
    ],
    importpath = "github.com/VitruvianSoftware/vitruvian-tesla-mcp/atrium-extension",
    visibility = ["//visibility:private"],
    deps = [
        "//apps/mcp/vitruvian-tesla-mcp/internal/tesla",
        "//packages/vitruvian-sdk/go/toolkit",
        "//packages/vitruvian-sdk/go/toolkit/ui",
    ],
)

go_binary(
    name = "vitruvian-tesla-tool",
    embed = [":atrium_extension_lib"],
    visibility = ["//apps/mcp/vitruvian-tesla-mcp:__subpackages__"],
)

go_test(
    name = "atrium_extension_test",
    size = "small",
    srcs = ["extension_test.go"],
    data = ["vitruvian-tool.json"],
    embed = [":atrium_extension_lib"],
    deps = [
        "//apps/mcp/vitruvian-tesla-mcp/internal/tesla",
        "//packages/vitruvian-sdk/go/toolkit",
    ],
)

# Self-contained extension folder that Vitruvian Atrium can install via
# Settings -> Extensions -> Add from Folder...
#
#   bazel build //apps/mcp/vitruvian-tesla-mcp/atrium-extension:tool-folder
genrule(
    name = "tool-folder",
    srcs = [
        "vitruvian-tool.json",
        ":vitruvian-tesla-tool",
    ],
    outs = [
        "built/vitruvian-tesla/vitruvian-tool.json",
        "built/vitruvian-tesla/bin/tool",
    ],
    cmd = " && ".join([
        "mkdir -p $(RULEDIR)/built/vitruvian-tesla/bin",
        "cp $(location vitruvian-tool.json) $(RULEDIR)/built/vitruvian-tesla/vitruvian-tool.json",
        "cp $(location :vitruvian-tesla-tool) $(RULEDIR)/built/vitruvian-tesla/bin/tool",
        "chmod 755 $(RULEDIR)/built/vitruvian-tesla/bin/tool",
    ]),
    visibility = ["//apps/mcp/vitruvian-tesla-mcp:__subpackages__"],
)

go_test(
    name = "conformance_test",
    size = "small",
    srcs = ["conformance_test.go"],
    data = [
        "built/vitruvian-tesla/vitruvian-tool.json",
        ":tool-folder",
        "//packages/vitruvian-sdk:conformance",
    ],
    env = {
        "CONFORMANCE_BIN": "$(rootpath //packages/vitruvian-sdk:conformance)",
        "MANIFEST_PATH": "$(rootpath built/vitruvian-tesla/vitruvian-tool.json)",
    },
    tags = ["block-network"],
)

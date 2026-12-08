# Copyright 2026 VitruvianSoftware
# SPDX-License-Identifier: AGPL-3.0-or-later

# gazelle:ignore

load("@rules_go//go:def.bzl", "go_binary", "go_library", "go_test")

go_library(
    name = "atrium_extension_lib",
    srcs = [
        "client.go",
        "extension.go",
        "main.go",
    ],
    importpath = "github.com/VitruvianSoftware/vitruvian-core/apps/desktop/vitruvian-courier/atrium-extension",
    visibility = ["//visibility:private"],
    deps = [
        "//packages/vitruvian-sdk/go/toolkit",
        "//packages/vitruvian-sdk/go/toolkit/ui",
    ],
)

go_binary(
    name = "vitruvian-courier-tool",
    embed = [":atrium_extension_lib"],
    visibility = ["//apps/desktop/vitruvian-courier:__subpackages__"],
)

go_test(
    name = "atrium_extension_test",
    size = "small",
    srcs = ["extension_test.go"],
    data = ["vitruvian-tool.json"],
    embed = [":atrium_extension_lib"],
    deps = [
        "//packages/vitruvian-sdk/go/toolkit",
    ],
)

# Self-contained extension folder that Vitruvian Atrium can install via
# Settings -> Extensions -> Add from Folder...
#
#   bazel build //apps/desktop/vitruvian-courier/atrium-extension:tool-folder
genrule(
    name = "tool-folder",
    srcs = [
        "vitruvian-tool.json",
        ":vitruvian-courier-tool",
    ],
    outs = [
        "built/vitruvian-courier/vitruvian-tool.json",
        "built/vitruvian-courier/bin/tool",
    ],
    cmd = " && ".join([
        "mkdir -p $(RULEDIR)/built/vitruvian-courier/bin",
        "cp $(location vitruvian-tool.json) $(RULEDIR)/built/vitruvian-courier/vitruvian-tool.json",
        "cp $(location :vitruvian-courier-tool) $(RULEDIR)/built/vitruvian-courier/bin/tool",
        "chmod 755 $(RULEDIR)/built/vitruvian-courier/bin/tool",
    ]),
    visibility = ["//apps/desktop/vitruvian-courier:__subpackages__"],
)

go_test(
    name = "conformance_test",
    size = "small",
    srcs = ["conformance_test.go"],
    data = [
        "built/vitruvian-courier/vitruvian-tool.json",
        ":tool-folder",
        "//packages/vitruvian-sdk:conformance",
    ],
    env = {
        "CONFORMANCE_BIN": "$(rootpath //packages/vitruvian-sdk:conformance)",
        "MANIFEST_PATH": "$(rootpath built/vitruvian-courier/vitruvian-tool.json)",
    },
    tags = ["block-network"],
)

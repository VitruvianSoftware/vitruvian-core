# The one definition of the protocol between Vitruvian Courier.app and vitruvian-courier-engine, and
# its examples. The engine's Go tests (engine/internal/rpc) and the app's Swift
# tests both read these files as test data and check against them, so the two
# sides cannot drift.
filegroup(
    name = "protocol",
    srcs = [
        "networks.json",
        "protocol.json",
    ] + glob(["examples/*.json"]),
    visibility = [
        "//apps/desktop/vitruvian-courier/app:__subpackages__",
        "//apps/desktop/vitruvian-courier/engine:__subpackages__",
    ],
)

# Formatting ranges and what the engine sends for them. The engine's richtext tests and the app's Swift tests
# both render these cases, so the two sides agree on every one.
filegroup(
    name = "richtext_cases",
    srcs = ["richtext/cases.json"],
    visibility = [
        "//apps/desktop/vitruvian-courier/app:__subpackages__",
        "//apps/desktop/vitruvian-courier/engine:__subpackages__",
    ],
)

# Shared crash and stderr scrubbing fixture run by both Go (engine/internal/logscrub) and Swift (VitruvianCourierCoreTests).
filegroup(
    name = "logscrub_cases",
    srcs = ["logscrub/cases.json"],
    visibility = [
        "//apps/desktop/vitruvian-courier/app:__subpackages__",
        "//apps/desktop/vitruvian-courier/engine:__subpackages__",
    ],
)

# The MCP tools (names and input schemas), which the local API's tools must match exactly
# (engine/internal/localapi's TestToolsMatchReferenceSchemas). Reference capture plus Vitruvian Courier's create_chat and send_file.
filegroup(
    name = "mcp_tools",
    srcs = ["mcp-tools.json"],
    visibility = ["//apps/desktop/vitruvian-courier/engine:__subpackages__"],
)

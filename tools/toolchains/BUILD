"Locally declared toolchains resolving to tools managed in this repo"

load("@rules_kotlin//kotlin:core.bzl", "define_kt_toolchain")

# Kotlin compiles for JVM 11. Compose 1.13 ships class files built for JVM 11
# and inlines them into our code, and Kotlin refuses to inline bytecode from a
# newer target than the one it is producing; rules_kotlin's default target is
# 1.8 ("cannot inline bytecode built with JVM target 11 into bytecode that is
# being built with JVM target 1.8"). Android's D8 desugars 11 for every minSdk
# we ship, and the Java toolchain here is 17, so nothing else changes.
# Registered through //tools/toolchains:all in MODULE.bazel, ahead of
# rules_kotlin's own default.
define_kt_toolchain(
    name = "kotlin_toolchain",
    jvm_target = "11",
)

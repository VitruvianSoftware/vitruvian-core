# syntax=docker/dockerfile:1
#
# Copyright (c) 2026 VitruvianSoftware
#
# Permission is hereby granted, free of charge, to any person obtaining a copy
# of this software and associated documentation files (the "Software"), to deal
# in the Software without restriction, including without limitation the rights
# to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
# copies of the Software, and to permit persons to whom the Software is
# furnished to do so, subject to the following conditions:
#
# The above copyright notice and this permission notice shall be included in
# all copies or substantial portions of the Software.
#
# THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
# IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
# FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
# AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
# LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
# OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
# SOFTWARE.
#
# Self-contained container build for the standalone repo + the monorepo deploy
# pipeline. The Node major is NOT hardcoded: it comes from the NODE_VERSION build
# arg below, which defaults to the repo canonical (the .nvmrc major) and is passed
# explicitly from .nvmrc by the deploy workflow — so the image always tracks the
# repo's single canonical Node. pnpm pinned via npm. The build context is this app
# directory; deps are resolved from package.json. In the monorepo the pinned
# versions live in the root pnpm-lock.yaml (used by CI/tests); here we resolve
# fresh so `docker build oauth-user-inspector/` works in both the monorepo and
# the one-way standalone mirror.

# NODE_VERSION defaults to the repo canonical (.nvmrc major); CI overrides it via
# --build-arg sourced from .nvmrc. //tools/conformance:check enforces that this
# default equals canonical, so it cannot silently drift. Node is used only to
# BUILD the frontend; the runtime image ships none.
ARG NODE_VERSION=26
# The Rust that compiles the server: the SAME release Bazel builds and tests it
# with (MODULE.bazel, rust.toolchain(versions = [...])), so the image runs the
# code the tests ran. //apps/web/oauth-user-inspector:dockerfile_test fails if
# the two drift.
ARG RUST_VERSION=1.98.1

# --- Server build stage: compile the Rust backend (-> dist-server/oauth-user-inspector-server)
# and the container entrypoint (scripts/src/bin/start.rs + scripts/src/lib.rs ->
# dist-server/start), which checks the build outputs and execs the server.
FROM rust:${RUST_VERSION}-slim-bookworm AS server-build
WORKDIR /app/server
# server/ carries its Cargo.lock (bazel run //tools/crates:lock -- --dir
# apps/web/oauth-user-inspector/server), so the image builds the versions that
# lock pins: --locked fails rather than resolving fresh ones.
COPY server/ ./
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,id=oauth-user-inspector-target,target=/app/server/target \
    cargo build --release --locked \
    && mkdir -p /app/dist-server \
    && cp target/release/oauth-user-inspector-server /app/dist-server/oauth-user-inspector-server
WORKDIR /app
COPY scripts/ ./scripts/
RUN rustc --edition=2021 -C opt-level=3 --crate-type=lib --crate-name=oauth_scripts_lib \
        scripts/src/lib.rs --out-dir /tmp/start-build \
    && rustc --edition=2021 -C opt-level=3 scripts/src/bin/start.rs \
        -L /tmp/start-build --extern oauth_scripts_lib=/tmp/start-build/liboauth_scripts_lib.rlib \
        -o /app/dist-server/start

# --- Frontend build stage: compile the Vite/React frontend (-> dist)
FROM node:${NODE_VERSION}-slim AS build
WORKDIR /app
RUN npm install -g pnpm@10.20.0
COPY package.json ./
COPY tsconfig.json ./
COPY frontend/ ./frontend/
# This image builds the app STANDALONE: the Docker context is just
# oauth-user-inspector/ (also all the copybara mirror has), with no monorepo root
# pnpm-workspace.yaml, so pnpm cannot resolve `catalog:` references. Pin them to a
# concrete version before install. These are dev-only deps (jest) the build never
# runs, so the exact version is immaterial — only that pnpm can resolve it.
RUN sed -i 's/"catalog:"/"^29.7.0"/g' package.json
RUN --mount=type=cache,id=pnpm,target=/root/.local/share/pnpm/store \
    pnpm install --no-frozen-lockfile
RUN pnpm run build:frontend

# --- Runtime stage: Debian with only what the native server uses at run time.
# No Node and no node_modules: the server is the Rust binary (#4039), and
# `start` no longer runs `node`/`npm --version` on every cold start (#4176).
# curl stays: the server makes its outbound HTTPS calls through it (safe_fetch,
# Secret Manager), and the HEALTHCHECK uses it. The base matches the
# server-build stage's Debian release (bookworm), so the binaries' glibc matches.
FROM debian:bookworm-slim AS runtime
WORKDIR /app
ENV NODE_ENV=production \
    PORT=8080
RUN --mount=type=cache,target=/var/cache/apt,sharing=locked \
    --mount=type=cache,target=/var/lib/apt,sharing=locked \
    rm -f /etc/apt/apt.conf.d/docker-clean \
    && apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl
COPY --from=build /app/dist ./dist
COPY --from=server-build /app/dist-server ./dist-server
# /app stays owned by root and read-only to the runtime user: the server writes
# no files, so uid 1001 has no reason to be able to rewrite its own binaries or
# the frontend it serves (#4176). Anything that ever needs to write gets its own
# directory, never /app.
RUN chmod 0755 dist-server/start dist-server/oauth-user-inspector-server \
    && chmod -R go-w /app \
    && groupadd -r -g 1001 app \
    && useradd -r -u 1001 -g app app
USER app
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=10s --start-period=10s --retries=3 \
    CMD curl -f http://localhost:8080/ || exit 1
CMD ["/app/dist-server/start"]

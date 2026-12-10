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
# Stage 1: Install + Build
# pnpm uses a symlink-based node_modules layout (.pnpm virtual store).
# Docker COPY resolves symlinks to their targets, which breaks pnpm's
# workspace resolution when node_modules is copied between stages.
# Keeping install and build in ONE stage preserves the symlink graph.
# Layer caching still works: package.json/lockfile change less often
# than source, so the install layer is cached across source-only rebuilds.
FROM node:26-alpine AS builder
WORKDIR /app
RUN npm install -g pnpm@10.20.0

# Copy workspace config and lockfile (cached layer)
COPY package.json pnpm-workspace.yaml pnpm-lock.yaml ./
COPY apps/suites/vitruvian-tabs/web/package.json apps/suites/vitruvian-tabs/web/package.json
COPY apps/suites/vitruvian-tabs/shared/package.json apps/suites/vitruvian-tabs/shared/package.json
COPY packages/design-system/web/package.json packages/design-system/web/package.json

RUN --mount=type=cache,id=pnpm,target=/root/.local/share/pnpm/store \
    pnpm install --frozen-lockfile

# Copy source for all needed workspaces
COPY apps/suites/vitruvian-tabs/shared/ apps/suites/vitruvian-tabs/shared/
COPY packages/design-system/web/ packages/design-system/web/
COPY apps/suites/vitruvian-tabs/web/ apps/suites/vitruvian-tabs/web/

# Build workspace dependencies before building Next.js app
RUN pnpm --filter @vitruvian-tabs/shared build
RUN pnpm --filter @vitruviansoftware/design-system build

# No NEXT_PUBLIC_API_URL build arg: this image is built once and promoted
# unchanged across dev/nonprod/prod, and a NEXT_PUBLIC_ var would be baked
# into the JS bundle here and frozen for every environment it's promoted to.
# The API URL is a plain API_URL env var instead, injected per-environment by
# Cloud Run at deploy time (apps/suites/vitruvian-tabs/infra/web/main.go), not baked into this
# image at all. apps/suites/vitruvian-tabs/web/lib/runtime-config.ts and middleware.ts read it
# fresh on every request.

WORKDIR /app/apps/suites/vitruvian-tabs/web
RUN npx next build

# Stage 3: Production runner
FROM node:26-alpine AS runner
WORKDIR /app

ENV NODE_ENV=production
ENV PORT=8080
ENV HOSTNAME=0.0.0.0

# Copy standalone output
COPY --from=builder /app/apps/suites/vitruvian-tabs/web/.next/standalone ./
COPY --from=builder /app/apps/suites/vitruvian-tabs/web/.next/static ./apps/suites/vitruvian-tabs/web/.next/static
COPY --from=builder /app/apps/suites/vitruvian-tabs/web/public ./apps/suites/vitruvian-tabs/web/public

EXPOSE 8080

# The standalone output creates server.js at the workspace root within the standalone dir
# Next.js standalone mode preserves the monorepo directory structure
CMD ["node", "apps/suites/vitruvian-tabs/web/server.js"]

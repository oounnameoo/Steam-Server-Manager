# Multi-stage production Dockerfile for Steam Server Manager (SSM)
# Compatible with Docker on Linux, macOS, and Windows (linux/amd64 & linux/arm64).
FROM --platform=$BUILDPLATFORM docker.io/library/node:24-bookworm-slim AS web-builder
WORKDIR /src/web
RUN corepack enable && corepack prepare pnpm@11 --activate
COPY web/package.json web/pnpm-lock.yaml web/pnpm-workspace.yaml ./
RUN pnpm install --frozen-lockfile
COPY web ./
RUN pnpm build

FROM docker.io/library/rust:1-bookworm AS rust-builder
WORKDIR /src
COPY rust ./rust
COPY migrations ./migrations
COPY --from=web-builder /src/web/dist ./web/dist
RUN cd rust && cargo build --release -p ssm-server

FROM docker.io/library/debian:bookworm-slim AS runtime
RUN apt-get update -qq \
    && apt-get install -y -qq --no-install-recommends \
       ca-certificates \
       curl \
       openssl \
       tar \
       gzip \
    && rm -rf /var/lib/apt/lists/* \
    && mkdir -p /var/lib/ssm/servers /var/lib/ssm/backups

COPY --from=rust-builder /src/rust/target/release/ssm /usr/local/bin/ssm

ENV SSM_ADDR=":8443" \
    SSM_DATA_DIR="/var/lib/ssm" \
    SSM_BACKUP_DIR="/var/lib/ssm/backups" \
    SSM_DB_PATH="/var/lib/ssm/ssm.db" \
    SSM_DOCKER_HOST="unix:///var/run/docker.sock" \
    SSM_STEAMCMD_IMAGE="cm2network/steamcmd:latest"

WORKDIR /var/lib/ssm
EXPOSE 8443
CMD ["ssm"]

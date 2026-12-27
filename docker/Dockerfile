# syntax=docker/dockerfile:1.7

FROM rust:1-bookworm AS builder

WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates/ crates/
COPY skills/ skills/

RUN cargo build --release --locked -p assay-cli

FROM debian:bookworm-slim AS runtime

ARG DEBIAN_FRONTEND=noninteractive
RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        ca-certificates \
        chromium \
        git \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd --system assay \
    && useradd --system --gid assay --create-home --home-dir /home/assay assay \
    && mkdir -p /tmp/assay-runtime /workspace \
    && chown assay:assay /tmp/assay-runtime /workspace \
    && chmod 0700 /tmp/assay-runtime \
    && git config --system --add safe.directory /workspace

COPY --from=builder /src/target/release/assay /usr/local/bin/assay

LABEL org.opencontainers.image.source="https://github.com/gustavo-meilus/assay-ai" \
      org.opencontainers.image.title="assay" \
      org.opencontainers.image.description="Standalone zero-npm Grey-Box Neuro-Symbolic QA Engine with headless Chromium" \
      org.opencontainers.image.licenses="MIT OR Apache-2.0"

ENV ASSAY_BROWSER_BIN=/usr/bin/chromium \
    XDG_RUNTIME_DIR=/tmp/assay-runtime

USER assay
WORKDIR /workspace

ENTRYPOINT ["assay"]
CMD ["version", "--check", "--json"]

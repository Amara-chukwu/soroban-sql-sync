FROM rust:1-trixie AS build
WORKDIR /app
COPY . .
# The cache mounts keep crates and build output between local builds. The target
# directory is not part of the image, so the binary is copied out of it.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/app/target \
    cargo build --release --locked --package soroban-sql-sync \
    && cp target/release/soroban-sql-sync /usr/local/bin/soroban-sql-sync

FROM debian:trixie-slim
# ca-certificates: HTTPS to the Soroban RPC. curl: the health check.
RUN apt-get update \
    && apt-get install --yes --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --no-create-home --shell /usr/sbin/nologin indexer
COPY --from=build /usr/local/bin/soroban-sql-sync /usr/local/bin/soroban-sql-sync
USER 10001
# Inside a container the API must listen on all interfaces to be reachable.
ENV API_ADDR=0.0.0.0:3000
EXPOSE 3000
# Fails while /health answers 503, which is when the database is unavailable.
HEALTHCHECK --interval=10s --timeout=5s --start-period=30s --retries=3 \
    CMD ["curl", "--fail", "--silent", "--show-error", "--output", "/dev/null", "http://127.0.0.1:3000/health"]
ENTRYPOINT ["soroban-sql-sync"]

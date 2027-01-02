# Backend image (K06-01). The builder's Rust version must match rust-toolchain.toml
# (task backend:check verifies it). Build and runtime on the same Debian release
# (trixie), so glibc matches.
FROM rust:1.101-trixie AS builder
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
# Pre-build dependencies (cache layer)
RUN mkdir src && echo "fn main() {}" > src/main.rs && cargo build --release --locked && rm -rf src
COPY src ./src
COPY migrations ./migrations
RUN touch src/main.rs && cargo build --release --locked

FROM debian:trixie-slim
# APT_REFRESH (a date, set by CI) busts the cache of this layer only, so the weekly
# rebuild installs Debian security fixes while the Rust stages stay cached.
ARG APT_REFRESH=""
RUN echo "apt refresh: ${APT_REFRESH}" \
    && apt-get update \
    && apt-get upgrade -y \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd --system --gid 10001 app \
    && useradd --system --uid 10001 --gid 10001 --no-create-home app
WORKDIR /app
COPY --from=builder /app/target/release/zugzwang .
# Numeric user, so runAsNonRoot can verify it. Writes nothing outside /tmp: the root
# filesystem can be read-only.
USER 10001:10001
EXPOSE 3000
CMD ["./zugzwang"]
# Declared last: it invalidates no layer. Label only, nothing changes at run time.
ARG GIT_SHA=""
LABEL org.opencontainers.image.source="https://github.com/Hoega/Zugzwang" \
    org.opencontainers.image.revision="${GIT_SHA}" \
    org.opencontainers.image.description="Zugzwang backend (Rust/Axum API)"

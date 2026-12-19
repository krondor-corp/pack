# Build stage
FROM rust:1.89-slim AS builder

WORKDIR /build

# Install build dependencies
RUN apt-get update && apt-get install -y pkg-config libssl-dev && rm -rf /var/lib/apt/lists/*

# Copy the entire workspace and build.
# (We tried a dummy-src dep-cache trick — it left stale rlibs for workspace
# libs because post-COPY source mtimes were older than the dummy build's
# fingerprints, and cargo skipped rebuilding them. Correctness > speed here.)
COPY Cargo.toml Cargo.lock ./
COPY crates crates
# Built-in skills are compiled into the binary (crates/app/src/skills).
COPY skills skills

RUN cargo build --release --bin pack-app

# Runtime stage
FROM debian:trixie-slim

RUN apt-get update && \
    apt-get install -y --no-install-recommends openssl ca-certificates && \
    apt-get autoremove -y && \
    apt-get clean -y && \
    rm -rf /var/lib/apt/lists/*

COPY --from=builder /build/target/release/pack-app /usr/local/bin/pack-app

WORKDIR /app

ENV LISTEN_ADDRESS=0.0.0.0:3000
ENV LOG_LEVEL=info

EXPOSE 3000

CMD ["pack-app"]

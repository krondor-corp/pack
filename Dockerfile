# Build stage
FROM rust:1.89-slim AS builder

WORKDIR /build

# Install build dependencies
RUN apt-get update && apt-get install -y pkg-config libssl-dev && rm -rf /var/lib/apt/lists/*

# Copy manifests first for layer caching
COPY Cargo.toml Cargo.lock ./
COPY crates/core/Cargo.toml crates/core/
COPY crates/app/Cargo.toml crates/app/
COPY crates/app/build.rs crates/app/

# Create dummy src for dependency caching
RUN mkdir -p crates/core/src crates/app/src crates/app/bin crates/core/migrations && \
    echo "" > crates/core/src/lib.rs && \
    echo "fn main() {}" > crates/app/src/main.rs && \
    echo "" > crates/app/src/lib.rs && \
    echo "fn main() {}" > crates/app/bin/seed.rs && \
    mkdir -p crates/app/migrations && \
    cargo build --release 2>/dev/null || true

# Copy real source (templates and static are compiled into the binary)
COPY crates/core/src crates/core/src
COPY crates/core/migrations crates/core/migrations
COPY crates/app/src crates/app/src
COPY crates/app/bin crates/app/bin
COPY crates/app/templates crates/app/templates
COPY crates/app/static crates/app/static

# Build for real
RUN cargo build --release

# Runtime stage
FROM debian:bookworm-slim

RUN apt-get update && \
    apt-get install -y ca-certificates && \
    rm -rf /var/lib/apt/lists/*

COPY --from=builder /build/target/release/pack-app /usr/local/bin/pack-app
COPY --from=builder /build/target/release/seed /usr/local/bin/seed

WORKDIR /app

ENV LISTEN_ADDRESS=0.0.0.0:3000
ENV LOG_LEVEL=info

EXPOSE 3000

CMD ["pack-app"]

# Build stage
FROM rust:1.93 AS builder

RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates \
    build-essential \
    pkg-config \
    libssl-dev \
    musl-tools \
    musl-dev \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /build

# Install musl target for static linking
RUN rustup target add x86_64-unknown-linux-musl aarch64-unknown-linux-musl

# Copy Cargo files first to cache dependencies
COPY Cargo.toml ./
COPY server/Cargo.toml ./server/
COPY server/src ./server/src
COPY src ./src
COPY examples ./examples

# Copy the patch for crypto-glue
COPY Cargo.toml ./Cargo.toml

# Build the server binary for both architectures
ARG TARGETARCH
RUN if [ "$TARGETARCH" = "amd64" ]; then \
    export PKG_CONFIG_ALLOW_CROSS=1 \
    export OPENSSL_STATIC=1 \
    export OPENSSL_DIR=/usr \
    export OPENSSL_LIB_DIR=/usr/lib/x86_64-linux-gnu \
    export OPENSSL_INCLUDE_DIR=/usr/include/openssl; \
    cargo build --release -p webdav-server --target x86_64-unknown-linux-musl; \
    elif [ "$TARGETARCH" = "arm64" ]; then \
    export PKG_CONFIG_ALLOW_CROSS=1 \
    export OPENSSL_STATIC=1 \
    export OPENSSL_DIR=/usr \
    export OPENSSL_LIB_DIR=/usr/lib/aarch64-linux-gnu \
    export OPENSSL_INCLUDE_DIR=/usr/include/openssl; \
    cargo build --release -p webdav-server --target aarch64-unknown-linux-musl; \
    fi

# Binary copy stage
FROM alpine:3.19 AS binary

ARG TARGETARCH
COPY --from=builder /build/target /build/target
RUN if [ "$TARGETARCH" = "amd64" ]; then \
    cp /build/target/x86_64-unknown-linux-musl/release/webdav-server /webdav-server; \
    elif [ "$TARGETARCH" = "arm64" ]; then \
    cp /build/target/aarch64-unknown-linux-musl/release/webdav-server /webdav-server; \
    fi

# Runtime stage - Alpine
FROM alpine:3.19

# Install runtime dependencies
RUN apk add --no-cache \
    ca-certificates \
    && rm -rf /var/cache/apk/*

# Copy the binary from binary stage
COPY --from=binary /webdav-server /webdav-server

# Make the binary executable
RUN chmod +x /webdav-server

# Create non-root user
RUN addgroup -g 55534 -S davuser && \
    adduser -D -S -s /bin/sh -u 55534 -G davuser davuser

# Create data directory
RUN mkdir -p /var/lib/dav/data && \
    chown davuser:davuser /var/lib/dav/data

# Switch to non-root user
USER davuser

# Expose WebDAV port
EXPOSE 8080

# Run the WebDAV server
ENTRYPOINT ["/webdav-server"]

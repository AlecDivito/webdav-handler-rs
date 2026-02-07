FROM rust:1.93 AS builder

RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates \
    build-essential \
    pkg-config \
    libssl-dev \
    libpam0g-dev \
    libcap-dev \
    quota \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /build

# Copy Cargo files first to cache dependencies
COPY Cargo.toml ./
COPY server/Cargo.toml ./server/
COPY server/src ./server/src
COPY src ./src
COPY examples ./examples

# Build the server binary
RUN cargo build --release -p webdav-server

FROM ubuntu:24.04

# Avoid prompts
ENV DEBIAN_FRONTEND=noninteractive

ARG KANIDM_PPA_CHANNEL=stable

# Install dependencies and Kanidm
RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates \
    curl \
    gnupg2 \
    tini \
    libpam0g \
    quota \
    && mkdir -p /etc/apt/trusted.gpg.d \
    && curl -s "https://kanidm.github.io/kanidm_ppa/kanidm_ppa.asc" \
        | tee /etc/apt/trusted.gpg.d/kanidm_ppa.asc >/dev/null \
    && distro_codename="$(. /etc/os-release && echo ${VERSION_CODENAME:-noble})" \
    && curl -s "https://kanidm.github.io/kanidm_ppa/kanidm_ppa.list" \
        | grep "${distro_codename}" | grep "${KANIDM_PPA_CHANNEL}" \
        | tee /etc/apt/sources.list.d/kanidm_ppa.list >/dev/null \
    && if [ ! -s /etc/apt/sources.list.d/kanidm_ppa.list ]; then \
        echo "No Kanidm PPA entry found for ${distro_codename} (${KANIDM_PPA_CHANNEL})." >&2; \
        exit 1; \
    fi \
    && apt-get update && apt-get install -y --no-install-recommends \
    kanidm-unixd \
    libpam-kanidm \
    libnss-kanidm \
    && if apt-cache show kanidm-unixd-tasks > /dev/null 2>&1; then \
        apt-get install -y --no-install-recommends kanidm-unixd-tasks; \
    fi \
    && if apt-cache show kanidm-unixd-clients > /dev/null 2>&1; then \
        apt-get install -y --no-install-recommends kanidm-unixd-clients; \
    fi \
    && apt-get clean && rm -rf /var/lib/apt/lists/*

# Copy webdav-server binary from builder
COPY --from=builder /build/target/release/webdav-server /usr/local/bin/webdav-server

# Create necessary directories for WebDAV and Kanidm Unixd
RUN mkdir -p /var/lib/dav /var/lib/dav/data \
    /var/cache/kanidm-unixd /var/lib/kanidm-unixd /run/kanidm-unixd \
    && chown -R www-data:www-data /var/lib/dav \
    /var/cache/kanidm-unixd /var/lib/kanidm-unixd /run/kanidm-unixd

# Copy configurations
COPY docker/pam/webdav /etc/pam.d/webdav

# Entrypoint script
COPY docker/entrypoint.sh /entrypoint.sh
RUN chmod +x /entrypoint.sh

# Expose WebDAV port
EXPOSE 8080

ENTRYPOINT ["/usr/bin/tini", "--", "/entrypoint.sh"]

#!/bin/bash
set -e

KANIDM_RUN_USER="${KANIDM_RUN_USER:-www-data}"
KANIDM_UNIXD_AUTOCONFIG="${KANIDM_UNIXD_AUTOCONFIG:-true}"

run_as_user() {
    local bin="$1"
    local label="$2"
    if [ -n "$bin" ]; then
        if id "$KANIDM_RUN_USER" > /dev/null 2>&1; then
            echo "Starting ${label} as ${KANIDM_RUN_USER}..."
            su -s /bin/bash -c "$bin" "$KANIDM_RUN_USER" &
        else
            echo "Error: user ${KANIDM_RUN_USER} not found."
            return 1
        fi
    fi
}

# Start kanidm-unixd in the background
# It needs to run to provide NSS and PAM services
if [ ! -f /etc/kanidm/unixd ] && [ "$KANIDM_UNIXD_AUTOCONFIG" = "true" ]; then
    if [ -w /etc/kanidm ]; then
        cat > /etc/kanidm/unixd <<'EOF'
version = "2"
[kanidm]
pam_allowed_login_groups = ["posix_group"]
EOF
    else
        echo "Error: /etc/kanidm is read-only and /etc/kanidm/unixd is missing."
        echo "Provide an unixd config in your mounted /etc/kanidm directory."
        exit 1
    fi
fi

KANIDM_UNIXD_BIN="$(command -v kanidm-unixd || command -v kanidm_unixd || true)"
if [ -n "$KANIDM_UNIXD_BIN" ]; then
    run_as_user "$KANIDM_UNIXD_BIN" "kanidm-unixd" || exit 1
else
    echo "Error: kanidm-unixd binary not found. Check package install."
    exit 1
fi

# Wait for the unixd socket to appear before starting tasks or Apache.
KANIDM_SOCKET="/run/kanidm-unixd/sock"
for _ in $(seq 1 10); do
    if [ -S "$KANIDM_SOCKET" ]; then
        break
    fi
    sleep 0.5
done
if [ ! -S "$KANIDM_SOCKET" ]; then
    echo "Error: kanidm-unixd socket not available at ${KANIDM_SOCKET}."
    echo "Check /etc/kanidm/config and /etc/kanidm/unixd."
    exit 1
fi

# Start kanidm-unixd-tasks in the background
# Required for home directory creation and other tasks
echo "Starting kanidm-unixd-tasks..."
KANIDM_UNIXD_TASKS_BIN="$(command -v kanidm-unixd-tasks || command -v kanidm_unixd_tasks || true)"
if [ -n "$KANIDM_UNIXD_TASKS_BIN" ]; then
    echo "Starting kanidm-unixd-tasks as root..."
    "$KANIDM_UNIXD_TASKS_BIN" &
else
    echo "Warning: /usr/sbin/kanidm-unixd-tasks not found, skipping."
fi

# Give services a moment to initialize
sleep 5

# Start Rust WebDAV server in the foreground
echo "Starting Rust WebDAV..."
exec /usr/local/bin/webdav-server \
    --listen 0.0.0.0:8080 \
    --data-dir /var/lib/dav/data \
    --pam-service webdav \
    --auth-cache-ttl "${AUTH_CACHE_TTL:-300}"


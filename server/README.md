# webdav-server

A standalone WebDAV server with PAM authentication and per-user directories. Built on top of the `webdav-handler` library.

## Features

- **PAM Authentication** - Authenticate users via PAM (works with Kanidm, LDAP, Unix accounts, etc.)
- **Per-user Directories** - Each authenticated user gets an isolated directory
- **Auth Caching** - Configurable LRU cache to reduce PAM calls
- **Kubernetes Ready** - Includes Dockerfile and Helm chart integration
- **Framework Agnostic** - Works with any PAM module, not tied to specific identity providers

## Quick Start

### Run (without authentication for testing)

```bash
mkdir -p /tmp/webdav-test
# From root directory:
RUST_LOG=debug cargo run -p webdav-server -- \
  --no-auth \
  --listen 127.0.0.1:8080 \
  --data-dir /tmp/webdav-test

# Or from server directory:
cd server
RUST_LOG=debug cargo run -- \
  --no-auth \
  --listen 127.0.0.1:8080 \
  --data-dir /tmp/webdav-test
```

### Run with PAM authentication

```bash
mkdir -p /tmp/webdav-test
# From root directory:
cargo run -p webdav-server -- \
  --listen 127.0.0.1:8080 \
  --data-dir /tmp/webdav-test \
  --pam-service webdav

# Or from server directory:
cd server
cargo run -- \
  --listen 127.0.0.1:8080 \
  --data-dir /tmp/webdav-test \
  --pam-service webdav
```

### Build for production

```bash
cargo build --release
./target/release/webdav-server \
  --listen 127.0.0.1:8080 \
  --data-dir /tmp/webdav-test
```

## Configuration

### Command Line Options

| Option | Short | Default | Description |
|--------|-------|---------|-------------|
| `--listen` | `-l` | `0.0.0.0:8080` | Bind address |
| `--data-dir` | `-d` | `/var/lib/dav/data` | Root data directory |
| `--pam-service` | | `webdav` | PAM service name |
| `--realm` | | `WebDAV` | HTTP Basic auth realm |
| `--auth-cache-ttl` | | `300` | Auth cache TTL in seconds |
| `--auth-cache-size` | | `1000` | Max auth cache entries |
| `--no-auth-cache` | | | Disable auth caching |
| `--create-user-dirs` | | `true` | Auto-create user directories |
| `--no-auth` | | | Disable authentication (testing only) |

### PAM Configuration

Create a PAM service file (e.g., `/etc/pam.d/webdav`):

```bash
# For Kanidm
auth    required    pam_kanidm.so
account required    pam_kanidm.so

# For Unix accounts
auth    required    pam_unix.so
account required    pam_unix.so
```

## Directory Structure

When users authenticate, they get isolated directories:

```
/data-dir/
├── alice/
│   ├── documents/
│   └── photos/
├── bob/
│   └── files/
└── charlie/
    └── workspace/
```

Each user can only access their own directory. Path traversal is prevented by the filesystem backend.

## Authentication Flow

1. Client sends `Authorization: Basic base64(user:pass)` header
2. Server checks auth cache first (if enabled)
3. If cache miss, authenticate via PAM using `pam::Authenticator`
4. On success, cache the result and create user directory
5. Build per-user `LocalFs` rooted at `{data_dir}/{username}/`
6. Handle WebDAV request with user-specific filesystem

## Docker Deployment

### Build Image

```bash
docker build -t webdav-server .
```

### Run with Kanidm

```bash
docker run -p 8080:8080 \
  -v /path/to/data:/var/lib/dav/data \
  -v /etc/pam.d:/etc/pam.d:ro \
  -v /etc/kanidm:/etc/kanidm:ro \
  webdav-server
```

## Kubernetes Deployment

Use the provided Helm chart:

```bash
helm install webdav ./helm \
  --set kanidm.uri=https://idm.example.com \
  --set kanidm.unixdConfig='[kanidm]\npam_allowed_login_groups = ["posix_group"]'
```

## Testing

### Without Authentication

```bash
# Start server
./target/release/webdav-server --no-auth --data-dir /tmp/test

# Test with curl (should work without auth)
curl -v http://localhost:8080/
```

### With PAM (using pam_permit.so for testing)

Create `/etc/pam.d/webdav-test`:
```
auth    required    pam_permit.so
account required    pam_permit.so
```

```bash
# Start server
./target/release/webdav-server \
  --pam-service webdav-test \
  --data-dir /tmp/test

# Test with curl (any username/password works)
curl -v -u testuser:testpass http://localhost:8080/
```

### WebDAV Client Testing

Mount with any WebDAV client:

**macOS:**
```bash
mount -t webdav -o username=alice http://localhost:8080/ /mnt/webdav
```

**Linux (davfs2):**
```bash
sudo mount -t davfs http://localhost:8080/ /mnt/webdav
```

**Windows:**
```
\\localhost@8080\DavWWWRoot
```

## Security Considerations

1. **PAM Configuration** - Ensure your PAM service file is secure
2. **Directory Permissions** - User directories are created with 0700 permissions
3. **Auth Cache TTL** - Shorter TTLs reduce window for revoked users
4. **TLS** - Use TLS termination in reverse proxy for production
5. **Container Security** - Run with minimal privileges, drop capabilities

## Performance

- **Auth Caching** - Reduces PAM calls from every request to cache hits
- **Async PAM** - PAM calls run in `spawn_blocking` to avoid blocking tokio
- **LRU Cache** - Bounded memory usage with configurable size

## Troubleshooting

### PAM Issues

```bash
# Test PAM directly
sudo -u www-data pamtester webdav alice authenticate

# Check PAM logs
tail -f /var/log/auth.log | grep pam
```

### Permission Issues

```bash
# Check data directory permissions
ls -la /var/lib/dav/

# Fix ownership
sudo chown -R www-data:www-data /var/lib/dav/
```

### Cache Issues

Disable auth cache temporarily to debug PAM issues:
```bash
./target/release/webdav-server --no-auth-cache
```

## Development

### Run in Debug Mode

```bash
RUST_LOG=debug ./target/release/webdav-server --data-dir /tmp/test
```

### Test with Litmus

```bash
# Install litmus
sudo apt-get install litmus

# Run tests
litmus http://localhost:8080/
```

## License

Apache-2.0 (same as webdav-handler library)

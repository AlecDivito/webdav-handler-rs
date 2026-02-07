# webdav-server

A standalone WebDAV server with Kanidm authentication and per-user directories. Built on top of the `webdav-handler` library.

## Features

- **Kanidm Authentication** - Direct Kanidm API authentication with group validation
- **Per-user Directories** - Each authenticated user gets an isolated directory
- **Auth Caching** - Configurable LRU cache to reduce authentication calls
- **Kubernetes Ready** - Includes Dockerfile and Helm chart integration
- **Group-based Access Control** - Require users to be in specific groups

## Quick Start

### Run Locally with Kanidm (idm.alecdivito.com)

```bash
mkdir -p /tmp/webdav-test
# From root directory:
RUST_LOG=debug cargo run -p webdav-server -- \
  --listen 127.0.0.1:8080 \
  --data-dir /tmp/webdav-test \
  --kanidm-uri https://idm.alecdivito.com \
  --required-groups posix_group

# Or from server directory:
cd server
RUST_LOG=debug cargo run -- \
  --listen 127.0.0.1:8080 \
  --data-dir /tmp/webdav-test \
  --kanidm-uri https://idm.alecdivito.com \
  --required-groups posix_group
```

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

### Build for production

```bash
cargo build --release
./target/release/webdav-server \
  --listen 127.0.0.1:8080 \
  --data-dir /tmp/webdav-test \
  --kanidm-uri https://idm.alecdivito.com \
  --required-groups posix_group
```

## Configuration

### Command Line Options

| Option | Short | Default | Description |
|--------|-------|---------|-------------|
| `--listen` | `-l` | `0.0.0.0:8080` | Bind address |
| `--data-dir` | `-d` | `/var/lib/dav/data` | Root data directory |
| `--kanidm-uri` | | **Required** | Kanidm server URI |
| `--kanidm-ca-cert` | | | Kanidm CA certificate path (optional) |
| `--required-groups` | | `["posix_group"]` | Required groups for user validation |
| `--realm` | | `WebDAV` | HTTP Basic auth realm |
| `--auth-cache-ttl` | | `300` | Auth cache TTL in seconds |
| `--auth-cache-size` | | `1000` | Max auth cache entries |
| `--no-auth-cache` | | | Disable auth caching |
| `--create-user-dirs` | | `true` | Auto-create user directories |
| `--no-auth` | | | Disable authentication (testing only) |

### Local Development with idm.alecdivito.com

For local development against your Kanidm instance:

```bash
# Basic setup
cd server
RUST_LOG=info cargo run -- \
  --kanidm-uri https://idm.alecdivito.com \
  --listen 127.0.0.1:8080 \
  --data-dir /tmp/webdav-test

# With multiple required groups
RUST_LOG=debug cargo run -- \
  --kanidm-uri https://idm.alecdivito.com \
  --required-groups posix_group \
  --required-groups webdav_users \
  --listen 127.0.0.1:8080 \
  --data-dir /tmp/webdav-test

# With custom CA certificate
RUST_LOG=debug cargo run -- \
  --kanidm-uri https://idm.alecdivito.com \
  --kanidm-ca-cert /path/to/ca.crt \
  --listen 127.0.0.1:8080 \
  --data-dir /tmp/webdav-test
```

### Testing with curl

```bash
# Test authentication (replace with your credentials)
curl -v -u your_username:your_password http://localhost:8080/

# Test without authentication (if --no-auth is enabled)
curl -v http://localhost:8080/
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
3. If cache miss, authenticate via Kanidm API
4. Fetch user groups and validate against required groups
5. On success, cache the result and create user directory
6. Build per-user `LocalFs` rooted at `{data_dir}/{username}/`
7. Handle WebDAV request with user-specific filesystem

## Docker Deployment

### Build with Kanidm (Simplified)

```bash
# Build the simplified image
docker build -f Dockerfile.kanidm -t webdav-kanidm .

# Run with Kanidm connection
docker run -p 8080:8080 \
  -v /path/to/data:/var/lib/dav/data \
  webdav-kanidm \
  --kanidm-uri https://idm.alecdivito.com \
  --required-groups posix_group
```

### Legacy Build (with PAM)

```bash
docker build -t webdav-server .
docker run -p 8080:8080 \
  -v /path/to/data:/var/lib/dav/data \
  -v /etc/pam.d:/etc/pam.d:ro \
  -v /etc/kanidm:/etc/kanidm:ro \
  webdav-server
```

## Kubernetes Deployment

### New Kanidm-based Deployment

```bash
helm install webdav ./helm \
  --set webdav.kanidmUri=https://idm.alecdivito.com \
  --set webdav.requiredGroups="{posix_group,webdav_users}"
```

### Legacy PAM-based Deployment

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

### With Kanidm (using your idm.alecdivito.com)

```bash
# Start server
./target/release/webdav-server \
  --kanidm-uri https://idm.alecdivito.com \
  --required-groups posix_group \
  --data-dir /tmp/test

# Test with curl (use your actual credentials)
curl -v -u your_username:your_password http://localhost:8080/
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

1. **Kanidm Configuration** - Ensure your Kanidm instance is secure and accessible
2. **Group Validation** - Use appropriate groups for access control
3. **Directory Permissions** - User directories are created with 0700 permissions
4. **Auth Cache TTL** - Shorter TTLs reduce window for revoked users
5. **TLS** - Use TLS termination in reverse proxy for production
6. **Container Security** - Run with minimal privileges, drop capabilities

## Performance

- **Auth Caching** - Reduces Kanidm API calls from every request to cache hits
- **Async Authentication** - Kanidm calls are async and non-blocking
- **LRU Cache** - Bounded memory usage with configurable size

## Troubleshooting

### Kanidm Connection Issues

```bash
# Test Kanidm connectivity
curl -v https://idm.alecdivito.com/

# Check certificate issues
openssl s_client -connect idm.alecdivito.com:443
```

### Authentication Issues

Disable auth cache temporarily to debug authentication:
```bash
./target/release/webdav-server --no-auth-cache --kanidm-uri https://idm.alecdivito.com
```

### Permission Issues

```bash
# Check data directory permissions
ls -la /var/lib/dav/

# Fix ownership
sudo chown -R www-data:www-data /var/lib/dav/
```

## Development

### Run in Debug Mode

```bash
RUST_LOG=debug cargo run -p webdav-server -- \
  --kanidm-uri https://idm.alecdivito.com \
  --data-dir /tmp/test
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

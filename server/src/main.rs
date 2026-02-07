use std::convert::Infallible;
use std::fs;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Result;
use clap::Parser;
use headers::{authorization::Basic, Authorization, HeaderMapExt};
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper::server::conn::http1;
use hyper::Response;
use hyper_util::rt::TokioIo;
use lru::LruCache;
use parking_lot::Mutex;
use sha2::{Digest, Sha256};
use tokio::net::TcpListener;
use tokio::task;
use webdav_handler::{localfs::LocalFs, fakels::FakeLs, DavConfig, DavHandler};

/// WebDAV server with PAM authentication and per-user directories
#[derive(Parser)]
#[command(name = "webdav-server")]
#[command(about = "WebDAV server with PAM authentication and per-user directories")]
struct Args {
    /// Bind address (default: 0.0.0.0:8080)
    #[arg(short, long, default_value = "0.0.0.0:8080")]
    listen: String,

    /// Root data directory (default: /var/lib/dav/data)
    #[arg(short, long, default_value = "/var/lib/dav/data")]
    data_dir: PathBuf,

    /// PAM service name (default: webdav)
    #[arg(long, default_value = "webdav")]
    pam_service: String,

    /// HTTP Basic auth realm (default: WebDAV)
    #[arg(long, default_value = "WebDAV")]
    realm: String,

    /// Auth cache TTL in seconds (default: 300)
    #[arg(long, default_value = "300")]
    auth_cache_ttl: u64,

    /// Max auth cache entries (default: 1000)
    #[arg(long, default_value = "1000")]
    auth_cache_size: usize,

    /// Disable auth caching
    #[arg(long)]
    no_auth_cache: bool,

    /// Auto-create user directories (default: true)
    #[arg(long, default_value = "true")]
    create_user_dirs: bool,

    /// Disable authentication (for testing)
    #[arg(long)]
    no_auth: bool,
}

#[derive(Clone)]
struct AuthCache {
    cache: Arc<Mutex<LruCache<[u8; 32], CacheEntry>>>,
    ttl: Duration,
}

#[derive(Clone)]
struct CacheEntry {
    username: String,
    expires_at: Instant,
}

impl AuthCache {
    fn new(ttl_seconds: u64, max_size: usize) -> Self {
        Self {
            cache: Arc::new(Mutex::new(LruCache::new(
                std::num::NonZeroUsize::new(max_size).unwrap(),
            ))),
            ttl: Duration::from_secs(ttl_seconds),
        }
    }

    fn get(&self, key: &[u8; 32]) -> Option<String> {
        let mut cache = self.cache.lock();
        if let Some(entry) = cache.get(key) {
            if entry.expires_at > Instant::now() {
                return Some(entry.username.clone());
            } else {
                // Expired, remove it
                cache.pop(key);
            }
        }
        None
    }

    fn put(&self, key: [u8; 32], username: String) {
        let expires_at = Instant::now() + self.ttl;
        let entry = CacheEntry { username, expires_at };
        self.cache.lock().put(key, entry);
    }
}

#[derive(Clone)]
struct Server {
    data_dir: PathBuf,
    pam_service: String,
    realm: String,
    auth_cache: Option<AuthCache>,
    create_user_dirs: bool,
    no_auth: bool,
}

impl Server {
    fn new(args: &Args) -> Self {
        let auth_cache = if args.no_auth_cache {
            None
        } else {
            Some(AuthCache::new(args.auth_cache_ttl, args.auth_cache_size))
        };

        Self {
            data_dir: args.data_dir.clone(),
            pam_service: args.pam_service.clone(),
            realm: args.realm.clone(),
            auth_cache,
            create_user_dirs: args.create_user_dirs,
            no_auth: args.no_auth,
        }
    }

    async fn handle_request(&self, req: hyper::Request<Incoming>) -> Result<Response<webdav_handler::body::Body>, Infallible> {
        log::info!("Handling {} {}", req.method(), req.uri());
        
        // Extract Basic auth header
        let auth_result = if self.no_auth {
            // When auth is disabled, use a default guest user
            log::debug!("Authentication disabled, using guest user");
            Ok("guest".to_string())
        } else {
            match req.headers().typed_get::<Authorization<Basic>>() {
                Some(Authorization(basic)) => {
                    let username = basic.username().to_string();
                    let password = basic.password().to_string();

                    // Check cache first
                    if let Some(ref cache) = self.auth_cache {
                        let mut hasher = Sha256::new();
                        hasher.update(username.as_bytes());
                        hasher.update(b":");
                        hasher.update(password.as_bytes());
                        let cache_key: [u8; 32] = hasher.finalize().into();

                        if let Some(cached_user) = cache.get(&cache_key) {
                            log::debug!("Auth cache hit for user: {}", cached_user);
                            Ok(cached_user)
                        } else {
                            // Cache miss, authenticate via PAM
                            match self.authenticate_pam(&username, &password).await {
                                Ok(()) => {
                                    cache.put(cache_key, username.clone());
                                    log::debug!("PAM auth success for user: {}", username);
                                    Ok(username)
                                }
                                Err(e) => {
                                    log::debug!("PAM auth failed for user: {} - {}", username, e);
                                    Err(())
                                }
                            }
                        }
                    } else {
                        // No caching, authenticate directly
                        match self.authenticate_pam(&username, &password).await {
                            Ok(()) => {
                                log::debug!("PAM auth success for user: {}", username);
                                Ok(username)
                            }
                            Err(e) => {
                                log::debug!("PAM auth failed for user: {} - {}", username, e);
                                Err(())
                            }
                        }
                    }
                }
                None => {
                    log::debug!("No auth header provided");
                    Err(())
                }
            }
        };

        match auth_result {
            Ok(username) => {
                log::info!("Authenticated user: {}", username);
                
                // Create per-user directory if needed
                let user_dir = self.data_dir.join(&username);
                if self.create_user_dirs {
                    if let Err(e) = fs::create_dir_all(&user_dir) {
                        log::error!("Failed to create user directory {}: {}", user_dir.display(), e);
                        return Ok(Response::builder()
                            .status(500)
                            .body(webdav_handler::body::Body::from("Internal server error"))
                            .unwrap());
                    }
                    log::info!("User directory created/verified: {}", user_dir.display());
                }

                // Build per-user filesystem
                let user_fs = LocalFs::new(user_dir.to_string_lossy().to_string(), true, true, false);
                
                // Build config with user-specific filesystem and principal
                let config = DavConfig::new()
                    .principal(username);

                // Build handler with user-specific filesystem
                let user_handler = DavHandler::builder()
                    .filesystem(user_fs)
                    .locksystem(FakeLs::new())
                    .build_handler();

                // Handle request with user-specific handler and config
                Ok(user_handler.handle_with(config, req).await)
            }
            Err(_) => {
                // Return 401 with WWW-Authenticate header
                let response = Response::builder()
                    .status(401)
                    .header("WWW-Authenticate", format!("Basic realm=\"{}\"", self.realm))
                    .body(webdav_handler::body::Body::from("Authentication required"))
                    .unwrap();
                Ok(response)
            }
        }
    }

    async fn authenticate_pam(&self, username: &str, password: &str) -> Result<()> {
        let service = self.pam_service.clone();
        let username = username.to_string();
        let password = password.to_string();

        // Use spawn_blocking because PAM calls are synchronous and may block
        task::spawn_blocking(move || {
            let mut auth = pam::Authenticator::with_password(&service)
                .map_err(|e| anyhow::anyhow!("PAM init failed: {}", e))?;
            
            auth.get_handler().set_credentials(&username, &password);
            
            auth.authenticate()
                .map_err(|e| anyhow::anyhow!("PAM authentication failed: {}", e))?;
            
            // Optionally open session (not needed for WebDAV)
            // auth.open_session()
            //     .map_err(|e| anyhow::anyhow!("PAM session failed: {}", e))?;
            
            Ok(())
        })
        .await
        .map_err(|e| anyhow::anyhow!("PAM task failed: {}", e))?
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    env_logger::init();

    let args = Args::parse();

    log::info!("Starting WebDAV server with configuration:");
    log::info!("  Listen address: {}", args.listen);
    log::info!("  Data directory: {}", args.data_dir.display());
    log::info!("  PAM service: {}", args.pam_service);
    log::info!("  Auth realm: {}", args.realm);
    log::info!("  Auth cache TTL: {} seconds", args.auth_cache_ttl);
    log::info!("  Auth cache size: {} entries", args.auth_cache_size);
    log::info!("  Auth cache enabled: {}", !args.no_auth_cache);
    log::info!("  Create user dirs: {}", args.create_user_dirs);
    log::info!("  Authentication disabled: {}", args.no_auth);

    // Ensure data directory exists
    if let Err(e) = fs::create_dir_all(&args.data_dir) {
        log::error!("Failed to create data directory {}: {}", args.data_dir.display(), e);
        return Err(e.into());
    }

    let server = Server::new(&args);
    let addr: SocketAddr = args.listen.parse()?;

    let listener = TcpListener::bind(addr).await?;
    log::info!("WebDAV server listening on {} serving {}", args.listen, args.data_dir.display());
    if args.no_auth {
        log::warn!("Authentication is disabled (for testing only)");
    }

    loop {
        let (stream, _) = listener.accept().await?;
        let io = TokioIo::new(stream);
        let server = server.clone();

        tokio::task::spawn(async move {
            if let Err(err) = http1::Builder::new()
                .serve_connection(io, service_fn(move |req| {
                    let server = server.clone();
                    async move {
                        server.handle_request(req).await
                    }
                }))
                .await
            {
                eprintln!("Error serving connection: {:?}", err);
            }
        });
    }
}

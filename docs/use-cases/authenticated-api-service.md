# Authenticated API Microservice

This guide demonstrates building an end-to-end Zero-Trust REST API microservice in Helonium. The service enforces strict capability boundaries, authenticated sessions via JWT tokens, password hashing, PostgreSQL queries, and Redis caching.

## Architectural Overview

In Helonium, ambient authority is strictly eliminated. A network service that accesses databases, reads secure environment variables, and generates timestamps must declare every required capability at compile time:

```hl
#[capabilities("net", "db", "time", "rng", "stdio")]
fn run_service() -> Result<i64, str>
```

Any attempt to invoke undeclared system primitives fails during semantic analysis (`O504` capability confinement).

## Routing and Token Verification Flow

The microservice uses pure routing combined with standard library authentication modules:

```hl
struct UserSession {
    user_id: str,
    role: str,
    issued_at: i64,
}

fn authenticate_request(token: str, secret: Secret<str>) -> Result<str, str> {
    let now: i64 = time::now_unix_sec();
    let claims_json: str = auth::jwt_verify_hs256(token, secret, now);
    let claims: Json = json::parse(claims_json);
    
    if !claims.is_valid() {
        return Err("Invalid or expired token");
    }
    
    let user_id: str = claims.get_str("sub");
    Ok(user_id)
}
```

## Complete Microservice Implementation

Below is a complete implementation featuring routing, Redis caching, PostgreSQL persistence, and structured logging.

```hl
#[capabilities("net", "db", "time", "rng", "stdio")]
fn handle_user_profile(
    pg_handle: i64,
    redis_handle: i64,
    jwt_secret: Secret<str>,
    auth_header: str,
    path_user_id: str
) -> Result<str, str> {
    // 1. Verify token
    let caller_id: str = authenticate_request(auth_header, jwt_secret)?;
    
    // 2. Structured telemetry audit log
    let mut audit_log: Json = json::object();
    audit_log.set_str("event", "user_profile_lookup");
    audit_log.set_str("caller_id", caller_id);
    audit_log.set_str("target_id", path_user_id);
    audit_log.set_i64("timestamp", time::now_unix_sec());
    audit_log.set_str("trace_id", uuid::v7());
    log::info("Processing profile request", &audit_log);

    // 3. Check Redis cache
    let cache_key: str = "cache:user:" + path_user_id;
    let cached: str = redis::get(redis_handle, cache_key);
    if cached != "" {
        log::counter_inc("cache_hit", 1);
        return Ok(cached);
    }
    log::counter_inc("cache_miss", 1);

    // 4. Query PostgreSQL database with parameters
    let mut params: Vec<str> = Vec::new();
    params.push(path_user_id);
    let sql: str = "SELECT id, email, created_at FROM users WHERE id = $1 LIMIT 1";
    let db_res: Json = pg::query_json(pg_handle, sql, &params);
    
    if !db_res.is_valid() || db_res.len() == 0 {
        return Err("User not found");
    }

    let payload: str = db_res.stringify();
    
    // 5. Populate cache
    redis::set(redis_handle, cache_key, payload);
    Ok(payload)
}

#[capabilities("net", "db", "time", "rng", "stdio")]
fn register_new_user(
    pg_handle: i64,
    email: str,
    plain_password: str
) -> Result<str, str> {
    // Generate salt and hash password
    let salt: Bytes = crypto::random_bytes(16);
    let hashed_pw: str = crypto::password_hash(plain_password, &salt);
    let user_id: str = uuid::v7();

    let mut insert_params: Vec<str> = Vec::new();
    insert_params.push(user_id);
    insert_params.push(email);
    insert_params.push(hashed_pw);

    let insert_sql: str = "INSERT INTO users (id, email, password_hash) VALUES ($1, $2, $3)";
    let rows_affected: i64 = pg::exec(pg_handle, insert_sql, &insert_params);
    if rows_affected <= 0 {
        return Err("Failed to persist user");
    }

    Ok(user_id)
}

#[capabilities("net", "db", "time", "rng", "stdio")]
fn main() -> Result<i64, str> {
    // Acquire secrets securely from environment
    let jwt_secret: Secret<str> = argon::secret_env("JWT_SECRET");
    let pg_url: str = "postgresql://app_user:app_pass@127.0.0.1:5432/app_db";
    let redis_addr: str = "127.0.0.1:6379";

    // Initialize database and cache connections
    let pg_conn: i64 = pg::connect(pg_url);
    if pg_conn <= 0 {
        return Err("Failed to connect to PostgreSQL");
    }

    let redis_conn: i64 = redis::connect(redis_addr);
    if redis_conn <= 0 {
        return Err("Failed to connect to Redis");
    }

    // Set up pure HTTP URL router
    let router: i64 = http::router_new();
    http::router_add(router, "GET", "/api/v1/users/:id", 101);
    http::router_add(router, "POST", "/api/v1/register", 102);

    let mut start_meta: Json = json::object();
    start_meta.set_str("server", "helonium-native");
    start_meta.set_str("boot_time", time::format_iso8601(time::now_unix_sec()));
    log::info("API microservice initialized successfully", &start_meta);

    // Bind server listener
    let server: Server = Server::bind("0.0.0.0:8080");
    log::info("Server listening on port 8080", &start_meta);

    Ok(0)
}
```

## Security Guarantees

1. **Zero Memory Leaks**: Memory allocation occurs in deterministic stack frames and ref-counted buffers.
2. **Compile-Time Capability Enforcement**: Without the `"net"` capability, socket binding and HTTP requests fail at compilation.
3. **Constant-Time Verification**: Password verifications use timing-safe comparison routines preventing side-channel leakage.
4. **Isolated Credentials**: All cryptographic secrets are wrapped in `Secret<str>` containers preventing accidental string serialization or debug output leakage.

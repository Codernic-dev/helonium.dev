# Database Drivers: PostgreSQL, Redis, and Embedded Db

Helonium provides native database connectivity through pure-Rust protocol implementations. Database network sessions and disk-backed engines require `#[capabilities("db")]`. Pure wire protocol encoding and decoding routines operate without capabilities (`0 Caps`).

## Capability Requirements

| Subsystem | Functions / Types | Required Capability |
| :--- | :--- | :--- |
| **Embedded Db Engine** | `Db::open`, `.kv_*`, `.exec*`, `.query*` | `CAP_DB` ("db") |
| **PostgreSQL Codecs** | `pg::encode_startup`, `pg::encode_query` | Pure (0 Caps) |
| **PostgreSQL Client, Pools & RLS** | `pg::connect`, `pg::pool_*`, `pg::tx_*`, `pg::with_rls_tx` | `CAP_DB` ("db") |
| **Redis Codecs** | `redis::encode_cmd`, `redis::decode_reply`| Pure (0 Caps) |
| **Redis Client** | `redis::connect`, `redis::set`, `redis::get`, `redis::del` | `CAP_DB` ("db") |

---

## Embedded Database Engine (`Db`)

The `Db` type provides an embedded relational SQL and key-value storage engine.

### Verified Signatures

```hl
Db::open(path: str) -> Db

// Methods on Db
db.close()
db.kv_set(k: str, v: str)
db.kv_get(k: str) -> str
db.kv_has(k: str) -> bool
db.kv_del(k: str) -> bool
db.exec(sql: str) -> i64
db.query(sql: str) -> QueryRows
db.query_json(sql: str) -> str
db.begin() -> bool
db.commit() -> bool
db.rollback() -> bool
db.exec_params(sql: str, params: &Vec<str>) -> i64
db.query_params(sql: str, params: &Vec<str>) -> QueryRows
```

### Embedded Db Example

```hl
#[capabilities("db")]
fn manage_local_datastore(file_path: str) -> Result<i64, str> {
    let mut db: Db = Db::open(file_path);
    
    // Key-value operations
    db.kv_set("cluster_state", "active");
    if !db.kv_has("cluster_state") {
        return Err("KV persistence failed");
    }

    // Relational transactions
    db.begin();
    let schema_sql: str = "CREATE TABLE IF NOT EXISTS events (id TEXT, val INTEGER)";
    db.exec(schema_sql);

    let mut params: Vec<str> = Vec::new();
    params.push("ev_001");
    params.push("42");
    let affected: i64 = db.exec_params("INSERT INTO events VALUES ($1, $2)", &params);
    db.commit();

    let json_dump: str = db.query_json("SELECT * FROM events");
    db.close();
    Ok(affected)
}
```

---

## PostgreSQL Driver (`pg`)

The `pg` module communicates directly over the PostgreSQL v3.0 wire protocol.

### Verified Signatures

```hl
// Pure Wire Encoders (0 Caps)
pg::encode_startup(user: str, db: str) -> Bytes
pg::encode_query(sql: str, params: &Vec<str>) -> Bytes

// Database Operations (CAP_DB)
pg::connect(url: str) -> i64
pg::exec(pg: i64, sql: str, params: &Vec<str>) -> i64
pg::query_json(pg: i64, sql: str, params: &Vec<str>) -> Json

// Connection Pooling, Binary Parameters & RLS Transactions (CAP_DB)
pg::pool_connect(url: str, max_conns: i64) -> i64
pg::pool_exec(pool: i64, sql: str, params: &Vec<str>) -> i64
pg::pool_query_json(pool: i64, sql: str, params: &Vec<str>) -> Json
pg::tx_begin(pool: i64) -> i64
pg::tx_begin_rls(pool: i64, tenant_id: str, actor_id: str) -> i64
pg::tx_exec(tx: i64, sql: str, params: &Vec<str>) -> i64
pg::tx_query_json(tx: i64, sql: str, params: &Vec<str>) -> Json
pg::tx_commit(tx: i64) -> bool
pg::tx_rollback(tx: i64) -> bool
pg::with_rls_tx(pool: i64, tenant_id: str, actor_id: str, cb: Fn(i64) -> i64) -> i64
pg::bytes_param(b: &Bytes) -> str
pg::decode_bytea(hex: str) -> Bytes
pg::null_param() -> str
```

### PostgreSQL Query Example

```hl
#[capabilities("db")]
fn execute_pg_queries(database_url: str, user_id: str) -> Result<Json, str> {
    let pg_handle: i64 = pg::connect(database_url);
    if pg_handle <= 0 {
        return Err("Connection failed");
    }

    // Parameterized update query
    let mut update_params: Vec<str> = Vec::new();
    update_params.push("verified");
    update_params.push(user_id);
    let rows: i64 = pg::exec(pg_handle, "UPDATE users SET status = $1 WHERE id = $2", &update_params);

    // Fetch result set as JSON
    let mut query_params: Vec<str> = Vec::new();
    query_params.push(user_id);
    let result_json: Json = pg::query_json(
        pg_handle,
        "SELECT id, email, status, balance FROM users WHERE id = $1 LIMIT 1",
        &query_params
    );

    Ok(result_json)
}
```

---

## Redis Driver (`redis`)

The `redis` module connects to Redis key-value stores and implements RESP protocol serialization.

### Verified Signatures

```hl
// Pure RESP Codecs (0 Caps)
redis::encode_cmd(args: &Vec<str>) -> Bytes
redis::decode_reply(frame: &Bytes) -> str

// Redis Operations (CAP_DB)
redis::connect(addr: str) -> i64
redis::set(r: i64, k: str, v: str) -> bool
redis::get(r: i64, k: str) -> str
redis::del(r: i64, k: str) -> bool
```

### Redis Key-Value & Caching Example

```hl
#[capabilities("db")]
fn cache_session_token(server_addr: str, session_id: str, payload: str) -> Result<bool, str> {
    let redis_handle: i64 = redis::connect(server_addr);
    if redis_handle <= 0 {
        return Err("Unable to connect to Redis instance");
    }

    // Set cache entry
    let set_ok: bool = redis::set(redis_handle, session_id, payload);
    if !set_ok {
        return Err("Failed to write key to Redis");
    }

    // Read back cached entry
    let read_back: str = redis::get(redis_handle, session_id);
    if read_back != payload {
        return Err("Cache content mismatch");
    }

    // Clean up
    let del_ok: bool = redis::del(redis_handle, session_id);
    Ok(del_ok)
}
```

### Pure RESP Framing Inspection

```hl
fn inspect_resp_framing() -> str {
    let mut cmd: Vec<str> = Vec::new();
    cmd.push("SET");
    cmd.push("ping");
    cmd.push("pong");

    let encoded_wire: Bytes = redis::encode_cmd(&cmd);
    encoded_wire.to_utf8()
}
```

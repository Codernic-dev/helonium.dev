# Time, UUID, and Telemetry Reference

The Helonium standard library delivers monotonic hardware clocks, ISO 8601 calendar conversions, collision-resistant UUIDs, and zero-allocation structured telemetry logging.

## Capability Requirements

| Module | Function | Required Capability | Purity / Invariant |
| :--- | :--- | :--- | :--- |
| **`time`** | `now_unix_sec`, `now_unix_ms`, `monotonic_ns` | `CAP_TIME` ("time") | Hardware clock access |
| **`time`** | `format_iso8601`, `parse_iso8601` | Pure (0 Caps) | Pure string calendar transformation |
| **`uuid`** | `v4` | `CAP_RNG` ("rng") | OS CSPRNG entropy |
| **`uuid`** | `v7` | `CAP_TIME \| CAP_RNG` | Time-ordered entropy |
| **`uuid`** | `is_valid` | Pure (0 Caps) | RFC 4122/9562 syntax validation |
| **`log`** | `info`, `warn`, `error` | `CAP_STDIO` ("stdio") | Formatted stderr/stdout sink |
| **`log`** | `counter_inc`, `snapshot_json` | Pure (0 Caps) | Atomic lock-free memory counters |

---

## High-Precision Time and Clocks (`time`)

The `time` module separates wall-clock calendar timestamps from high-precision monotonic timers.

### Verified Signatures

```hl
// Clock Reading (Requires CAP_TIME)
time::now_unix_sec() -> i64
time::now_unix_ms() -> i64
time::monotonic_ns() -> i64

// Pure Calendar Parsing (0 Caps)
time::format_iso8601(sec: i64) -> str
time::parse_iso8601(iso: str) -> i64
```

### Benchmarking and ISO 8601 Example

```hl
#[capabilities("time")]
fn benchmark_heavy_task() -> i64 {
    let t_start: i64 = time::monotonic_ns();

    // Workload simulation
    let mut sum: i64 = 0;
    for i in 0..1000 {
        sum = sum + i;
    }

    let elapsed_ns: i64 = time::monotonic_ns() - t_start;
    elapsed_ns
}

fn convert_timestamps(epoch_sec: i64) -> i64 {
    let iso: str = time::format_iso8601(epoch_sec);
    let parsed: i64 = time::parse_iso8601(iso);
    parsed
}
```

---

## Universally Unique Identifiers (`uuid`)

Helonium implements RFC 4122 (UUIDv4) and RFC 9562 (UUIDv7 time-ordered) generators alongside pure format validators.

### Verified Signatures

```hl
uuid::v4() -> str                     // Requires CAP_RNG
uuid::v7() -> str                     // Requires CAP_TIME | CAP_RNG
uuid::is_valid(s: str) -> bool        // Pure (0 Caps)
```

### Distributed Trace Context Example

```hl
#[capabilities("time", "rng")]
fn create_trace_envelope() -> (str, str) {
    // Ephemeral random session ID (UUIDv4)
    let session_id: str = uuid::v4();

    // Time-ordered database primary key (UUIDv7)
    let event_id: str = uuid::v7();

    if !uuid::is_valid(session_id) || !uuid::is_valid(event_id) {
        return ("", "");
    }

    (session_id, event_id)
}
```

---

## Structured Telemetry and Metrics (`log`)

The `log` module provides structured JSON-native logging and high-throughput atomic telemetry counters.

### Verified Signatures

```hl
// Logging Sinks (Requires CAP_STDIO)
log::info(msg: str, meta: &Json)
log::warn(msg: str, meta: &Json)
log::error(msg: str, meta: &Json)

// Telemetry Metrics (Pure, 0 Caps)
log::counter_inc(name: str, delta: i64)
log::snapshot_json() -> str
```

### Structured Auditing Example

```hl
#[capabilities("stdio", "time")]
fn emit_audit_checkpoint(action: str, duration_ms: i64) {
    // Increment pure in-memory counter
    log::counter_inc("api_requests_total", 1);

    // Build structured JSON metadata
    let mut meta: Json = json::object();
    meta.set_str("action", action);
    meta.set_i64("duration_ms", duration_ms);
    meta.set_i64("timestamp", time::now_unix_sec());

    if duration_ms > 1000 {
        log::warn("Slow operation detected", &meta);
    } else {
        log::info("Operation completed successfully", &meta);
    }
}

fn export_telemetry_dump() -> str {
    // Pure metric snapshot export
    log::snapshot_json()
}
```

---

## Production Guarantees

1. **Non-Blocking Clocks**: Monotonic timing reads raw hardware TSC/CNTVCT registers without system call overhead.
2. **CSPRNG Hardening**: UUIDv4 entropy is acquired from the kernel's cryptographically secure randomness pool.
3. **Structured Invariance**: Log entries mandate a typed `&Json` metadata record to prevent unstructured string concatenation.
4. **Pure Metric Storage**: Counters are recorded in thread-safe atomic slots, allowing metric collection in zero-capability compute loops.

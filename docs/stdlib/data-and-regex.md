# Data Formats, Encoding, and Regular Expressions

The Helonium standard library provides pure, zero-allocation-aware parsing, serialization, binary buffer manipulation, and deterministic regular expression engines. All functions in this reference are mathematically pure and require zero system capabilities (`0 Caps`).

## Capability Requirements

| Module | Required Capabilities | Purity Guarantee |
| :--- | :--- | :--- |
| `json` | None (0 Caps) | Pure AST manipulation |
| `toml` | None (0 Caps) | Pure recursive descent parser |
| `csv` | None (0 Caps) | Pure tabular scanner |
| `encoding` | None (0 Caps) | Pure bitwise transformations |
| `regex` | None (0 Caps) | Pure DFA linear-time matcher |
| `Bytes` | None (0 Caps) | Bounded memory buffer + Deflate / LZ4 compression |
| `zip` | None (0 Caps) | Pure ZIP archive packing & unpacking |
| `doc` | None (0 Caps) | Pure DOCX template rendering & PDF 1.4 generation |

---

## JSON Processing (`json` & `#[derive(Json)]`)

The `json` module provides structured JSON manipulation. Helonium also supports automatic JSON schema derivation via `#[derive(Json)]`.

### Function Signatures & Methods

```hl
// Constructors
json::parse(s: str) -> Json
json::object() -> Json
json::array() -> Json

// Methods on Json: .is_valid(), .len(), .get_str(k), .get_i64(k), .get_f64(k)
// .get_bool(k), .set_str(k, v), .set_i64(k, v), .set_f64(k, v), .push_f64(v), .stringify()
```

### Deriving Schema & Parsing

```hl
#[derive(Json)]
struct ConfigRecord {
    host: str,
    port: i64,
}

fn inspect_schema() {
    let schema_def: str = ConfigRecord::schema();
    let sample: Json = ConfigRecord::from_json("{\"host\": \"localhost\", \"port\": 9000}");
    if sample.is_valid() {
        let port: i64 = sample.get_i64("port");
    }
}
```

---

## TOML & CSV Parsing (`toml`, `csv`)

Configuration files and columnar data are parsed into native `Json` tree representations or indexed directly.

### Verified Signatures

```hl
// TOML
toml::parse(src: str) -> Json
toml::stringify(j: Json) -> str

// CSV
csv::parse(src: str) -> Json
csv::row_count(src: str) -> i64
csv::cell(src: str, row: i64, col: i64) -> str
csv::stringify(j: Json) -> str
```

### Tabular Data Example

```hl
fn parse_metrics_csv(raw: str) -> Result<i64, str> {
    let count: i64 = csv::row_count(raw);
    if count == 0 {
        return Err("Empty CSV");
    }

    // Inspect individual cells directly without allocating AST trees
    let first_sensor: str = csv::cell(raw, 0, 0);
    let parsed_tree: Json = csv::parse(raw);
    
    Ok(count)
}
```

---

## ZIP Archives & Document Generation (`zip`, `doc`)

The `zip` and `doc` modules produce compressed archives, DOCX documents from templates, and standalone PDF 1.4 documents with zero external dependencies (`0` capabilities).

### Verified Signatures

```hl
// ZIP Archives
zip::pack_entries(entries_json: &Json) -> Bytes
zip::unpack_entries(archive: &Bytes) -> Json

// Document Generation
doc::docx_render(template: &Bytes, vars: &Json) -> Bytes
doc::pdf_render_text(title: str, body: str) -> Bytes
```

---

## Binary Buffer Operations (`Bytes`)

`Bytes` is Helonium's owned heap byte buffer type, providing safe slicing, mutation, and BLAKE3 checksumming.

### Verified Signatures

```hl
Bytes::new() -> Bytes
Bytes::with_capacity(cap: i64) -> Bytes
Bytes::from_str(s: str) -> Bytes
Bytes::from_hex(h: str) -> Bytes

// Methods
b.len() -> i64
b.is_empty() -> bool
b.push(b: u8)
b.get(i: i64) -> u8
b.set(i: i64, b: u8)
b.extend(other: &Bytes)
b.slice(start: i64, end: i64) -> Bytes
b.to_utf8() -> str
b.to_hex() -> str
b.blake3_hex() -> str
b.clone_buf() -> Bytes
b.deflate() -> Bytes
b.inflate() -> Bytes
b.lz4_pack() -> Bytes
b.lz4_unpack() -> Bytes
```

### Buffer Example

```hl
fn process_packet_buffer(raw_hex: str) -> Bytes {
    let mut buf: Bytes = Bytes::from_hex(raw_hex);
    let initial_len: i64 = buf.len();
    
    // Sub-slice packet header (first 4 bytes)
    let header: Bytes = buf.slice(0, 4);
    let digest: str = header.blake3_hex();

    buf.push(0xAA);
    buf
}
```

---

## String and Byte Encodings (`encoding`)

The `encoding` module provides zero-allocation base64, hex, and URL encoding routines.

### Verified Signatures

```hl
encoding::base64_encode(b: &Bytes) -> str
encoding::base64_decode(s: str) -> Bytes
encoding::hex_encode(b: &Bytes) -> str
encoding::hex_decode(s: str) -> Bytes
encoding::url_encode(s: str) -> str
encoding::url_decode(s: str) -> str
```

### Example

```hl
fn roundtrip_token(token_bytes: &Bytes) -> str {
    let b64: str = encoding::base64_encode(token_bytes);
    let back: Bytes = encoding::base64_decode(b64);
    encoding::url_encode(b64)
}
```

---

## Deterministic Regular Expressions (`regex`)

The `regex` engine implements linear-time DFA matching guaranteeing $O(N)$ execution against input length, fully immune to Regular Expression Denial of Service (ReDoS).

### Verified Signatures

```hl
regex::is_match(pat: str, text: str) -> bool
regex::find(pat: str, text: str) -> str
regex::find_all(pat: str, text: str) -> Vec<str>
regex::replace_all(pat: str, text: str, rep: str) -> str
```

### Pattern Matching Example

```hl
fn sanitize_identifiers(input: str) -> Vec<str> {
    let pattern: str = "[a-zA-Z_][a-zA-Z0-9_]*";
    if regex::is_match(pattern, input) {
        let first_ident: str = regex::find(pattern, input);
        let all_idents: Vec<str> = regex::find_all(pattern, input);
        let masked: str = regex::replace_all("[0-9]", input, "X");
        all_idents
    } else {
        Vec::new()
    }
}
```

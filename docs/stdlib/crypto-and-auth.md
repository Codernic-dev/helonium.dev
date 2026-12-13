# Cryptography and Authentication Reference

The `crypto` and `auth` modules implement built-in cryptographic primitives and authentication workflows with zero external native dependencies. All hashing, AEAD, and digital signature routines operate directly on `&Bytes` buffers.

## Capability Matrix

| Routine Group | Signatures | Capability Required |
| :--- | :--- | :--- |
| **Digests & HMAC** | `sha256`, `blake3`, `hmac_sha256`, `constant_time_eq` | Pure (0 Caps) |
| **AEAD Encryption** | `aes_256_gcm_seal`, `aes_256_gcm_open`, `chacha20_poly1305_seal`, `chacha20_poly1305_open` | Pure (0 Caps) |
| **Ed25519 Signatures**| `ed25519_derive_pub`, `ed25519_sign`, `ed25519_verify`| Pure (0 Caps) |
| **Webhooks & Zeroize** | `stripe_verify_sig`, `zeroize_bytes` | Pure (0 Caps) |
| **Passwords (Argon2id)** | `password_hash`, `password_verify` | Pure (0 Caps) |
| **Entropy Generation**| `random_bytes` | `CAP_RNG` ("rng") |
| **JWT Tokens** | `jwt_sign_hs256`, `jwt_verify_hs256` | Pure (0 Caps) |

---

## Hashing, MACs, and Constant-Time Equality

All digest calculations take references to byte buffers and return owned `Bytes` digests.

### Verified Signatures

```hl
crypto::sha256(b: &Bytes) -> Bytes
crypto::blake3(b: &Bytes) -> Bytes
crypto::hmac_sha256(key: &Bytes, msg: &Bytes) -> Bytes
crypto::constant_time_eq(a: &Bytes, b: &Bytes) -> bool
```

### Usage Example

```hl
fn verify_request_hmac(secret_key: &Bytes, payload: &Bytes, expected_mac: &Bytes) -> bool {
    let computed_mac: Bytes = crypto::hmac_sha256(secret_key, payload);
    crypto::constant_time_eq(&computed_mac, expected_mac)
}

fn compute_file_fingerprints(data: &Bytes) -> str {
    let sha: Bytes = crypto::sha256(data);
    let b3: Bytes = crypto::blake3(data);
    b3.to_hex()
}
```

---

## Authenticated Encryption (AES-256-GCM & ChaCha20-Poly1305)

Helonium provides NIST SP 800-38D **AES-256-GCM** (with associated data and `Option<Bytes>` tamper-rejecting decryption) alongside RFC 8439 **ChaCha20-Poly1305** AEAD.

### Verified Signatures

```hl
crypto::aes_256_gcm_seal(key: &Bytes, nonce: &Bytes, pt: &Bytes, aad: &Bytes) -> Bytes
crypto::aes_256_gcm_open(key: &Bytes, nonce: &Bytes, ct: &Bytes, aad: &Bytes) -> Option<Bytes>
crypto::chacha20_poly1305_seal(key: &Bytes, nonce: &Bytes, pt: &Bytes) -> Bytes
crypto::chacha20_poly1305_open(key: &Bytes, nonce: &Bytes, ct: &Bytes) -> Bytes
crypto::zeroize_bytes(buf: &mut Bytes)
crypto::stripe_verify_sig(body: &Bytes, sig_header: str, secret: Secret<str>, now_unix: i64, tolerance_sec: i64) -> bool
```

### Encryption Cycle

```hl
#[capabilities("rng")]
fn encrypt_confidential_message(key: &Bytes, plaintext: &Bytes) -> Bytes {
    // Generate 12-byte cryptographically secure nonce
    let nonce: Bytes = crypto::random_bytes(12);
    let ciphertext_with_tag: Bytes = crypto::chacha20_poly1305_seal(key, &nonce, plaintext);
    ciphertext_with_tag
}

fn decrypt_confidential_message(key: &Bytes, nonce: &Bytes, ciphertext: &Bytes) -> Bytes {
    crypto::chacha20_poly1305_open(key, nonce, ciphertext)
}
```

---

## Ed25519 Asymmetric Signatures

Digital signatures use the high-speed Ed25519 scheme over Edwards curve 25519.

### Verified Signatures

```hl
crypto::ed25519_derive_pub(seed: &Bytes) -> Bytes
crypto::ed25519_sign(sk: &Bytes, msg: &Bytes) -> Bytes
crypto::ed25519_verify(pk: &Bytes, msg: &Bytes, sig: &Bytes) -> bool
```

### Signature Verification Workflow

```hl
fn sign_and_verify_transaction(seed: &Bytes, payload: &Bytes) -> bool {
    let public_key: Bytes = crypto::ed25519_derive_pub(seed);
    let signature: Bytes = crypto::ed25519_sign(seed, payload);
    
    // Constant-time signature verification
    crypto::ed25519_verify(&public_key, payload, &signature)
}
```

---

## Password Hashing & CSPRNG

Password hashing emits standard `$argon2id$v=19$` hashes via pure-`std` Argon2id and timing-safe verification.

### Verified Signatures

```hl
crypto::random_bytes(len: i64) -> Bytes  // Requires CAP_RNG
crypto::password_hash(pw: str, salt: &Bytes) -> str
crypto::password_verify(pw: str, hash: str) -> bool
```

### Credentials Example

```hl
#[capabilities("rng")]
fn register_credentials(password: str) -> str {
    let salt: Bytes = crypto::random_bytes(16);
    crypto::password_hash(password, &salt)
}

fn authenticate_credentials(password: str, stored_hash: str) -> bool {
    crypto::password_verify(password, stored_hash)
}
```

---

## JSON Web Tokens (`auth`)

The `auth` module provides RFC 7519 HS256 JSON Web Token generation and validation using `Secret<str>` credentials.

### Verified Signatures

```hl
auth::jwt_sign_hs256(payload_json: str, secret: Secret<str>, ttl_sec: i64) -> str
auth::jwt_verify_hs256(token: str, secret: Secret<str>, now_unix_sec: i64) -> str
```

### Token Lifecycle Example

```hl
#[capabilities("time")]
fn create_auth_token(user_id: str, secret: Secret<str>) -> str {
    let mut payload: Json = json::object();
    payload.set_str("sub", user_id);
    payload.set_str("role", "admin");
    
    let ttl_seconds: i64 = 3600; // 1 hour
    auth::jwt_sign_hs256(payload.stringify(), secret, ttl_seconds)
}

#[capabilities("time")]
fn validate_auth_token(token_str: str, secret: Secret<str>) -> Result<str, str> {
    let current_timestamp: i64 = time::now_unix_sec();
    let validated_json: str = auth::jwt_verify_hs256(token_str, secret, current_timestamp);
    
    let claims: Json = json::parse(validated_json);
    if !claims.is_valid() {
        return Err("Expired or invalid signature");
    }
    
    Ok(claims.get_str("sub"))
}
```

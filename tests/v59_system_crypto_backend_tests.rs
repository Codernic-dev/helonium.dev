// SPDX-License-Identifier: Apache-2.0

use std::sync::Mutex;

use helonium::rt::crypto::aes256_gcm::{aes_256_gcm_open, aes_256_gcm_seal};
use helonium::rt::crypto::sha256_hmac::{hmac_sha256, sha256_bytes};
use helonium::rt::crypto::system_backend::{
    active_backend, try_aes_256_gcm_open, try_aes_256_gcm_seal, try_hmac_sha256, try_sha256,
    CryptoBackend,
};

static ENV_LOCK: Mutex<()> = Mutex::new(());

fn with_crypto_backend<T>(val: &str, f: impl FnOnce() -> T) -> T {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let prev = std::env::var_os("HELO_CRYPTO_BACKEND");
    unsafe { std::env::set_var("HELO_CRYPTO_BACKEND", val); }
    let out = f();
    match prev {
        Some(p) => unsafe { std::env::set_var("HELO_CRYPTO_BACKEND", p); },
        None => unsafe { std::env::remove_var("HELO_CRYPTO_BACKEND"); },
    }
    out
}

#[test]
fn sha256_and_hmac_match_builtin_when_system_backend_enabled() {
    let builtin_sha = with_crypto_backend("builtin", || sha256_bytes(b"helonium-fips-parity"));
    let builtin_empty = with_crypto_backend("builtin", || sha256_bytes(b""));
    let builtin_mac = with_crypto_backend("builtin", || hmac_sha256(b"k-secret", b"msg-payload"));
    let builtin_empty_mac = with_crypto_backend("builtin", || hmac_sha256(b"", b""));

    with_crypto_backend("system", || {
        assert_eq!(active_backend(), CryptoBackend::SystemOpenSsl);
        eprintln!("[v59] testing try_sha256");
        let sys_sha = try_sha256(b"helonium-fips-parity");
        eprintln!("[v59] try_sha256={}", sys_sha.is_some());
        #[cfg(target_os = "linux")]
        assert!(sys_sha.is_some(), "system libcrypto SHA-256 should resolve on Linux");
        if let Some(sys_sha) = sys_sha {
            assert_eq!(sys_sha, builtin_sha);
            assert_eq!(sha256_bytes(b"helonium-fips-parity"), builtin_sha);
            assert_eq!(sha256_bytes(b""), builtin_empty);
        }
        eprintln!("[v59] testing try_hmac_sha256");
        let sys_mac = try_hmac_sha256(b"k-secret", b"msg-payload");
        eprintln!("[v59] try_hmac_sha256={}", sys_mac.is_some());
        #[cfg(target_os = "linux")]
        assert!(sys_mac.is_some(), "system libcrypto HMAC-SHA256 should resolve on Linux");
        if let Some(sys_mac) = sys_mac {
            assert_eq!(sys_mac, builtin_mac);
            assert_eq!(hmac_sha256(b"k-secret", b"msg-payload"), builtin_mac);
            assert_eq!(hmac_sha256(b"", b""), builtin_empty_mac);
        }
    });
}

#[test]
fn aes256_gcm_cross_verifies_between_builtin_and_system_openssl() {
    let key = [0x42u8; 32];
    let nonce = [0x13u8; 12];
    let aad = b"header-v2.2.0";
    let plain = vec![0x7au8; 4096];

    let builtin_ct = with_crypto_backend("builtin", || aes_256_gcm_seal(&key, &nonce, &plain, aad));
    let builtin_empty = with_crypto_backend("builtin", || aes_256_gcm_seal(&key, &nonce, b"", aad));

    with_crypto_backend("openssl", || {
        let opt_ct = try_aes_256_gcm_seal(&key, &nonce, &plain, aad);
        #[cfg(target_os = "linux")]
        assert!(opt_ct.is_some(), "system libcrypto AES-256-GCM should resolve on Linux");
        let Some(sys_ct) = opt_ct else {
            return;
        };
        assert_eq!(sys_ct, builtin_ct);
        assert_eq!(try_aes_256_gcm_seal(&key, &nonce, b"", aad), Some(builtin_empty.clone()));
        assert_eq!(try_aes_256_gcm_open(&key, &nonce, &builtin_ct, aad), Some(Some(plain.clone())));
        assert_eq!(aes_256_gcm_open(&key, &nonce, &sys_ct, aad), Some(plain.clone()));
        assert_eq!(aes_256_gcm_open(&key, &nonce, &builtin_empty, aad), Some(Vec::new()));

        let mut tampered = sys_ct.clone();
        tampered[0] ^= 0x01;
        assert_eq!(aes_256_gcm_open(&key, &nonce, &tampered, aad), None);
        assert_eq!(aes_256_gcm_open(&key, &nonce, &sys_ct, b"wrong-aad"), None);
    });

    assert_eq!(
        with_crypto_backend("builtin", || aes_256_gcm_open(&key, &nonce, &builtin_ct, aad)),
        Some(plain)
    );
}

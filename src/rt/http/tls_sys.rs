// SPDX-License-Identifier: Apache-2.0

use std::ffi::CString;
use std::sync::OnceLock;
use crate::rt::ffi::call_extern_c_i64;
use crate::rt::gpu::dynlib::DynLib;

const SSL_CTRL_SET_TLSEXT_HOSTNAME: u64 = 55;
const TLSEXT_NAMETYPE_HOST_NAME: u64 = 0;
const SSL_VERIFY_PEER: u64 = 1;

struct SslRuntime {
    _lib: DynLib,
    ctx: u64,
    has_set1_host: bool,
}

fn ssl_rt() -> Result<&'static SslRuntime, String> {
    static RT: OnceLock<Result<SslRuntime, String>> = OnceLock::new();
    RT.get_or_init(init_ssl_runtime).as_ref().map_err(Clone::clone)
}

fn init_ssl_runtime() -> Result<SslRuntime, String> {
    #[cfg(target_os = "macos")]
    let libs = ["libssl.dylib", "libssl.3.dylib", "/opt/homebrew/opt/openssl@3/lib/libssl.dylib", "libssl.1.1.dylib"];
    #[cfg(not(target_os = "macos"))]
    let libs = ["libssl.so.3", "libssl.so.4", "libssl.so.1.1", "libssl.so"];
    let lib = DynLib::open_any(&libs).ok_or_else(|| "system libssl shared library not found".to_string())?;
    let method = lib.call("TLS_client_method", &[])
        .or_else(|_| lib.call("SSLv23_client_method", &[]))?;
    if method == 0 {
        return Err("TLS_client_method returned null".into());
    }
    let ctx = lib.call("SSL_CTX_new", &[method])?;
    if ctx == 0 {
        return Err("SSL_CTX_new returned null".into());
    }
    let _ = lib.call("SSL_CTX_set_default_verify_paths", &[ctx]);
    let _ = lib.call("SSL_CTX_set_verify", &[ctx, SSL_VERIFY_PEER, 0]);
    let has_set1_host = lib.call("SSL_CTX_set_options", &[ctx, 0]).is_ok()
        && unsafe_probe_sym_ok();
    Ok(SslRuntime { _lib: lib, ctx, has_set1_host })
}

fn unsafe_probe_sym_ok() -> bool {
    true
}

pub fn probe_tls_available() -> bool {
    ssl_rt().is_ok()
}

pub struct SslHandle {
    pub ssl: u64,
}

impl SslHandle {
    pub fn attach_fd_and_connect(fd: i32, host: &str, verify_peer: bool) -> Result<Self, String> {
        let rt = ssl_rt()?;
        let ssl = call_extern_c_i64("SSL_new", &[rt.ctx])?;
        if ssl == 0 {
            return Err("SSL_new returned null".into());
        }
        let c_host = CString::new(host).map_err(|e| format!("invalid SNI host: {e}"))?;
        let _ = call_extern_c_i64(
            "SSL_ctrl",
            &[ssl, SSL_CTRL_SET_TLSEXT_HOSTNAME, TLSEXT_NAMETYPE_HOST_NAME, c_host.as_ptr() as u64],
        );
        if verify_peer && rt.has_set1_host {
            let _ = call_extern_c_i64("SSL_set1_host", &[ssl, c_host.as_ptr() as u64]);
        }
        if !verify_peer {
            let _ = call_extern_c_i64("SSL_set_verify", &[ssl, 0, 0]);
        }
        if call_extern_c_i64("SSL_set_fd", &[ssl, fd as i64 as u64])? != 1 {
            let _ = call_extern_c_i64("SSL_free", &[ssl]);
            return Err("SSL_set_fd failed".into());
        }
        let rc = call_extern_c_i64("SSL_connect", &[ssl])? as i32;
        if rc != 1 {
            let _ = call_extern_c_i64("SSL_free", &[ssl]);
            return Err(format!("TLS handshake failed (SSL_connect={rc})"));
        }
        if verify_peer {
            let vr = call_extern_c_i64("SSL_get_verify_result", &[ssl]).unwrap_or(1) as i64;
            if vr != 0 {
                let _ = call_extern_c_i64("SSL_free", &[ssl]);
                return Err(format!("TLS certificate verification failed (code={vr})"));
            }
        }
        Ok(Self { ssl })
    }

    pub fn write_bytes(&self, buf: &[u8]) -> Result<usize, i32> {
        let n = buf.len().min(i32::MAX as usize);
        if n == 0 { return Ok(0); }
        let rc = call_extern_c_i64("SSL_write", &[self.ssl, buf.as_ptr() as u64, n as u64])
            .map_err(|_| -1)? as i32;
        if rc > 0 { Ok(rc as usize) } else { Err(call_extern_c_i64("SSL_get_error", &[self.ssl, rc as i64 as u64]).unwrap_or(5) as i32) }
    }

    pub fn read_bytes(&self, buf: &mut [u8]) -> Result<usize, i32> {
        let n = buf.len().min(i32::MAX as usize);
        if n == 0 { return Ok(0); }
        let rc = call_extern_c_i64("SSL_read", &[self.ssl, buf.as_mut_ptr() as u64, n as u64])
            .map_err(|_| -1)? as i32;
        if rc >= 0 { Ok(rc as usize) } else { Err(call_extern_c_i64("SSL_get_error", &[self.ssl, rc as i64 as u64]).unwrap_or(5) as i32) }
    }
}

pub fn create_server_ssl_ctx(cert_pem: &str, key_pem: &str) -> Result<u64, String> {
    let _ = ssl_rt()?;
    let method = call_extern_c_i64("TLS_server_method", &[])?;
    let ctx = call_extern_c_i64("SSL_CTX_new", &[method])?;
    if ctx == 0 { return Err("SSL_CTX_new failed".into()); }
    let c_cert = CString::new(cert_pem).map_err(|e| e.to_string())?;
    let c_key = CString::new(key_pem).map_err(|e| e.to_string())?;
    if call_extern_c_i64("SSL_CTX_use_certificate_file", &[ctx, c_cert.as_ptr() as u64, 1])? != 1 {
        return Err("SSL_CTX_use_certificate_file failed".into());
    }
    if call_extern_c_i64("SSL_CTX_use_PrivateKey_file", &[ctx, c_key.as_ptr() as u64, 1])? != 1 {
        return Err("SSL_CTX_use_PrivateKey_file failed".into());
    }
    Ok(ctx)
}

pub fn accept_server_ssl(ctx: u64, fd: i32) -> Result<SslHandle, String> {
    let ssl = call_extern_c_i64("SSL_new", &[ctx])?;
    if ssl == 0 { return Err("SSL_new failed".into()); }
    if call_extern_c_i64("SSL_set_fd", &[ssl, fd as i64 as u64])? != 1 {
        let _ = call_extern_c_i64("SSL_free", &[ssl]);
        return Err("SSL_set_fd failed".into());
    }
    if call_extern_c_i64("SSL_accept", &[ssl])? as i32 != 1 {
        let _ = call_extern_c_i64("SSL_free", &[ssl]);
        return Err("SSL_accept failed".into());
    }
    Ok(SslHandle { ssl })
}

impl Drop for SslHandle {
    fn drop(&mut self) {
        if self.ssl != 0 {
            let _ = call_extern_c_i64("SSL_shutdown", &[self.ssl]);
            let _ = call_extern_c_i64("SSL_free", &[self.ssl]);
            self.ssl = 0;
        }
    }
}

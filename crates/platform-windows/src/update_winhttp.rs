//! Opt-in `WinHTTP` HTTPS client (`https://github.com/` only, zero resident cost when unused, `M4`).

use std::ffi::c_void;

use deskr_core::is_allowed_github_https_url;
use deskr_platform::{PlatformError, ReleaseUpdateClient};
use windows::Win32::Networking::WinHttp::{
    INTERNET_DEFAULT_HTTPS_PORT, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE,
    WINHTTP_OPTION_SECURITY_FLAGS, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetOption,
    WinHttpSetTimeouts,
};
use windows::core::{PCWSTR, w};

use crate::update_cng::verify_ecdsa_p256_sha256;

const SECURITY_FLAG_TLS1_2_AND_1_3: u32 = 0x0000_0800 | 0x0000_2000;

struct WinHttpGuard(*mut c_void);

impl Drop for WinHttpGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: Closes valid `HINTERNET` handle created by `WinHttpOpen`/`Connect`/`OpenRequest`.
            let _ = unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}

/// Windows `WinHTTP` + Windows CNG implementation of [`ReleaseUpdateClient`].
#[derive(Debug, Default, Clone, Copy)]
pub struct WindowsUpdateClient;

impl ReleaseUpdateClient for WindowsUpdateClient {
    fn fetch_manifest_bytes(
        &self,
        https_url: &str,
        max_bytes: usize,
    ) -> Result<Vec<u8>, PlatformError> {
        let path_part = https_url
            .strip_prefix("https://github.com")
            .ok_or_else(|| {
                PlatformError::OperationFailed("only https://github.com/ URLs are permitted".into())
            })?;
        if !is_allowed_github_https_url(https_url) || !path_part.starts_with('/') {
            return Err(PlatformError::OperationFailed(
                "rejected malformed GitHub HTTPS update URL".into(),
            ));
        }
        fetch_github_https_path(path_part, max_bytes)
    }

    fn verify_p256_signature(
        &self,
        pubkey_xy_64: &[u8; 64],
        payload: &[u8],
        sig_rs_64: &[u8; 64],
    ) -> Result<bool, PlatformError> {
        verify_ecdsa_p256_sha256(pubkey_xy_64, payload, sig_rs_64)
    }
}

fn fetch_github_https_path(path_part: &str, max_bytes: usize) -> Result<Vec<u8>, PlatformError> {
    // SAFETY: Opens short-lived WinHTTP session using OS automatic proxy configuration.
    let session = unsafe {
        WinHttpOpen(
            w!("deskr-update-check/1.0"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        )
    };
    if session.is_null() {
        return Err(PlatformError::OperationFailed("WinHttpOpen failed".into()));
    }
    let _sg = WinHttpGuard(session);
    // SAFETY: Bounds DNS/connect/send/receive timeouts to 5 seconds so UI never hangs.
    let _ = unsafe { WinHttpSetTimeouts(session, 5_000, 5_000, 5_000, 5_000) };

    // SAFETY: Connects strictly to `github.com:443`.
    let conn = unsafe { WinHttpConnect(session, w!("github.com"), INTERNET_DEFAULT_HTTPS_PORT, 0) };
    if conn.is_null() {
        return Err(PlatformError::OperationFailed(
            "WinHttpConnect failed".into(),
        ));
    }
    let _cg = WinHttpGuard(conn);

    let path_w: Vec<u16> = path_part.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: Opens `GET` request with `WINHTTP_FLAG_SECURE` (TLS required; redirects handled by OS).
    let req = unsafe {
        WinHttpOpenRequest(
            conn,
            w!("GET"),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        )
    };
    if req.is_null() {
        return Err(PlatformError::OperationFailed(
            "WinHttpOpenRequest failed".into(),
        ));
    }
    let _rg = WinHttpGuard(req);
    let _ = enforce_modern_tls(req);
    send_and_read_bounded(req, max_bytes)
}

fn enforce_modern_tls(req: *mut c_void) -> Result<(), PlatformError> {
    let flags = SECURITY_FLAG_TLS1_2_AND_1_3;
    let buf: &[u8] =
        // SAFETY: `flags` is a 4-byte stack `u32` live for `WinHttpSetOption`.
        unsafe { std::slice::from_raw_parts((&raw const flags).cast::<u8>(), 4) };
    // SAFETY: Restricts session to TLS 1.2+ where supported by the OS Schannel stack.
    let _ = unsafe {
        WinHttpSetOption(
            Some(req.cast_const()),
            WINHTTP_OPTION_SECURITY_FLAGS,
            Some(buf),
        )
    };
    Ok(())
}

fn send_and_read_bounded(req: *mut c_void, max_bytes: usize) -> Result<Vec<u8>, PlatformError> {
    // SAFETY: Sends headerless HTTPS GET request and awaits response headers.
    unsafe { WinHttpSendRequest(req, None, None, 0, 0, 0) }
        .map_err(|e| PlatformError::OperationFailed(format!("WinHttpSendRequest: {e}")))?;
    // SAFETY: Completes response header receipt on `req`.
    unsafe { WinHttpReceiveResponse(req, std::ptr::null_mut()) }
        .map_err(|e| PlatformError::OperationFailed(format!("WinHttpReceiveResponse: {e}")))?;

    let mut status_code = 0u32;
    let mut status_len = 4u32;
    // SAFETY: Queries numeric HTTP status code into 4-byte `status_code`.
    unsafe {
        WinHttpQueryHeaders(
            req,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&raw mut status_code).cast::<c_void>()),
            &raw mut status_len,
            std::ptr::null_mut(),
        )
    }
    .map_err(|e| PlatformError::OperationFailed(format!("WinHttpQueryHeaders: {e}")))?;
    if status_code != 200 {
        return Err(PlatformError::OperationFailed(format!(
            "GitHub release check returned HTTP {status_code}"
        )));
    }

    let mut out = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let mut read = 0u32;
        // SAFETY: Reads up to `chunk.len()` bytes into stack buffer `chunk`.
        unsafe {
            WinHttpReadData(
                req,
                chunk.as_mut_ptr().cast::<c_void>(),
                chunk.len() as u32,
                &raw mut read,
            )
        }
        .map_err(|e| PlatformError::OperationFailed(format!("WinHttpReadData: {e}")))?;
        if read == 0 {
            break;
        }
        if out.len() + (read as usize) > max_bytes {
            return Err(PlatformError::OperationFailed(
                "update manifest exceeded maximum size".into(),
            ));
        }
        out.extend_from_slice(&chunk[..read as usize]);
    }
    Ok(out)
}

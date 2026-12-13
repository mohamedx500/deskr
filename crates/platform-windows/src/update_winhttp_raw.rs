//! Low-level WinHTTP HTTPS session, TLS 1.2/1.3 enforcement, and header helpers for `update_winhttp`.

use std::ffi::c_void;

use deskr_platform::PlatformError;
use windows::Win32::Networking::WinHttp::{
    INTERNET_DEFAULT_HTTPS_PORT, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_DISABLE_REDIRECTS,
    WINHTTP_FLAG_SECURE, WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2, WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3,
    WINHTTP_OPTION_DISABLE_FEATURE, WINHTTP_OPTION_SECURE_PROTOCOLS, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_LOCATION, WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect,
    WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
    WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts,
};
use windows::core::{PCWSTR, w};

pub(crate) struct WinHttpGuard(pub(crate) *mut c_void);

impl Drop for WinHttpGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: Closes valid `HINTERNET` handle created by `WinHttpOpen`/`Connect`/`OpenRequest`.
            let _ = unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}

fn open_https_session(recv_timeout_ms: i32) -> Result<WinHttpGuard, PlatformError> {
    // SAFETY: Opens short-lived WinHTTP session using OS automatic proxy configuration.
    let session = unsafe {
        WinHttpOpen(
            w!("DeskrUpdater/1.0 (+https://github.com/mohamedx500/deskr)"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        )
    };
    if session.is_null() {
        return Err(PlatformError::OperationFailed("WinHttpOpen failed".into()));
    }
    let sg = WinHttpGuard(session);
    // SAFETY: Bounds DNS/connect/send/receive timeouts so UI never hangs.
    let _ = unsafe { WinHttpSetTimeouts(session, 8_000, 10_000, 10_000, recv_timeout_ms) };
    enforce_tls_12_13(session);
    Ok(sg)
}

pub(crate) fn open_update_request(
    host: &str,
    path: &str,
    recv_timeout_ms: i32,
) -> Result<(WinHttpGuard, WinHttpGuard, WinHttpGuard), PlatformError> {
    let sg = open_https_session(recv_timeout_ms)?;
    let host_w = to_wide(host);
    // SAFETY: Connects strictly over HTTPS port 443 to allowlisted GitHub host.
    let conn = unsafe {
        WinHttpConnect(
            sg.0,
            PCWSTR(host_w.as_ptr()),
            INTERNET_DEFAULT_HTTPS_PORT,
            0,
        )
    };
    if conn.is_null() {
        return Err(PlatformError::OperationFailed(
            "WinHttpConnect failed".into(),
        ));
    }
    let cg = WinHttpGuard(conn);
    let path_w = to_wide(path);
    // SAFETY: Opens HTTPS GET request with `WINHTTP_FLAG_SECURE`.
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
    let rg = WinHttpGuard(req);
    disable_auto_redirects(req);
    Ok((sg, cg, rg))
}

pub(crate) fn send_request_and_status(req: *mut c_void) -> Result<u32, PlatformError> {
    send_request_with_headers_and_status(req, None)
}

pub(crate) fn send_request_with_headers_and_status(
    req: *mut c_void,
    headers: Option<&str>,
) -> Result<u32, PlatformError> {
    let wide_headers = headers.map(|h| h.encode_utf16().collect::<Vec<u16>>());
    // SAFETY: Sends HTTPS GET request with optional UTF-16 headers and awaits response headers.
    unsafe { WinHttpSendRequest(req, wide_headers.as_deref(), None, 0, 0, 0) }
        .map_err(|e| PlatformError::OperationFailed(format!("WinHttpSendRequest: {e}")))?;
    // SAFETY: Completes response header receipt on `req`.
    unsafe { WinHttpReceiveResponse(req, std::ptr::null_mut()) }
        .map_err(|e| PlatformError::OperationFailed(format!("WinHttpReceiveResponse: {e}")))?;
    query_u32_header(req, WINHTTP_QUERY_STATUS_CODE)
}

pub(crate) fn read_response_body_bounded(
    req: *mut c_void,
    max_bytes: usize,
) -> Result<Vec<u8>, PlatformError> {
    let mut out = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let mut read = 0u32;
        // SAFETY: Reads up to `chunk.len()` bytes into stack buffer `chunk`.
        unsafe {
            WinHttpReadData(
                req,
                chunk.as_mut_ptr().cast(),
                chunk.len() as u32,
                &raw mut read,
            )
        }
        .map_err(|e| PlatformError::OperationFailed(format!("WinHttpReadData: {e}")))?;
        if read == 0 {
            break;
        }
        if out.len().saturating_add(read as usize) > max_bytes {
            return Err(PlatformError::OperationFailed(
                "update response exceeded maximum size".into(),
            ));
        }
        out.extend_from_slice(&chunk[..read as usize]);
    }
    Ok(out)
}

fn enforce_tls_12_13(session: *mut c_void) {
    let protos = WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2 | WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3;
    // SAFETY: Stack `u32` live during `WinHttpSetOption`.
    let buf = unsafe { std::slice::from_raw_parts((&raw const protos).cast::<u8>(), 4) };
    // SAFETY: Restricts WinHTTP session to TLS 1.2/1.3 with full OS certificate validation.
    let _ = unsafe {
        WinHttpSetOption(
            Some(session.cast_const()),
            WINHTTP_OPTION_SECURE_PROTOCOLS,
            Some(buf),
        )
    };
}

fn disable_auto_redirects(req: *mut c_void) {
    let flag = WINHTTP_DISABLE_REDIRECTS;
    // SAFETY: Stack `u32` live during `WinHttpSetOption`.
    let buf = unsafe { std::slice::from_raw_parts((&raw const flag).cast::<u8>(), 4) };
    // SAFETY: Disables implicit redirects so every hop is re-checked against GitHub allowlist.
    let _ = unsafe {
        WinHttpSetOption(
            Some(req.cast_const()),
            WINHTTP_OPTION_DISABLE_FEATURE,
            Some(buf),
        )
    };
}

pub(crate) fn query_u32_header(req: *mut c_void, info_level: u32) -> Result<u32, PlatformError> {
    let mut value = 0u32;
    let mut len = 4u32;
    // SAFETY: Queries numeric HTTP header into 4-byte stack `value`.
    unsafe {
        WinHttpQueryHeaders(
            req,
            info_level | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&raw mut value).cast()),
            &raw mut len,
            std::ptr::null_mut(),
        )
    }
    .map_err(|e| PlatformError::OperationFailed(format!("WinHttpQueryHeaders(u32): {e}")))?;
    Ok(value)
}

pub(crate) fn query_location_header(req: *mut c_void) -> Result<String, PlatformError> {
    let mut wide = [0u16; 1024];
    let mut byte_len = (wide.len() * 2) as u32;
    // SAFETY: Queries UTF-16 `Location` header into stack buffer `wide`.
    unsafe {
        WinHttpQueryHeaders(
            req,
            WINHTTP_QUERY_LOCATION,
            PCWSTR::null(),
            Some(wide.as_mut_ptr().cast()),
            &raw mut byte_len,
            std::ptr::null_mut(),
        )
    }
    .map_err(|e| PlatformError::OperationFailed(format!("WinHttpQueryHeaders(Location): {e}")))?;
    let units = (byte_len as usize / 2).min(wide.len());
    Ok(String::from_utf16_lossy(&wide[..units])
        .trim_end_matches('\0')
        .to_owned())
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

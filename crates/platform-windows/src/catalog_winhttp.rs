//! Hardened WinHTTP streaming catalog downloader with TLS 1.2+, redirect allowlist, and byte caps.

use std::ffi::c_void;
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

use deskr_core::parse_allowed_catalog_https_url;
use deskr_platform::{CatalogDownloader, PlatformError};
use windows::Win32::Networking::WinHttp::{
    INTERNET_DEFAULT_HTTPS_PORT, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_DISABLE_REDIRECTS,
    WINHTTP_FLAG_SECURE, WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2, WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3,
    WINHTTP_OPTION_DISABLE_FEATURE, WINHTTP_OPTION_SECURE_PROTOCOLS, WINHTTP_QUERY_CONTENT_LENGTH,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_LOCATION, WINHTTP_QUERY_STATUS_CODE,
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetOption,
    WinHttpSetTimeouts,
};
use windows::core::{PCWSTR, w};

const MAX_CATALOG_REDIRECTS: usize = 4;

struct WinHttpHandle(*mut c_void);

impl Drop for WinHttpHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: Closes valid WinHTTP `HINTERNET` handle opened in this module.
            let _ = unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}

/// Windows `WinHTTP` implementation of [`CatalogDownloader`] for allowlisted open-source CDNs.
#[derive(Debug, Default, Clone, Copy)]
pub struct WindowsCatalogDownloader;

impl CatalogDownloader for WindowsCatalogDownloader {
    fn download_to_file(
        &self,
        https_url: &str,
        dest_path: &Path,
        max_bytes: usize,
        on_progress: &mut dyn FnMut(u64, u64),
    ) -> Result<u64, PlatformError> {
        let mut current = https_url.to_owned();
        for _ in 0..=MAX_CATALOG_REDIRECTS {
            let (host, path) = parse_allowed_catalog_https_url(&current)
                .map_err(|e| PlatformError::OperationFailed(e.to_string()))?;
            match fetch_once(&host, &path, dest_path, max_bytes, on_progress)? {
                FetchStep::Done(written) => return Ok(written),
                FetchStep::Redirect(next_url) => current = next_url,
            }
        }
        Err(PlatformError::OperationFailed(
            "too many HTTPS redirects while downloading catalog asset".into(),
        ))
    }
}

enum FetchStep {
    Done(u64),
    Redirect(String),
}

fn open_https_request(
    host: &str,
    path: &str,
) -> Result<(WinHttpHandle, WinHttpHandle, WinHttpHandle), PlatformError> {
    // SAFETY: Opens short-lived WinHTTP session using OS automatic proxy configuration.
    let session = unsafe {
        WinHttpOpen(
            w!("DeskrAssetClient/2.0 (+https://github.com/mohamedx500/deskr)"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        )
    };
    if session.is_null() {
        return Err(PlatformError::OperationFailed("WinHttpOpen failed".into()));
    }
    let sg = WinHttpHandle(session);
    configure_session_tls(session);
    let host_w = to_wide_nul(host);
    // SAFETY: Connects strictly over HTTPS port 443 to validated `host`.
    let conn = unsafe {
        WinHttpConnect(
            session,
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
    let cg = WinHttpHandle(conn);
    let path_w = to_wide_nul(path);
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
    let rg = WinHttpHandle(req);
    disable_auto_redirects(req);
    Ok((sg, cg, rg))
}

fn fetch_once(
    host: &str,
    path: &str,
    dest_path: &Path,
    max_bytes: usize,
    on_progress: &mut dyn FnMut(u64, u64),
) -> Result<FetchStep, PlatformError> {
    let (_sg, _cg, rg) = open_https_request(host, path)?;
    let req = rg.0;
    // SAFETY: Sends HTTPS GET request and awaits response headers.
    unsafe { WinHttpSendRequest(req, None, None, 0, 0, 0) }
        .map_err(|e| PlatformError::OperationFailed(format!("WinHttpSendRequest: {e}")))?;
    // SAFETY: Completes HTTP header receipt for `req`.
    unsafe { WinHttpReceiveResponse(req, std::ptr::null_mut()) }
        .map_err(|e| PlatformError::OperationFailed(format!("WinHttpReceiveResponse: {e}")))?;
    let status = query_u32_header(req, WINHTTP_QUERY_STATUS_CODE)?;
    if matches!(status, 301 | 302 | 303 | 307 | 308) {
        return Ok(FetchStep::Redirect(query_string_header(
            req,
            WINHTTP_QUERY_LOCATION,
        )?));
    }
    if status != 200 {
        return Err(PlatformError::OperationFailed(format!(
            "catalog download returned HTTP {status}"
        )));
    }
    let content_len = query_u32_header(req, WINHTTP_QUERY_CONTENT_LENGTH).unwrap_or(0) as u64;
    if content_len > max_bytes as u64 {
        return Err(PlatformError::OperationFailed(
            "remote catalog asset Content-Length exceeds security limit".into(),
        ));
    }
    let written = stream_body_to_file(req, dest_path, max_bytes, content_len, on_progress)?;
    Ok(FetchStep::Done(written))
}

fn configure_session_tls(session: *mut c_void) {
    // SAFETY: Bounds DNS/connect/send/receive timeouts to avoid UI hangs.
    let _ = unsafe { WinHttpSetTimeouts(session, 10_000, 15_000, 15_000, 45_000) };
    let tls_protos = WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2 | WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3;
    // SAFETY: Stack `u32` live during `WinHttpSetOption`.
    let tls_buf = unsafe { std::slice::from_raw_parts((&raw const tls_protos).cast::<u8>(), 4) };
    // SAFETY: Enforces TLS 1.2/1.3 on `session` while keeping strict certificate verification.
    let _ = unsafe {
        WinHttpSetOption(
            Some(session.cast_const()),
            WINHTTP_OPTION_SECURE_PROTOCOLS,
            Some(tls_buf),
        )
    };
}

fn disable_auto_redirects(req: *mut c_void) {
    let no_redir = WINHTTP_DISABLE_REDIRECTS;
    // SAFETY: Stack `u32` live during `WinHttpSetOption`.
    let rd_buf = unsafe { std::slice::from_raw_parts((&raw const no_redir).cast::<u8>(), 4) };
    // SAFETY: Disables implicit redirects so every hop is re-checked against the host allowlist.
    let _ = unsafe {
        WinHttpSetOption(
            Some(req.cast_const()),
            WINHTTP_OPTION_DISABLE_FEATURE,
            Some(rd_buf),
        )
    };
}

fn stream_body_to_file(
    req: *mut c_void,
    dest_path: &Path,
    max_bytes: usize,
    total_hint: u64,
    on_progress: &mut dyn FnMut(u64, u64),
) -> Result<u64, PlatformError> {
    if let Some(parent) = dest_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| PlatformError::OperationFailed(format!("create staging dir: {e}")))?;
    }
    let mut file = File::create(dest_path)
        .map_err(|e| PlatformError::OperationFailed(format!("create staging file: {e}")))?;
    let mut written = 0u64;
    let mut buf = [0u8; 16 * 1024];
    loop {
        let mut read = 0u32;
        // SAFETY: Reads up to `buf.len()` bytes into stack buffer `buf`.
        let res = unsafe {
            WinHttpReadData(
                req,
                buf.as_mut_ptr().cast::<c_void>(),
                buf.len() as u32,
                &raw mut read,
            )
        };
        if let Err(e) = res {
            drop(file);
            let _ = fs::remove_file(dest_path);
            return Err(PlatformError::OperationFailed(format!(
                "WinHttpReadData: {e}"
            )));
        }
        if read == 0 {
            break;
        }
        written = written.saturating_add(u64::from(read));
        if written > max_bytes as u64 {
            drop(file);
            let _ = fs::remove_file(dest_path);
            return Err(PlatformError::OperationFailed(
                "downloaded catalog asset exceeded maximum byte limit".into(),
            ));
        }
        if let Err(e) = file.write_all(&buf[..read as usize]) {
            drop(file);
            let _ = fs::remove_file(dest_path);
            return Err(PlatformError::OperationFailed(format!(
                "write staging file: {e}"
            )));
        }
        on_progress(written, total_hint.max(written));
    }
    file.flush()
        .map_err(|e| PlatformError::OperationFailed(format!("flush staging file: {e}")))?;
    Ok(written)
}

fn query_u32_header(req: *mut c_void, info_level: u32) -> Result<u32, PlatformError> {
    let mut value = 0u32;
    let mut len = 4u32;
    // SAFETY: Queries numeric HTTP header into 4-byte stack `value`.
    unsafe {
        WinHttpQueryHeaders(
            req,
            info_level | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&raw mut value).cast::<c_void>()),
            &raw mut len,
            std::ptr::null_mut(),
        )
    }
    .map_err(|e| PlatformError::OperationFailed(format!("WinHttpQueryHeaders(u32): {e}")))?;
    Ok(value)
}

fn query_string_header(req: *mut c_void, info_level: u32) -> Result<String, PlatformError> {
    let mut wide = [0u16; 1024];
    let mut byte_len = (wide.len() * 2) as u32;
    // SAFETY: Queries UTF-16 HTTP header into stack buffer `wide`.
    unsafe {
        WinHttpQueryHeaders(
            req,
            info_level,
            PCWSTR::null(),
            Some(wide.as_mut_ptr().cast::<c_void>()),
            &raw mut byte_len,
            std::ptr::null_mut(),
        )
    }
    .map_err(|e| PlatformError::OperationFailed(format!("WinHttpQueryHeaders(str): {e}")))?;
    let units = (byte_len as usize / 2).min(wide.len());
    Ok(String::from_utf16_lossy(&wide[..units])
        .trim_end_matches('\0')
        .to_owned())
}

fn to_wide_nul(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

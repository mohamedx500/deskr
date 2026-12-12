//! Store-aware `WinHTTP` HTTPS release checker & streaming SHA-256-verified artifact downloader.
//!
//! Enforces TLS 1.2/1.3, explicit per-hop GitHub redirect host allowlisting, bounded size caps,
//! streaming FIPS 180-4 SHA-256 verification, and immediate bypass in Microsoft Store MSIX builds.

use std::ffi::c_void;
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

use deskr_core::sha256::{Sha256Hasher, decode_hex_fixed};
use deskr_core::{is_allowed_github_https_url, parse_allowed_update_https_url};
use deskr_platform::{PlatformError, ReleaseUpdateClient};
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

use crate::package_identity::is_store_packaged;
use crate::update_cng::verify_ecdsa_p256_sha256;

const MAX_UPDATE_REDIRECTS: usize = 4;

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
        if is_store_packaged() {
            return Err(PlatformError::OperationFailed(
                "self-updater disabled in Microsoft Store packaged build".into(),
            ));
        }
        if !is_allowed_github_https_url(https_url) {
            return Err(PlatformError::OperationFailed(
                "only https://github.com/ URLs are permitted".into(),
            ));
        }
        fetch_bytes_with_redirects(https_url, max_bytes)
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

/// Downloads a signature-verified GitHub release artifact into `dest_path`, streaming SHA-256
/// verification against `expected_sha256_hex` before atomically committing the final file.
pub fn download_verified_release_artifact(
    https_url: &str,
    expected_sha256_hex: &str,
    dest_path: &Path,
    max_bytes: usize,
    on_progress: &mut dyn FnMut(u64, u64),
) -> Result<u64, PlatformError> {
    if is_store_packaged() {
        return Err(PlatformError::OperationFailed(
            "updates are managed automatically by Microsoft Store".into(),
        ));
    }
    if !is_allowed_github_https_url(https_url) {
        return Err(PlatformError::OperationFailed(
            "release download URL must start with https://github.com/".into(),
        ));
    }
    let expected = decode_hex_fixed::<32>(expected_sha256_hex)
        .ok_or_else(|| PlatformError::OperationFailed("invalid expected SHA-256 hex".into()))?;
    let part_path = dest_path.with_extension("part");
    let mut current = https_url.to_owned();
    for _ in 0..=MAX_UPDATE_REDIRECTS {
        let (host, path) = parse_allowed_update_https_url(&current)
            .map_err(|e| PlatformError::OperationFailed(e.to_string()))?;
        match download_hop(&host, &path, &part_path, max_bytes, on_progress)? {
            DownloadHop::Redirect(next) => current = next,
            DownloadHop::Done { written, digest } => {
                if digest != expected {
                    let _ = fs::remove_file(&part_path);
                    return Err(PlatformError::OperationFailed(
                        "downloaded update SHA-256 mismatch — file rejected and deleted".into(),
                    ));
                }
                if dest_path.exists() {
                    let _ = fs::remove_file(dest_path);
                }
                fs::rename(&part_path, dest_path).map_err(|e| {
                    let _ = fs::remove_file(&part_path);
                    PlatformError::OperationFailed(format!("commit update file: {e}"))
                })?;
                return Ok(written);
            }
        }
    }
    let _ = fs::remove_file(&part_path);
    Err(PlatformError::OperationFailed(
        "too many HTTPS redirects while downloading release artifact".into(),
    ))
}

enum BytesHop {
    Done(Vec<u8>),
    Redirect(String),
}

enum DownloadHop {
    Done { written: u64, digest: [u8; 32] },
    Redirect(String),
}

fn fetch_bytes_with_redirects(https_url: &str, max_bytes: usize) -> Result<Vec<u8>, PlatformError> {
    let mut current = https_url.to_owned();
    for _ in 0..=MAX_UPDATE_REDIRECTS {
        let (host, path) = parse_allowed_update_https_url(&current)
            .map_err(|e| PlatformError::OperationFailed(e.to_string()))?;
        match fetch_bytes_hop(&host, &path, max_bytes)? {
            BytesHop::Done(bytes) => return Ok(bytes),
            BytesHop::Redirect(next) => current = next,
        }
    }
    Err(PlatformError::OperationFailed(
        "too many HTTPS redirects while checking for updates".into(),
    ))
}

fn open_update_request(
    host: &str,
    path: &str,
    recv_timeout_ms: i32,
) -> Result<(WinHttpGuard, WinHttpGuard, WinHttpGuard), PlatformError> {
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
    let host_w = to_wide(host);
    // SAFETY: Connects strictly over HTTPS port 443 to allowlisted GitHub host.
    let conn = unsafe { WinHttpConnect(session, PCWSTR(host_w.as_ptr()), INTERNET_DEFAULT_HTTPS_PORT, 0) };
    if conn.is_null() {
        return Err(PlatformError::OperationFailed("WinHttpConnect failed".into()));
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
        return Err(PlatformError::OperationFailed("WinHttpOpenRequest failed".into()));
    }
    let rg = WinHttpGuard(req);
    disable_auto_redirects(req);
    Ok((sg, cg, rg))
}

fn send_request_and_status(req: *mut c_void) -> Result<u32, PlatformError> {
    // SAFETY: Sends headerless HTTPS GET request and awaits response headers.
    unsafe { WinHttpSendRequest(req, None, None, 0, 0, 0) }
        .map_err(|e| PlatformError::OperationFailed(format!("WinHttpSendRequest: {e}")))?;
    // SAFETY: Completes response header receipt on `req`.
    unsafe { WinHttpReceiveResponse(req, std::ptr::null_mut()) }
        .map_err(|e| PlatformError::OperationFailed(format!("WinHttpReceiveResponse: {e}")))?;
    query_u32_header(req, WINHTTP_QUERY_STATUS_CODE)
}

fn fetch_bytes_hop(host: &str, path: &str, max_bytes: usize) -> Result<BytesHop, PlatformError> {
    let (_sg, _cg, rg) = open_update_request(host, path, 10_000)?;
    let status = send_request_and_status(rg.0)?;
    if matches!(status, 301 | 302 | 303 | 307 | 308) {
        return Ok(BytesHop::Redirect(query_location_header(rg.0)?));
    }
    if status != 200 {
        return Err(PlatformError::OperationFailed(format!(
            "GitHub release check returned HTTP {status}"
        )));
    }
    let mut out = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let mut read = 0u32;
        // SAFETY: Reads up to `chunk.len()` bytes into stack buffer `chunk`.
        unsafe {
            WinHttpReadData(rg.0, chunk.as_mut_ptr().cast(), chunk.len() as u32, &raw mut read)
        }
        .map_err(|e| PlatformError::OperationFailed(format!("WinHttpReadData: {e}")))?;
        if read == 0 {
            break;
        }
        if out.len().saturating_add(read as usize) > max_bytes {
            return Err(PlatformError::OperationFailed(
                "update manifest exceeded maximum size".into(),
            ));
        }
        out.extend_from_slice(&chunk[..read as usize]);
    }
    Ok(BytesHop::Done(out))
}

fn download_hop(
    host: &str,
    path: &str,
    part_path: &Path,
    max_bytes: usize,
    on_progress: &mut dyn FnMut(u64, u64),
) -> Result<DownloadHop, PlatformError> {
    let (_sg, _cg, rg) = open_update_request(host, path, 60_000)?;
    let status = send_request_and_status(rg.0)?;
    if matches!(status, 301 | 302 | 303 | 307 | 308) {
        return Ok(DownloadHop::Redirect(query_location_header(rg.0)?));
    }
    if status != 200 {
        return Err(PlatformError::OperationFailed(format!(
            "GitHub release download returned HTTP {status}"
        )));
    }
    let content_len = u64::from(query_u32_header(rg.0, WINHTTP_QUERY_CONTENT_LENGTH).unwrap_or(0));
    if content_len > max_bytes as u64 {
        return Err(PlatformError::OperationFailed(
            "release artifact Content-Length exceeds security limit".into(),
        ));
    }
    let (written, digest) =
        stream_and_hash_to_file(rg.0, part_path, max_bytes, content_len, on_progress)?;
    Ok(DownloadHop::Done { written, digest })
}

fn stream_and_hash_to_file(
    req: *mut c_void,
    part_path: &Path,
    max_bytes: usize,
    total_hint: u64,
    on_progress: &mut dyn FnMut(u64, u64),
) -> Result<(u64, [u8; 32]), PlatformError> {
    if let Some(parent) = part_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| PlatformError::OperationFailed(format!("create updates dir: {e}")))?;
    }
    let mut file = File::create(part_path)
        .map_err(|e| PlatformError::OperationFailed(format!("create update temp file: {e}")))?;
    let mut hasher = Sha256Hasher::new();
    let mut written = 0u64;
    let mut buf = [0u8; 32 * 1024];
    loop {
        let mut read = 0u32;
        // SAFETY: Reads up to `buf.len()` bytes into stack buffer `buf`.
        let res = unsafe { WinHttpReadData(req, buf.as_mut_ptr().cast(), buf.len() as u32, &raw mut read) };
        if let Err(e) = res {
            drop(file);
            let _ = fs::remove_file(part_path);
            return Err(PlatformError::OperationFailed(format!("WinHttpReadData: {e}")));
        }
        if read == 0 {
            break;
        }
        written = written.saturating_add(u64::from(read));
        if written > max_bytes as u64 {
            drop(file);
            let _ = fs::remove_file(part_path);
            return Err(PlatformError::OperationFailed("release download exceeded size cap".into()));
        }
        let slice = &buf[..read as usize];
        hasher.update(slice);
        if let Err(e) = file.write_all(slice) {
            drop(file);
            let _ = fs::remove_file(part_path);
            return Err(PlatformError::OperationFailed(format!("write update file: {e}")));
        }
        on_progress(written, total_hint.max(written));
    }
    file.flush()
        .map_err(|e| PlatformError::OperationFailed(format!("flush update file: {e}")))?;
    Ok((written, hasher.finalize()))
}

fn enforce_tls_12_13(session: *mut c_void) {
    let protos = WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2 | WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3;
    // SAFETY: Stack `u32` live during `WinHttpSetOption`.
    let buf = unsafe { std::slice::from_raw_parts((&raw const protos).cast::<u8>(), 4) };
    // SAFETY: Restricts WinHTTP session to TLS 1.2/1.3 with full OS certificate validation.
    let _ = unsafe {
        WinHttpSetOption(Some(session.cast_const()), WINHTTP_OPTION_SECURE_PROTOCOLS, Some(buf))
    };
}

fn disable_auto_redirects(req: *mut c_void) {
    let flag = WINHTTP_DISABLE_REDIRECTS;
    // SAFETY: Stack `u32` live during `WinHttpSetOption`.
    let buf = unsafe { std::slice::from_raw_parts((&raw const flag).cast::<u8>(), 4) };
    // SAFETY: Disables implicit redirects so every hop is re-checked against GitHub allowlist.
    let _ = unsafe {
        WinHttpSetOption(Some(req.cast_const()), WINHTTP_OPTION_DISABLE_FEATURE, Some(buf))
    };
}

fn query_u32_header(req: *mut c_void, info_level: u32) -> Result<u32, PlatformError> {
    let mut value = 0u32;
    let mut len = 4u32;
    // SAFETY: Queries numeric HTTP header into 4-byte stack `value`.
    unsafe {
        WinHttpQueryHeaders(
            req, info_level | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(),
            Some((&raw mut value).cast()), &raw mut len, std::ptr::null_mut(),
        )
    }
    .map_err(|e| PlatformError::OperationFailed(format!("WinHttpQueryHeaders(u32): {e}")))?;
    Ok(value)
}

fn query_location_header(req: *mut c_void) -> Result<String, PlatformError> {
    let mut wide = [0u16; 1024];
    let mut byte_len = (wide.len() * 2) as u32;
    // SAFETY: Queries UTF-16 `Location` header into stack buffer `wide`.
    unsafe {
        WinHttpQueryHeaders(
            req, WINHTTP_QUERY_LOCATION, PCWSTR::null(),
            Some(wide.as_mut_ptr().cast()), &raw mut byte_len, std::ptr::null_mut(),
        )
    }
    .map_err(|e| PlatformError::OperationFailed(format!("WinHttpQueryHeaders(Location): {e}")))?;
    let units = (byte_len as usize / 2).min(wide.len());
    Ok(String::from_utf16_lossy(&wide[..units]).trim_end_matches('\0').to_owned())
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

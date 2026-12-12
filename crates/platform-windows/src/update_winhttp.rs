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
use windows::Win32::Networking::WinHttp::{WINHTTP_QUERY_CONTENT_LENGTH, WinHttpReadData};

use crate::package_identity::is_store_packaged;
use crate::update_cng::verify_ecdsa_p256_sha256;
use crate::update_winhttp_raw::{
    open_update_request, query_location_header, query_u32_header, send_request_and_status,
};

const MAX_UPDATE_REDIRECTS: usize = 4;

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
            WinHttpReadData(
                rg.0,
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

fn read_http_chunk(req: *mut c_void, buf: &mut [u8]) -> Result<u32, PlatformError> {
    let mut read = 0u32;
    // SAFETY: Reads up to `buf.len()` bytes into writable buffer `buf`.
    unsafe {
        WinHttpReadData(
            req,
            buf.as_mut_ptr().cast(),
            buf.len() as u32,
            &raw mut read,
        )
    }
    .map_err(|e| PlatformError::OperationFailed(format!("WinHttpReadData: {e}")))?;
    Ok(read)
}

fn abort_partial_file(file: File, part_path: &Path, err: PlatformError) -> PlatformError {
    drop(file);
    let _ = fs::remove_file(part_path);
    err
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
        let read = match read_http_chunk(req, &mut buf) {
            Ok(n) => n,
            Err(e) => return Err(abort_partial_file(file, part_path, e)),
        };
        if read == 0 {
            break;
        }
        written = written.saturating_add(u64::from(read));
        if written > max_bytes as u64 {
            return Err(abort_partial_file(
                file,
                part_path,
                PlatformError::OperationFailed("release download exceeded size cap".into()),
            ));
        }
        let slice = &buf[..read as usize];
        hasher.update(slice);
        if let Err(e) = file.write_all(slice) {
            return Err(abort_partial_file(
                file,
                part_path,
                PlatformError::OperationFailed(format!("write update file: {e}")),
            ));
        }
        on_progress(written, total_hint.max(written));
    }
    file.flush()
        .map_err(|e| PlatformError::OperationFailed(format!("flush update file: {e}")))?;
    Ok((written, hasher.finalize()))
}

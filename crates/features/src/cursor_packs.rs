//! Built-in vector cursor pack generation, pack import/export, and `--worker` SVG preparation (`M2.3`).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use deskr_core::{
    BUILTIN_VECTOR_PACK_ID, CURSOR_PACK_SCHEMA_VERSION, CursorConfig, CursorPackManifest,
    CursorRasterEntry, CursorRasterJobSpec, CursorRole, MAX_CURSOR_FILE_BYTES, StateJournal,
    builtin_vector_svg_for_role, parse_svg_cursor, validate_contained_path, validate_cursor_bytes,
    validate_safe_asset_id,
};
use deskr_platform::{CursorManager, JournalStore, PlatformError};

use crate::FeatureError;

/// Materializes the built-in 17-role vector SVG pack under `<cursors_dir>/deskr_vector`.
pub fn ensure_builtin_vector_pack(
    cursors_dir: &Path,
    accent_rgb: u32,
) -> Result<PathBuf, FeatureError> {
    let pack_dir = cursors_dir.join(BUILTIN_VECTOR_PACK_ID);
    fs::create_dir_all(&pack_dir).map_err(|e| {
        PlatformError::OperationFailed(format!("mkdir {}: {e}", pack_dir.display()))
    })?;
    let stamp_path = pack_dir.join(".accent_hex");
    let want_stamp = format!("{:06X}", accent_rgb & 0x00FF_FFFF);
    let existing_stamp = fs::read_to_string(&stamp_path).unwrap_or_default();
    if existing_stamp == want_stamp && pack_dir.join("pack.toml").is_file() {
        return Ok(pack_dir);
    }
    let mut roles = BTreeMap::new();
    for role in CursorRole::ALL {
        let fname = format!("{}.svg", role.key_name());
        let svg = builtin_vector_svg_for_role(role, accent_rgb);
        fs::write(pack_dir.join(&fname), svg.as_bytes()).map_err(|e| {
            PlatformError::OperationFailed(format!("write builtin svg {fname}: {e}"))
        })?;
        roles.insert(role.key_name().to_owned(), fname);
    }
    let manifest = CursorPackManifest {
        schema_version: CURSOR_PACK_SCHEMA_VERSION,
        id: BUILTIN_VECTOR_PACK_ID.to_owned(),
        name: "deskr Fluent Vector".to_owned(),
        author: "deskr".to_owned(),
        license: "MIT OR Apache-2.0".to_owned(),
        roles,
    };
    let toml_text = manifest.to_toml_string()?;
    fs::write(pack_dir.join("pack.toml"), toml_text.as_bytes())
        .map_err(|e| PlatformError::OperationFailed(format!("write pack.toml: {e}")))?;
    let _ = fs::write(&stamp_path, want_stamp.as_bytes());
    Ok(pack_dir)
}

/// Lists valid installed and bundled cursor pack IDs (always starting with `deskr_vector`).
#[must_use]
pub fn list_installed_pack_ids(cursors_dir: &Path) -> Vec<String> {
    crate::asset_library::discover_cursor_pack_manifests(cursors_dir)
        .into_iter()
        .map(|m| m.id)
        .collect()
}

/// Validates and imports a cursor pack folder containing `pack.toml` into `cursors_dir`.
pub fn import_cursor_pack_dir(
    src_dir: &Path,
    cursors_dir: &Path,
) -> Result<CursorPackManifest, FeatureError> {
    let raw = fs::read_to_string(src_dir.join("pack.toml")).map_err(|e| {
        PlatformError::OperationFailed(format!("missing pack.toml in {}: {e}", src_dir.display()))
    })?;
    let manifest = CursorPackManifest::parse_and_validate(&raw)?;
    validate_safe_asset_id(&manifest.id)?;
    for rel_file in manifest.roles.values() {
        let src_asset = validate_contained_path(src_dir, rel_file)?;
        validate_pack_asset(&src_asset)?;
    }
    let dst_dir = cursors_dir.join(&manifest.id);
    fs::create_dir_all(&dst_dir)
        .map_err(|e| PlatformError::OperationFailed(format!("mkdir {}: {e}", dst_dir.display())))?;
    for rel_file in manifest.roles.values() {
        let src_asset = validate_contained_path(src_dir, rel_file)?;
        let dst_asset = validate_contained_path(&dst_dir, rel_file)?;
        fs::copy(&src_asset, &dst_asset).map_err(|e| {
            PlatformError::OperationFailed(format!("copy cursor asset {rel_file}: {e}"))
        })?;
    }
    fs::write(
        dst_dir.join("pack.toml"),
        manifest.to_toml_string()?.as_bytes(),
    )
    .map_err(|e| PlatformError::OperationFailed(format!("save pack.toml: {e}")))?;
    Ok(manifest)
}

/// Exports the active cursor pack (including per-role overrides) into `dest_dir/<pack>_export`.
pub fn export_cursor_pack_dir(
    cfg: &CursorConfig,
    cursors_dir: &Path,
    accent_rgb: u32,
    dest_dir: &Path,
) -> Result<PathBuf, FeatureError> {
    let _ = ensure_builtin_vector_pack(cursors_dir, accent_rgb)?;
    let src_pack_dir = crate::asset_library::resolve_cursor_pack_dir(&cfg.active_pack, cursors_dir)
        .unwrap_or_else(|| cursors_dir.join(&cfg.active_pack));
    let raw = fs::read_to_string(src_pack_dir.join("pack.toml"))
        .map_err(|e| PlatformError::OperationFailed(format!("read active pack.toml: {e}")))?;
    let mut manifest = CursorPackManifest::parse_and_validate(&raw)?;
    let out_dir = dest_dir.join(format!("{}_export", manifest.id));
    fs::create_dir_all(&out_dir)
        .map_err(|e| PlatformError::OperationFailed(format!("mkdir export: {e}")))?;

    for role in CursorRole::ALL {
        let key = role.key_name();
        if let Some(ovr) = cfg.per_role_overrides.get(key) {
            let ovr_path = Path::new(ovr);
            validate_pack_asset(ovr_path)?;
            let ext = ovr_path
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("cur");
            let fname = format!("{key}.{ext}");
            fs::copy(ovr_path, out_dir.join(&fname))
                .map_err(|e| PlatformError::OperationFailed(format!("copy override: {e}")))?;
            manifest.roles.insert(key.to_owned(), fname);
        } else if let Some(rel) = manifest.roles.get(key).cloned() {
            fs::copy(src_pack_dir.join(&rel), out_dir.join(&rel))
                .map_err(|e| PlatformError::OperationFailed(format!("copy asset {rel}: {e}")))?;
        }
    }
    fs::write(
        out_dir.join("pack.toml"),
        manifest.to_toml_string()?.as_bytes(),
    )
    .map_err(|e| PlatformError::OperationFailed(format!("write exported pack.toml: {e}")))?;
    Ok(out_dir)
}

/// Resolves all role cursor files for `cfg.active_pack`, rasterizing `.svg` sources via `--worker`.
pub fn prepare_role_files(
    cfg: &CursorConfig,
    cursors_dir: &Path,
    accent_rgb: u32,
    mgr: &dyn CursorManager,
) -> Result<BTreeMap<CursorRole, PathBuf>, FeatureError> {
    prepare_role_files_for_pack(&cfg.active_pack, cfg, cursors_dir, accent_rgb, mgr)
}

/// Resolves all role cursor files for `pack_id`, rasterizing `.svg` sources via `--worker` first.
pub fn prepare_role_files_for_pack(
    pack_id: &str,
    cfg: &CursorConfig,
    cursors_dir: &Path,
    accent_rgb: u32,
    mgr: &dyn CursorManager,
) -> Result<BTreeMap<CursorRole, PathBuf>, FeatureError> {
    if pack_id == BUILTIN_VECTOR_PACK_ID {
        let _ = ensure_builtin_vector_pack(cursors_dir, accent_rgb)?;
    }
    let pack_dir = crate::asset_library::resolve_cursor_pack_dir(pack_id, cursors_dir)
        .unwrap_or_else(|| cursors_dir.join(pack_id));
    let raw = fs::read_to_string(pack_dir.join("pack.toml"))
        .map_err(|e| PlatformError::OperationFailed(format!("missing pack '{pack_id}': {e}")))?;
    let manifest = CursorPackManifest::parse_and_validate(&raw)?;
    let cache_dir = cursors_dir.join(".raster_cache").join(format!(
        "{}_{}_{:06X}",
        manifest.id,
        cfg.size_px,
        accent_rgb & 0x00FF_FFFF
    ));

    let mut role_files = BTreeMap::new();
    let mut svg_entries = Vec::new();
    for role in CursorRole::ALL {
        let src = if let Some(ovr) = cfg.per_role_overrides.get(role.key_name()) {
            Some(PathBuf::from(ovr))
        } else {
            manifest
                .roles
                .get(role.key_name())
                .map(|r| pack_dir.join(r))
        };
        let Some(src_path) = src else { continue };
        if is_svg_path(&src_path) {
            let out_cur = cache_dir.join(format!("{}.cur", role.key_name()));
            if !out_cur.is_file() {
                svg_entries.push(CursorRasterEntry {
                    svg_path: src_path,
                    out_cur_path: out_cur.clone(),
                    hotspot_norm: role.default_hotspot_norm(),
                });
            }
            role_files.insert(role, out_cur);
        } else {
            validate_pack_asset(&src_path)?;
            role_files.insert(role, src_path);
        }
    }
    if !svg_entries.is_empty() {
        let spec = CursorRasterJobSpec {
            sizes_px: cfg.dpi_raster_sizes().to_vec(),
            entries: svg_entries,
        };
        mgr.run_svg_raster_job(&spec)?;
    }
    verify_prepared_cursor_map(&role_files)?;
    Ok(role_files)
}

fn verify_prepared_cursor_map(
    role_files: &BTreeMap<CursorRole, PathBuf>,
) -> Result<(), FeatureError> {
    for out_path in role_files.values() {
        let bytes = fs::read(out_path).map_err(|e| {
            PlatformError::OperationFailed(format!("missing cursor {}: {e}", out_path.display()))
        })?;
        validate_cursor_bytes(&bytes)?;
    }
    Ok(())
}

/// Restores `journal.cursors` if `modified_by_deskr == true` and saves the updated journal.
pub fn restore_journaled_cursors(
    mgr: &mut dyn CursorManager,
    journal_store: &dyn JournalStore,
    journal: &mut StateJournal,
) -> Result<bool, FeatureError> {
    if let Some(ref mut snap) = journal.cursors
        && snap.modified_by_deskr
    {
        mgr.restore_snapshot(snap)?;
        snap.modified_by_deskr = false;
        journal_store.save(journal)?;
        return Ok(true);
    }
    Ok(false)
}

pub(crate) fn ensure_cursor_baseline_journaled(
    mgr: &dyn CursorManager,
    journal_store: &dyn JournalStore,
    journal: &mut StateJournal,
) -> Result<(), FeatureError> {
    if journal
        .cursors
        .as_ref()
        .is_some_and(|c| c.modified_by_deskr)
    {
        return Ok(());
    }
    let mut snap = mgr.capture_snapshot()?;
    snap.modified_by_deskr = true;
    journal.cursors = Some(snap);
    journal_store.save(journal)?;
    Ok(())
}

fn validate_pack_asset(path: &Path) -> Result<(), FeatureError> {
    let meta = fs::symlink_metadata(path).map_err(|e| {
        PlatformError::OperationFailed(format!("stat cursor {}: {e}", path.display()))
    })?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(PlatformError::OperationFailed(format!(
            "cursor asset must be a regular non-symlink file: {}",
            path.display()
        ))
        .into());
    }
    if meta.len() > MAX_CURSOR_FILE_BYTES as u64 {
        return Err(PlatformError::OperationFailed(format!(
            "cursor asset exceeds 4 MiB limit: {}",
            path.display()
        ))
        .into());
    }
    if is_svg_path(path) {
        let text = fs::read_to_string(path).map_err(|e| {
            PlatformError::OperationFailed(format!("unreadable SVG {}: {e}", path.display()))
        })?;
        let _ = parse_svg_cursor(&text)?;
        Ok(())
    } else {
        let bytes = fs::read(path).map_err(|e| {
            PlatformError::OperationFailed(format!("unreadable cursor {}: {e}", path.display()))
        })?;
        let _ = validate_cursor_bytes(&bytes)?;
        Ok(())
    }
}

fn is_svg_path(path: &Path) -> bool {
    path.extension()
        .and_then(|s| s.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"))
}

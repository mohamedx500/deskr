//! Persistent type-specific Windows Shell item identity and deterministic re-resolution.
//!
//! Never persists fragile `SysListView32` item indexes or serialized PIDLs as immutable UUIDs.
//! PIDLs are treated strictly as ephemeral Shell tokens reacquired on demand before Shell calls.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::items::normalize_path_key;
use crate::model::{BoxId, IconSourceKey};

/// Stable 128-bit NTFS/ReFS filesystem object identity (`FILE_ID_INFO`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct FileObjectId {
    /// Volume serial number hosting the file or directory.
    pub volume_serial: u64,
    /// 128-bit volume-unique object identifier (serialized as a decimal string so
    /// internally-tagged enums like `ShellItemIdentity` round-trip cleanly in JSON).
    #[serde(with = "u128_json_compat")]
    pub file_id_128: u128,
}

mod u128_json_compat {
    use super::{Deserializer, Serializer};
    use serde::de::{self, Visitor};

    pub(super) fn serialize<S: Serializer>(val: &u128, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&val.to_string())
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<u128, D::Error> {
        struct U128Visitor;
        impl Visitor<'_> for U128Visitor {
            type Value = u128;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a 128-bit unsigned integer or decimal/hex string")
            }

            fn visit_u64<E: de::Error>(self, v: u64) -> Result<u128, E> {
                Ok(u128::from(v))
            }

            fn visit_u128<E: de::Error>(self, v: u128) -> Result<u128, E> {
                Ok(v)
            }

            fn visit_i64<E: de::Error>(self, v: i64) -> Result<u128, E> {
                u128::try_from(v).map_err(|_| E::custom("negative file_id_128"))
            }

            fn visit_str<E: de::Error>(self, v: &str) -> Result<u128, E> {
                let s = v.trim();
                if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
                    u128::from_str_radix(hex, 16)
                        .map_err(|_| E::custom(format!("invalid hex file_id_128: '{s}'")))
                } else {
                    s.parse::<u128>()
                        .map_err(|_| E::custom(format!("invalid decimal file_id_128: '{s}'")))
                }
            }
        }
        deserializer.deserialize_any(U128Visitor)
    }
}

impl FileObjectId {
    /// Converts a legacy [`IconSourceKey::FileId`] into [`FileObjectId`], if present.
    #[must_use]
    pub const fn from_icon_source(key: &IconSourceKey) -> Option<Self> {
        match *key {
            IconSourceKey::FileId {
                volume_serial,
                file_id,
            } => Some(Self {
                volume_serial,
                file_id_128: file_id,
            }),
            IconSourceKey::Path(_) => None,
        }
    }

    /// Converts this identity into an [`IconSourceKey::FileId`].
    #[must_use]
    pub const fn to_icon_source(self) -> IconSourceKey {
        IconSourceKey::FileId {
            volume_serial: self.volume_serial,
            file_id: self.file_id_128,
        }
    }
}

/// Type-specific persistent identity for desktop files, `.lnk`/`.url` shortcuts, and virtual items.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ShellItemIdentity {
    /// Regular filesystem file or directory (User Desktop, Public Desktop, or Folder Tab).
    FileSystem {
        /// Stable NTFS/ReFS identity (`None` on FAT32/exFAT/network shares without stable 128-bit IDs).
        file_id: Option<FileObjectId>,
        /// Normalized resolvable filesystem path fallback.
        canonical_path: String,
        /// Distinguishes directories from regular files during path fallback matching.
        is_directory: bool,
    },
    /// `.lnk` or `.url` shortcut separating shortcut file identity from resolved target identity.
    Shortcut {
        /// Identity of the shortcut file itself on disk (survives renaming the `.lnk`).
        link_file_id: Option<FileObjectId>,
        /// Resolvable path to the `.lnk` / `.url` file itself.
        link_path: String,
        /// Optional resolved target object ID (read non-destructively without broken-link search).
        target_file_id: Option<FileObjectId>,
        /// Optional raw target path stored inside the shortcut.
        target_path: Option<String>,
        /// Optional truncated SHA-256 hex digest of shortcut arguments to distinguish wrappers.
        arguments_hash_hex: Option<String>,
    },
    /// Virtual Shell namespace object (Recycle Bin, This PC, Control Panel, Network, User Files).
    VirtualShell {
        /// Desktop-absolute Shell parsing name (`SIGDN_DESKTOPABSOLUTEPARSING`, e.g. `::{645FF040-...}`).
        parsing_name: String,
        /// Optional normalized CLSID extracted from `parsing_name` for cross-locale stability.
        clsid: Option<String>,
    },
}

impl ShellItemIdentity {
    /// Builds a [`ShellItemIdentity::FileSystem`] entry with normalized path storage.
    #[must_use]
    pub fn filesystem(file_id: Option<FileObjectId>, path: &str, is_directory: bool) -> Self {
        Self::FileSystem {
            file_id,
            canonical_path: path.to_owned(),
            is_directory,
        }
    }

    /// Builds a [`ShellItemIdentity::VirtualShell`] entry, extracting a `{GUID}` CLSID if present.
    #[must_use]
    pub fn virtual_shell(parsing_name: &str) -> Self {
        Self::VirtualShell {
            clsid: extract_clsid(parsing_name),
            parsing_name: parsing_name.to_owned(),
        }
    }

    /// Returns `true` for virtual Shell namespace objects.
    #[must_use]
    pub const fn is_virtual(&self) -> bool {
        matches!(self, Self::VirtualShell { .. })
    }

    /// Returns `true` for `.lnk` / `.url` shortcuts.
    #[must_use]
    pub const fn is_shortcut(&self) -> bool {
        matches!(self, Self::Shortcut { .. })
    }

    /// Returns the filesystem path or Shell parsing name used to reacquire an ephemeral PIDL.
    #[must_use]
    pub fn resolvable_name(&self) -> &str {
        match self {
            Self::FileSystem { canonical_path, .. } => canonical_path,
            Self::Shortcut { link_path, .. } => link_path,
            Self::VirtualShell { parsing_name, .. } => parsing_name,
        }
    }

    /// Returns the primary filesystem object ID (`.lnk` file ID for shortcuts, `None` for virtual).
    #[must_use]
    pub const fn primary_file_id(&self) -> Option<FileObjectId> {
        match self {
            Self::FileSystem { file_id, .. } => *file_id,
            Self::Shortcut { link_file_id, .. } => *link_file_id,
            Self::VirtualShell { .. } => None,
        }
    }

    /// Projects this identity into the cache-compatible [`IconSourceKey`].
    #[must_use]
    pub fn to_icon_source_key(&self) -> IconSourceKey {
        match self.primary_file_id() {
            Some(fid) => fid.to_icon_source(),
            None => IconSourceKey::Path(self.resolvable_name().to_owned()),
        }
    }

    /// Returns a normalized case-insensitive lookup key suitable for deterministic deduplication.
    #[must_use]
    pub fn normalized_lookup_key(&self) -> String {
        match self {
            Self::FileSystem { canonical_path, .. } => normalize_path_key(canonical_path),
            Self::Shortcut { link_path, .. } => normalize_path_key(link_path),
            Self::VirtualShell {
                parsing_name,
                clsid,
            } => clsid
                .as_deref()
                .map(str::to_ascii_lowercase)
                .unwrap_or_else(|| parsing_name.trim().to_ascii_lowercase()),
        }
    }
}

/// Result of resolving an observed Shell item against previously persisted entries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellIdentityMatch {
    /// Matched uniquely by 128-bit NTFS/ReFS `FileId`.
    ExactFileId(usize),
    /// Matched uniquely by `.lnk`/`.url` shortcut file identity.
    ExactShortcutLink(usize),
    /// Matched uniquely by virtual Shell CLSID or parsing name.
    ExactVirtual(usize),
    /// Unambiguous fallback match by normalized path (FAT32/exFAT or safe save-by-replace rebind).
    SafePathFallback(usize),
    /// Multiple candidates conflicted; caller MUST NOT guess or overwrite state.
    Ambiguous,
    /// No stored candidate matched.
    NoMatch,
}

/// Resolves `observed` against `stored` without confusing shortcut targets or ambiguous collisions.
///
/// When `allow_replaced_file_id_rebind` is `true`, a single matching path whose old `FileId` is no
/// longer live (e.g. atomic temp-file save-by-replace) yields [`ShellIdentityMatch::SafePathFallback`].
#[must_use]
pub fn reconcile_shell_identity(
    stored: &[ShellItemIdentity],
    observed: &ShellItemIdentity,
    allow_replaced_file_id_rebind: bool,
) -> ShellIdentityMatch {
    match observed {
        ShellItemIdentity::VirtualShell { .. } => match_virtual(stored, observed),
        ShellItemIdentity::Shortcut { .. } => {
            match_shortcut(stored, observed, allow_replaced_file_id_rebind)
        }
        ShellItemIdentity::FileSystem { .. } => {
            match_filesystem(stored, observed, allow_replaced_file_id_rebind)
        }
    }
}

fn match_virtual(stored: &[ShellItemIdentity], observed: &ShellItemIdentity) -> ShellIdentityMatch {
    let target_key = observed.normalized_lookup_key();
    let mut matched: Option<usize> = None;
    for (idx, cand) in stored.iter().enumerate() {
        if cand.is_virtual() && cand.normalized_lookup_key() == target_key {
            if matched.is_some() {
                return ShellIdentityMatch::Ambiguous;
            }
            matched = Some(idx);
        }
    }
    matched.map_or(
        ShellIdentityMatch::NoMatch,
        ShellIdentityMatch::ExactVirtual,
    )
}

fn match_shortcut(
    stored: &[ShellItemIdentity],
    observed: &ShellItemIdentity,
    allow_rebind: bool,
) -> ShellIdentityMatch {
    let obs_fid = observed.primary_file_id();
    if let Some(fid) = obs_fid
        && let Some(res) = unique_match(stored.iter().enumerate().filter_map(|(i, c)| {
            (c.is_shortcut() && c.primary_file_id() == Some(fid)).then_some(i)
        }))
    {
        return match res {
            Ok(i) => ShellIdentityMatch::ExactShortcutLink(i),
            Err(()) => ShellIdentityMatch::Ambiguous,
        };
    }
    let obs_path = observed.normalized_lookup_key();
    match_by_path(stored, &obs_path, obs_fid, allow_rebind, |c| {
        c.is_shortcut()
    })
}

fn match_filesystem(
    stored: &[ShellItemIdentity],
    observed: &ShellItemIdentity,
    allow_rebind: bool,
) -> ShellIdentityMatch {
    let ShellItemIdentity::FileSystem {
        file_id: obs_fid,
        is_directory: obs_dir,
        ..
    } = *observed
    else {
        return ShellIdentityMatch::NoMatch;
    };
    if let Some(fid) = obs_fid
        && let Some(res) = unique_match(stored.iter().enumerate().filter_map(|(i, c)| {
            matches!(c, ShellItemIdentity::FileSystem { file_id: Some(cf), is_directory: cd, .. } if *cf == fid && *cd == obs_dir).then_some(i)
        }))
    {
        return match res {
            Ok(i) => ShellIdentityMatch::ExactFileId(i),
            Err(()) => ShellIdentityMatch::Ambiguous,
        };
    }
    let obs_path = observed.normalized_lookup_key();
    match_by_path(
        stored,
        &obs_path,
        obs_fid,
        allow_rebind,
        |c| matches!(c, ShellItemIdentity::FileSystem { is_directory, .. } if *is_directory == obs_dir),
    )
}

fn match_by_path<F: Fn(&ShellItemIdentity) -> bool>(
    stored: &[ShellItemIdentity],
    obs_path: &str,
    obs_fid: Option<FileObjectId>,
    allow_rebind: bool,
    same_kind: F,
) -> ShellIdentityMatch {
    if obs_path.is_empty() {
        return ShellIdentityMatch::NoMatch;
    }
    let mut hits = stored.iter().enumerate().filter_map(|(idx, cand)| {
        if !same_kind(cand) || cand.normalized_lookup_key() != obs_path {
            return None;
        }
        let fid_compatible = match (cand.primary_file_id(), obs_fid) {
            (Some(a), Some(b)) => a == b || allow_rebind,
            _ => true,
        };
        fid_compatible.then_some(idx)
    });
    match (hits.next(), hits.next()) {
        (Some(idx), None) => ShellIdentityMatch::SafePathFallback(idx),
        (Some(_), Some(_)) => ShellIdentityMatch::Ambiguous,
        (None, _) => ShellIdentityMatch::NoMatch,
    }
}

fn unique_match(mut iter: impl Iterator<Item = usize>) -> Option<Result<usize, ()>> {
    let first = iter.next()?;
    if iter.next().is_some() {
        Some(Err(()))
    } else {
        Some(Ok(first))
    }
}

/// Extracts a normalized `{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}` CLSID from a parsing name.
#[must_use]
pub fn extract_clsid(parsing_name: &str) -> Option<String> {
    let start = parsing_name.find('{')?;
    let rest = &parsing_name[start..];
    let end = rest.find('}')?;
    let token = &rest[..=end];
    if token.len() == 38 {
        Some(token.to_ascii_uppercase())
    } else {
        None
    }
}

/// Durable desktop item coordinate and ownership record stored in `StateJournal`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JournaledDesktopItem {
    /// Persistent type-specific Shell item identity (never an index or serialized PIDL).
    pub identity: ShellItemIdentity,
    /// User-visible label captured at snapshot time.
    pub display_name: String,
    /// Original desktop coordinates in virtual-screen physical pixels from `IFolderView`, if known.
    pub original_pos_px: Option<(i32, i32)>,
    /// Monitor `stable_id` hosting `original_pos_px`, if resolved.
    pub monitor_id: Option<String>,
    /// Effective monitor DPI when `original_pos_px` was captured (`96` = 100%).
    pub dpi: u32,
    /// Owning Deskr Box when hidden from the unboxed overlay (`None` if unboxed).
    pub hidden_in_box: Option<BoxId>,
}

#[cfg(test)]
#[path = "shell_identity_tests.rs"]
mod tests;

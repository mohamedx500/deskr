//! Rule-based tab predicate evaluation, zero-alloc glob matching, and folder portal filters.

use crate::error::CoreError;
use crate::items::{ItemKind, ItemRef, normalize_path_key};
use crate::tabs::{DateField, DatePredicate, ItemCategory, RuleExpr, TabSource};

/// Maximum nesting depth permitted in [`RuleExpr`] trees.
pub const MAX_RULE_DEPTH: usize = 32;

const DOCUMENT_EXTS: &[&str] = &[
    "pdf", "doc", "docx", "txt", "md", "rtf", "odt", "xls", "xlsx", "csv", "ppt", "pptx",
];
const IMAGE_EXTS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "ico", "svg", "tif", "tiff", "heic", "avif",
];
const VIDEO_EXTS: &[&str] = &[
    "mp4", "mkv", "mov", "avi", "wmv", "webm", "m4v", "flv", "mpg", "mpeg",
];
const AUDIO_EXTS: &[&str] = &["mp3", "wav", "flac", "aac", "ogg", "m4a", "wma", "opus"];
const ARCHIVE_EXTS: &[&str] = &[
    "zip", "7z", "rar", "tar", "gz", "bz2", "xz", "zst", "cab", "iso",
];
const EXECUTABLE_EXTS: &[&str] = &["exe", "msi", "bat", "cmd", "ps1", "com", "scr"];
const SHORTCUT_EXTS: &[&str] = &["lnk", "url"];

/// Evaluation context passed into rule predicates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RuleEvalContext {
    /// Current wall-clock time in Unix epoch seconds.
    pub now_epoch_secs: u64,
}

/// Evaluates a case-insensitive glob pattern supporting `*` (0+ chars) and `?` (1 char).
///
/// Allocates zero heap memory and works across arbitrary UTF-8 strings.
#[must_use]
pub fn glob_match_ci(pattern: &str, text: &str) -> bool {
    let mut p = 0usize;
    let mut t = 0usize;
    let mut star_p: Option<usize> = None;
    let mut star_t = 0usize;

    while t < text.len() {
        if let Some(pch) = pattern[p..].chars().next() {
            if pch == '*' {
                star_p = Some(p);
                p += 1;
                star_t = t;
                continue;
            }
            if let Some(tch) = text[t..].chars().next()
                && (pch == '?' || eq_char_ci(pch, tch))
            {
                p += pch.len_utf8();
                t += tch.len_utf8();
                continue;
            }
        }
        if let Some(sp) = star_p {
            let Some(skipped) = text[star_t..].chars().next() else {
                return false;
            };
            star_t += skipped.len_utf8();
            t = star_t;
            p = sp + 1;
        } else {
            return false;
        }
    }

    while let Some(pch) = pattern[p..].chars().next() {
        if pch != '*' {
            return false;
        }
        p += 1;
    }
    true
}

fn eq_char_ci(a: char, b: char) -> bool {
    if a.is_ascii() && b.is_ascii() {
        a.eq_ignore_ascii_case(&b)
    } else {
        a.to_lowercase().eq(b.to_lowercase())
    }
}

/// Extracts the file extension (without leading `.`) from an [`ItemRef`], if any.
#[must_use]
pub fn item_extension(item: &ItemRef) -> Option<&str> {
    if matches!(item.kind, ItemKind::Directory) {
        return None;
    }
    let source_name = if item.path.is_empty() {
        item.display_name.as_str()
    } else {
        item.path
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(item.display_name.as_str())
    };
    let dot = source_name.rfind('.')?;
    if dot == 0 || dot + 1 >= source_name.len() {
        return None;
    }
    Some(&source_name[dot + 1..])
}

/// Returns `true` if `item` belongs to semantic category `category`.
#[must_use]
pub fn item_matches_category(item: &ItemRef, category: ItemCategory) -> bool {
    let ext = item_extension(item);
    match category {
        ItemCategory::File => matches!(item.kind, ItemKind::File),
        ItemCategory::Folder => matches!(item.kind, ItemKind::Directory),
        ItemCategory::Shortcut => {
            matches!(item.kind, ItemKind::Shortcut) || ext_in(ext, SHORTCUT_EXTS)
        }
        ItemCategory::Executable => {
            matches!(item.kind, ItemKind::Application) || ext_in(ext, EXECUTABLE_EXTS)
        }
        ItemCategory::Document => ext_in(ext, DOCUMENT_EXTS),
        ItemCategory::Image => ext_in(ext, IMAGE_EXTS),
        ItemCategory::Video => ext_in(ext, VIDEO_EXTS),
        ItemCategory::Audio => ext_in(ext, AUDIO_EXTS),
        ItemCategory::Archive => ext_in(ext, ARCHIVE_EXTS),
    }
}

fn ext_in(ext: Option<&str>, list: &[&str]) -> bool {
    ext.is_some_and(|e| list.iter().any(|cand| e.eq_ignore_ascii_case(cand)))
}

fn ext_matches(item: &ItemRef, expected: &str) -> bool {
    let expected = expected.trim().trim_start_matches('.');
    if expected.is_empty() {
        return false;
    }
    item_extension(item).is_some_and(|ext| ext.eq_ignore_ascii_case(expected))
}

fn eval_date_predicate(ts: u64, predicate: DatePredicate, ctx: RuleEvalContext) -> bool {
    if ts == 0 {
        return false;
    }
    match predicate {
        DatePredicate::BeforeEpochSecs(limit) => ts < limit,
        DatePredicate::AfterEpochSecs(limit) => ts > limit,
        DatePredicate::WithinLastDays(days) => {
            let secs = u64::from(days).saturating_mul(86_400);
            ts <= ctx.now_epoch_secs && ctx.now_epoch_secs - ts <= secs
        }
        DatePredicate::WithinLastSecs(secs) => {
            ts <= ctx.now_epoch_secs && ctx.now_epoch_secs - ts <= secs
        }
    }
}

/// Evaluates a single [`RuleExpr`] against `item` with [`MAX_RULE_DEPTH`] recursion protection.
#[must_use]
pub fn evaluate_rule(expr: &RuleExpr, item: &ItemRef, ctx: RuleEvalContext) -> bool {
    evaluate_rule_depth(expr, item, ctx, 0).unwrap_or(false)
}

fn evaluate_rule_depth(
    expr: &RuleExpr,
    item: &ItemRef,
    ctx: RuleEvalContext,
    depth: usize,
) -> Option<bool> {
    if depth > MAX_RULE_DEPTH {
        return None;
    }
    let matched = match expr {
        RuleExpr::Extension(ext) => ext_matches(item, ext),
        RuleExpr::Extensions(exts) => exts.iter().any(|ext| ext_matches(item, ext)),
        RuleExpr::ItemKind(kind) => item.kind == *kind,
        RuleExpr::Category(cat) => item_matches_category(item, *cat),
        RuleExpr::NameGlob(pat) => glob_match_ci(pat, &item.display_name),
        RuleExpr::SizeAtLeast(min) => {
            !matches!(item.kind, ItemKind::Directory) && item.metadata.size_bytes >= *min
        }
        RuleExpr::SizeAtMost(max) => {
            !matches!(item.kind, ItemKind::Directory) && item.metadata.size_bytes <= *max
        }
        RuleExpr::Date { field, predicate } => {
            let ts = match field {
                DateField::Created => item.metadata.created_epoch_secs,
                DateField::Modified => item.metadata.modified_epoch_secs,
                DateField::Added => item.metadata.added_epoch_secs,
            };
            eval_date_predicate(ts, *predicate, ctx)
        }
        RuleExpr::ModifiedWithinSecs(secs) => eval_date_predicate(
            item.metadata.modified_epoch_secs,
            DatePredicate::WithinLastSecs(*secs),
            ctx,
        ),
        RuleExpr::All(list) => {
            for sub in list {
                if !evaluate_rule_depth(sub, item, ctx, depth + 1)? {
                    return Some(false);
                }
            }
            true
        }
        RuleExpr::Any(list) => {
            let mut any_match = false;
            for sub in list {
                if evaluate_rule_depth(sub, item, ctx, depth + 1)? {
                    any_match = true;
                }
            }
            any_match
        }
        RuleExpr::Not(inner) => !evaluate_rule_depth(inner, item, ctx, depth + 1)?,
    };
    Some(matched)
}

/// Evaluates a slice of [`RuleExpr`] belonging to a [`TabSource::RuleBased`] tab.
///
/// Empty `rules` always evaluates to `false` so unconfigured rule tabs never swallow all items.
#[must_use]
pub fn evaluate_tab_rules(
    rules: &[RuleExpr],
    match_all: bool,
    item: &ItemRef,
    ctx: RuleEvalContext,
) -> bool {
    if rules.is_empty() {
        return false;
    }
    if match_all {
        rules.iter().all(|rule| evaluate_rule(rule, item, ctx))
    } else {
        rules.iter().any(|rule| evaluate_rule(rule, item, ctx))
    }
}

/// Checks whether `item_path` lies within a [`TabSource::FolderPortal`] and satisfies its filters.
#[must_use]
pub fn matches_folder_portal(
    root_path: &str,
    recursive: bool,
    include_globs: &[String],
    exclude_globs: &[String],
    item_path: &str,
) -> bool {
    let root = normalize_path_key(root_path);
    let candidate = normalize_path_key(item_path);
    if root.is_empty() || candidate.is_empty() {
        return false;
    }
    let rel = if root.ends_with('/') {
        candidate.strip_prefix(&root)
    } else {
        candidate
            .strip_prefix(&root)
            .and_then(|rest| rest.strip_prefix('/'))
    };
    let Some(rel) = rel else {
        return false;
    };
    if rel.is_empty() || (!recursive && rel.contains('/')) {
        return false;
    }
    let file_name = rel.rsplit('/').next().unwrap_or(rel);
    if !include_globs.is_empty()
        && !include_globs
            .iter()
            .any(|pat| portal_glob_matches(pat, rel, file_name))
    {
        return false;
    }
    if exclude_globs
        .iter()
        .any(|pat| portal_glob_matches(pat, rel, file_name))
    {
        return false;
    }
    true
}

fn portal_glob_matches(pattern: &str, rel_path: &str, file_name: &str) -> bool {
    let trimmed = pattern.trim();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.contains(['/', '\\']) {
        let norm_pat = normalize_path_key(trimmed);
        glob_match_ci(&norm_pat, rel_path)
    } else {
        glob_match_ci(trimmed, file_name)
    }
}

/// Validates a [`TabSource`] configuration (portal paths/globs and rule nesting depth).
pub fn validate_tab_source(source: &TabSource) -> Result<(), CoreError> {
    match source {
        TabSource::Manual => Ok(()),
        TabSource::FolderPortal {
            root_path,
            include_globs,
            exclude_globs,
            ..
        } => {
            if root_path.trim().is_empty() {
                return Err(CoreError::Validation {
                    field: "tab.source.root_path",
                    reason: "folder portal root_path must not be empty".to_owned(),
                });
            }
            if include_globs
                .iter()
                .chain(exclude_globs.iter())
                .any(|g| g.trim().is_empty())
            {
                return Err(CoreError::Validation {
                    field: "tab.source.globs",
                    reason: "folder portal glob patterns must not be empty".to_owned(),
                });
            }
            Ok(())
        }
        TabSource::RuleBased { rules, .. } => {
            for rule in rules {
                validate_rule_depth(rule, 0)?;
            }
            Ok(())
        }
    }
}

fn validate_rule_depth(expr: &RuleExpr, depth: usize) -> Result<(), CoreError> {
    if depth > MAX_RULE_DEPTH {
        return Err(CoreError::Validation {
            field: "tab.source.rules",
            reason: format!("rule nesting depth exceeds maximum {MAX_RULE_DEPTH}"),
        });
    }
    match expr {
        RuleExpr::Extension(ext) if ext.trim().trim_start_matches('.').is_empty() => {
            Err(CoreError::Validation {
                field: "tab.source.rules",
                reason: "extension rule must not be empty".to_owned(),
            })
        }
        RuleExpr::Extensions(exts)
            if exts.is_empty()
                || exts
                    .iter()
                    .any(|ext| ext.trim().trim_start_matches('.').is_empty()) =>
        {
            Err(CoreError::Validation {
                field: "tab.source.rules",
                reason: "extensions rule must not be empty or contain empty extensions".to_owned(),
            })
        }
        RuleExpr::NameGlob(pat) if pat.trim().is_empty() => Err(CoreError::Validation {
            field: "tab.source.rules",
            reason: "name glob rule must not be empty".to_owned(),
        }),
        RuleExpr::All(list) | RuleExpr::Any(list) => {
            for sub in list {
                validate_rule_depth(sub, depth + 1)?;
            }
            Ok(())
        }
        RuleExpr::Not(inner) => validate_rule_depth(inner, depth + 1),
        _ => Ok(()),
    }
}

#[cfg(test)]
#[path = "rules_tests.rs"]
mod tests;

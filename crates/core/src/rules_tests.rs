use super::*;
use crate::items::{ItemAvailability, ItemMetadata};
use crate::model::{IconSourceKey, ItemId};

fn make_item(name: &str, path: &str, kind: ItemKind, meta: ItemMetadata) -> ItemRef {
    ItemRef {
        id: ItemId(1),
        source: IconSourceKey::Path(path.to_owned()),
        path: path.to_owned(),
        display_name: name.to_owned(),
        kind,
        availability: ItemAvailability::Available,
        metadata: meta,
        manual_order: 0,
    }
}

#[test]
fn glob_match_ci_handles_wildcards_unicode_and_backtracking() {
    assert!(glob_match_ci("*.png", "photo.PNG"));
    assert!(glob_match_ci("img_?.jpg", "IMG_1.jpg"));
    assert!(!glob_match_ci("img_?.jpg", "IMG_12.jpg"));
    assert!(glob_match_ci(
        "*report*2026*.pdf",
        "Q1_Report_Final_2026.PDF"
    ));
    assert!(glob_match_ci("***", ""));
    assert!(!glob_match_ci("?", ""));
    assert!(glob_match_ci("ملف_*.txt", "ملف_12.TXT"));
    assert!(glob_match_ci("ä*.txt", "ÄBC.txt"));
}

const CATEGORY_CASES: &[(&str, &str, ItemKind, ItemCategory)] = &[
    (
        "sunset",
        r"C:\Desktop\sunset.JPEG",
        ItemKind::File,
        ItemCategory::Image,
    ),
    (
        "sunset",
        r"C:\Desktop\sunset.JPEG",
        ItemKind::File,
        ItemCategory::File,
    ),
    (
        "clip.mkv",
        r"C:\Desktop\clip.mkv",
        ItemKind::File,
        ItemCategory::Video,
    ),
    (
        "track.flac",
        r"C:\Desktop\track.flac",
        ItemKind::File,
        ItemCategory::Audio,
    ),
    (
        "spec.pdf",
        r"C:\Desktop\spec.pdf",
        ItemKind::File,
        ItemCategory::Document,
    ),
    (
        "bundle.7z",
        r"C:\Desktop\bundle.7z",
        ItemKind::File,
        ItemCategory::Archive,
    ),
    (
        "setup.msi",
        r"C:\Desktop\setup.msi",
        ItemKind::File,
        ItemCategory::Executable,
    ),
    (
        "Code",
        r"C:\Desktop\Code.lnk",
        ItemKind::Shortcut,
        ItemCategory::Shortcut,
    ),
];

#[test]
fn item_extension_and_categories_cover_all_nine_categories() {
    let dotfile = make_item(
        ".gitignore",
        r"C:\repo\.gitignore",
        ItemKind::File,
        ItemMetadata::default(),
    );
    assert_eq!(item_extension(&dotfile), None);

    let folder = make_item(
        "Photos.png",
        r"C:\Desktop\Photos.png",
        ItemKind::Directory,
        ItemMetadata::default(),
    );
    assert_eq!(item_extension(&folder), None);
    assert!(item_matches_category(&folder, ItemCategory::Folder));
    assert!(!item_matches_category(&folder, ItemCategory::Image));

    for &(name, path, kind, cat) in CATEGORY_CASES {
        let item = make_item(name, path, kind, ItemMetadata::default());
        assert!(item_matches_category(&item, cat));
    }
}

#[test]
fn rule_evaluation_guards_zero_timestamps_and_depth_cap() {
    let ctx = RuleEvalContext {
        now_epoch_secs: 1_000_000,
    };
    let unset = make_item(
        "new.txt",
        r"C:\Desktop\new.txt",
        ItemKind::File,
        ItemMetadata::default(),
    );
    assert!(!evaluate_rule(
        &RuleExpr::Date {
            field: DateField::Modified,
            predicate: DatePredicate::BeforeEpochSecs(2_000_000),
        },
        &unset,
        ctx
    ));
    assert!(!evaluate_rule(
        &RuleExpr::Date {
            field: DateField::Created,
            predicate: DatePredicate::WithinLastDays(7),
        },
        &unset,
        ctx
    ));
    let mut deep = RuleExpr::Extension("md".into());
    for _ in 0..=MAX_RULE_DEPTH {
        deep = RuleExpr::Not(Box::new(deep));
    }
    assert!(!evaluate_rule(&deep, &unset, ctx));
    assert!(
        validate_tab_source(&TabSource::RuleBased {
            rules: vec![deep],
            match_all: true,
        })
        .is_err()
    );
}

#[test]
fn rule_evaluation_handles_dates_algebra_and_legacy_aliases() {
    let ctx = RuleEvalContext {
        now_epoch_secs: 1_000_000,
    };
    let dated = make_item(
        "notes.md",
        r"C:\Desktop\notes.md",
        ItemKind::File,
        ItemMetadata {
            size_bytes: 2048,
            created_epoch_secs: 990_000,
            modified_epoch_secs: 999_500,
            added_epoch_secs: 999_900,
            ..ItemMetadata::default()
        },
    );
    let expr = RuleExpr::All(vec![
        RuleExpr::Extensions(vec![".txt".into(), "md".into()]),
        RuleExpr::SizeAtLeast(1024),
        RuleExpr::SizeAtMost(4096),
        RuleExpr::ModifiedWithinSecs(1000),
        RuleExpr::Date {
            field: DateField::Added,
            predicate: DatePredicate::AfterEpochSecs(999_000),
        },
        RuleExpr::Not(Box::new(RuleExpr::Category(ItemCategory::Archive))),
    ]);
    assert!(evaluate_rule(&expr, &dated, ctx));
    assert!(evaluate_rule(&RuleExpr::All(Vec::new()), &dated, ctx));
    assert!(!evaluate_rule(&RuleExpr::Any(Vec::new()), &dated, ctx));
    assert!(!evaluate_tab_rules(&[], true, &dated, ctx));
    assert!(!evaluate_tab_rules(&[], false, &dated, ctx));

    let legacy_json = r#"{"And":[{"Or":[{"Extension":"md"}]},{"SizeAtLeast":10}]}"#;
    let decoded: RuleExpr = serde_json::from_str(legacy_json).expect("deserialize legacy And/Or");
    assert!(evaluate_rule(&decoded, &dated, ctx));
}

#[test]
fn folder_portal_matching_enforces_root_recursion_and_exclude_precedence() {
    let root = r"C:\Users\Demo\Pictures";
    let inc = vec!["*.png".into(), "*.jpg".into()];
    let exc = vec!["*_thumb.png".into(), "private/*".into()];

    assert!(!matches_folder_portal(root, false, &inc, &exc, root));
    assert!(matches_folder_portal(
        root,
        false,
        &inc,
        &exc,
        r"c:/users/demo/pictures/Vacation.PNG"
    ));
    assert!(!matches_folder_portal(
        root,
        false,
        &inc,
        &exc,
        r"C:\Users\Demo\Pictures\Sub\Vacation.png"
    ));
    assert!(matches_folder_portal(
        root,
        true,
        &inc,
        &exc,
        r"C:\Users\Demo\Pictures\Sub\Vacation.png"
    ));
    assert!(!matches_folder_portal(
        root,
        true,
        &inc,
        &exc,
        r"C:\Users\Demo\Pictures\Sub\photo_thumb.png"
    ));
    assert!(!matches_folder_portal(
        root,
        true,
        &inc,
        &exc,
        r"C:\Users\Demo\Pictures\private\secret.jpg"
    ));
    assert!(!matches_folder_portal(
        root,
        true,
        &inc,
        &exc,
        r"C:\Users\Demo\Pictures2\Vacation.png"
    ));
    // Root drive edge case.
    assert!(matches_folder_portal(
        r"C:\",
        false,
        &[],
        &[],
        r"C:\readme.txt"
    ));
}

#[test]
fn validate_tab_source_rejects_empty_extension_and_extensions_entries() {
    for bad in [
        RuleExpr::Extension(String::new()),
        RuleExpr::Extension(" . ".into()),
        RuleExpr::Extensions(Vec::new()),
        RuleExpr::Extensions(vec![String::new()]),
        RuleExpr::Extensions(vec!["png".into(), ".".into()]),
        RuleExpr::Extensions(vec!["  ".into()]),
    ] {
        assert!(
            validate_tab_source(&TabSource::RuleBased {
                rules: vec![bad],
                match_all: true,
            })
            .is_err()
        );
    }
    assert!(
        validate_tab_source(&TabSource::RuleBased {
            rules: vec![RuleExpr::Extensions(vec![".png".into(), "jpg".into()])],
            match_all: true,
        })
        .is_ok()
    );
}

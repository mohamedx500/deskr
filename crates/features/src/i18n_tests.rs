use std::collections::BTreeSet;

use deskr_ui_kit::LayoutDirection;

use super::{AR_TOML, EN_TOML, LocaleCatalog};

fn collect_keys(prefix: &str, val: &toml::Value, out: &mut BTreeSet<String>) {
    if let Some(tbl) = val.as_table() {
        for (k, v) in tbl {
            let path = if prefix.is_empty() {
                k.clone()
            } else {
                format!("{prefix}.{k}")
            };
            if v.is_table() {
                collect_keys(&path, v, out);
            } else {
                out.insert(path);
            }
        }
    }
}

fn collect_values(val: &toml::Value, out: &mut Vec<String>) {
    match val {
        toml::Value::String(s) => out.push(s.clone()),
        toml::Value::Table(tbl) => {
            for v in tbl.values() {
                collect_values(v, out);
            }
        }
        _ => {}
    }
}

#[test]
fn en_and_ar_have_exact_key_parity_and_restraint() {
    let en_val: toml::Value = toml::from_str(EN_TOML).expect("en.toml");
    let ar_val: toml::Value = toml::from_str(AR_TOML).expect("ar.toml");
    let mut en_keys = BTreeSet::new();
    let mut ar_keys = BTreeSet::new();
    collect_keys("", &en_val, &mut en_keys);
    collect_keys("", &ar_val, &mut ar_keys);
    assert_eq!(en_keys, ar_keys);

    let mut strings = Vec::new();
    collect_values(&en_val, &mut strings);
    collect_values(&ar_val, &mut strings);
    for s in &strings {
        assert!(!s.trim().is_empty());
        assert!(!s.contains('!'));
        let lower = s.to_ascii_lowercase();
        for (a, b) in [
            ("it", "op"),
            ("star", "dock"),
            ("fen", "ces"),
            ("wind", "hawk"),
            ("ap", "ple"),
            ("dynamic ", "island"),
        ] {
            let banned = format!("{a}{b}");
            assert!(!lower.contains(&banned), "banned term '{banned}' in '{s}'");
        }
        assert!(!s.chars().any(|c| (0x1F300..=0x1FAFF).contains(&(c as u32))));
    }

    let en = LocaleCatalog::for_locale("en");
    let ar = LocaleCatalog::for_locale("ar");
    assert_eq!(en.direction(), LayoutDirection::Ltr);
    assert_eq!(ar.direction(), LayoutDirection::Rtl);
    assert_eq!(en.widget_labels().clock_title, "Clock");
    assert_eq!(ar.widget_labels().clock_title, "الساعة");
}

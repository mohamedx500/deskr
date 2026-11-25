use super::*;
use crate::model::SortMode;

#[test]
fn icon_size_dip_and_validation_work_for_presets_and_custom() {
    assert_eq!(IconSize::Small.dip(), 32);
    assert_eq!(IconSize::Medium.dip(), 48);
    assert_eq!(IconSize::Large.dip(), 64);
    assert_eq!(IconSize::Custom(8).dip(), 16);
    assert_eq!(IconSize::Custom(256).dip(), 128);
    assert_eq!(IconSize::Custom(56).dip(), 56);

    assert!(IconSize::Custom(48).validate().is_ok());
    assert!(matches!(
        IconSize::Custom(8).validate(),
        Err(CoreError::Validation {
            field: "icon_size",
            ..
        })
    ));
}

#[test]
fn desktop_tab_round_trips_through_serde_json() {
    let tab = DesktopTab {
        id: TabId(10),
        name: "Pictures".to_owned(),
        source: TabSource::FolderPortal {
            root_path: r"C:\Users\demo\Pictures".to_owned(),
            recursive: false,
            include_globs: vec!["*.png".to_owned(), "*.jpg".to_owned()],
            exclude_globs: Vec::new(),
        },
        sort: TabSort {
            mode: SortMode::DateModified,
            descending: true,
        },
        view: ViewMode {
            kind: BoxViewKind::Grid,
            icon_size: IconSize::Large,
            show_names: true,
        },
        item_ids: vec![ItemId(1), ItemId(2)],
    };
    let json = serde_json::to_string(&tab).expect("serialize DesktopTab");
    let decoded: DesktopTab = serde_json::from_str(&json).expect("deserialize DesktopTab");
    assert_eq!(decoded, tab);
}

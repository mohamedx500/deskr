use super::*;

fn fid(vol: u64, id: u128) -> Option<FileObjectId> {
    Some(FileObjectId {
        volume_serial: vol,
        file_id_128: id,
    })
}

#[test]
fn filesystem_identity_survives_rename_via_file_id_and_rejects_dir_mismatch() {
    let stored = vec![
        ShellItemIdentity::filesystem(fid(1, 100), r"C:\Users\u\Desktop\notes.txt", false),
        ShellItemIdentity::filesystem(fid(1, 200), r"C:\Users\u\Desktop\Projects", true),
    ];
    let renamed = ShellItemIdentity::filesystem(
        fid(1, 100),
        r"C:\Users\u\Desktop\notes_renamed.txt",
        false,
    );
    assert_eq!(
        reconcile_shell_identity(&stored, &renamed, false),
        ShellIdentityMatch::ExactFileId(0)
    );

    // Same path as a directory but observed as a file must never conflate types.
    let wrong_kind = ShellItemIdentity::filesystem(None, r"C:\Users\u\Desktop\Projects", false);
    assert_eq!(
        reconcile_shell_identity(&stored, &wrong_kind, true),
        ShellIdentityMatch::NoMatch
    );
}

#[test]
fn shortcuts_distinguish_link_file_identity_from_shared_target_identity() {
    let shared_target_id = fid(1, 999);
    let stored = vec![
        ShellItemIdentity::Shortcut {
            link_file_id: fid(1, 10),
            link_path: r"C:\Users\u\Desktop\App Dev.lnk".into(),
            target_file_id: shared_target_id,
            target_path: Some(r"C:\Tools\app.exe".into()),
            arguments_hash_hex: Some("aaaa1111bbbb2222".into()),
        },
        ShellItemIdentity::Shortcut {
            link_file_id: fid(1, 11),
            link_path: r"C:\Users\u\Desktop\App Prod.lnk".into(),
            target_file_id: shared_target_id,
            target_path: Some(r"C:\Tools\app.exe".into()),
            arguments_hash_hex: Some("cccc3333dddd4444".into()),
        },
    ];

    // Renaming second shortcut still matches index 1 via link_file_id, never index 0.
    let renamed_prod = ShellItemIdentity::Shortcut {
        link_file_id: fid(1, 11),
        link_path: r"C:\Users\u\Desktop\App Production.lnk".into(),
        target_file_id: shared_target_id,
        target_path: Some(r"C:\Tools\app.exe".into()),
        arguments_hash_hex: Some("cccc3333dddd4444".into()),
    };
    assert_eq!(
        reconcile_shell_identity(&stored, &renamed_prod, false),
        ShellIdentityMatch::ExactShortcutLink(1)
    );
}

#[test]
fn virtual_shell_items_match_by_clsid_and_detect_ambiguity() {
    let stored = vec![
        ShellItemIdentity::virtual_shell("::{645FF040-5081-101B-9F08-00AA002F954E}"),
        ShellItemIdentity::virtual_shell("::{20D04FE0-3AEA-1069-A2D8-08002B30309D}"),
    ];
    let recycle_lower =
        ShellItemIdentity::virtual_shell("::{645ff040-5081-101b-9f08-00aa002f954e}");
    assert_eq!(
        reconcile_shell_identity(&stored, &recycle_lower, false),
        ShellIdentityMatch::ExactVirtual(0)
    );

    let duplicate = vec![
        ShellItemIdentity::virtual_shell("::{645FF040-5081-101B-9F08-00AA002F954E}"),
        ShellItemIdentity::virtual_shell("::{645ff040-5081-101b-9f08-00aa002f954e}"),
    ];
    assert_eq!(
        reconcile_shell_identity(&duplicate, &recycle_lower, false),
        ShellIdentityMatch::Ambiguous
    );
}

#[test]
fn save_by_replace_rebind_requires_explicit_opt_in_and_fat32_falls_back_by_path() {
    let stored = vec![ShellItemIdentity::filesystem(
        fid(1, 50),
        r"C:\Users\u\Desktop\doc.md",
        false,
    )];
    let replaced = ShellItemIdentity::filesystem(fid(1, 51), r"C:\Users\u\Desktop\doc.md", false);
    assert_eq!(
        reconcile_shell_identity(&stored, &replaced, false),
        ShellIdentityMatch::NoMatch
    );
    assert_eq!(
        reconcile_shell_identity(&stored, &replaced, true),
        ShellIdentityMatch::SafePathFallback(0)
    );

    let fat32_stored = vec![ShellItemIdentity::filesystem(
        None,
        r"E:\Desktop\report.pdf",
        false,
    )];
    let fat32_obs = ShellItemIdentity::filesystem(None, r"e:/desktop/REPORT.PDF", false);
    assert_eq!(
        reconcile_shell_identity(&fat32_stored, &fat32_obs, false),
        ShellIdentityMatch::SafePathFallback(0)
    );
}

#[test]
fn journaled_desktop_item_serializes_cleanly_without_pidl_blobs() {
    let entries = vec![
        JournaledDesktopItem {
            identity: ShellItemIdentity::virtual_shell("::{645FF040-5081-101B-9F08-00AA002F954E}"),
            display_name: "Recycle Bin".into(),
            original_pos_px: Some((24, 24)),
            monitor_id: Some("MON-1".into()),
            dpi: 144,
            hidden_in_box: Some(BoxId(3)),
        },
        JournaledDesktopItem {
            identity: ShellItemIdentity::filesystem(
                fid(0xABCD_1234, 0x1234_5678_9ABC_DEF0_FEDC_BA98_7654_3210),
                r"C:\Users\u\Desktop\report.pdf",
                false,
            ),
            display_name: "report.pdf".into(),
            original_pos_px: Some((120, 48)),
            monitor_id: Some("MON-1".into()),
            dpi: 96,
            hidden_in_box: None,
        },
        JournaledDesktopItem {
            identity: ShellItemIdentity::Shortcut {
                link_file_id: fid(0x9988_7766, u128::MAX),
                link_path: r"C:\Users\u\Desktop\App.lnk".into(),
                target_file_id: fid(0x9988_7766, 42),
                target_path: Some(r"C:\Program Files\App\app.exe".into()),
                arguments_hash_hex: Some("deadbeef".into()),
            },
            display_name: "App".into(),
            original_pos_px: Some((240, 48)),
            monitor_id: Some("MON-1".into()),
            dpi: 96,
            hidden_in_box: None,
        },
    ];
    let mut journal = crate::StateJournal::new(1, 1234, 1_700_000_000);
    journal.desktop_item_contexts = entries.clone();
    let json = serde_json::to_string_pretty(&journal).expect("serialize journal");
    assert!(json.contains("virtual_shell"));
    assert!(json.contains("645FF040-5081-101B-9F08-00AA002F954E"));
    let back: crate::StateJournal = serde_json::from_str(&json).expect("deserialize journal");
    assert_eq!(back.desktop_item_contexts, entries);
}

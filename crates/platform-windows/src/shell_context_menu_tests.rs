use std::path::Path;

use crate::reg_hkcu::{delete_tree, open_key_read, read_dword_val, read_string_val};

use super::{CMD_FLAG_SEPARATOR_BEFORE, DesktopContextMenuLabels, WindowsShellContextMenu};

fn sample_labels(toggle: &str) -> DesktopContextMenuLabels {
    DesktopContextMenuLabels {
        root: "Deskr".into(),
        create_box: "Create a Box".into(),
        toggle_boxes: toggle.into(),
        settings: "Settings".into(),
        restore_defaults: "Restore Windows defaults".into(),
    }
}

fn read_str(subkey: &str, name: &str) -> Option<String> {
    let key = open_key_read(subkey).ok().flatten()?;
    read_string_val(key.0, name).ok().flatten()
}

#[test]
fn hkcu_cascading_menu_registers_updates_and_cleans_up() {
    let pid = std::process::id();
    let shell_root = format!(r"Software\deskr_test_shell_menu_{pid}\Deskr");
    let state_root = format!(r"Software\deskr_test_shell_state_{pid}");
    let exe = Path::new(r"C:\Tools\deskr.exe");
    let icon = r"C:\Tools\deskr.ico,0";

    {
        let mut mgr = WindowsShellContextMenu::with_test_roots(&shell_root, &state_root);
        assert!(mgr.sync(exe, icon, &sample_labels("Hide Boxes")).is_ok());

        assert_eq!(read_str(&shell_root, "MUIVerb").as_deref(), Some("Deskr"));
        assert_eq!(read_str(&shell_root, "Icon").as_deref(), Some(icon));
        assert_eq!(read_str(&shell_root, "SubCommands").as_deref(), Some(""));
        assert_eq!(
            read_str(&format!(r"{shell_root}\shell\01_create_box\command"), "").as_deref(),
            Some(r#""C:\Tools\deskr.exe" --desktop-action create-box"#)
        );
        let restore_key = open_key_read(&format!(r"{shell_root}\shell\04_restore_defaults"))
            .ok()
            .flatten();
        assert_eq!(
            restore_key.and_then(|k| read_dword_val(k.0, "CommandFlags").ok().flatten()),
            Some(CMD_FLAG_SEPARATOR_BEFORE)
        );

        assert!(
            mgr.update_if_registered(exe, icon, &sample_labels("Show Boxes"))
                .is_ok()
        );
        assert_eq!(
            read_str(&format!(r"{shell_root}\shell\02_toggle_boxes"), "MUIVerb").as_deref(),
            Some("Show Boxes")
        );
    }

    assert!(open_key_read(&shell_root).ok().flatten().is_none());
    assert!(open_key_read(&state_root).ok().flatten().is_none());
    let _ = delete_tree(&format!(r"Software\deskr_test_shell_menu_{pid}"));
}

#[test]
fn update_if_registered_does_not_resurrect_menu_after_restore_defaults_cleanup() {
    let pid = std::process::id();
    let shell_root = format!(r"Software\deskr_test_shell_revert_{pid}\Deskr");
    let state_root = format!(r"Software\deskr_test_shell_revert_state_{pid}");
    let exe = Path::new(r"C:\Tools\deskr.exe");
    let icon = r"C:\Tools\deskr.ico,0";

    {
        let mut mgr = WindowsShellContextMenu::with_test_roots(&shell_root, &state_root);
        assert!(mgr.sync(exe, icon, &sample_labels("Hide Boxes")).is_ok());
        assert!(delete_tree(&shell_root).is_ok());
        assert!(delete_tree(&state_root).is_ok());

        assert!(
            mgr.update_if_registered(exe, icon, &sample_labels("Show Boxes"))
                .is_ok()
        );
        assert!(open_key_read(&shell_root).ok().flatten().is_none());
        assert!(open_key_read(&state_root).ok().flatten().is_none());
    }
    let _ = delete_tree(&format!(r"Software\deskr_test_shell_revert_{pid}"));
}

use super::*;

fn folder_hit(preferred_effect: DropEffect) -> DropTargetHit {
    DropTargetHit::BoxInsertion {
        box_id: BoxId(1),
        tab_id: TabId(1),
        insert_index: None,
        preferred_effect,
        is_virtual_box: false,
    }
}

fn virtual_hit(preferred_effect: DropEffect) -> DropTargetHit {
    DropTargetHit::BoxInsertion {
        box_id: BoxId(1),
        tab_id: TabId(2),
        insert_index: Some(0),
        preferred_effect,
        is_virtual_box: true,
    }
}

fn exe_hit() -> DropTargetHit {
    DropTargetHit::ExecutableTile {
        box_id: BoxId(1),
        tab_id: TabId(1),
        item_id: ItemId(42),
        target_path: PathBuf::from(r"C:\Windows\notepad.exe"),
    }
}

#[test]
fn negotiate_respects_modifiers_for_folder_portal() {
    let hit = folder_hit(DropEffect::Move);
    assert_eq!(
        negotiate_drop_effect(DropEffectMask::ALL, DragModifiers::default(), &hit),
        DropEffect::Move
    );
    assert_eq!(
        negotiate_drop_effect(
            DropEffectMask::ALL,
            DragModifiers {
                ctrl: true,
                ..Default::default()
            },
            &hit
        ),
        DropEffect::Copy
    );
    assert_eq!(
        negotiate_drop_effect(
            DropEffectMask::ALL,
            DragModifiers {
                alt: true,
                ..Default::default()
            },
            &hit
        ),
        DropEffect::Link
    );
    assert_eq!(
        negotiate_drop_effect(
            DropEffectMask::ALL,
            DragModifiers {
                ctrl: true,
                shift: true,
                ..Default::default()
            },
            &hit
        ),
        DropEffect::Link
    );
}

#[test]
fn negotiate_never_returns_move_for_executable_tile_or_virtual_box() {
    let shift_mods = DragModifiers {
        shift: true,
        ..Default::default()
    };
    let exe = exe_hit();
    assert_ne!(
        negotiate_drop_effect(DropEffectMask::ALL, shift_mods, &exe),
        DropEffect::Move
    );
    assert_eq!(
        negotiate_drop_effect(DropEffectMask::ALL, shift_mods, &exe),
        DropEffect::Copy
    );
    assert_eq!(
        negotiate_drop_effect(DropEffectMask::MOVE, shift_mods, &exe),
        DropEffect::None
    );

    let v_box = virtual_hit(DropEffect::Move);
    assert_ne!(
        negotiate_drop_effect(DropEffectMask::ALL, shift_mods, &v_box),
        DropEffect::Move
    );
    assert_eq!(
        negotiate_drop_effect(DropEffectMask::ALL, shift_mods, &v_box),
        DropEffect::Copy
    );
    assert_eq!(
        negotiate_drop_effect(DropEffectMask::MOVE, DragModifiers::default(), &v_box),
        DropEffect::None
    );
    assert_eq!(
        negotiate_drop_effect(
            DropEffectMask::ALL,
            DragModifiers::default(),
            &DropTargetHit::None
        ),
        DropEffect::None
    );
}

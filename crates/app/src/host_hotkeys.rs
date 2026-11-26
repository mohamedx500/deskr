//! Hotkey registration, dynamic chord matching, column estimation, and Control Center launch.
#![cfg(windows)]

use deskr_core::{BoxId, Config, HotkeyAction, HotkeyChord, RectDip, compute_item_slots};
use deskr_platform::{HotkeyHost, KeyModifiers, VirtualKey};
use deskr_platform_windows::desktop_attach::spawn_on_default_desktop;
use deskr_ui_kit::{LayoutDirection, box_content_rect};

use crate::host_input::HostInputContext;
use crate::host_input_actions::resolved_box_placement;

pub(crate) fn build_global_hotkey_bindings(config: &Config) -> Vec<(HotkeyAction, HotkeyChord)> {
    let mut bindings = Vec::new();
    for (action, raw) in [
        (HotkeyAction::ToggleBoxes, &config.hotkeys.toggle_boxes),
        (
            HotkeyAction::OpenControlCenter,
            &config.hotkeys.open_control_center,
        ),
        (
            HotkeyAction::QuickCreateBox,
            &config.hotkeys.quick_create_box,
        ),
    ] {
        if let Ok(chord) = HotkeyChord::parse(raw) {
            bindings.push((action, chord));
        }
    }
    if let Ok(chord) = HotkeyChord::parse(&config.hotkeys.quick_filter_focus)
        && (chord.modifiers.alt
            || chord.modifiers.win
            || (chord.modifiers.ctrl && chord.modifiers.shift))
    {
        bindings.push((HotkeyAction::QuickFilterFocus, chord));
    }
    bindings
}

pub(crate) fn register_configured_hotkeys(host: &mut dyn HotkeyHost, config: &Config) {
    let bindings = build_global_hotkey_bindings(config);
    let _ = host.register_hotkeys(&bindings);
}

pub(crate) fn matches_hotkey_chord(key: VirtualKey, mods: KeyModifiers, raw_chord: &str) -> bool {
    let Ok(chord) = HotkeyChord::parse(raw_chord) else {
        return false;
    };
    if chord.modifiers.win {
        return false;
    }
    if mods.ctrl != chord.modifiers.ctrl
        || mods.shift != chord.modifiers.shift
        || mods.alt != chord.modifiers.alt
    {
        return false;
    }
    let vk = match key {
        VirtualKey::FilterShortcut => Some(u32::from(b'F')),
        VirtualKey::Other(code) => Some(u32::from(code)),
        VirtualKey::Enter => Some(0x0D),
        VirtualKey::Escape => Some(0x1B),
        VirtualKey::Tab => Some(0x09),
        VirtualKey::Backspace => Some(0x08),
        VirtualKey::Delete => Some(0x2E),
        VirtualKey::F2 => Some(0x71),
        _ => None,
    };
    vk == Some(chord.vk)
}

pub(crate) fn estimate_cols(hctx: &HostInputContext<'_>, box_id: BoxId) -> usize {
    let Some(dbox) = hctx.doc.state().boxes.iter().find(|b| b.id == box_id) else {
        return 1;
    };
    let Some(tab) = dbox.tabs.iter().find(|t| t.id == dbox.active_tab) else {
        return 1;
    };
    let Some(pl) = resolved_box_placement(hctx.doc, hctx.monitors, box_id) else {
        return 1;
    };
    let inter = hctx.render.interactions.get(&box_id);
    let has_filter = inter.is_some_and(|i| !i.filter.query().is_empty() || i.filter_focused);
    let dir = hctx.render.catalog.direction();
    let ui_rect = box_content_rect(
        pl.rect_dip.width,
        pl.rect_dip.height,
        dbox.title_visibility,
        false,
        pl.rolled_up,
        dbox.tabs.len(),
        has_filter,
        dir,
    );
    let rect = RectDip::new(
        ui_rect.x,
        ui_rect.y,
        ui_rect.width,
        ui_rect.height.max(40.0),
    );
    let slots = compute_item_slots(
        rect,
        tab.item_ids.len().max(1),
        &tab.view,
        0.0,
        dir == LayoutDirection::Rtl,
    );
    let Some(first_y) = slots.first().map(|s| s.rect_dip.y) else {
        return 1;
    };
    slots
        .iter()
        .filter(|s| (s.rect_dip.y - first_y).abs() < 1.0)
        .count()
        .max(1)
}

pub(crate) fn spawn_control_center() {
    spawn_control_center_target(None, None);
}

pub(crate) fn spawn_control_center_target(tab: Option<&str>, box_id: Option<BoxId>) {
    if let Ok(exe) = std::env::current_exe() {
        let mut args = vec!["--center".to_owned()];
        if let Some(t) = tab {
            args.push("--tab".to_owned());
            args.push(t.to_owned());
        }
        if let Some(id) = box_id {
            args.push("--box".to_owned());
            args.push(id.0.to_string());
        }
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let _ = spawn_on_default_desktop(&exe, &refs);
    }
}

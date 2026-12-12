//! Full-canvas Start Menu folder layout & origin-anchored morph coordinator rules (Build 26200+).

use serde_json::Value;

use crate::shell_styles::{ShellElementSelector, ShellStyleRuleRaw};

fn mk_rule(
    id: &str,
    selector: ShellElementSelector,
    property: &str,
    value: Value,
) -> ShellStyleRuleRaw {
    ShellStyleRuleRaw {
        id: id.to_owned(),
        selector,
        property: property.to_owned(),
        value,
    }
}

fn folder_content_selector(anc: &[String]) -> ShellElementSelector {
    ShellElementSelector {
        type_name: Some("ContentControl".to_owned()),
        name: Some("ContentControl".to_owned()),
        parent_name: Some("Root".to_owned()),
        ancestor_types: anc.to_vec(),
        ..Default::default()
    }
}

/// Builds the full-canvas Start Menu folder layout & origin-anchored GPU morph rules for
/// `StartMenu.FolderModal` (Build 26200+):
/// - Hides Windows' clunky floating `Border[idx=1]` popup box
/// - Makes `LightDismissLayer` optically clear (`#01000000`) yet 100% hit-testable for click-anywhere dismiss
/// - Swaps `Grid#Root.RenderTransform` to a fresh identity `CompositeTransform` (zero double-scale)
/// - Expands `ContentControl` + `ContentPresenter` cleanly across the interior glass canvas
/// - Attaches the event-driven origin-anchored `FolderMorph` coordinator onto `StartFolderModal`.
#[must_use]
pub fn start_menu_folder_morph_rules() -> Vec<ShellStyleRuleRaw> {
    let anc = vec!["StartMenu.FolderModal".to_owned()];
    let cc = folder_content_selector(&anc);
    let cp = ShellElementSelector {
        type_name: Some("ContentPresenter".to_owned()),
        parent_name: Some("ContentControl".to_owned()),
        ancestor_types: anc.clone(),
        ..Default::default()
    };
    let mut rules = folder_modal_shell_rules(&anc);
    rules.extend(folder_canvas_layout_rules(&cc, &cp));
    rules.push(mk_rule(
        "sm_folder_morph_coord",
        ShellElementSelector {
            type_name: Some("StartMenu.FolderModal".to_owned()),
            name: Some("StartFolderModal".to_owned()),
            ..Default::default()
        },
        "FolderMorph",
        serde_json::json!({
            "kind": "folder_morph_animation",
            "full_canvas": true,
            "open_ms": 285,
            "close_ms": 255,
            "damping_ratio": 0.90,
            "recede_scale": 0.92,
            "scrim_only": false
        }),
    ));
    rules
}

fn folder_modal_shell_rules(anc: &[String]) -> Vec<ShellStyleRuleRaw> {
    vec![
        mk_rule(
            "sm_folder_morph_hide_box",
            ShellElementSelector {
                type_name: Some("Border".to_owned()),
                parent_name: Some("Root".to_owned()),
                ancestor_types: anc.to_vec(),
                child_index: Some(1),
                ..Default::default()
            },
            "Visibility",
            serde_json::json!({ "kind": "visibility", "value": "Collapsed" }),
        ),
        mk_rule(
            "sm_folder_morph_scrim_clear",
            ShellElementSelector {
                type_name: Some("Rectangle".to_owned()),
                name: Some("LightDismissLayer".to_owned()),
                ancestor_types: anc.to_vec(),
                ..Default::default()
            },
            "Fill",
            serde_json::json!({ "kind": "solid_color_brush", "color": "#01000000" }),
        ),
        mk_rule(
            "sm_folder_morph_root_rt",
            ShellElementSelector {
                type_name: Some("Grid".to_owned()),
                name: Some("Root".to_owned()),
                ancestor_types: anc.to_vec(),
                ..Default::default()
            },
            "RenderTransform",
            serde_json::json!({
                "kind": "raw",
                "type_name": "Windows.UI.Xaml.Media.CompositeTransform",
                "value": ""
            }),
        ),
    ]
}

fn folder_canvas_layout_rules(
    cc: &ShellElementSelector,
    cp: &ShellElementSelector,
) -> Vec<ShellStyleRuleRaw> {
    let mut rules: Vec<ShellStyleRuleRaw> = [
        ("sm_folder_morph_cc_row", "Grid.Row", 0),
        ("sm_folder_morph_cc_rspan", "Grid.RowSpan", 3),
        ("sm_folder_morph_cc_col", "Grid.Column", 0),
        ("sm_folder_morph_cc_cspan", "Grid.ColumnSpan", 3),
    ]
    .into_iter()
    .map(|(id, prop, val)| {
        mk_rule(
            id,
            cc.clone(),
            prop,
            serde_json::json!({ "kind": "int32", "value": val }),
        )
    })
    .collect();
    rules.extend([
        mk_rule(
            "sm_folder_morph_cc_ha",
            cc.clone(),
            "HorizontalAlignment",
            serde_json::json!({ "kind": "horizontal_alignment", "value": "Stretch" }),
        ),
        mk_rule(
            "sm_folder_morph_cc_va",
            cc.clone(),
            "VerticalAlignment",
            serde_json::json!({ "kind": "vertical_alignment", "value": "Top" }),
        ),
        mk_rule(
            "sm_folder_morph_cc_margin",
            cc.clone(),
            "Margin",
            serde_json::json!({ "kind": "thickness", "value": "28,-38,28,16" }),
        ),
        mk_rule(
            "sm_folder_morph_cp_ha",
            cp.clone(),
            "HorizontalAlignment",
            serde_json::json!({ "kind": "horizontal_alignment", "value": "Stretch" }),
        ),
        mk_rule(
            "sm_folder_morph_cp_va",
            cp.clone(),
            "VerticalAlignment",
            serde_json::json!({ "kind": "vertical_alignment", "value": "Top" }),
        ),
    ]);
    rules
}

/// Replaces preset floating-popup folder card & opaque scrim rules with our seamless full-canvas
/// origin-anchored morph rules (eliminating duplicate brush churn while keeping `folder_morph = false`
/// cleanly falling back to each preset's styled frosted folder card).
pub fn apply_start_menu_folder_morph_overrides(rules: &mut Vec<ShellStyleRuleRaw>) {
    rules.retain(|r| {
        let in_modal = r
            .selector
            .ancestor_types
            .iter()
            .any(|a| a == "StartMenu.FolderModal");
        if !in_modal {
            return true;
        }
        let is_scrim_fill =
            r.selector.name.as_deref() == Some("LightDismissLayer") && r.property == "Fill";
        let is_popup_box = r.selector.type_name.as_deref() == Some("Border")
            && r.selector.parent_name.as_deref() == Some("Root")
            && r.selector.child_index == Some(1);
        !(is_scrim_fill || is_popup_box)
    });
    rules.extend(start_menu_folder_morph_rules());
}

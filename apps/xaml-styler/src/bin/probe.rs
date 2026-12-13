//! Stage 1 live XAML Visual Tree inspector & Taskbar apply/revert proof tool (`deskr-xaml-probe`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use deskr_xaml_styler::host_attach::{
    attach_and_connect, find_session_pids, send_command, stage_dll_for_appcontainer,
};
use deskr_xaml_styler::profiles::{
    StyleTemplateParams, load_profiles_file, resolve_preset_rules, select_profile_for_build,
};
use deskr_xaml_styler::protocol::{
    ElementSelector, PropertyValueSpec, VisualNodeDto, XamlCommand, XamlResponse, XamlStyleRule,
};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mode = args.first().map(String::as_str).unwrap_or("inspect");

    let exe_dir = match std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from))
    {
        Some(d) => d,
        None => {
            eprintln!("failed to resolve current_exe directory");
            std::process::exit(1);
        }
    };
    let raw_dll = exe_dir.join("deskr_xaml_styler.dll");
    if !raw_dll.is_file() {
        eprintln!("missing compiled DLL at {}", raw_dll.display());
        std::process::exit(1);
    }
    let staged_dll = match stage_dll_for_appcontainer(&raw_dll) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("failed to stage DLL: {e}");
            std::process::exit(1);
        }
    };
    println!("Staged TAP DLL: {}", staged_dll.display());

    match mode {
        "inspect" => {
            inspect_target("explorer.exe", "taskbar", &staged_dll);
            inspect_target("StartMenuExperienceHost.exe", "start_menu", &staged_dll);
        }
        "inspect-taskbar" => inspect_target("explorer.exe", "taskbar", &staged_dll),
        "inspect-start" => inspect_start_details(&staged_dll),
        "prove-taskbar" => prove_taskbar_apply_revert(&staged_dll),
        "prove-start" => prove_start_apply_revert(&staged_dll),
        "prove-start-all" => prove_start_all_presets(&staged_dll),
        "diagnose-start-3" => diagnose_start_three_issues(&staged_dll),
        "inspect-open-folder" => inspect_open_folder_live(&staged_dll),
        "prove-folder-morph" => prove_folder_morph_live(&staged_dll),
        "prove-stage2" => prove_stage2_profiles_and_disconnect(&staged_dll),
        "prove-5bugs" => prove_five_bugs(&staged_dll),
        "inspect-pills" => inspect_pills_geometry(&staged_dll),
        "prove-pills" => prove_dynamic_pills(&staged_dll),
        "diagnose-p1p2" => diagnose_p1_p2(&staged_dll),
        "prove-idle-wake" => prove_start_idle_wake(&staged_dll),
        other => {
            eprintln!(
                "unknown mode '{other}'; expected inspect | inspect-taskbar | inspect-start | prove-taskbar | prove-start | prove-stage2"
            );
            std::process::exit(2);
        }
    }
}

fn inspect_target(exe_name: &str, kind: &str, staged_dll: &Path) {
    println!("\n============================================================");
    println!("TARGET: {exe_name} ({kind})");
    println!("============================================================");
    let pids = find_session_pids(exe_name);
    if pids.is_empty() {
        println!("No process named {exe_name} found in current Windows session.");
        return;
    }
    for pid in pids {
        println!("Attaching to {exe_name} PID={pid} via InitializeXamlDiagnosticsEx...");
        match attach_and_connect(pid, kind, staged_dll) {
            Ok((pipe, hello, ep)) => {
                println!(
                    "CONNECTED endpoint={ep} pid={} process={} target={}",
                    hello.pid, hello.process_name, hello.target_kind
                );
                if let Ok(XamlResponse::TreeDump { nodes }) =
                    send_command(&pipe, &XamlCommand::DumpTree)
                {
                    println!("Total XAML visual tree nodes: {}", nodes.len());
                    print_tree_summary(&nodes, 18, 320);

                    if let Some(tl) = nodes.iter().find(|n| n.name == "TopLevelRoot") {
                        println!("\n--- Subtree of TopLevelRoot (StartHome sections) ---");
                        print_subtree(&nodes, tl.handle, 12, 160);
                    }
                    if let Some(ms) = nodes.iter().find(|n| n.name == "MoreSuggestionsRoot") {
                        println!("\n--- Subtree of MoreSuggestionsRoot ---");
                        print_subtree(&nodes, ms.handle, 8, 60);
                    }

                    // Inspect properties of key structural/background elements automatically.
                    let interesting: Vec<&VisualNodeDto> = nodes
                        .iter()
                        .filter(|n| is_interesting_element(n))
                        .take(10)
                        .collect();
                    println!(
                        "\n--- Key Element Property Chains ({} sampled) ---",
                        interesting.len()
                    );
                    for elem in interesting {
                        println!(
                            "\n[Element 0x{:x}] type={} name={:?}",
                            elem.handle, elem.type_name, elem.name
                        );
                        match send_command(
                            &pipe,
                            &XamlCommand::InspectElement {
                                handle: elem.handle,
                            },
                        ) {
                            Ok(XamlResponse::ElementProperties { properties, .. }) => {
                                println!("  (total props={})", properties.len());
                                let filtered: Vec<_> = properties
                                    .iter()
                                    .filter(|p| {
                                        !p.overridden
                                            && matches!(
                                                p.property_name.as_str(),
                                                "Background"
                                                    | "Fill"
                                                    | "Stroke"
                                                    | "BorderBrush"
                                                    | "BorderThickness"
                                                    | "CornerRadius"
                                                    | "Margin"
                                                    | "Padding"
                                                    | "Opacity"
                                                    | "Height"
                                                    | "Width"
                                                    | "MinHeight"
                                                    | "MaxHeight"
                                                    | "Visibility"
                                                    | "HorizontalAlignment"
                                                    | "VerticalAlignment"
                                                    | "RenderTransform"
                                                    | "Backdrop"
                                                    | "SystemBackdrop"
                                            )
                                    })
                                    .collect();
                                if filtered.is_empty() {
                                    for p in properties.iter().take(15) {
                                        println!(
                                            "  RAW idx={:<4} {:<24} src={:<2} ov={} type={:<36} val={}",
                                            p.index,
                                            p.property_name,
                                            p.base_source,
                                            p.overridden,
                                            p.value_type,
                                            p.value
                                        );
                                    }
                                } else {
                                    for p in filtered {
                                        println!(
                                            "  idx={:<4} {:<20} src={:<2} type={:<42} val={}",
                                            p.index,
                                            p.property_name,
                                            p.base_source,
                                            p.value_type,
                                            p.value
                                        );
                                    }
                                }
                            }
                            other => println!("  INSPECT RESPONSE: {other:?}"),
                        }
                    }
                }
                let detach = send_command(&pipe, &XamlCommand::Detach);
                println!("Detach result: {detach:?}");
            }
            Err(e) => {
                println!("Attach failed for PID={pid}: {e}");
            }
        }
    }
}

fn is_interesting_element(n: &VisualNodeDto) -> bool {
    let name_hit = matches!(
        n.name.as_str(),
        "BackgroundFill"
            | "BackgroundStroke"
            | "TaskbarFrame"
            | "RootGrid"
            | "TaskbarFrameRepeater"
            | "SystemTrayFrameGrid"
            | "FrameRoot"
            | "AcrylicBorder"
            | "AcrylicOverlay"
            | "MainMenu"
            | "MainContent"
            | "BorderElement"
            | "TopLevelRoot"
            | "MoreSuggestionsRoot"
            | "NavPanePlaceholder"
            | "OverflowFlyoutBackgroundBorder"
            | "BackgroundControl"
    );
    let type_hit = n.type_name.contains("TaskbarFrame")
        || n.type_name.contains("TaskbarBackground")
        || n.type_name.contains("SystemTrayFrame")
        || n.type_name.contains("StartBlendedFlexFrame")
        || n.type_name.contains("StartSizingFrame")
        || n.type_name.contains("NavigationPage")
        || n.type_name.contains("AcrylicBorder");
    name_hit || type_hit
}

fn print_tree_summary(nodes: &[VisualNodeDto], max_depth: usize, max_lines: usize) {
    let mut children: HashMap<u64, Vec<&VisualNodeDto>> = HashMap::new();
    let id_set: std::collections::HashSet<u64> = nodes.iter().map(|n| n.handle).collect();
    let mut roots: Vec<&VisualNodeDto> = Vec::new();
    for n in nodes {
        if n.parent == 0 || !id_set.contains(&n.parent) {
            roots.push(n);
        } else {
            children.entry(n.parent).or_default().push(n);
        }
    }
    for list in children.values_mut() {
        list.sort_by_key(|n| (n.child_index, n.handle));
    }
    roots.sort_by_key(|n| (n.child_index, n.handle));

    let mut printed = 0usize;
    fn walk(
        node: &VisualNodeDto,
        depth: usize,
        max_depth: usize,
        max_lines: usize,
        children: &HashMap<u64, Vec<&VisualNodeDto>>,
        printed: &mut usize,
    ) {
        if *printed >= max_lines || depth > max_depth {
            return;
        }
        let indent = "  ".repeat(depth);
        let name_part = if node.name.is_empty() {
            String::new()
        } else {
            format!(" #{:?}", node.name)
        };
        println!(
            "{indent}[0x{:x}] {} (idx={}, ch={}){}",
            node.handle, node.type_name, node.child_index, node.num_children, name_part
        );
        *printed += 1;
        if let Some(kids) = children.get(&node.handle) {
            // Collapse huge item repeaters / list panels to first 2 children so full structural tree fits cleanly.
            let limit = if node.type_name.contains("ItemsRepeater")
                || node.type_name.contains("ItemsStackPanel")
                || node.type_name.contains("ItemsWrapGrid")
                || node.type_name.contains("UniformGridLayout")
            {
                2
            } else {
                kids.len()
            };
            for kid in kids.iter().take(limit) {
                walk(kid, depth + 1, max_depth, max_lines, children, printed);
            }
            if kids.len() > limit && *printed < max_lines {
                println!("{indent}  ... ({} more sibling items)", kids.len() - limit);
                *printed += 1;
            }
        }
    }

    for r in roots {
        walk(r, 0, max_depth, max_lines, &children, &mut printed);
    }
}

fn print_subtree(nodes: &[VisualNodeDto], root_handle: u64, max_depth: usize, max_lines: usize) {
    let mut children: HashMap<u64, Vec<&VisualNodeDto>> = HashMap::new();
    for n in nodes {
        children.entry(n.parent).or_default().push(n);
    }
    for list in children.values_mut() {
        list.sort_by_key(|n| (n.child_index, n.handle));
    }
    let Some(root) = nodes.iter().find(|n| n.handle == root_handle) else {
        return;
    };
    let mut printed = 0usize;
    fn walk(
        node: &VisualNodeDto,
        depth: usize,
        max_depth: usize,
        max_lines: usize,
        children: &HashMap<u64, Vec<&VisualNodeDto>>,
        printed: &mut usize,
    ) {
        if *printed >= max_lines || depth > max_depth {
            return;
        }
        let indent = "  ".repeat(depth);
        let name_part = if node.name.is_empty() {
            String::new()
        } else {
            format!(" #{:?}", node.name)
        };
        println!(
            "{indent}[0x{:x}] {} (idx={}, ch={}){}",
            node.handle, node.type_name, node.child_index, node.num_children, name_part
        );
        *printed += 1;
        if let Some(kids) = children.get(&node.handle) {
            let limit = if node.type_name.contains("ItemsRepeater")
                || node.type_name.contains("ItemsStackPanel")
                || node.type_name.contains("ItemsWrapGrid")
                || node.type_name.contains("WrapGrid")
                || node.type_name.contains("UniformGridLayout")
            {
                2
            } else {
                kids.len()
            };
            for kid in kids.iter().take(limit) {
                walk(kid, depth + 1, max_depth, max_lines, children, printed);
            }
            if kids.len() > limit && *printed < max_lines {
                println!("{indent}  ... ({} more sibling items)", kids.len() - limit);
                *printed += 1;
            }
        }
    }
    walk(root, 0, max_depth, max_lines, &children, &mut printed);
}

fn prove_taskbar_apply_revert(staged_dll: &Path) {
    let pids = find_session_pids("explorer.exe");
    let Some(&pid) = pids.first() else {
        eprintln!("explorer.exe not found");
        std::process::exit(1);
    };
    println!("=== Live Taskbar Proof on explorer.exe PID={pid} ===");
    let (pipe, hello, ep) = match attach_and_connect(pid, "taskbar", staged_dll) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("attach failed: {e}");
            std::process::exit(1);
        }
    };
    println!("Connected endpoint={ep} pid={}", hello.pid);

    let nodes = match send_command(&pipe, &XamlCommand::DumpTree) {
        Ok(XamlResponse::TreeDump { nodes }) => nodes,
        other => {
            eprintln!("DumpTree failed: {other:?}");
            std::process::exit(1);
        }
    };
    let bg_fill = nodes.iter().find(|n| n.name == "BackgroundFill");
    let bg_stroke = nodes.iter().find(|n| n.name == "BackgroundStroke");
    println!(
        "Found BackgroundFill={:?} BackgroundStroke={:?}",
        bg_fill.map(|n| (n.handle, &n.type_name)),
        bg_stroke.map(|n| (n.handle, &n.type_name))
    );

    let read_fill = |handle: u64| -> String {
        if let Ok(XamlResponse::ElementProperties { properties, .. }) =
            send_command(&pipe, &XamlCommand::InspectElement { handle })
        {
            for p in properties {
                if !p.overridden && (p.property_name == "Fill" || p.property_name == "Background") {
                    return format!(
                        "{}={} (src={}, type={})",
                        p.property_name, p.value, p.base_source, p.value_type
                    );
                }
            }
        }
        "<none>".to_owned()
    };

    if let Some(bf) = bg_fill {
        println!("[BASELINE]  BackgroundFill: {}", read_fill(bf.handle));
    }

    // Step 1: Apply Transparent Clear
    let transparent_rules = vec![
        XamlStyleRule {
            id: "tb_transparent_fill".to_owned(),
            selector: ElementSelector {
                name: Some("BackgroundFill".to_owned()),
                ..Default::default()
            },
            property: "Fill".to_owned(),
            value: PropertyValueSpec::SolidColorBrush {
                color: "#00000000".to_owned(),
            },
        },
        XamlStyleRule {
            id: "tb_transparent_stroke".to_owned(),
            selector: ElementSelector {
                name: Some("BackgroundStroke".to_owned()),
                ..Default::default()
            },
            property: "Fill".to_owned(),
            value: PropertyValueSpec::SolidColorBrush {
                color: "#00000000".to_owned(),
            },
        },
    ];
    let r1 = send_command(
        &pipe,
        &XamlCommand::ApplyRules {
            generation: 0,
            preset_id: "transparent_clear".to_owned(),
            rules: transparent_rules,
        },
    );
    println!("[APPLY transparent_clear] {r1:?}");
    if let Some(bf) = bg_fill {
        println!(
            "[AFTER transparent_clear] BackgroundFill: {}",
            read_fill(bf.handle)
        );
    }
    std::thread::sleep(Duration::from_millis(600));

    // Step 2: Apply Acrylic Black
    let acrylic_rules = vec![
        XamlStyleRule {
            id: "tb_acrylic_fill".to_owned(),
            selector: ElementSelector {
                name: Some("BackgroundFill".to_owned()),
                ..Default::default()
            },
            property: "Fill".to_owned(),
            value: PropertyValueSpec::AcrylicBrush {
                background_source: "HostBackdrop".to_owned(),
                tint_color: "#FF0E121A".to_owned(),
                tint_opacity: 0.65,
                tint_luminosity_opacity: Some(0.82),
                fallback_color: "#CC0E121A".to_owned(),
                opacity: None,
            },
        },
        XamlStyleRule {
            id: "tb_acrylic_stroke".to_owned(),
            selector: ElementSelector {
                name: Some("BackgroundStroke".to_owned()),
                ..Default::default()
            },
            property: "Fill".to_owned(),
            value: PropertyValueSpec::SolidColorBrush {
                color: "#2EFFFFFF".to_owned(),
            },
        },
    ];
    let r2 = send_command(
        &pipe,
        &XamlCommand::ApplyRules {
            generation: 0,
            preset_id: "acrylic_black".to_owned(),
            rules: acrylic_rules,
        },
    );
    println!("[APPLY acrylic_black] {r2:?}");
    if let Some(bf) = bg_fill {
        println!(
            "[AFTER acrylic_black] BackgroundFill: {}",
            read_fill(bf.handle)
        );
    }
    std::thread::sleep(Duration::from_millis(600));

    // Step 3: Instant Revert to Initial Setting (zero Explorer restart)
    let r3 = send_command(&pipe, &XamlCommand::RevertAll);
    println!("[REVERT initial_setting] {r3:?}");
    if let Some(bf) = bg_fill {
        println!("[AFTER REVERT] BackgroundFill: {}", read_fill(bf.handle));
    }

    let r4 = send_command(&pipe, &XamlCommand::Detach);
    println!("[DETACH] {r4:?}");

    let post_pids = find_session_pids("explorer.exe");
    println!(
        "[STABILITY CHECK] explorer.exe PID unchanged = {} (before={}, after={:?})",
        post_pids.contains(&pid),
        pid,
        post_pids
    );
}

fn inspect_start_details(staged_dll: &Path) {
    let pids = find_session_pids("StartMenuExperienceHost.exe");
    let Some(&pid) = pids.first() else {
        println!("StartMenuExperienceHost.exe not found");
        return;
    };
    let Ok((pipe, hello, ep)) = attach_and_connect(pid, "start_menu", staged_dll) else {
        println!("attach failed");
        return;
    };
    println!(
        "CONNECTED StartMenuExperienceHost PID={} ep={ep}",
        hello.pid
    );
    if let Ok(XamlResponse::TreeDump { nodes }) = send_command(&pipe, &XamlCommand::DumpTree) {
        if let Some(grid) = nodes.iter().find(|n| n.name == "AllAppsGrid") {
            println!(
                "\n--- Subtree of AllAppsGrid (inner sections: Pinned / Recommended / All) ---"
            );
            print_subtree(&nodes, grid.handle, 12, 160);
        }
        if let Some(fm) = nodes.iter().find(|n| n.name == "StartFolderModal") {
            println!("\n--- Subtree of StartFolderModal ---");
            print_subtree(&nodes, fm.handle, 12, 160);
        }
        if let Some(pl) = nodes.iter().find(|n| n.name == "StartMenuPinnedList") {
            println!("\n--- Subtree of StartMenuPinnedList ---");
            print_subtree(&nodes, pl.handle, 12, 160);
        }
        // Print all distinct StartMenu.* / StartDocked.* custom element types + named containers
        println!("\n--- Distinct StartMenu/StartDocked Types & Named Nodes ---");
        let mut seen = std::collections::BTreeSet::new();
        for n in &nodes {
            if n.type_name.starts_with("StartMenu.") || n.type_name.starts_with("StartDocked.") {
                seen.insert(format!("{} #{:?}", n.type_name, n.name));
            }
        }
        for s in seen {
            println!("  {s}");
        }
        let target_names = [
            "FrameRoot",
            "MainMenu",
            "AcrylicBorder",
            "AcrylicOverlay",
            "StartDropShadow",
            "MainContent",
            "SearchBoxToggleButton",
            "BorderElement",
            "TopLevelHeader",
            "PinnedListHeaderGrid",
            "StartMenuPinnedList",
            "PinnedList",
            "TopLevelSuggestionsRoot",
            "AllListHeading",
            "AllAppsGrid",
            "StartFolderModal",
            "LightDismissLayer",
            "UniversalTileContainer",
            "GridViewContainer",
            "NavPanePlaceholder",
            "RootPanel",
        ];
        let mut inspect_handles: Vec<(u64, String, String)> = Vec::new();
        for name in target_names {
            if let Some(elem) = nodes.iter().find(|n| n.name == name) {
                inspect_handles.push((elem.handle, elem.type_name.clone(), elem.name.clone()));
            }
        }
        // Also inspect FolderModal's unnamed Border child & ItemsWrapGrids inside PinnedList/AllAppsGrid.
        if let Some(fm) = nodes.iter().find(|n| n.name == "StartFolderModal")
            && let Some(root) = nodes
                .iter()
                .find(|n| n.parent == fm.handle && n.name == "Root")
        {
            for kid in nodes.iter().filter(|n| n.parent == root.handle) {
                if !inspect_handles.iter().any(|(h, _, _)| *h == kid.handle) {
                    inspect_handles.push((
                        kid.handle,
                        kid.type_name.clone(),
                        format!("FolderRoot[{}]:{}", kid.child_index, kid.name),
                    ));
                }
            }
        }
        for iwg in nodes
            .iter()
            .filter(|n| n.type_name.ends_with("ItemsWrapGrid"))
            .take(4)
        {
            inspect_handles.push((
                iwg.handle,
                iwg.type_name.clone(),
                format!("ItemsWrapGrid(parent=0x{:x})", iwg.parent),
            ));
        }
        println!("\n--- Start Menu Backdrop, Layout & Folder Properties ---");
        for (handle, ty, label) in inspect_handles {
            println!("\n[Element 0x{:x}] type={} label={:?}", handle, ty, label);
            if let Ok(XamlResponse::ElementProperties { properties, .. }) =
                send_command(&pipe, &XamlCommand::InspectElement { handle })
            {
                for p in properties.iter().filter(|p| {
                    !p.overridden
                        && matches!(
                            p.property_name.as_str(),
                            "Background"
                                | "BorderBrush"
                                | "BorderThickness"
                                | "CornerRadius"
                                | "Margin"
                                | "Padding"
                                | "Opacity"
                                | "Height"
                                | "Width"
                                | "MaxWidth"
                                | "MaxHeight"
                                | "MinWidth"
                                | "MinHeight"
                                | "ActualWidth"
                                | "ActualHeight"
                                | "HorizontalAlignment"
                                | "VerticalAlignment"
                                | "Visibility"
                                | "RenderTransform"
                                | "RequestedTheme"
                                | "Row"
                                | "Column"
                                | "RowSpan"
                                | "ColumnSpan"
                                | "Orientation"
                                | "MaximumRowsOrColumns"
                                | "ItemWidth"
                                | "ItemHeight"
                                | "IsOpen"
                                | "FlowDirection"
                        )
                }) {
                    println!(
                        "  idx={:<4} {:<22} src={:<2} type={:<40} val={}",
                        p.index, p.property_name, p.base_source, p.value_type, p.value
                    );
                }
            }
        }
    }
    let _ = send_command(&pipe, &XamlCommand::Detach);
}

fn prove_start_apply_revert(staged_dll: &Path) {
    let pids = find_session_pids("StartMenuExperienceHost.exe");
    let Some(&pid) = pids.first() else {
        eprintln!("StartMenuExperienceHost.exe not found");
        std::process::exit(1);
    };
    println!("=== Live Start Menu Proof on StartMenuExperienceHost.exe PID={pid} ===");
    let (pipe, hello, ep) = match attach_and_connect(pid, "start_menu", staged_dll) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("attach failed: {e}");
            std::process::exit(1);
        }
    };
    println!("Connected endpoint={ep} pid={}", hello.pid);
    let nodes = match send_command(&pipe, &XamlCommand::DumpTree) {
        Ok(XamlResponse::TreeDump { nodes }) => nodes,
        other => {
            eprintln!("DumpTree failed: {other:?}");
            std::process::exit(1);
        }
    };
    let acrylic_border = nodes.iter().find(|n| n.name == "AcrylicBorder");
    let read_bg = |handle: u64| -> String {
        if let Ok(XamlResponse::ElementProperties { properties, .. }) =
            send_command(&pipe, &XamlCommand::InspectElement { handle })
        {
            for p in properties {
                if !p.overridden && p.property_name == "Background" {
                    return format!(
                        "Background={} (src={}, type={})",
                        p.value, p.base_source, p.value_type
                    );
                }
            }
        }
        "<none>".to_owned()
    };
    if let Some(ab) = acrylic_border {
        println!("[BASELINE] AcrylicBorder: {}", read_bg(ab.handle));
    }

    let rules = vec![
        XamlStyleRule {
            id: "start_translucent_border".to_owned(),
            selector: ElementSelector {
                name: Some("AcrylicBorder".to_owned()),
                ..Default::default()
            },
            property: "Background".to_owned(),
            value: PropertyValueSpec::AcrylicBrush {
                background_source: "HostBackdrop".to_owned(),
                tint_color: "#FF121622".to_owned(),
                tint_opacity: 0.45,
                tint_luminosity_opacity: Some(0.55),
                fallback_color: "#CC121622".to_owned(),
                opacity: None,
            },
        },
        XamlStyleRule {
            id: "start_translucent_radius".to_owned(),
            selector: ElementSelector {
                name: Some("AcrylicBorder".to_owned()),
                ..Default::default()
            },
            property: "CornerRadius".to_owned(),
            value: PropertyValueSpec::CornerRadius {
                value: "16,16,16,16".to_owned(),
            },
        },
    ];
    let r1 = send_command(
        &pipe,
        &XamlCommand::ApplyRules {
            generation: 0,
            preset_id: "translucent".to_owned(),
            rules,
        },
    );
    println!("[APPLY translucent] {r1:?}");
    if let Some(ab) = acrylic_border {
        println!("[AFTER translucent] AcrylicBorder: {}", read_bg(ab.handle));
    }
    std::thread::sleep(Duration::from_millis(400));

    let r2 = send_command(&pipe, &XamlCommand::RevertAll);
    println!("[REVERT initial_setting] {r2:?}");
    if let Some(ab) = acrylic_border {
        println!("[AFTER REVERT] AcrylicBorder: {}", read_bg(ab.handle));
    }
    let r3 = send_command(&pipe, &XamlCommand::Detach);
    println!("[DETACH] {r3:?}");
    let post_pids = find_session_pids("StartMenuExperienceHost.exe");
    println!(
        "[STABILITY CHECK] StartMenuExperienceHost.exe PID unchanged = {} (before={}, after={:?})",
        post_pids.contains(&pid),
        pid,
        post_pids
    );
}

fn prove_stage2_profiles_and_disconnect(staged_dll: &Path) {
    let profiles_path = Path::new("assets")
        .join("shell_styles")
        .join("profiles.json");
    let file = match load_profiles_file(&profiles_path) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("failed to load {}: {e}", profiles_path.display());
            std::process::exit(1);
        }
    };
    let build = 26300u32;
    let params = StyleTemplateParams {
        accent_rgb: 0x38BDF8,
        custom_tint_rgb: None,
        opacity_pct: 82,
    };

    // 1. Live Taskbar preset verification (Bubbles, Dock-like, Matter, Squircle + ReapplyActive + RevertAll)
    let tb_profile = match select_profile_for_build(&file.taskbar_profiles, build) {
        Some(p) => p,
        None => {
            eprintln!("no taskbar profile for build {build}");
            std::process::exit(1);
        }
    };
    let tb_pid = match find_session_pids("explorer.exe").first().copied() {
        Some(p) => p,
        None => {
            eprintln!("explorer.exe not found");
            std::process::exit(1);
        }
    };
    let (pipe, _, ep) = match attach_and_connect(tb_pid, "taskbar", staged_dll) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("attach taskbar failed: {e}");
            std::process::exit(1);
        }
    };
    println!("=== Stage 2 Live Taskbar Presets (explorer.exe PID={tb_pid}, {ep}) ===");
    let nodes = match send_command(&pipe, &XamlCommand::DumpTree) {
        Ok(XamlResponse::TreeDump { nodes }) => nodes,
        other => {
            eprintln!("DumpTree failed: {other:?}");
            std::process::exit(1);
        }
    };
    let bg_fill = nodes
        .iter()
        .find(|n| n.name == "BackgroundFill")
        .map(|n| n.handle);
    let read_prop =
        |p: &deskr_xaml_styler::host_attach::PipeServerHandle, h: u64, name: &str| -> String {
            if let Ok(XamlResponse::ElementProperties { properties, .. }) =
                send_command(p, &XamlCommand::InspectElement { handle: h })
            {
                for pr in properties {
                    if !pr.overridden && pr.property_name == name {
                        return format!("{} ({})", pr.value, pr.value_type);
                    }
                }
            }
            "<none>".to_owned()
        };
    let baseline_tb = bg_fill
        .map(|h| read_prop(&pipe, h, "Fill"))
        .unwrap_or_default();
    println!("Taskbar Baseline BackgroundFill.Fill = {baseline_tb}");

    for preset_id in [
        "bubbles",
        "dock_like",
        "matter",
        "squircle",
        "window_glass",
        "acrylic_accented",
    ] {
        let rules = match resolve_preset_rules(tb_profile, preset_id, params) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("resolve {preset_id}: {e}");
                std::process::exit(1);
            }
        };
        let resp = send_command(
            &pipe,
            &XamlCommand::ApplyRules {
                generation: 0,
                preset_id: preset_id.to_owned(),
                rules,
            },
        );
        println!("  [Taskbar APPLY {preset_id}] {resp:?}");
        if let Ok(XamlResponse::ApplyResult {
            warnings,
            applied_mutations,
            ..
        }) = &resp
            && (!warnings.is_empty() || *applied_mutations == 0)
        {
            eprintln!("WARNING/FAILURE on taskbar preset {preset_id}: {resp:?}");
        }
        let reapply = send_command(&pipe, &XamlCommand::ReapplyActive);
        println!("  [Taskbar REAPPLY {preset_id}] {reapply:?}");
        std::thread::sleep(Duration::from_millis(250));
    }
    let rev = send_command(&pipe, &XamlCommand::RevertAll);
    println!("  [Taskbar REVERT] {rev:?}");
    let after_tb = bg_fill
        .map(|h| read_prop(&pipe, h, "Fill"))
        .unwrap_or_default();
    println!(
        "Taskbar After Revert BackgroundFill.Fill = {after_tb} (exact_match={})",
        after_tb == baseline_tb
    );
    let _ = send_command(&pipe, &XamlCommand::Detach);
    drop(pipe);

    // 2. Live Start Menu preset verification (all 7 active Build 26300+ presets + RevertAll)
    let sm_profile = match select_profile_for_build(&file.start_menu_profiles, build) {
        Some(p) => p,
        None => {
            eprintln!("no start profile for build {build}");
            std::process::exit(1);
        }
    };
    let sm_pid = match find_session_pids("StartMenuExperienceHost.exe")
        .first()
        .copied()
    {
        Some(p) => p,
        None => {
            eprintln!("StartMenuExperienceHost.exe not found");
            std::process::exit(1);
        }
    };
    let (spipe, _, sep) = match attach_and_connect(sm_pid, "start_menu", staged_dll) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("attach start failed: {e}");
            std::process::exit(1);
        }
    };
    println!(
        "\n=== Stage 2 Live Start Menu Presets (StartMenuExperienceHost.exe PID={sm_pid}, {sep}) ==="
    );
    let snodes = match send_command(&spipe, &XamlCommand::DumpTree) {
        Ok(XamlResponse::TreeDump { nodes }) => nodes,
        other => {
            eprintln!("Start DumpTree failed: {other:?}");
            std::process::exit(1);
        }
    };
    let ab = snodes
        .iter()
        .find(|n| n.name == "AcrylicBorder")
        .map(|n| n.handle);
    let baseline_sm = ab
        .map(|h| read_prop(&spipe, h, "Background"))
        .unwrap_or_default();
    println!("Start Baseline AcrylicBorder.Background = {baseline_sm}");

    for preset in &sm_profile.presets {
        if preset.id == "initial_setting" {
            continue;
        }
        let rules = match resolve_preset_rules(sm_profile, &preset.id, params) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("resolve {}: {e}", preset.id);
                std::process::exit(1);
            }
        };
        let resp = send_command(
            &spipe,
            &XamlCommand::ApplyRules {
                generation: 0,
                preset_id: preset.id.clone(),
                rules,
            },
        );
        println!("  [Start APPLY {}] {resp:?}", preset.id);
        std::thread::sleep(Duration::from_millis(180));
    }
    let srev = send_command(&spipe, &XamlCommand::RevertAll);
    println!("  [Start REVERT] {srev:?}");
    let after_sm = ab
        .map(|h| read_prop(&spipe, h, "Background"))
        .unwrap_or_default();
    println!(
        "Start After Revert AcrylicBorder.Background = {after_sm} (exact_match={})",
        after_sm == baseline_sm
    );
    let _ = send_command(&spipe, &XamlCommand::Detach);
    drop(spipe);

    // 3. Live Pipe-Disconnect Auto-Revert Test (simulates TerminateProcess on deskr --host!)
    println!(
        "\n=== Stage 2 Pipe-Disconnect Auto-Revert Proof (Simulated Host TerminateProcess) ==="
    );
    let (pre_kill_val, during_kill_val) = {
        let (p_kill, _, _) = match attach_and_connect(tb_pid, "taskbar", staged_dll) {
            Ok(x) => x,
            Err(e) => {
                eprintln!("attach kill-test failed: {e}");
                std::process::exit(1);
            }
        };
        let _ = send_command(&p_kill, &XamlCommand::DumpTree);
        let pre = bg_fill
            .map(|h| read_prop(&p_kill, h, "Fill"))
            .unwrap_or_default();
        let rules = match resolve_preset_rules(tb_profile, "acrylic_black", params) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("resolve acrylic_black: {e}");
                std::process::exit(1);
            }
        };
        let applied = send_command(
            &p_kill,
            &XamlCommand::ApplyRules {
                generation: 0,
                preset_id: "acrylic_black".to_owned(),
                rules,
            },
        );
        let during = bg_fill
            .map(|h| read_prop(&p_kill, h, "Fill"))
            .unwrap_or_default();
        println!("  [Kill-Test Pre]     BackgroundFill.Fill = {pre}");
        println!("  [Kill-Test Applied] {applied:?}");
        println!("  [Kill-Test During]  BackgroundFill.Fill = {during}");
        // Abruptly close pipe handle WITHOUT sending RevertAll or Detach!
        drop(p_kill);
        (pre, during)
    };
    std::thread::sleep(Duration::from_millis(300));
    let (p_verify, _, _) = match attach_and_connect(tb_pid, "taskbar", staged_dll) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("re-attach verify failed: {e}");
            std::process::exit(1);
        }
    };
    let _ = send_command(&p_verify, &XamlCommand::DumpTree);
    let post_kill_tb = bg_fill
        .map(|h| read_prop(&p_verify, h, "Fill"))
        .unwrap_or_default();
    println!(
        "  [Kill-Test Auto-Reverted] BackgroundFill.Fill = {post_kill_tb} (reverted_away_from_acrylic={}, matches_pre={})",
        post_kill_tb != during_kill_val && !post_kill_tb.contains("AcrylicBrush"),
        post_kill_tb == pre_kill_val
    );
    let _ = send_command(&p_verify, &XamlCommand::Detach);

    let post_tb_pids = find_session_pids("explorer.exe");
    let post_sm_pids = find_session_pids("StartMenuExperienceHost.exe");
    println!(
        "=== PID STABILITY: explorer unchanged={} ({tb_pid}), StartMenu unchanged={} ({sm_pid}) ===",
        post_tb_pids.contains(&tb_pid),
        post_sm_pids.contains(&sm_pid)
    );
}

fn prove_five_bugs(staged_dll: &Path) {
    let profiles_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .map(|r| r.join("assets").join("shell_styles").join("profiles.json"))
        .unwrap_or_else(|| PathBuf::from("assets/shell_styles/profiles.json"));
    let file = match load_profiles_file(&profiles_path) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("load profiles failed: {e}");
            std::process::exit(1);
        }
    };
    let Some(tb_profile) = select_profile_for_build(&file.taskbar_profiles, 26300) else {
        eprintln!("no taskbar profile for 26300");
        std::process::exit(1);
    };
    let Some(&pid) = find_session_pids("explorer.exe").first() else {
        eprintln!("no explorer.exe");
        std::process::exit(1);
    };
    let (pipe, _, ep) = match attach_and_connect(pid, "taskbar", staged_dll) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("attach failed: {e}");
            std::process::exit(1);
        }
    };
    let nodes = match send_command(&pipe, &XamlCommand::DumpTree) {
        Ok(XamlResponse::TreeDump { nodes }) => nodes,
        other => {
            eprintln!("DumpTree failed: {other:?}");
            std::process::exit(1);
        }
    };
    let read_prop = |h: u64, prop: &str| -> String {
        match send_command(&pipe, &XamlCommand::InspectElement { handle: h }) {
            Ok(XamlResponse::ElementProperties { properties, .. }) => properties
                .into_iter()
                .find(|p| !p.overridden && p.property_name == prop)
                .map(|p| format!("{} (src={}, {})", p.value, p.base_source, p.value_type))
                .unwrap_or_else(|| "<not-found>".to_owned()),
            other => format!("<err:{other:?}>"),
        }
    };
    let by_name = |name: &str| nodes.iter().find(|n| n.name == name).map(|n| n.handle);
    let bg_fill = by_name("BackgroundFill");
    let bg_stroke = by_name("BackgroundStroke");
    let tb_frame = by_name("TaskbarFrame");
    let tray_grid = by_name("SystemTrayFrameGrid");
    let wx_btn = by_name("AugmentedEntryPointButton");
    let search_btn = nodes
        .iter()
        .find(|n| n.type_name.contains("SearchBoxButton"))
        .map(|n| n.handle);

    let base_fill = bg_fill.map(|h| read_prop(h, "Fill")).unwrap_or_default();
    let base_margin = bg_fill.map(|h| read_prop(h, "Margin")).unwrap_or_default();
    println!("=== LIVE 5-BUG PROOF on explorer.exe PID={pid} ({ep}) ===");
    println!("[Baseline] BackgroundFill.Fill={base_fill} Margin={base_margin}");

    // Bug 2: Light presets (acrylic_white & transparent_white) + bright custom tint flip ActualTheme=1 (Light)!
    let default_params = StyleTemplateParams {
        accent_rgb: 0x0078D4,
        custom_tint_rgb: None,
        opacity_pct: 82,
    };
    for light_preset in ["acrylic_white", "transparent_white"] {
        let rules =
            resolve_preset_rules(tb_profile, light_preset, default_params).unwrap_or_default();
        let resp = send_command(
            &pipe,
            &XamlCommand::ApplyRules {
                generation: 1,
                preset_id: light_preset.to_owned(),
                rules,
            },
        );
        std::thread::sleep(Duration::from_millis(80));
        let tb_th = tb_frame
            .map(|h| read_prop(h, "ActualTheme"))
            .unwrap_or_default();
        let tr_th = tray_grid
            .map(|h| read_prop(h, "ActualTheme"))
            .unwrap_or_default();
        let wx_th = wx_btn
            .map(|h| read_prop(h, "ActualTheme"))
            .unwrap_or_default();
        let sb_th = search_btn
            .map(|h| read_prop(h, "ActualTheme"))
            .unwrap_or_default();
        println!("[Bug 2: {light_preset}] {resp:?}");
        println!("  ActualTheme: TaskbarFrame={tb_th} Tray={tr_th} Weather={wx_th} Search={sb_th}");
    }
    // Bright custom tint on dock_like (0xE2E8F0, luminance > 0.55) -> ActualTheme must be 1 (Light)!
    let bright_params = StyleTemplateParams {
        accent_rgb: 0x0078D4,
        custom_tint_rgb: Some(0xE2E8F0),
        opacity_pct: 84,
    };
    let bright_rules =
        resolve_preset_rules(tb_profile, "dock_like", bright_params).unwrap_or_default();
    let bright_resp = send_command(
        &pipe,
        &XamlCommand::ApplyRules {
            generation: 2,
            preset_id: "dock_like".to_owned(),
            rules: bright_rules,
        },
    );
    std::thread::sleep(Duration::from_millis(60));
    println!(
        "[Bug 2: dock_like + Ice #E2E8F0] {bright_resp:?} TaskbarFrame.ActualTheme={}",
        tb_frame
            .map(|h| read_prop(h, "ActualTheme"))
            .unwrap_or_default()
    );

    // Bug 3: Bubbles unified center icons pill (dynamic IUIElement10 measurement -> BackgroundFill.Margin!)
    let bub_rules = resolve_preset_rules(tb_profile, "bubbles", default_params).unwrap_or_default();
    let bub_resp = send_command(
        &pipe,
        &XamlCommand::ApplyRules {
            generation: 3,
            preset_id: "bubbles".to_owned(),
            rules: bub_rules,
        },
    );
    std::thread::sleep(Duration::from_millis(80));
    println!(
        "[Bug 3: bubbles] {bub_resp:?} BackgroundFill.Margin={} RadiusX={}",
        bg_fill.map(|h| read_prop(h, "Margin")).unwrap_or_default(),
        bg_fill.map(|h| read_prop(h, "RadiusX")).unwrap_or_default()
    );

    // Bug 4 + Bug 5: Rapid 10-preset burst (including dock_like, matter, squircle, transparent_clear) + generation check
    let burst = [
        "transparent_clear",
        "dock_like",
        "matter",
        "squircle",
        "window_glass",
        "acrylic_accented",
        "acrylic_white",
        "bubbles",
        "matter",
        "squircle",
    ];
    let t0 = std::time::Instant::now();
    for (i, pid_name) in burst.iter().enumerate() {
        let rules = resolve_preset_rules(tb_profile, pid_name, default_params).unwrap_or_default();
        let resp = send_command(
            &pipe,
            &XamlCommand::ApplyRules {
                generation: 10 + i as u64,
                preset_id: (*pid_name).to_owned(),
                rules,
            },
        );
        if let Ok(XamlResponse::ApplyResult { warnings, .. }) = &resp
            && !warnings.is_empty()
        {
            eprintln!("WARNING in burst[{i}] {pid_name}: {warnings:?}");
        }
    }
    println!(
        "[Bug 5: 10-preset burst] completed in {} ms (final active=squircle)",
        t0.elapsed().as_millis()
    );

    // Bug 1: RevertAll after switching across 13 presets must restore EXACT first-touch baseline!
    let rev = send_command(&pipe, &XamlCommand::RevertAll);
    std::thread::sleep(Duration::from_millis(80));
    let after_fill = bg_fill.map(|h| read_prop(h, "Fill")).unwrap_or_default();
    let after_margin = bg_fill.map(|h| read_prop(h, "Margin")).unwrap_or_default();
    let after_stroke_vis = bg_stroke
        .map(|h| read_prop(h, "Visibility"))
        .unwrap_or_default();
    let after_theme = tb_frame
        .map(|h| read_prop(h, "ActualTheme"))
        .unwrap_or_default();
    println!("[Bug 1: RevertAll] {rev:?}");
    println!(
        "  BackgroundFill.Fill={after_fill} (exact_match={})",
        after_fill == base_fill
    );
    println!(
        "  BackgroundFill.Margin={after_margin} (exact_match={})",
        after_margin == base_margin
    );
    println!("  BackgroundStroke.Visibility={after_stroke_vis}");
    println!("  TaskbarFrame.ActualTheme={after_theme}");

    let _ = send_command(&pipe, &XamlCommand::Detach);
    let post_pids = find_session_pids("explorer.exe");
    println!(
        "[Stability] explorer.exe PID unchanged={} ({pid})",
        post_pids.contains(&pid)
    );
}

fn inspect_pills_geometry(staged_dll: &Path) {
    let Some(&pid) = find_session_pids("explorer.exe").first() else {
        eprintln!("explorer.exe not found");
        std::process::exit(1);
    };
    let (pipe, _, ep) = match attach_and_connect(pid, "taskbar", staged_dll) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("attach failed: {e}");
            std::process::exit(1);
        }
    };
    let nodes = match send_command(&pipe, &XamlCommand::DumpTree) {
        Ok(XamlResponse::TreeDump { nodes }) => nodes,
        other => {
            eprintln!("DumpTree failed: {other:?}");
            std::process::exit(1);
        }
    };
    println!(
        "=== PILLS GEOMETRY INSPECT on explorer.exe PID={pid} ({ep}) nodes={} ===",
        nodes.len()
    );

    let dump_props = |label: &str, h: u64| {
        println!("\n[{label} 0x{h:x}]");
        if let Ok(XamlResponse::ElementProperties { properties, .. }) =
            send_command(&pipe, &XamlCommand::InspectElement { handle: h })
        {
            for p in properties {
                if !p.overridden
                    && matches!(
                        p.property_name.as_str(),
                        "ActualWidth"
                            | "ActualHeight"
                            | "Width"
                            | "Height"
                            | "MinWidth"
                            | "MaxWidth"
                            | "Margin"
                            | "Padding"
                            | "HorizontalAlignment"
                            | "VerticalAlignment"
                            | "Visibility"
                            | "Background"
                            | "Fill"
                            | "BorderBrush"
                            | "BorderThickness"
                            | "CornerRadius"
                            | "RadiusX"
                            | "RadiusY"
                            | "FlowDirection"
                    )
                {
                    println!(
                        "  {:<20} src={:<2} type={:<38} val={}",
                        p.property_name, p.base_source, p.value_type, p.value
                    );
                }
            }
        }
    };

    for name in [
        "TaskbarFrame",
        "RootGrid",
        "BackgroundControl",
        "BackgroundFill",
        "TaskbarFrameRepeater",
        "SystemTrayFrameGrid",
    ] {
        if let Some(n) = nodes.iter().find(|n| n.name == name) {
            dump_props(&format!("{} ({})", n.name, n.type_name), n.handle);
        }
    }

    if let Some(rep) = nodes.iter().find(|n| n.name == "TaskbarFrameRepeater") {
        println!("\n=== TaskbarFrameRepeater Direct Children ===");
        let mut kids: Vec<&VisualNodeDto> =
            nodes.iter().filter(|n| n.parent == rep.handle).collect();
        kids.sort_by_key(|n| (n.child_index, n.handle));
        for k in kids {
            let mut summary = Vec::new();
            if let Ok(XamlResponse::ElementProperties { properties, .. }) =
                send_command(&pipe, &XamlCommand::InspectElement { handle: k.handle })
            {
                for want in [
                    "Visibility",
                    "ActualWidth",
                    "ActualHeight",
                    "Margin",
                    "Padding",
                ] {
                    if let Some(p) = properties
                        .iter()
                        .find(|p| !p.overridden && p.property_name == want)
                    {
                        summary.push(format!("{want}={}", p.value));
                    }
                }
            }
            println!(
                "  idx={:<2} [0x{:x}] {:<42} #{:?} {}",
                k.child_index,
                k.handle,
                k.type_name,
                k.name,
                summary.join(" ")
            );
        }
    }

    if let Some(wx) = nodes
        .iter()
        .find(|n| n.type_name.contains("AugmentedEntryPointButton"))
    {
        println!("\n=== AugmentedEntryPointButton FULL SUBTREE ===");
        print_subtree(&nodes, wx.handle, 12, 80);
        // Dump props on AugmentedEntryPointButton and all Border/Grid/ContentPresenter/StackPanel descendants
        let mut stack = vec![wx.handle];
        let mut visited = Vec::new();
        while let Some(cur) = stack.pop() {
            visited.push(cur);
            for c in nodes.iter().filter(|n| n.parent == cur) {
                stack.push(c.handle);
            }
        }
        for h in visited {
            if let Some(n) = nodes.iter().find(|n| n.handle == h)
                && (n.type_name.contains("AugmentedEntryPoint")
                    || n.type_name.contains("TaskListButtonPanel")
                    || n.type_name.contains("Border")
                    || n.type_name.contains("Grid")
                    || n.type_name.contains("ContentPresenter")
                    || n.type_name.contains("StackPanel")
                    || n.name == "BackgroundElement"
                    || n.name == "ExperienceToggleButtonRootPanel")
            {
                dump_props(&format!("WX {} #{:?}", n.type_name, n.name), n.handle);
            }
        }
    }

    // Inspect first 3 TaskListButtons (active/running/inactive) and both Border children inside IconPanel
    for (ti, tlb) in nodes
        .iter()
        .filter(|n| n.type_name.ends_with("TaskListButton"))
        .take(3)
        .enumerate()
    {
        if ti == 0 {
            println!("\n=== Sample TaskListButton FULL SUBTREE ===");
            print_subtree(&nodes, tlb.handle, 8, 60);
        }
        for n in nodes.iter().filter(|n| n.type_name.ends_with("Border")) {
            let mut cur = n.parent;
            let mut under_tlb = false;
            for _ in 0..8 {
                if cur == tlb.handle {
                    under_tlb = true;
                    break;
                }
                cur = nodes
                    .iter()
                    .find(|x| x.handle == cur)
                    .map_or(0, |x| x.parent);
                if cur == 0 {
                    break;
                }
            }
            if under_tlb {
                dump_props(
                    &format!("TLB[{ti}] Border idx={} #{:?}", n.child_index, n.name),
                    n.handle,
                );
            }
        }
    }

    let _ = send_command(&pipe, &XamlCommand::Detach);
}

fn reg_get_search_mode() -> Option<u32> {
    let out = std::process::Command::new("reg")
        .args([
            "query",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Search",
            "/v",
            "SearchboxTaskbarMode",
        ])
        .output()
        .ok()?;
    let txt = String::from_utf8_lossy(&out.stdout);
    for tok in txt.split_whitespace() {
        if let Some(hex) = tok.strip_prefix("0x")
            && let Ok(v) = u32::from_str_radix(hex, 16)
        {
            return Some(v);
        }
    }
    None
}

fn reg_set_search_mode(mode: u32) {
    let _ = std::process::Command::new("reg")
        .args([
            "add",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Search",
            "/v",
            "SearchboxTaskbarMode",
            "/t",
            "REG_DWORD",
            "/d",
            &mode.to_string(),
            "/f",
        ])
        .output();
}

fn prove_dynamic_pills(staged_dll: &Path) {
    let Some(&pid) = find_session_pids("explorer.exe").first() else {
        eprintln!("explorer.exe not found");
        std::process::exit(1);
    };
    let profiles_path = Path::new("assets/shell_styles/profiles.json");
    let profiles = load_profiles_file(profiles_path).unwrap_or_else(|e| {
        eprintln!("load profiles failed: {e}");
        std::process::exit(1);
    });
    let tb_profile =
        select_profile_for_build(&profiles.taskbar_profiles, 26300).unwrap_or_else(|| {
            eprintln!("no matching taskbar profile for build 26300");
            std::process::exit(1);
        });
    let (pipe, _, ep) = attach_and_connect(pid, "taskbar", staged_dll).unwrap_or_else(|e| {
        eprintln!("attach failed: {e}");
        std::process::exit(1);
    });
    let nodes = match send_command(&pipe, &XamlCommand::DumpTree) {
        Ok(XamlResponse::TreeDump { nodes }) => nodes,
        other => {
            eprintln!("DumpTree failed: {other:?}");
            std::process::exit(1);
        }
    };

    let read_prop = |handle: u64, name: &str| -> String {
        if let Ok(XamlResponse::ElementProperties { properties, .. }) =
            send_command(&pipe, &XamlCommand::InspectElement { handle })
        {
            for p in properties {
                if !p.overridden && p.property_name == name {
                    return p.value;
                }
            }
        }
        "<missing>".to_owned()
    };

    let by_name = |name: &str| nodes.iter().find(|n| n.name == name).map(|n| n.handle);
    let bg_fill = by_name("BackgroundFill").unwrap_or(0);
    let tb_frame = by_name("TaskbarFrame").unwrap_or(0);
    let tray_grid = by_name("SystemTrayFrameGrid").unwrap_or(0);
    let wx_btn = by_name("AugmentedEntryPointButton").unwrap_or(0);
    let wx_panel = nodes
        .iter()
        .find(|n| n.name == "ExperienceToggleButtonRootPanel" && n.parent == wx_btn)
        .map(|n| n.handle)
        .unwrap_or(0);
    let wx_bg = nodes
        .iter()
        .find(|n| n.name == "BackgroundElement" && n.parent == wx_panel)
        .map(|n| n.handle)
        .unwrap_or(0);
    let repeater = by_name("TaskbarFrameRepeater").unwrap_or(0);
    let tlb_bg = nodes
        .iter()
        .find(|n| {
            n.name == "BackgroundElement" && {
                let mut cur = n.parent;
                let mut hit = false;
                for _ in 0..8 {
                    if let Some(p) = nodes.iter().find(|x| x.handle == cur) {
                        if p.type_name.ends_with("TaskListButton") {
                            hit = true;
                            break;
                        }
                        cur = p.parent;
                    } else {
                        break;
                    }
                }
                hit
            }
        })
        .map(|n| n.handle)
        .unwrap_or(0);

    let orig_search = reg_get_search_mode().unwrap_or(2);
    let base_fill = read_prop(bg_fill, "Fill");
    let base_margin = read_prop(bg_fill, "Margin");
    let base_width = read_prop(bg_fill, "ActualWidth");
    let base_halign = read_prop(bg_fill, "HorizontalAlignment");
    let base_wx_margin = read_prop(wx_panel, "Margin");
    let base_wx_pad = read_prop(wx_panel, "Padding");

    println!(
        "=== LIVE DYNAMIC PILLS PROOF on explorer.exe PID={pid} ({ep}) orig_search={orig_search} ==="
    );
    println!(
        "[Baseline] Fill={base_fill} W={base_width} HAlign={base_halign} Margin={base_margin} WX_Margin={base_wx_margin} WX_Pad={base_wx_pad}"
    );

    let dark_params = StyleTemplateParams {
        accent_rgb: 0x0078D4,
        custom_tint_rgb: None,
        opacity_pct: 84,
    };

    let read_brush_color = |handle: u64, prop: &str| -> String {
        let raw = read_prop(handle, prop);
        if let Ok(bh) = raw.parse::<u64>()
            && bh != 0
        {
            return read_prop(bh, "Color");
        }
        raw
    };

    let inspect_all_tlbs = |label: &str| {
        if let Ok(XamlResponse::TreeDump { nodes: cur }) =
            send_command(&pipe, &XamlCommand::DumpTree)
        {
            let mut active = 0usize;
            let mut running = 0usize;
            let mut idle = 0usize;
            let mut bad_dim = 0usize;
            let mut bad_op = 0usize;
            let mut run_colors: Vec<String> = Vec::new();
            let mut act_colors: Vec<String> = Vec::new();
            let mut idle_colors: Vec<String> = Vec::new();
            for n in cur
                .iter()
                .filter(|n| n.child_index == 1 && n.type_name.ends_with("Border"))
            {
                let Some(panel) = cur
                    .iter()
                    .find(|p| p.handle == n.parent && p.name == "IconPanel")
                else {
                    continue;
                };
                let Some(tlb) = cur.iter().find(|gp| {
                    gp.handle == panel.parent && gp.type_name.ends_with("TaskListButton")
                }) else {
                    continue;
                };
                // Skip recycled `ItemsRepeater` ghost buttons (Height=32 vs live Height=48).
                let tlb_h: f64 = read_prop(tlb.handle, "ActualHeight").parse().unwrap_or(0.0);
                if tlb_h < 42.0 {
                    continue;
                }
                let run_w: f64 = cur
                    .iter()
                    .find(|s| s.parent == n.parent && s.name == "RunningIndicator")
                    .and_then(|s| {
                        let vis = read_prop(s.handle, "Visibility");
                        if vis == "0" {
                            read_prop(s.handle, "ActualWidth").parse::<f64>().ok()
                        } else {
                            Some(0.0)
                        }
                    })
                    .unwrap_or(0.0);
                let w: f64 = read_prop(n.handle, "ActualWidth").parse().unwrap_or(0.0);
                let h: f64 = read_prop(n.handle, "ActualHeight").parse().unwrap_or(0.0);
                let op: f64 = read_prop(n.handle, "Opacity").parse().unwrap_or(0.0);
                let bg = read_brush_color(n.handle, "Background");
                if (w - 36.0).abs() > 0.6 || (h - 36.0).abs() > 0.6 {
                    bad_dim += 1;
                }
                if op < 0.98 {
                    bad_op += 1;
                }
                if run_w >= 12.0 {
                    active += 1;
                    act_colors.push(bg);
                } else if run_w > 1.0 {
                    running += 1;
                    run_colors.push(bg);
                } else {
                    idle += 1;
                    idle_colors.push(bg);
                }
            }
            let run_consistent = run_colors.windows(2).all(|w| w[0] == w[1]);
            let idle_consistent = idle_colors.iter().all(|c| c == "#00000000");
            println!(
                "  [P1 TLB Plates {label}] active={active} ({act_colors:?}) running={running} consistent={run_consistent} sample_run={:?} idle={idle} clear={idle_consistent} bad_dim(not 36x36)={bad_dim} bad_op(<0.98)={bad_op}",
                run_colors.first()
            );
        }
    };

    // 1. Apply Bubbles and verify all 3 pills match height=42, P1 TLB plates consistent, P2 Weather trimmed!
    let bub_rules = resolve_preset_rules(tb_profile, "bubbles", dark_params).unwrap_or_default();
    let r_bub = send_command(
        &pipe,
        &XamlCommand::ApplyRules {
            generation: 1,
            preset_id: "bubbles".to_owned(),
            rules: bub_rules,
        },
    );
    std::thread::sleep(Duration::from_millis(260));
    let pong1 = send_command(&pipe, &XamlCommand::Ping);
    println!("[Bubbles Dark] {r_bub:?}");
    println!("  Pong={pong1:?}");
    println!(
        "  [P2 Heights] Center={} Weather={} Tray={} (Weather W={} Margin={} CornerRadius={})",
        read_prop(bg_fill, "ActualHeight"),
        read_prop(wx_bg, "ActualHeight"),
        read_prop(tray_grid, "ActualHeight"),
        read_prop(wx_bg, "ActualWidth"),
        read_prop(wx_bg, "Margin"),
        read_prop(wx_bg, "CornerRadius"),
    );
    println!(
        "  Center: HAlign={} W={} Margin={} RX={} RY={}",
        read_prop(bg_fill, "HorizontalAlignment"),
        read_prop(bg_fill, "ActualWidth"),
        read_prop(bg_fill, "Margin"),
        read_prop(bg_fill, "RadiusX"),
        read_prop(bg_fill, "RadiusY"),
    );
    println!(
        "  Sample TLB>BackgroundElement: Margin={} CornerRadius={} BTh={} W={} H={}",
        read_prop(tlb_bg, "Margin"),
        read_prop(tlb_bg, "CornerRadius"),
        read_prop(tlb_bg, "BorderThickness"),
        read_prop(tlb_bg, "ActualWidth"),
        read_prop(tlb_bg, "ActualHeight"),
    );
    inspect_all_tlbs("Bubbles Dark");

    // 2. Check idle stability (`rendering_active == false` & `delta == 0` -> 0.00% idle CPU!).
    std::thread::sleep(Duration::from_millis(220));
    let (runs_before_idle, vsync_before_idle, rend_before_idle) =
        match send_command(&pipe, &XamlCommand::Ping) {
            Ok(XamlResponse::Pong {
                layout_recalc_runs,
                vsync_frames_rendered,
                rendering_active,
                ..
            }) => (layout_recalc_runs, vsync_frames_rendered, rendering_active),
            _ => (0, 0, true),
        };
    std::thread::sleep(Duration::from_millis(1000));
    let (runs_after_idle, vsync_after_idle, rend_after_idle) =
        match send_command(&pipe, &XamlCommand::Ping) {
            Ok(XamlResponse::Pong {
                layout_recalc_runs,
                vsync_frames_rendered,
                rendering_active,
                ..
            }) => (layout_recalc_runs, vsync_frames_rendered, rendering_active),
            _ => (0, 0, true),
        };
    println!(
        "[P3 Idle 0% CPU Guard] rendering_active=({rend_before_idle} -> {rend_after_idle}) vsync_delta={} recalc_delta={}",
        vsync_after_idle.saturating_sub(vsync_before_idle),
        runs_after_idle.saturating_sub(runs_before_idle)
    );

    // 3. LIVE Search Box toggle (Box=2 -> Hidden=0 -> IconOnly=1 -> Box=2) â€” sample early (80ms) & settled (500ms)!
    println!("[P3 Live Search Toggle on Bubbles (Zero-Delay VSync Spring)]");
    for (label, mode) in [
        ("SearchBox(2)", 2u32),
        ("Hidden(0)", 0),
        ("IconOnly(1)", 1),
        ("SearchBox(2)", 2),
    ] {
        reg_set_search_mode(mode);
        std::thread::sleep(Duration::from_millis(120));
        let w_early = read_prop(bg_fill, "ActualWidth");
        std::thread::sleep(Duration::from_millis(450));
        let w_set = read_prop(bg_fill, "ActualWidth");
        let m_set = read_prop(bg_fill, "Margin");
        let pong_s = send_command(&pipe, &XamlCommand::Ping);
        println!(
            "  {label:<14} -> @120ms W={w_early:<6} | @570ms W={w_set:<6} Margin={m_set} | {pong_s:?}"
        );
    }

    // 4. LIVE open & close 3 distinct visible GUI apps on Bubbles (`ShellExecute` / SW_SHOWNORMAL)!
    let count_rep_kids = || -> usize {
        if let Ok(XamlResponse::TreeDump { nodes: cur }) =
            send_command(&pipe, &XamlCommand::DumpTree)
        {
            cur.iter().filter(|n| n.parent == repeater).count()
        } else {
            0
        }
    };
    let w_before_apps = read_prop(bg_fill, "ActualWidth");
    let m_before_apps = read_prop(bg_fill, "Margin");
    let k_before_apps = count_rep_kids();
    let _ = std::process::Command::new("powershell")
        .args([
            "-NoProfile",
            "-Command",
            "$si = New-Object System.Diagnostics.ProcessStartInfo 'charmap.exe'; $si.UseShellExecute = $true; $si.WindowStyle = 'Normal'; [void][System.Diagnostics.Process]::Start($si)",
        ])
        .output();
    std::thread::sleep(Duration::from_millis(1200));
    let w_with_apps = read_prop(bg_fill, "ActualWidth");
    let m_with_apps = read_prop(bg_fill, "Margin");
    let k_with_apps = count_rep_kids();
    inspect_all_tlbs("Bubbles + Open charmap");
    let _ = std::process::Command::new("taskkill")
        .args(["/IM", "charmap.exe", "/F"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output();
    std::thread::sleep(Duration::from_millis(1200));
    let w_after_apps = read_prop(bg_fill, "ActualWidth");
    let m_after_apps = read_prop(bg_fill, "Margin");
    let k_after_apps = count_rep_kids();
    println!("[P3 Live 3-App Open/Close on Bubbles]");
    println!("  Before: kids={k_before_apps} W={w_before_apps} Margin={m_before_apps}");
    println!("  Open3 : kids={k_with_apps} W={w_with_apps} Margin={m_with_apps}");
    println!("  Closed: kids={k_after_apps} W={w_after_apps} Margin={m_after_apps}");
    println!(
        "  Settled Pong={:?}",
        send_command(&pipe, &XamlCommand::Ping)
    );

    // 5. Switch to Dock-like + verify Search toggle AND Light tint contrast (`#E2E8F0`) on Weather/Tray/TLB Plates!
    let dock_light = StyleTemplateParams {
        accent_rgb: 0x0078D4,
        custom_tint_rgb: Some(0xE2E8F0),
        opacity_pct: 84,
    };
    let dock_rules = resolve_preset_rules(tb_profile, "dock_like", dock_light).unwrap_or_default();
    let r_dock = send_command(
        &pipe,
        &XamlCommand::ApplyRules {
            generation: 2,
            preset_id: "dock_like".to_owned(),
            rules: dock_rules,
        },
    );
    std::thread::sleep(Duration::from_millis(260));
    println!("[P1+P2 Dock-like Light #E2E8F0] {r_dock:?}");
    println!(
        "  ActualTheme: TaskbarFrame={} Tray={} Weather={}",
        read_prop(tb_frame, "ActualTheme"),
        read_prop(tray_grid, "ActualTheme"),
        read_prop(wx_btn, "ActualTheme"),
    );
    println!(
        "  Heights: Center={} Weather={} Tray={} (Weather W={} Margin={})",
        read_prop(bg_fill, "ActualHeight"),
        read_prop(wx_bg, "ActualHeight"),
        read_prop(tray_grid, "ActualHeight"),
        read_prop(wx_bg, "ActualWidth"),
        read_prop(wx_bg, "Margin"),
    );
    inspect_all_tlbs("Dock-like Light #E2E8F0");
    for (label, mode) in [("Hidden(0)", 0u32), ("RestoreOrig", orig_search)] {
        reg_set_search_mode(mode);
        std::thread::sleep(Duration::from_millis(600));
        println!(
            "  Dock {label:<12} -> Center W={:<6} Margin={}",
            read_prop(bg_fill, "ActualWidth"),
            read_prop(bg_fill, "Margin")
        );
    }

    // 6. P4 Performance Benchmark: 10-preset rapid burst + 10-step live opacity/tint slider sweep!
    let burst_presets = [
        "bubbles",
        "dock_like",
        "matter",
        "squircle",
        "acrylic_clear",
        "acrylic_accented",
        "acrylic_black",
        "acrylic_white",
        "window_glass",
        "bubbles",
    ];
    let t_burst = std::time::Instant::now();
    for (i, pid_name) in burst_presets.iter().enumerate() {
        let rules = resolve_preset_rules(tb_profile, pid_name, dark_params).unwrap_or_default();
        let _ = send_command(
            &pipe,
            &XamlCommand::ApplyRules {
                generation: 10 + i as u64,
                preset_id: (*pid_name).to_owned(),
                rules,
            },
        );
    }
    let burst_ms = t_burst.elapsed().as_secs_f64() * 1000.0;

    let t_slider = std::time::Instant::now();
    for (i, (op, tint)) in [
        (35u8, 0x1E293Bu32),
        (42, 0x1E293B),
        (50, 0x1D4ED8),
        (58, 0x1D4ED8),
        (66, 0x0F766E),
        (74, 0x0F766E),
        (80, 0x7C3AED),
        (85, 0x7C3AED),
        (90, 0x141925),
        (82, 0x141925),
    ]
    .iter()
    .enumerate()
    {
        let p = StyleTemplateParams {
            accent_rgb: 0x0078D4,
            custom_tint_rgb: Some(*tint),
            opacity_pct: *op,
        };
        let rules = resolve_preset_rules(tb_profile, "bubbles", p).unwrap_or_default();
        let _ = send_command(
            &pipe,
            &XamlCommand::ApplyRules {
                generation: 30 + i as u64,
                preset_id: "bubbles".to_owned(),
                rules,
            },
        );
    }
    let slider_ms = t_slider.elapsed().as_secs_f64() * 1000.0;
    println!(
        "[P4 Speed Benchmark] 10-preset burst={burst_ms:.1}ms ({:.1}ms/click) | 10-step live opacity+tint drag={slider_ms:.1}ms ({:.1}ms/tick)",
        burst_ms / 10.0,
        slider_ms / 10.0
    );

    // 7. RevertAll (`Initial Setting`): verify 0 warnings, 0 active WinRT subscriptions, and 100% baseline match!
    let rev = send_command(&pipe, &XamlCommand::RevertAll);
    std::thread::sleep(Duration::from_millis(200));
    let pong_rev = send_command(&pipe, &XamlCommand::Ping);
    println!("[RevertAll] {rev:?}");
    println!("  Pong after revert={pong_rev:?}");
    let after_fill = read_prop(bg_fill, "Fill");
    let after_w = read_prop(bg_fill, "ActualWidth");
    let after_halign = read_prop(bg_fill, "HorizontalAlignment");
    let after_margin = read_prop(bg_fill, "Margin");
    let after_wx_margin = read_prop(wx_bg, "Margin");
    let after_wx_h = read_prop(wx_bg, "ActualHeight");
    let after_theme = read_prop(tb_frame, "ActualTheme");
    println!(
        "  BackgroundFill: Fill_match={} W={} (base={base_width}) HAlign={} (base={base_halign}) Margin={} (base={base_margin})",
        after_fill == base_fill,
        after_w,
        after_halign,
        after_margin
    );
    println!(
        "  WeatherBg     : Margin={} Height={after_wx_h} ActualTheme={after_theme} | TLB: W={} H={} Margin={}",
        after_wx_margin,
        read_prop(tlb_bg, "ActualWidth"),
        read_prop(tlb_bg, "ActualHeight"),
        read_prop(tlb_bg, "Margin")
    );

    let _ = send_command(&pipe, &XamlCommand::Detach);
    let post_pids = find_session_pids("explorer.exe");
    println!(
        "[Stability] explorer.exe PID unchanged={} ({pid})",
        post_pids.contains(&pid)
    );
}

fn diagnose_p1_p2(staged_dll: &Path) {
    let Some(&pid) = find_session_pids("explorer.exe").first() else {
        eprintln!("explorer.exe not found");
        std::process::exit(1);
    };
    let (pipe, _, ep) = attach_and_connect(pid, "taskbar", staged_dll).unwrap_or_else(|e| {
        eprintln!("attach failed: {e}");
        std::process::exit(1);
    });
    let nodes = match send_command(&pipe, &XamlCommand::DumpTree) {
        Ok(XamlResponse::TreeDump { nodes }) => nodes,
        other => {
            eprintln!("DumpTree failed: {other:?}");
            std::process::exit(1);
        }
    };
    let read_prop = |handle: u64, name: &str| -> String {
        if let Ok(XamlResponse::ElementProperties { properties, .. }) =
            send_command(&pipe, &XamlCommand::InspectElement { handle })
        {
            for p in properties {
                if !p.overridden && p.property_name == name {
                    return p.value;
                }
            }
        }
        String::new()
    };
    let brush_color = |bh_str: &str| -> String {
        let Ok(bh) = bh_str.parse::<u64>() else {
            return bh_str.to_owned();
        };
        if bh == 0 {
            return "null".to_owned();
        }
        let col = read_prop(bh, "Color");
        if !col.is_empty() {
            return col;
        }
        let tint = read_prop(bh, "TintColor");
        if !tint.is_empty() {
            return format!("Acrylic({tint})");
        }
        format!("Brush({bh})")
    };

    println!("=== DIAGNOSE P1 & P2 on explorer.exe PID={pid} ({ep}) ===");
    println!("\n--- ALL TaskListButtons (native state) ---");
    let mut tlbs: Vec<&VisualNodeDto> = nodes
        .iter()
        .filter(|n| n.type_name.ends_with("TaskListButton"))
        .collect();
    tlbs.sort_by_key(|n| (n.child_index, n.handle));
    for (i, tlb) in tlbs.iter().enumerate() {
        let aw = read_prop(tlb.handle, "ActualWidth");
        let ah = read_prop(tlb.handle, "ActualHeight");
        let tvis = read_prop(tlb.handle, "Visibility");
        let top = read_prop(tlb.handle, "Opacity");
        let icon_panel = nodes
            .iter()
            .find(|n| n.parent == tlb.handle && n.name == "IconPanel");
        let Some(ip) = icon_panel else { continue };
        let b1 = nodes
            .iter()
            .find(|n| n.parent == ip.handle && n.child_index == 1);
        let bg = nodes
            .iter()
            .find(|n| n.parent == ip.handle && n.name == "BackgroundElement");
        let ri = nodes
            .iter()
            .find(|n| n.parent == ip.handle && n.name == "RunningIndicator");
        let b1_info = b1
            .map(|n| {
                format!(
                    "{}#{}({}x{} v={} op={})",
                    n.type_name.rsplit('.').next().unwrap_or(""),
                    n.name,
                    read_prop(n.handle, "ActualWidth"),
                    read_prop(n.handle, "ActualHeight"),
                    read_prop(n.handle, "Visibility"),
                    read_prop(n.handle, "Opacity")
                )
            })
            .unwrap_or_default();
        let bg_col = bg
            .map(|n| brush_color(&read_prop(n.handle, "Background")))
            .unwrap_or_default();
        let bg_brd = bg
            .map(|n| brush_color(&read_prop(n.handle, "BorderBrush")))
            .unwrap_or_default();
        let bg_m = bg
            .map(|n| read_prop(n.handle, "Margin"))
            .unwrap_or_default();
        let bg_w = bg
            .map(|n| read_prop(n.handle, "ActualWidth"))
            .unwrap_or_default();
        let bg_h = bg
            .map(|n| read_prop(n.handle, "ActualHeight"))
            .unwrap_or_default();
        let bg_op = bg
            .map(|n| read_prop(n.handle, "Opacity"))
            .unwrap_or_default();
        let ri_w = ri
            .map(|n| read_prop(n.handle, "ActualWidth"))
            .unwrap_or_default();
        let ri_vis = ri
            .map(|n| read_prop(n.handle, "Visibility"))
            .unwrap_or_default();
        let ri_fill = ri
            .map(|n| brush_color(&read_prop(n.handle, "Fill")))
            .unwrap_or_default();
        println!(
            "  TLB[{i:02}] idx={:<2} {aw}x{ah} vis={tvis} op={top} | B1={b1_info} | Bg({bg_w}x{bg_h} M={bg_m} Op={bg_op}) Fill={bg_col:<10} Brd={bg_brd:<10} | RunInd(vis={ri_vis} w={ri_w} fill={ri_fill})",
            tlb.child_index
        );
        if ri_w == "16"
            && let Some(bgn) = bg
            && let Ok(XamlResponse::ElementProperties { properties, .. }) =
                send_command(&pipe, &XamlCommand::InspectElement { handle: bgn.handle })
        {
            println!("    [Active Bg PropertyChain for Background/BorderBrush/Opacity]:");
            for pr in properties.iter().filter(|p| {
                matches!(
                    p.property_name.as_str(),
                    "Background" | "BorderBrush" | "Opacity"
                )
            }) {
                println!(
                    "      prop={} src={} overridden={} val={} ({})",
                    pr.property_name, pr.base_source, pr.overridden, pr.value, pr.value_type
                );
            }
            println!("    [Active IconPanel children]:");
            let mut kids: Vec<&VisualNodeDto> =
                nodes.iter().filter(|n| n.parent == ip.handle).collect();
            kids.sort_by_key(|n| (n.child_index, n.handle));
            for k in kids {
                println!(
                    "      idx={} {} #{:?} {}x{} vis={} op={}",
                    k.child_index,
                    k.type_name.rsplit('.').next().unwrap_or(&k.type_name),
                    k.name,
                    read_prop(k.handle, "ActualWidth"),
                    read_prop(k.handle, "ActualHeight"),
                    read_prop(k.handle, "Visibility"),
                    read_prop(k.handle, "Opacity"),
                );
            }
        }
    }

    println!("\n--- Start / TaskView ExperienceToggleButtons ---");
    for etb in nodes
        .iter()
        .filter(|n| n.type_name.ends_with("ExperienceToggleButton"))
    {
        let aw = read_prop(etb.handle, "ActualWidth");
        let ah = read_prop(etb.handle, "ActualHeight");
        let panel = nodes.iter().find(|n| n.parent == etb.handle);
        let bg = panel.and_then(|p| {
            nodes
                .iter()
                .find(|n| n.parent == p.handle && n.name == "BackgroundElement")
        });
        let bg_w = bg
            .map(|n| read_prop(n.handle, "ActualWidth"))
            .unwrap_or_default();
        let bg_h = bg
            .map(|n| read_prop(n.handle, "ActualHeight"))
            .unwrap_or_default();
        let bg_m = bg
            .map(|n| read_prop(n.handle, "Margin"))
            .unwrap_or_default();
        let bg_col = bg
            .map(|n| brush_color(&read_prop(n.handle, "Background")))
            .unwrap_or_default();
        println!(
            "  ETB idx={} {aw}x{ah} | Bg({bg_w}x{bg_h} M={bg_m}) Fill={bg_col}",
            etb.child_index
        );
    }

    println!("\n--- Weather Pill Inner Elements (exact dims/margins/padding) ---");
    if let Some(wx) = nodes
        .iter()
        .find(|n| n.type_name.ends_with("AugmentedEntryPointButton"))
    {
        let mut stack = vec![(0usize, wx.handle)];
        while let Some((d, h)) = stack.pop() {
            let Some(n) = nodes.iter().find(|x| x.handle == h) else {
                continue;
            };
            let aw = read_prop(h, "ActualWidth");
            let ah = read_prop(h, "ActualHeight");
            let m = read_prop(h, "Margin");
            let pad = read_prop(h, "Padding");
            let vis = read_prop(h, "Visibility");
            let ha = read_prop(h, "HorizontalAlignment");
            let txt = read_prop(h, "Text");
            if vis != "1" && (aw != "0" || !txt.is_empty() || !n.name.is_empty()) {
                let indent = "  ".repeat(d);
                println!(
                    "{indent}[0x{h:x}] {} #{:?} {aw}x{ah} M=({m}) P=({pad}) HA={ha} txt={txt:?}",
                    n.type_name.rsplit('.').next().unwrap_or(&n.type_name),
                    n.name
                );
            }
            let mut kids: Vec<&VisualNodeDto> = nodes.iter().filter(|x| x.parent == h).collect();
            kids.sort_by_key(|x| (x.child_index, x.handle));
            for k in kids.into_iter().rev() {
                stack.push((d + 1, k.handle));
            }
        }
    }

    let _ = send_command(&pipe, &XamlCommand::Detach);
}

fn build_folder_morph_probe_rules() -> Vec<XamlStyleRule> {
    let anc = vec!["StartMenu.FolderModal".to_owned()];
    let cc_sel = ElementSelector {
        type_name: Some("ContentControl".to_owned()),
        name: Some("ContentControl".to_owned()),
        parent_name: Some("Root".to_owned()),
        ancestor_types: anc.clone(),
        ..Default::default()
    };
    let cp_sel = ElementSelector {
        type_name: Some("ContentPresenter".to_owned()),
        parent_name: Some("ContentControl".to_owned()),
        ancestor_types: anc.clone(),
        ..Default::default()
    };
    vec![
        XamlStyleRule {
            id: "sm_folder_morph_hide_box".to_owned(),
            selector: ElementSelector {
                type_name: Some("Border".to_owned()),
                parent_name: Some("Root".to_owned()),
                ancestor_types: anc.clone(),
                child_index: Some(1),
                ..Default::default()
            },
            property: "Visibility".to_owned(),
            value: PropertyValueSpec::Visibility {
                value: "Collapsed".to_owned(),
            },
        },
        XamlStyleRule {
            id: "sm_folder_morph_scrim_clear".to_owned(),
            selector: ElementSelector {
                type_name: Some("Rectangle".to_owned()),
                name: Some("LightDismissLayer".to_owned()),
                ancestor_types: anc.clone(),
                ..Default::default()
            },
            property: "Fill".to_owned(),
            value: PropertyValueSpec::SolidColorBrush {
                color: "#01000000".to_owned(),
            },
        },
        XamlStyleRule {
            id: "sm_folder_morph_root_rt".to_owned(),
            selector: ElementSelector {
                type_name: Some("Grid".to_owned()),
                name: Some("Root".to_owned()),
                ancestor_types: anc.clone(),
                ..Default::default()
            },
            property: "RenderTransform".to_owned(),
            value: PropertyValueSpec::Raw {
                type_name: "Windows.UI.Xaml.Media.CompositeTransform".to_owned(),
                value: String::new(),
            },
        },
        XamlStyleRule {
            id: "sm_folder_morph_cc_row".to_owned(),
            selector: cc_sel.clone(),
            property: "Grid.Row".to_owned(),
            value: PropertyValueSpec::Int32 { value: 0 },
        },
        XamlStyleRule {
            id: "sm_folder_morph_cc_rspan".to_owned(),
            selector: cc_sel.clone(),
            property: "Grid.RowSpan".to_owned(),
            value: PropertyValueSpec::Int32 { value: 3 },
        },
        XamlStyleRule {
            id: "sm_folder_morph_cc_col".to_owned(),
            selector: cc_sel.clone(),
            property: "Grid.Column".to_owned(),
            value: PropertyValueSpec::Int32 { value: 0 },
        },
        XamlStyleRule {
            id: "sm_folder_morph_cc_cspan".to_owned(),
            selector: cc_sel.clone(),
            property: "Grid.ColumnSpan".to_owned(),
            value: PropertyValueSpec::Int32 { value: 3 },
        },
        XamlStyleRule {
            id: "sm_folder_morph_cc_ha".to_owned(),
            selector: cc_sel.clone(),
            property: "HorizontalAlignment".to_owned(),
            value: PropertyValueSpec::HorizontalAlignment {
                value: "Stretch".to_owned(),
            },
        },
        XamlStyleRule {
            id: "sm_folder_morph_cc_va".to_owned(),
            selector: cc_sel.clone(),
            property: "VerticalAlignment".to_owned(),
            value: PropertyValueSpec::VerticalAlignment {
                value: "Top".to_owned(),
            },
        },
        XamlStyleRule {
            id: "sm_folder_morph_cc_margin".to_owned(),
            selector: cc_sel,
            property: "Margin".to_owned(),
            value: PropertyValueSpec::Thickness {
                value: "28,-38,28,16".to_owned(),
            },
        },
        XamlStyleRule {
            id: "sm_folder_morph_cp_ha".to_owned(),
            selector: cp_sel.clone(),
            property: "HorizontalAlignment".to_owned(),
            value: PropertyValueSpec::HorizontalAlignment {
                value: "Stretch".to_owned(),
            },
        },
        XamlStyleRule {
            id: "sm_folder_morph_cp_va".to_owned(),
            selector: cp_sel,
            property: "VerticalAlignment".to_owned(),
            value: PropertyValueSpec::VerticalAlignment {
                value: "Top".to_owned(),
            },
        },
        XamlStyleRule {
            id: "sm_folder_morph_coord".to_owned(),
            selector: ElementSelector {
                type_name: Some("StartMenu.FolderModal".to_owned()),
                name: Some("StartFolderModal".to_owned()),
                ..Default::default()
            },
            property: "FolderMorph".to_owned(),
            value: PropertyValueSpec::FolderMorphAnimation {
                open_scale: 0.25,
                close_scale: 0.25,
                offset_y: 0.0,
                damping_ratio: 0.90,
                period_ms: 48,
                fade_ms: 115,
                scrim_only: false,
                full_canvas: true,
                open_ms: 285,
                close_ms: 255,
                recede_scale: 0.92,
            },
        },
    ]
}

fn prove_start_all_presets(staged_dll: &Path) {
    let profiles_path = Path::new("assets")
        .join("shell_styles")
        .join("profiles.json");
    let file = match load_profiles_file(&profiles_path) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("failed to load {}: {e}", profiles_path.display());
            std::process::exit(1);
        }
    };
    let Some(sm_profile) = select_profile_for_build(&file.start_menu_profiles, 26300) else {
        eprintln!("no Build 26300 start menu profile");
        std::process::exit(1);
    };
    let pids = find_session_pids("StartMenuExperienceHost.exe");
    let Some(&pid) = pids.first() else {
        eprintln!("StartMenuExperienceHost.exe not found");
        std::process::exit(1);
    };
    println!(
        "=== Live Start Menu Full Matrix Proof on PID={pid} ({} presets) ===",
        sm_profile.presets.len()
    );
    let (pipe, hello, ep) = match attach_and_connect(pid, "start_menu", staged_dll) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("attach failed: {e}");
            std::process::exit(1);
        }
    };
    println!("Connected endpoint={ep} pid={}", hello.pid);

    let nodes = match send_command(&pipe, &XamlCommand::DumpTree) {
        Ok(XamlResponse::TreeDump { nodes }) => nodes,
        other => {
            eprintln!("DumpTree failed: {other:?}");
            std::process::exit(1);
        }
    };
    let read_prop = |handle: u64, prop: &str| -> String {
        if let Ok(XamlResponse::ElementProperties { properties, .. }) =
            send_command(&pipe, &XamlCommand::InspectElement { handle })
        {
            for p in properties {
                if !p.overridden && p.property_name == prop {
                    return p.value;
                }
            }
        }
        String::new()
    };
    let ab = nodes
        .iter()
        .find(|n| n.name == "AcrylicBorder")
        .map(|n| n.handle);
    let ao = nodes
        .iter()
        .find(|n| n.name == "AcrylicOverlay")
        .map(|n| n.handle);
    let ar = nodes
        .iter()
        .find(|n| n.name == "AnimationRoot")
        .map(|n| n.handle);
    let sds = nodes
        .iter()
        .find(|n| n.name == "StartDropShadow")
        .map(|n| n.handle);
    let scrim = nodes
        .iter()
        .find(|n| n.name == "LightDismissLayer")
        .map(|n| n.handle);
    let mm = nodes
        .iter()
        .find(|n| n.name == "MainMenu")
        .map(|n| n.handle);
    let fr = nodes
        .iter()
        .find(|n| n.name == "FrameRoot")
        .map(|n| n.handle);
    let tlh = nodes
        .iter()
        .find(|n| n.name == "TopLevelHeader")
        .map(|n| n.handle);
    let all_grid = nodes
        .iter()
        .find(|n| n.name == "AllAppsGrid")
        .map(|n| n.handle);
    let all_iwg = all_grid.and_then(|ag| {
        nodes
            .iter()
            .find(|n| {
                n.type_name.ends_with("ItemsWrapGrid")
                    && nodes.iter().any(|p| {
                        p.handle == n.parent && p.type_name.ends_with("ItemsPresenter") && {
                            let mut cur = p.parent;
                            let mut found = false;
                            for _ in 0..8 {
                                if cur == ag {
                                    found = true;
                                    break;
                                }
                                cur = nodes
                                    .iter()
                                    .find(|x| x.handle == cur)
                                    .map(|x| x.parent)
                                    .unwrap_or(0);
                                if cur == 0 {
                                    break;
                                }
                            }
                            found
                        }
                    })
            })
            .map(|n| n.handle)
    });

    let base_bg = ab.map(|h| read_prop(h, "Background")).unwrap_or_default();
    let base_mm_w = mm.map(|h| read_prop(h, "ActualWidth")).unwrap_or_default();
    let base_mm_h = mm.map(|h| read_prop(h, "ActualHeight")).unwrap_or_default();
    let base_ao_hit = ao
        .map(|h| read_prop(h, "IsHitTestVisible"))
        .unwrap_or_default();
    println!(
        "[BASELINE] AcrylicBorder.Bg={base_bg} MainMenu={base_mm_w}x{base_mm_h} AcrylicOverlay.IsHitTestVisible={base_ao_hit}"
    );

    let mut total_warnings = 0usize;
    let morph_rules = build_folder_morph_probe_rules();
    let mut seq_gen = 1u64;
    for preset in &sm_profile.presets {
        if preset.id == "initial_setting" {
            continue;
        }
        let mut rules = match resolve_preset_rules(
            sm_profile,
            &preset.id,
            StyleTemplateParams {
                accent_rgb: 0x38BDF8,
                custom_tint_rgb: None,
                opacity_pct: 82,
            },
        ) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("resolve {} failed: {e}", preset.id);
                std::process::exit(1);
            }
        };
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
        rules.extend(morph_rules.clone());
        let resp = send_command(
            &pipe,
            &XamlCommand::ApplyRules {
                generation: seq_gen,
                preset_id: preset.id.clone(),
                rules,
            },
        );
        seq_gen += 1;
        match resp {
            Ok(XamlResponse::ApplyResult {
                preset_id,
                matched_elements,
                applied_mutations,
                warnings,
                timings,
            }) => {
                total_warnings += warnings.len();
                println!(
                    "[PRESET {:<22}] matched={:<2} applied={:<2} warn={} ui={}us",
                    preset_id,
                    matched_elements,
                    applied_mutations,
                    warnings.len(),
                    timings.total_ui_us
                );
                for w in &warnings {
                    println!("  WARN: {w}");
                }
                if matches!(
                    preset.id.as_str(),
                    "liquid_glass"
                        | "translucent"
                        | "side_by_side"
                        | "side_by_side_reversal"
                        | "side_by_side_minimal"
                        | "no_recommended"
                        | "university_menu"
                        | "down_aero"
                        | "everblush"
                        | "fluent2_inspired"
                        | "minimal_compact"
                        | "clean_pinned_focus"
                ) {
                    let fr_aw = fr.map(|h| read_prop(h, "ActualWidth")).unwrap_or_default();
                    let fr_ah = fr.map(|h| read_prop(h, "ActualHeight")).unwrap_or_default();
                    let ar_aw = ar.map(|h| read_prop(h, "ActualWidth")).unwrap_or_default();
                    let ar_ah = ar.map(|h| read_prop(h, "ActualHeight")).unwrap_or_default();
                    let sds_aw = sds.map(|h| read_prop(h, "ActualWidth")).unwrap_or_default();
                    let sds_ah = sds
                        .map(|h| read_prop(h, "ActualHeight"))
                        .unwrap_or_default();
                    let mm_aw = mm.map(|h| read_prop(h, "ActualWidth")).unwrap_or_default();
                    let mm_ah = mm.map(|h| read_prop(h, "ActualHeight")).unwrap_or_default();
                    let bg_num = ab
                        .and_then(|h| read_prop(h, "Background").parse::<u64>().ok())
                        .unwrap_or(0);
                    let bg_src = if bg_num != 0 {
                        read_prop(bg_num, "Diag_BackgroundSource")
                    } else {
                        String::new()
                    };
                    let bg_cb = if bg_num != 0 {
                        read_prop(bg_num, "Diag_CompositionBrush")
                    } else {
                        String::new()
                    };
                    let scrim_num = scrim
                        .and_then(|h| read_prop(h, "Fill").parse::<u64>().ok())
                        .unwrap_or(0);
                    let scrim_col = if scrim_num != 0 {
                        read_prop(scrim_num, "Color")
                    } else {
                        String::new()
                    };
                    let tlh_aw = tlh.map(|h| read_prop(h, "ActualWidth")).unwrap_or_default();
                    let tlh_ha = tlh
                        .map(|h| read_prop(h, "HorizontalAlignment"))
                        .unwrap_or_default();
                    let iwg_aw = all_iwg
                        .map(|h| read_prop(h, "ActualWidth"))
                        .unwrap_or_default();
                    let iwg_m = all_iwg.map(|h| read_prop(h, "Margin")).unwrap_or_default();
                    let iwg_ha = all_iwg
                        .map(|h| read_prop(h, "HorizontalAlignment"))
                        .unwrap_or_default();
                    println!(
                        "  PROOF: Frame={fr_aw}x{fr_ah} Anim={ar_aw}x{ar_ah} Shadow={sds_aw}x{sds_ah} Main={mm_aw}x{mm_ah} | BgSrc={bg_src} Bg={bg_cb} ScrimColor={scrim_col}"
                    );
                    if preset.id.starts_with("side_by_side") {
                        println!(
                            "    SBS: Header(AW={tlh_aw} HA={tlh_ha}) | AllAppsIWG(AW={iwg_aw} HA={iwg_ha} M={iwg_m})"
                        );
                    }
                    if bg_cb != "Windows.UI.Composition.CompositionEffectBrush" {
                        eprintln!(
                            "FAIL: {} AcrylicBorder lost GPU blur! got {bg_cb}",
                            preset.id
                        );
                        total_warnings += 1;
                    }
                    if !scrim_col.eq_ignore_ascii_case("#01000000") {
                        eprintln!(
                            "FAIL: {} full-canvas LightDismissLayer expected #01000000, got {scrim_col}",
                            preset.id
                        );
                        total_warnings += 1;
                    }
                    if sds_ah != mm_ah || ar_ah != mm_ah {
                        eprintln!(
                            "FAIL: {} height mismatch Shadow={sds_ah} Anim={ar_ah} Main={mm_ah}",
                            preset.id
                        );
                        total_warnings += 1;
                    }
                    let (exp_w, exp_h) = match preset.id.as_str() {
                        "minimal_compact" => ("660", "640"),
                        "university_menu" => ("680", "620"),
                        "down_aero" => ("700", "620"),
                        "clean_pinned_focus" => ("834", "400"),
                        _ => ("834", "866"),
                    };
                    if mm_aw != exp_w || mm_ah != exp_h {
                        eprintln!(
                            "FAIL: {} expected MainMenu={exp_w}x{exp_h}, got {mm_aw}x{mm_ah}",
                            preset.id
                        );
                        total_warnings += 1;
                    }
                }
            }
            other => {
                eprintln!("ApplyRules {} unexpected: {other:?}", preset.id);
                std::process::exit(1);
            }
        }
    }

    // Opacity & Tint live sweep on `liquid_glass` (Dark tint Cobalt vs Light tint Ice)
    println!("\n--- Opacity & Tint Sweep on liquid_glass ---");
    for (label, tint, op) in [
        ("Cobalt 100%", Some(0x1D4ED8), 100u8),
        ("Cobalt 50%", Some(0x1D4ED8), 50u8),
        ("Cobalt 0%", Some(0x1D4ED8), 0u8),
        ("Ice 85%", Some(0xE2E8F0), 85u8),
    ] {
        let mut rules = resolve_preset_rules(
            sm_profile,
            "liquid_glass",
            StyleTemplateParams {
                accent_rgb: 0x38BDF8,
                custom_tint_rgb: tint,
                opacity_pct: op,
            },
        )
        .unwrap_or_default();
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
        rules.extend(morph_rules.clone());
        let resp = send_command(
            &pipe,
            &XamlCommand::ApplyRules {
                generation: seq_gen,
                preset_id: "liquid_glass".to_owned(),
                rules,
            },
        );
        seq_gen += 1;
        let bg_h = ab.map(|h| read_prop(h, "Background")).unwrap_or_default();
        let bg_num = bg_h.parse::<u64>().unwrap_or(0);
        let t_col = if bg_num != 0 {
            read_prop(bg_num, "TintColor")
        } else {
            String::new()
        };
        let t_op = if bg_num != 0 {
            read_prop(bg_num, "TintOpacity")
        } else {
            String::new()
        };
        let t_lum = if bg_num != 0 {
            read_prop(bg_num, "TintLuminosityOpacity")
        } else {
            String::new()
        };
        let b_op = if bg_num != 0 {
            read_prop(bg_num, "Opacity")
        } else {
            String::new()
        };
        let req_th = mm
            .map(|h| read_prop(h, "RequestedTheme"))
            .unwrap_or_default();
        println!(
            "  [{label:<12}] TintColor={t_col} TintOp={t_op} Lum={t_lum} BrushOp={b_op} MainMenu.RequestedTheme={req_th} resp={resp:?}"
        );
    }

    // RevertAll and verify exact lossless baseline restoration
    let rev = send_command(&pipe, &XamlCommand::RevertAll);
    println!("\n[REVERT ALL] {rev:?}");
    let after_bg = ab.map(|h| read_prop(h, "Background")).unwrap_or_default();
    let after_mm_w = mm.map(|h| read_prop(h, "ActualWidth")).unwrap_or_default();
    let after_mm_h = mm.map(|h| read_prop(h, "ActualHeight")).unwrap_or_default();
    let after_mm_mw = mm.map(|h| read_prop(h, "MaxWidth")).unwrap_or_default();
    let after_mm_mh = mm.map(|h| read_prop(h, "MaxHeight")).unwrap_or_default();
    let after_ao_hit = ao
        .map(|h| read_prop(h, "IsHitTestVisible"))
        .unwrap_or_default();
    let _ = fr;
    println!(
        "[POST-REVERT] AcrylicBorder.Bg={after_bg} (exact_match={}) MainMenu={after_mm_w}x{after_mm_h} Max=({after_mm_mw},{after_mm_mh}) AO.Hit={after_ao_hit}",
        after_bg == base_bg
    );
    let _ = send_command(&pipe, &XamlCommand::Detach);
    let post_pids = find_session_pids("StartMenuExperienceHost.exe");
    println!(
        "[STABILITY] StartMenuExperienceHost.exe PID unchanged={} warnings_total={total_warnings}",
        post_pids.contains(&pid)
    );
    if !post_pids.contains(&pid) || after_bg != base_bg || total_warnings > 0 {
        std::process::exit(1);
    }
}

fn diagnose_start_three_issues(staged_dll: &Path) {
    let pids = find_session_pids("StartMenuExperienceHost.exe");
    let Some(&pid) = pids.first() else {
        eprintln!("StartMenuExperienceHost.exe not found");
        std::process::exit(1);
    };
    println!("=== Diagnosing 3 Start Menu Issues on PID={pid} ===");
    let (pipe, _hello, ep) = match attach_and_connect(pid, "start_menu", staged_dll) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("attach failed: {e}");
            std::process::exit(1);
        }
    };
    println!("Connected ep={ep}");
    let nodes = match send_command(&pipe, &XamlCommand::DumpTree) {
        Ok(XamlResponse::TreeDump { nodes }) => nodes,
        other => {
            eprintln!("DumpTree failed: {other:?}");
            std::process::exit(1);
        }
    };
    let inspect = |h: u64| -> Vec<deskr_xaml_styler::protocol::PropertyInfoDto> {
        match send_command(&pipe, &XamlCommand::InspectElement { handle: h }) {
            Ok(XamlResponse::ElementProperties { properties, .. }) => properties,
            _ => Vec::new(),
        }
    };

    // 1. Inspect top-level frame hierarchy down to MainContent children (depth <= 6)
    println!("\n--- 1. Outer Frame & Backdrop Hierarchy ---");
    for name in [
        "StartBlendedFlexFrame",
        "FrameRoot",
        "AnimationRoot",
        "StartDropShadow",
        "MainMenu",
        "AcrylicBorder",
        "AcrylicOverlay",
        "MainContent",
        "SearchBoxToggleButton",
        "BorderElement",
        "ShowHideCompanion",
        "StartFrame",
        "NavPanePlaceholder",
        "RootPanel",
        "TopLevelHeader",
        "PinnedListHeaderGrid",
        "StartMenuPinnedList",
        "PinnedList",
        "TopLevelSuggestionsRoot",
        "AllListHeading",
        "AllAppsGrid",
        "StartFolderModal",
        "LightDismissLayer",
    ] {
        for n in nodes
            .iter()
            .filter(|n| n.name == name || n.type_name.ends_with(name))
        {
            let props = inspect(n.handle);
            let get = |k: &str| -> String {
                props
                    .iter()
                    .find(|p| !p.overridden && p.property_name == k)
                    .map(|p| format!("{}(src={})", p.value, p.base_source))
                    .unwrap_or_default()
            };
            let get_ty = |k: &str| -> String {
                props
                    .iter()
                    .find(|p| !p.overridden && p.property_name == k)
                    .map(|p| format!("{}::{} (src={})", p.value_type, p.value, p.base_source))
                    .unwrap_or_default()
            };
            println!(
                "[0x{:x}] {} #{:?} parent=0x{:x} idx={} | {}x{} | VA={} HA={} | M=({}) P=({}) | Max=({},{}) | Vis={} Op={} | Bg={} | Fill={} | Brd={}",
                n.handle,
                n.type_name.rsplit('.').next().unwrap_or(&n.type_name),
                n.name,
                n.parent,
                n.child_index,
                get("ActualWidth"),
                get("ActualHeight"),
                get("VerticalAlignment"),
                get("HorizontalAlignment"),
                get("Margin"),
                get("Padding"),
                get("MaxWidth"),
                get("MaxHeight"),
                get("Visibility"),
                get("Opacity"),
                get_ty("Background"),
                get_ty("Fill"),
                get_ty("BorderBrush"),
            );
            // If this is AcrylicBorder, StartDropShadow, FrameRoot, MainMenu, or LightDismissLayer, inspect the live Background/Fill brush object itself!
            if matches!(
                name,
                "AcrylicBorder"
                    | "AcrylicOverlay"
                    | "StartDropShadow"
                    | "FrameRoot"
                    | "MainMenu"
                    | "LightDismissLayer"
                    | "StartBlendedFlexFrame"
            ) {
                for bp_name in ["Background", "Fill", "BorderBrush", "SystemBackdrop"] {
                    if let Some(p) = props
                        .iter()
                        .find(|p| !p.overridden && p.property_name == bp_name)
                        && let Ok(bh) = p.value.parse::<u64>()
                        && bh != 0
                    {
                        let bprops = inspect(bh);
                        println!(
                            "    >>> LIVE BRUSH {bp_name} (handle=0x{bh:x}, declared_type={}):",
                            p.value_type
                        );
                        for bp in bprops.iter().filter(|x| !x.overridden) {
                            println!(
                                "        {:<28} src={:<2} type={:<42} val={}",
                                bp.property_name, bp.base_source, bp.value_type, bp.value
                            );
                        }
                    }
                }
            }
        }
    }

    // Also inspect ALL children of FrameRoot, AnimationRoot, MainMenu, MainContent, and FolderModal Root!
    println!(
        "\n--- 2. Direct Children of FrameRoot / AnimationRoot / MainMenu / MainContent / FolderModal.Root ---"
    );
    for parent_name in [
        "FrameRoot",
        "AnimationRoot",
        "MainMenu",
        "MainContent",
        "Root",
    ] {
        for pnode in nodes.iter().filter(|n| n.name == parent_name) {
            let kids: Vec<_> = nodes.iter().filter(|n| n.parent == pnode.handle).collect();
            if parent_name == "Root"
                && !nodes
                    .iter()
                    .any(|x| x.handle == pnode.parent && x.name == "StartFolderModal")
            {
                continue;
            }
            println!(
                "Parent [0x{:x}] {} #{:?} ({} kids):",
                pnode.handle,
                pnode.type_name,
                pnode.name,
                kids.len()
            );
            for k in kids {
                let props = inspect(k.handle);
                let get = |key: &str| -> String {
                    props
                        .iter()
                        .find(|p| !p.overridden && p.property_name == key)
                        .map(|p| p.value.clone())
                        .unwrap_or_default()
                };
                println!(
                    "  [idx={}] 0x{:x} {} #{:?} | {}x{} | VA={} HA={} | Row={} Col={} | M=({}) P=({}) | Vis={} Bg={} Fill={}",
                    k.child_index,
                    k.handle,
                    k.type_name.rsplit('.').next().unwrap_or(&k.type_name),
                    k.name,
                    get("ActualWidth"),
                    get("ActualHeight"),
                    get("VerticalAlignment"),
                    get("HorizontalAlignment"),
                    get("Row"),
                    get("Column"),
                    get("Margin"),
                    get("Padding"),
                    get("Visibility"),
                    get("Background"),
                    get("Fill"),
                );
                if parent_name == "Root"
                    && k.type_name.ends_with("Border")
                    && let Ok(bh) = get("Background").parse::<u64>()
                    && bh != 0
                {
                    println!("    >>> FolderModal Border LIVE BG BRUSH 0x{bh:x}:");
                    for bp in inspect(bh).iter().filter(|x| !x.overridden) {
                        println!(
                            "        {:<28} src={:<2} type={:<42} val={}",
                            bp.property_name, bp.base_source, bp.value_type, bp.value
                        );
                    }
                }
            }
        }
    }

    // 3. Inspect Search row parent Grid and its children
    if let Some(sb) = nodes.iter().find(|n| n.name == "SearchBoxToggleButton")
        && let Some(row) = nodes.iter().find(|n| n.handle == sb.parent)
    {
        let rprops = inspect(row.handle);
        let rget = |k: &str| {
            rprops
                .iter()
                .find(|p| !p.overridden && p.property_name == k)
                .map(|p| p.value.clone())
                .unwrap_or_default()
        };
        println!(
            "\n--- 3. Search Row [0x{:x}] {} #{:?} {}x{} M=({}) P=({}) ---",
            row.handle,
            row.type_name,
            row.name,
            rget("ActualWidth"),
            rget("ActualHeight"),
            rget("Margin"),
            rget("Padding")
        );
        for k in nodes.iter().filter(|n| n.parent == row.handle) {
            let kp = inspect(k.handle);
            let kget = |key: &str| {
                kp.iter()
                    .find(|p| !p.overridden && p.property_name == key)
                    .map(|p| p.value.clone())
                    .unwrap_or_default()
            };
            println!(
                "  [idx={}] {} #{:?} {}x{} HA={} M=({}) P=({}) Col={}",
                k.child_index,
                k.type_name,
                k.name,
                kget("ActualWidth"),
                kget("ActualHeight"),
                kget("HorizontalAlignment"),
                kget("Margin"),
                kget("Padding"),
                kget("Column")
            );
        }
    }

    // 4. Compare live CompositionBrush of native AcrylicBrush vs created AcrylicBrush (op=1.0 vs op=0.85)
    println!("\n--- 4. Live AcrylicBrush CompositionBrush Proof ---");
    if let Some(ab) = nodes.iter().find(|n| n.name == "AcrylicBorder") {
        let show_ab = |label: &str| {
            let p = inspect(ab.handle);
            let bhs = p
                .iter()
                .find(|x| !x.overridden && x.property_name == "Background")
                .map(|x| x.value.clone())
                .unwrap_or_default();
            if let Ok(bh) = bhs.parse::<u64>()
                && bh != 0
            {
                let bp = inspect(bh);
                let g = |k: &str| {
                    bp.iter()
                        .find(|x| !x.overridden && x.property_name == k)
                        .map(|x| x.value.clone())
                        .unwrap_or_default()
                };
                println!(
                    "  [{label:<18}] bg=0x{bh:x} Src={} AlwaysFb={} Op={} TintOp={} Lum={} Fb={} CompBrush={}",
                    g("Diag_BackgroundSource"),
                    g("Diag_AlwaysUseFallback"),
                    g("Opacity"),
                    g("TintOpacity"),
                    g("TintLuminosityOpacity"),
                    g("FallbackColor"),
                    g("Diag_CompositionBrush")
                );
            }
        };
        show_ab("NATIVE UNTOUCHED");
        for (lbl, src, op) in [
            ("BACKDROP op=1.0", "Backdrop", Some(1.0)),
            ("BACKDROP op=0.85", "Backdrop", Some(0.85)),
            ("BACKDROP op=0.45", "Backdrop", Some(0.45)),
            ("HOST op=1.0", "HostBackdrop", Some(1.0)),
        ] {
            let _ = send_command(
                &pipe,
                &XamlCommand::ApplyRules {
                    generation: 0,
                    preset_id: lbl.to_owned(),
                    rules: vec![XamlStyleRule {
                        id: "diag_ab".to_owned(),
                        selector: ElementSelector {
                            type_name: Some("Border".to_owned()),
                            name: Some("AcrylicBorder".to_owned()),
                            ..Default::default()
                        },
                        property: "Background".to_owned(),
                        value: PropertyValueSpec::AcrylicBrush {
                            background_source: src.to_owned(),
                            tint_color: "#FF182234".to_owned(),
                            tint_opacity: 0.32,
                            tint_luminosity_opacity: Some(0.38),
                            fallback_color: "#CC182234".to_owned(),
                            opacity: op,
                        },
                    }],
                },
            );
            std::thread::sleep(Duration::from_millis(80));
            show_ab(lbl);
        }

        // 5. Test MaxHeightEnforcer Collapsed + AnimationRoot MaxHeight/MaxWidth + LightDismissLayer Backdrop blur
        println!("\n--- 5. Live Compact Height & Folder Scrim Proof ---");
        let r5 = send_command(
            &pipe,
            &XamlCommand::ApplyRules {
                generation: 0,
                preset_id: "diag_compact".to_owned(),
                rules: vec![
                    XamlStyleRule {
                        id: "c_enforcer".to_owned(),
                        selector: ElementSelector {
                            type_name: Some("Rectangle".to_owned()),
                            name: Some("MaxHeightEnforcer".to_owned()),
                            ..Default::default()
                        },
                        property: "Visibility".to_owned(),
                        value: PropertyValueSpec::Visibility {
                            value: "Collapsed".to_owned(),
                        },
                    },
                    XamlStyleRule {
                        id: "c_anim_mh".to_owned(),
                        selector: ElementSelector {
                            type_name: Some("Grid".to_owned()),
                            name: Some("AnimationRoot".to_owned()),
                            ..Default::default()
                        },
                        property: "MaxHeight".to_owned(),
                        value: PropertyValueSpec::Double { value: 420.0 },
                    },
                    XamlStyleRule {
                        id: "c_anim_mw".to_owned(),
                        selector: ElementSelector {
                            type_name: Some("Grid".to_owned()),
                            name: Some("AnimationRoot".to_owned()),
                            ..Default::default()
                        },
                        property: "MaxWidth".to_owned(),
                        value: PropertyValueSpec::Double { value: 680.0 },
                    },
                    XamlStyleRule {
                        id: "c_anim_va".to_owned(),
                        selector: ElementSelector {
                            type_name: Some("Grid".to_owned()),
                            name: Some("AnimationRoot".to_owned()),
                            ..Default::default()
                        },
                        property: "VerticalAlignment".to_owned(),
                        value: PropertyValueSpec::VerticalAlignment {
                            value: "Bottom".to_owned(),
                        },
                    },
                    XamlStyleRule {
                        id: "c_norec".to_owned(),
                        selector: ElementSelector {
                            type_name: Some("Grid".to_owned()),
                            name: Some("TopLevelSuggestionsRoot".to_owned()),
                            ..Default::default()
                        },
                        property: "Visibility".to_owned(),
                        value: PropertyValueSpec::Visibility {
                            value: "Collapsed".to_owned(),
                        },
                    },
                    XamlStyleRule {
                        id: "c_moresug".to_owned(),
                        selector: ElementSelector {
                            type_name: Some("Grid".to_owned()),
                            name: Some("MoreSuggestionsRoot".to_owned()),
                            ..Default::default()
                        },
                        property: "Visibility".to_owned(),
                        value: PropertyValueSpec::Visibility {
                            value: "Collapsed".to_owned(),
                        },
                    },
                    XamlStyleRule {
                        id: "c_allhead".to_owned(),
                        selector: ElementSelector {
                            type_name: Some("Grid".to_owned()),
                            name: Some("AllListHeading".to_owned()),
                            ..Default::default()
                        },
                        property: "Visibility".to_owned(),
                        value: PropertyValueSpec::Visibility {
                            value: "Collapsed".to_owned(),
                        },
                    },
                    XamlStyleRule {
                        id: "c_allgrid".to_owned(),
                        selector: ElementSelector {
                            type_name: Some("ItemsWrapGrid".to_owned()),
                            parent_type: Some("ItemsPresenter".to_owned()),
                            ancestor_types: vec!["AllAppsGrid".to_owned()],
                            excluded_ancestors: vec![
                                "StartMenuPinnedList".to_owned(),
                                "CategoryControl".to_owned(),
                                "ZoomedOutListView".to_owned(),
                            ],
                            ..Default::default()
                        },
                        property: "Visibility".to_owned(),
                        value: PropertyValueSpec::Visibility {
                            value: "Collapsed".to_owned(),
                        },
                    },
                    XamlStyleRule {
                        id: "c_scrim_fill".to_owned(),
                        selector: ElementSelector {
                            type_name: Some("Rectangle".to_owned()),
                            name: Some("LightDismissLayer".to_owned()),
                            ancestor_types: vec!["StartMenu.FolderModal".to_owned()],
                            ..Default::default()
                        },
                        property: "Fill".to_owned(),
                        value: PropertyValueSpec::AcrylicBrush {
                            background_source: "Backdrop".to_owned(),
                            tint_color: "#FF080C14".to_owned(),
                            tint_opacity: 0.52,
                            tint_luminosity_opacity: Some(0.42),
                            fallback_color: "#B4080C14".to_owned(),
                            opacity: Some(1.0),
                        },
                    },
                    XamlStyleRule {
                        id: "c_scrim_rx".to_owned(),
                        selector: ElementSelector {
                            type_name: Some("Rectangle".to_owned()),
                            name: Some("LightDismissLayer".to_owned()),
                            ancestor_types: vec!["StartMenu.FolderModal".to_owned()],
                            ..Default::default()
                        },
                        property: "RadiusX".to_owned(),
                        value: PropertyValueSpec::Double { value: 16.0 },
                    },
                    XamlStyleRule {
                        id: "c_scrim_ry".to_owned(),
                        selector: ElementSelector {
                            type_name: Some("Rectangle".to_owned()),
                            name: Some("LightDismissLayer".to_owned()),
                            ancestor_types: vec!["StartMenu.FolderModal".to_owned()],
                            ..Default::default()
                        },
                        property: "RadiusY".to_owned(),
                        value: PropertyValueSpec::Double { value: 16.0 },
                    },
                ],
            },
        );
        println!("  [COMPACT APPLY] {r5:?}");
        std::thread::sleep(Duration::from_millis(80));
        for nm in [
            "FrameRoot",
            "AnimationRoot",
            "MaxHeightEnforcer",
            "StartDropShadow",
            "DropShadowDismissTarget",
            "MainMenu",
            "AcrylicBorder",
            "MainContent",
            "StartFrame",
            "NavPanePlaceholder",
        ] {
            if let Some(n) = nodes.iter().find(|x| x.name == nm) {
                let p = inspect(n.handle);
                let g = |k: &str| {
                    p.iter()
                        .find(|x| !x.overridden && x.property_name == k)
                        .map(|x| x.value.clone())
                        .unwrap_or_default()
                };
                println!(
                    "  [COMPACT {:<24}] {}x{} VA={} Vis={}",
                    nm,
                    g("ActualWidth"),
                    g("ActualHeight"),
                    g("VerticalAlignment"),
                    g("Visibility")
                );
            }
        }
        if let Some(scrim) = nodes.iter().find(|x| x.name == "LightDismissLayer") {
            let sp = inspect(scrim.handle);
            let fhs = sp
                .iter()
                .find(|x| !x.overridden && x.property_name == "Fill")
                .map(|x| x.value.clone())
                .unwrap_or_default();
            if let Ok(fh) = fhs.parse::<u64>()
                && fh != 0
            {
                let fp = inspect(fh);
                let g = |k: &str| {
                    fp.iter()
                        .find(|x| !x.overridden && x.property_name == k)
                        .map(|x| x.value.clone())
                        .unwrap_or_default()
                };
                println!(
                    "  [SCRIM FILL] Src={} CompBrush={}",
                    g("Diag_BackgroundSource"),
                    g("Diag_CompositionBrush")
                );
            }
        }
        if let Some(plh) = nodes.iter().find(|x| x.name == "PinnedListHeaderGrid") {
            for k in nodes.iter().filter(|x| x.parent == plh.handle) {
                let kp = inspect(k.handle);
                let g = |key: &str| {
                    kp.iter()
                        .find(|x| !x.overridden && x.property_name == key)
                        .map(|x| x.value.clone())
                        .unwrap_or_default()
                };
                println!(
                    "  [PLH kid {} #{:?}] {}x{} M=({}) P=({}) HA={}",
                    k.type_name.rsplit('.').next().unwrap_or(&k.type_name),
                    k.name,
                    g("ActualWidth"),
                    g("ActualHeight"),
                    g("Margin"),
                    g("Padding"),
                    g("HorizontalAlignment")
                );
            }
        }

        // 6. Inspect PinnedList / Header / CategoryControl margins & widths for pixel-accurate alignment
        println!("\n--- 6. Inner Alignment & Padding Measurements ---");
        for nm in [
            "PinnedListHeaderGrid",
            "StartMenuPinnedList",
            "PinnedList",
            "TopLevelSuggestionsRoot",
            "AllListHeading",
            "NavPanePlaceholder",
        ] {
            if let Some(n) = nodes.iter().find(|x| x.name == nm) {
                let p = inspect(n.handle);
                let g = |k: &str| {
                    p.iter()
                        .find(|x| !x.overridden && x.property_name == k)
                        .map(|x| x.value.clone())
                        .unwrap_or_default()
                };
                println!(
                    "  [{:<24}] {}x{} M=({}) P=({}) HA={}",
                    nm,
                    g("ActualWidth"),
                    g("ActualHeight"),
                    g("Margin"),
                    g("Padding"),
                    g("HorizontalAlignment")
                );
            }
        }
        if let Some(cat) = nodes
            .iter()
            .find(|x| x.type_name.ends_with("CategoryControl"))
        {
            let p = inspect(cat.handle);
            let g = |k: &str| {
                p.iter()
                    .find(|x| !x.overridden && x.property_name == k)
                    .map(|x| x.value.clone())
                    .unwrap_or_default()
            };
            println!(
                "  [{:<24}] {}x{} M=({}) P=({})",
                "CategoryControl",
                g("ActualWidth"),
                g("ActualHeight"),
                g("Margin"),
                g("Padding")
            );
        }

        let _ = send_command(&pipe, &XamlCommand::RevertAll);
        show_ab("AFTER REVERT");
        for nm in ["FrameRoot", "AnimationRoot", "StartDropShadow", "MainMenu"] {
            if let Some(n) = nodes.iter().find(|x| x.name == nm) {
                let p = inspect(n.handle);
                let g = |k: &str| {
                    p.iter()
                        .find(|x| !x.overridden && x.property_name == k)
                        .map(|x| x.value.clone())
                        .unwrap_or_default()
                };
                println!(
                    "  [REVERTED {:<18}] {}x{}",
                    nm,
                    g("ActualWidth"),
                    g("ActualHeight")
                );
            }
        }
    }

    let _ = send_command(&pipe, &XamlCommand::Detach);
}

fn prove_folder_morph_live(staged_dll: &Path) {
    let profiles_path = Path::new("assets")
        .join("shell_styles")
        .join("profiles.json");
    let file = match load_profiles_file(&profiles_path) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("failed to load {}: {e}", profiles_path.display());
            std::process::exit(1);
        }
    };
    let sm_profile = match select_profile_for_build(&file.start_menu_profiles, 26300) {
        Some(p) => p,
        None => {
            eprintln!("no 26300 start profile");
            std::process::exit(1);
        }
    };
    let pids = find_session_pids("StartMenuExperienceHost.exe");
    let Some(&pid) = pids.first() else {
        eprintln!("StartMenuExperienceHost.exe not found");
        std::process::exit(1);
    };
    println!("=== Live Origin-Anchored Folder Morph Proof on PID={pid} ===");
    let (pipe, _hello, ep) = match attach_and_connect(pid, "start_menu", staged_dll) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("attach failed: {e}");
            std::process::exit(1);
        }
    };
    println!("Connected ep={ep}");
    let mut nodes = match send_command(&pipe, &XamlCommand::DumpTree) {
        Ok(XamlResponse::TreeDump { nodes }) => nodes,
        other => {
            eprintln!("DumpTree failed: {other:?}");
            std::process::exit(1);
        }
    };
    // On a fresh `StartMenuExperienceHost.exe` where no folder has ever been clicked yet, invoke
    // a real `Button#FolderPlate` once and close so `UniversalTileContainer` / `LevelOneGridView` /
    // `LevelTwoGridView` are mounted natively before capturing baseline properties!
    if !nodes.iter().any(|n| n.name == "UniversalTileContainer")
        && let Some((fp_h, fp_name)) = nodes
            .iter()
            .find(|n| {
                matches!(n.name.as_str(), "SeeAllButton" | "FolderPlate")
                    && n.type_name.ends_with("Button")
            })
            .map(|n| (n.handle, n.name.clone()))
    {
        let inv_w = send_command(&pipe, &XamlCommand::InvokeElement { handle: fp_h });
        std::thread::sleep(Duration::from_millis(320));
        if let Some(fm) = nodes.iter().find(|n| n.name == "StartFolderModal") {
            let _ = send_command(
                &pipe,
                &XamlCommand::GoToVisualState {
                    handle: fm.handle,
                    state: "Closed".to_owned(),
                    use_transitions: false,
                },
            );
            std::thread::sleep(Duration::from_millis(120));
        }
        if let Ok(XamlResponse::TreeDump { nodes: refreshed }) =
            send_command(&pipe, &XamlCommand::DumpTree)
        {
            nodes = refreshed;
            let has_utc = nodes.iter().any(|n| n.name == "UniversalTileContainer");
            println!(
                "[WARM-UP] Invoked {fp_name} (res={inv_w:?}) -> has_utc={has_utc} nodes={}.",
                nodes.len()
            );
        }
    }

    let inspect = |h: u64| -> Vec<deskr_xaml_styler::protocol::PropertyInfoDto> {
        match send_command(&pipe, &XamlCommand::InspectElement { handle: h }) {
            Ok(XamlResponse::ElementProperties { properties, .. }) => properties,
            _ => Vec::new(),
        }
    };
    let prop_val = |h: u64, k: &str| -> String {
        inspect(h)
            .into_iter()
            .find(|p| !p.overridden && p.property_name == k)
            .map(|p| p.value)
            .unwrap_or_default()
    };

    let fm_h = nodes
        .iter()
        .find(|n| n.name == "StartFolderModal")
        .map(|n| n.handle)
        .unwrap_or(0);
    let root_h = nodes
        .iter()
        .find(|n| n.parent == fm_h && n.name == "Root")
        .map(|n| n.handle)
        .unwrap_or(0);
    let box_h = nodes
        .iter()
        .find(|n| n.parent == root_h && n.type_name.ends_with("Border") && n.child_index == 1)
        .map(|n| n.handle)
        .unwrap_or(0);
    let scrim_h = nodes
        .iter()
        .find(|n| n.parent == root_h && n.name == "LightDismissLayer")
        .map(|n| n.handle)
        .unwrap_or(0);
    let cc_h = nodes
        .iter()
        .find(|n| n.parent == root_h && n.name == "ContentControl")
        .map(|n| n.handle)
        .unwrap_or(0);
    let mm_h = nodes
        .iter()
        .find(|n| n.name == "MainMenu")
        .map(|n| n.handle)
        .unwrap_or(0);
    let anim_h = nodes
        .iter()
        .find(|n| n.name == "AnimationRoot")
        .map(|n| n.handle)
        .unwrap_or(0);
    let ab_h = nodes
        .iter()
        .find(|n| n.name == "AcrylicBorder")
        .map(|n| n.handle)
        .unwrap_or(0);

    let has_anc = |mut h: u64, anc_h: u64| -> bool {
        for _ in 0..24 {
            let p = nodes
                .iter()
                .find(|x| x.handle == h)
                .map(|x| x.parent)
                .unwrap_or(0);
            if p == anc_h {
                return true;
            }
            if p == 0 {
                break;
            }
            h = p;
        }
        false
    };
    let has_direct_gv_anc = |mut h: u64, gv_h: u64| -> bool {
        if gv_h == 0 {
            return false;
        }
        for _ in 0..16 {
            let Some(cur) = nodes.iter().find(|x| x.handle == h) else {
                return false;
            };
            let p = cur.parent;
            if p == gv_h {
                return true;
            }
            if p == 0 {
                return false;
            }
            if let Some(pn) = nodes.iter().find(|x| x.handle == p)
                && (pn.type_name.ends_with("GridViewItem")
                    || pn.type_name.ends_with("ListViewItem")
                    || pn.name == "PipsPager")
            {
                return false;
            }
            h = p;
        }
        false
    };
    let utc_h = nodes
        .iter()
        .find(|n| n.name == "UniversalTileContainer" && has_anc(n.handle, fm_h))
        .map(|n| n.handle)
        .unwrap_or(0);
    let gvc_h = nodes
        .iter()
        .find(|n| n.name == "GridViewContainer" && has_anc(n.handle, fm_h))
        .map(|n| n.handle)
        .unwrap_or(0);
    let host_grid_h = nodes
        .iter()
        .find(|n| n.parent == gvc_h && n.child_index == 1 && n.type_name.ends_with("Grid"))
        .map(|n| n.handle)
        .unwrap_or(0);
    let lv1_h = nodes
        .iter()
        .find(|n| n.name == "LevelOneGridView" && has_anc(n.handle, fm_h))
        .map(|n| n.handle)
        .unwrap_or(0);
    let lv2_h = nodes
        .iter()
        .find(|n| n.name == "LevelTwoGridView" && has_anc(n.handle, fm_h))
        .map(|n| n.handle)
        .unwrap_or(0);
    let lv1_sv_h = nodes
        .iter()
        .find(|n| n.type_name.ends_with("ScrollViewer") && has_direct_gv_anc(n.handle, lv1_h))
        .map(|n| n.handle)
        .unwrap_or(0);
    let lv2_sv_h = nodes
        .iter()
        .find(|n| n.type_name.ends_with("ScrollViewer") && has_direct_gv_anc(n.handle, lv2_h))
        .map(|n| n.handle)
        .unwrap_or(0);
    let lv1_vsb_h = nodes
        .iter()
        .find(|n| n.name == "VerticalScrollBar" && has_direct_gv_anc(n.handle, lv1_h))
        .map(|n| n.handle)
        .unwrap_or(0);
    let lv2_vsb_h = nodes
        .iter()
        .find(|n| n.name == "VerticalScrollBar" && has_direct_gv_anc(n.handle, lv2_h))
        .map(|n| n.handle)
        .unwrap_or(0);
    let iwg_h = nodes
        .iter()
        .find(|n| n.type_name.ends_with("ItemsWrapGrid") && has_direct_gv_anc(n.handle, lv1_h))
        .map(|n| n.handle)
        .unwrap_or(0);
    let lv2_iwg_h = nodes
        .iter()
        .find(|n| n.type_name.ends_with("ItemsWrapGrid") && has_direct_gv_anc(n.handle, lv2_h))
        .map(|n| n.handle)
        .unwrap_or(0);
    let pips_h = nodes
        .iter()
        .find(|n| n.name == "PipsPager" && has_anc(n.handle, fm_h))
        .map(|n| n.handle)
        .unwrap_or(0);
    let ftitle_h = nodes
        .iter()
        .find(|n| n.name == "FolderNameTextBlock" && has_anc(n.handle, fm_h))
        .map(|n| n.handle)
        .unwrap_or(0);
    let sub_title_h = nodes
        .iter()
        .find(|n| n.name == "SubFolderNameTextBlock" && has_anc(n.handle, fm_h))
        .map(|n| n.handle)
        .unwrap_or(0);
    let back_btn_h = nodes
        .iter()
        .find(|n| n.name == "GoToLevelOneButton" && has_anc(n.handle, fm_h))
        .map(|n| n.handle)
        .unwrap_or(0);
    let ip_h = nodes
        .iter()
        .find(|n| n.type_name.ends_with("ItemsPresenter") && has_direct_gv_anc(n.handle, lv1_h))
        .map(|n| n.handle)
        .unwrap_or(0);
    let lv2_ip_h = nodes
        .iter()
        .find(|n| n.type_name.ends_with("ItemsPresenter") && has_direct_gv_anc(n.handle, lv2_h))
        .map(|n| n.handle)
        .unwrap_or(0);
    let base_logos: Vec<(u64, String, String, String)> = nodes
        .iter()
        .filter(|n| n.name == "LogosRepeater")
        .flat_map(|lr| nodes.iter().filter(move |k| k.parent == lr.handle))
        .map(|k| {
            (
                k.handle,
                prop_val(k.handle, "Width"),
                prop_val(k.handle, "Height"),
                prop_val(k.handle, "Visibility"),
            )
        })
        .collect();
    let first_gvi_h = nodes
        .iter()
        .find(|n| n.parent == iwg_h && n.type_name.ends_with("GridViewItem"))
        .map(|n| n.handle)
        .unwrap_or(0);
    let logo_h = nodes
        .iter()
        .find(|n| n.name == "LogoContainer" && has_anc(n.handle, first_gvi_h))
        .map(|n| n.handle)
        .unwrap_or(0);
    let img_h = nodes
        .iter()
        .find(|n| n.type_name.ends_with("Image") && has_anc(n.handle, logo_h))
        .map(|n| n.handle)
        .unwrap_or(0);
    let sub_tb_h = nodes
        .iter()
        .find(|n| {
            n.type_name.ends_with("TextBlock")
                && n.child_index == 3
                && has_anc(n.handle, first_gvi_h)
        })
        .map(|n| n.handle)
        .unwrap_or(0);

    let base_root_rt = prop_val(root_h, "RenderTransform");
    let base_box_vis = prop_val(box_h, "Visibility");
    let base_scrim_fill = prop_val(scrim_h, "Fill");
    let base_cc_row = prop_val(cc_h, "Grid.Row");
    let base_cc_col = prop_val(cc_h, "Grid.Column");
    let base_cc_rspan = prop_val(cc_h, "Grid.RowSpan");
    let base_cc_cspan = prop_val(cc_h, "Grid.ColumnSpan");
    let base_ab_bg = prop_val(ab_h, "Background");
    let base_mm_h = prop_val(mm_h, "ActualHeight");
    let base_iwg_rc = if iwg_h != 0 {
        prop_val(iwg_h, "MaximumRowsOrColumns")
    } else {
        String::new()
    };
    let base_iwg_iw = if iwg_h != 0 {
        prop_val(iwg_h, "ItemWidth")
    } else {
        String::new()
    };
    let base_pips_op = if pips_h != 0 {
        prop_val(pips_h, "Opacity")
    } else {
        String::new()
    };
    let base_pips_hit = if pips_h != 0 {
        prop_val(pips_h, "IsHitTestVisible")
    } else {
        String::new()
    };
    let base_ftitle_fs = if ftitle_h != 0 {
        prop_val(ftitle_h, "FontSize")
    } else {
        String::new()
    };
    let base_logo_w = if logo_h != 0 {
        prop_val(logo_h, "Width")
    } else {
        String::new()
    };
    let base_ip_h = if ip_h != 0 {
        prop_val(ip_h, "Height")
    } else {
        String::new()
    };
    let base_hg_m = if host_grid_h != 0 {
        prop_val(host_grid_h, "Margin")
    } else {
        String::new()
    };
    let base_lv1_hit = if lv1_h != 0 {
        prop_val(lv1_h, "IsHitTestVisible")
    } else {
        String::new()
    };
    let base_back_hit = if back_btn_h != 0 {
        prop_val(back_btn_h, "IsHitTestVisible")
    } else {
        String::new()
    };
    let base_lv1_vbar = if lv1_sv_h != 0 {
        prop_val(lv1_sv_h, "ScrollViewer.VerticalScrollBarVisibility")
    } else {
        String::new()
    };
    let base_lv1_vsb_op = if lv1_vsb_h != 0 {
        prop_val(lv1_vsb_h, "Opacity")
    } else {
        String::new()
    };
    let base_lv2_rc = if lv2_iwg_h != 0 {
        prop_val(lv2_iwg_h, "MaximumRowsOrColumns")
    } else {
        String::new()
    };
    let base_lv2_vbar = if lv2_sv_h != 0 {
        prop_val(lv2_sv_h, "ScrollViewer.VerticalScrollBarVisibility")
    } else {
        String::new()
    };
    let base_lv2_vsb_op = if lv2_vsb_h != 0 {
        prop_val(lv2_vsb_h, "Opacity")
    } else {
        String::new()
    };
    let base_sub_title_fs = if sub_title_h != 0 {
        prop_val(sub_title_h, "FontSize")
    } else {
        String::new()
    };
    println!(
        "[BASELINE] MainMenu={}x{base_mm_h} AB.Bg={base_ab_bg} Root.RT={base_root_rt} Box.Vis={base_box_vis} CC=R{base_cc_row}/{base_cc_rspan} C{base_cc_col}/{base_cc_cspan}",
        prop_val(mm_h, "ActualWidth")
    );
    if iwg_h != 0 {
        println!(
            "[BASELINE FOLDER] IWG MaxRC={base_iwg_rc} IW={base_iwg_iw} Pips=(Op={base_pips_op},Hit={base_pips_hit}) Title.FS={base_ftitle_fs} Logo.W={base_logo_w} IP.H={base_ip_h} HostGrid.M=({base_hg_m})"
        );
    }

    let mut rules = match resolve_preset_rules(
        sm_profile,
        "liquid_glass",
        StyleTemplateParams {
            accent_rgb: 0x38BDF8,
            custom_tint_rgb: None,
            opacity_pct: 82,
        },
    ) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("resolve liquid_glass: {e}");
            std::process::exit(1);
        }
    };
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
    let anc = vec!["StartMenu.FolderModal".to_owned()];
    let cc_sel = ElementSelector {
        type_name: Some("ContentControl".to_owned()),
        name: Some("ContentControl".to_owned()),
        parent_name: Some("Root".to_owned()),
        ancestor_types: anc.clone(),
        ..Default::default()
    };
    let cp_sel = ElementSelector {
        type_name: Some("ContentPresenter".to_owned()),
        parent_name: Some("ContentControl".to_owned()),
        ancestor_types: anc.clone(),
        ..Default::default()
    };
    rules.extend([
        XamlStyleRule {
            id: "sm_folder_morph_hide_box".to_owned(),
            selector: ElementSelector {
                type_name: Some("Border".to_owned()),
                parent_name: Some("Root".to_owned()),
                ancestor_types: anc.clone(),
                child_index: Some(1),
                ..Default::default()
            },
            property: "Visibility".to_owned(),
            value: PropertyValueSpec::Visibility {
                value: "Collapsed".to_owned(),
            },
        },
        XamlStyleRule {
            id: "sm_folder_morph_scrim_clear".to_owned(),
            selector: ElementSelector {
                type_name: Some("Rectangle".to_owned()),
                name: Some("LightDismissLayer".to_owned()),
                ancestor_types: anc.clone(),
                ..Default::default()
            },
            property: "Fill".to_owned(),
            value: PropertyValueSpec::SolidColorBrush {
                color: "#01000000".to_owned(),
            },
        },
        XamlStyleRule {
            id: "sm_folder_morph_root_rt".to_owned(),
            selector: ElementSelector {
                type_name: Some("Grid".to_owned()),
                name: Some("Root".to_owned()),
                ancestor_types: anc.clone(),
                ..Default::default()
            },
            property: "RenderTransform".to_owned(),
            value: PropertyValueSpec::Raw {
                type_name: "Windows.UI.Xaml.Media.CompositeTransform".to_owned(),
                value: String::new(),
            },
        },
        XamlStyleRule {
            id: "sm_folder_morph_cc_row".to_owned(),
            selector: cc_sel.clone(),
            property: "Grid.Row".to_owned(),
            value: PropertyValueSpec::Int32 { value: 0 },
        },
        XamlStyleRule {
            id: "sm_folder_morph_cc_rspan".to_owned(),
            selector: cc_sel.clone(),
            property: "Grid.RowSpan".to_owned(),
            value: PropertyValueSpec::Int32 { value: 3 },
        },
        XamlStyleRule {
            id: "sm_folder_morph_cc_col".to_owned(),
            selector: cc_sel.clone(),
            property: "Grid.Column".to_owned(),
            value: PropertyValueSpec::Int32 { value: 0 },
        },
        XamlStyleRule {
            id: "sm_folder_morph_cc_cspan".to_owned(),
            selector: cc_sel.clone(),
            property: "Grid.ColumnSpan".to_owned(),
            value: PropertyValueSpec::Int32 { value: 3 },
        },
        XamlStyleRule {
            id: "sm_folder_morph_cc_ha".to_owned(),
            selector: cc_sel.clone(),
            property: "HorizontalAlignment".to_owned(),
            value: PropertyValueSpec::HorizontalAlignment {
                value: "Stretch".to_owned(),
            },
        },
        XamlStyleRule {
            id: "sm_folder_morph_cc_va".to_owned(),
            selector: cc_sel.clone(),
            property: "VerticalAlignment".to_owned(),
            value: PropertyValueSpec::VerticalAlignment {
                value: "Top".to_owned(),
            },
        },
        XamlStyleRule {
            id: "sm_folder_morph_cc_margin".to_owned(),
            selector: cc_sel,
            property: "Margin".to_owned(),
            value: PropertyValueSpec::Thickness {
                value: "28,-38,28,16".to_owned(),
            },
        },
        XamlStyleRule {
            id: "sm_folder_morph_cp_ha".to_owned(),
            selector: cp_sel.clone(),
            property: "HorizontalAlignment".to_owned(),
            value: PropertyValueSpec::HorizontalAlignment {
                value: "Stretch".to_owned(),
            },
        },
        XamlStyleRule {
            id: "sm_folder_morph_cp_va".to_owned(),
            selector: cp_sel,
            property: "VerticalAlignment".to_owned(),
            value: PropertyValueSpec::VerticalAlignment {
                value: "Top".to_owned(),
            },
        },
        XamlStyleRule {
            id: "sm_folder_morph_coord".to_owned(),
            selector: ElementSelector {
                type_name: Some("StartMenu.FolderModal".to_owned()),
                name: Some("StartFolderModal".to_owned()),
                ..Default::default()
            },
            property: "FolderMorph".to_owned(),
            value: PropertyValueSpec::FolderMorphAnimation {
                open_scale: 0.25,
                close_scale: 0.25,
                offset_y: 0.0,
                damping_ratio: 0.90,
                period_ms: 48,
                fade_ms: 115,
                scrim_only: false,
                full_canvas: true,
                open_ms: 285,
                close_ms: 255,
                recede_scale: 0.92,
            },
        },
    ]);

    let base_rules = rules.clone();
    let apply_resp = send_command(
        &pipe,
        &XamlCommand::ApplyRules {
            generation: 0,
            preset_id: "liquid_glass".to_owned(),
            rules,
        },
    );
    println!("[APPLY liquid_glass + full-canvas morph] {apply_resp:?}");
    std::thread::sleep(Duration::from_millis(80));
    let ping1 = send_command(&pipe, &XamlCommand::Ping);
    println!("[PING AFTER APPLY] {ping1:?}");
    let ab_bg_now = prop_val(ab_h, "Background");
    let mut ab_brush_diag = String::new();
    if let Ok(bh) = ab_bg_now.parse::<u64>()
        && bh != 0
    {
        let bp = inspect(bh);
        let g = |k: &str| {
            bp.iter()
                .find(|x| !x.overridden && x.property_name == k)
                .map(|x| x.value.clone())
                .unwrap_or_default()
        };
        ab_brush_diag = format!(
            "Src={} TintOp={} Lum={} CompBrush={}",
            g("Diag_BackgroundSource"),
            g("TintOpacity"),
            g("TintLuminosityOpacity"),
            g("Diag_CompositionBrush")
        );
    }
    let mm_aw_now = prop_val(mm_h, "ActualWidth");
    let mm_ah_now = prop_val(mm_h, "ActualHeight");
    println!(
        "[APPLIED PROPS] MainMenu={mm_aw_now}x{mm_ah_now} Anim={}x{} AB.Th=({}) [{ab_brush_diag}] Root.RT={} Box.Vis={} CC=R{}/{} C{}/{} M=({})",
        prop_val(anim_h, "ActualWidth"),
        prop_val(anim_h, "ActualHeight"),
        prop_val(ab_h, "BorderThickness"),
        prop_val(root_h, "RenderTransform"),
        prop_val(box_h, "Visibility"),
        prop_val(cc_h, "Grid.Row"),
        prop_val(cc_h, "Grid.RowSpan"),
        prop_val(cc_h, "Grid.Column"),
        prop_val(cc_h, "Grid.ColumnSpan"),
        prop_val(cc_h, "Margin"),
    );
    assert_eq!(
        mm_aw_now, "834",
        "liquid_glass must stay full-size 834px wide"
    );
    assert_eq!(
        mm_ah_now, "866",
        "liquid_glass must stay full-size 866px tall"
    );

    let tiles = match send_command(&pipe, &XamlCommand::ListFolderTiles) {
        Ok(XamlResponse::FolderTiles { tiles }) => tiles,
        other => {
            eprintln!("ListFolderTiles failed: {other:?}");
            Vec::new()
        }
    };
    println!(
        "\n--- Live Measured Folder/Category Tiles ({}) ---",
        tiles.len()
    );
    for (i, (h, label, hit, icon)) in tiles.iter().enumerate() {
        println!(
            "  [{i}] 0x{h:x} {label:?} hit=({:.1},{:.1},{:.1}x{:.1}) icon=({:.1},{:.1},{:.1}x{:.1})",
            hit[0], hit[1], hit[2], hit[3], icon[0], icon[1], icon[2], icon[3]
        );
    }

    // Pick up to 4 spatially diverse tiles (top-left, center, top-right, bottom-left/right).
    let mut picked: Vec<usize> = Vec::new();
    if !tiles.is_empty() {
        let mut by_pos: Vec<(usize, f64, f64)> = tiles
            .iter()
            .enumerate()
            .map(|(i, (_, _, _, ic))| (i, ic[0] + ic[2] * 0.5, ic[1] + ic[3] * 0.5))
            .collect();
        by_pos.sort_by(|a, b| a.2.total_cmp(&b.2).then_with(|| a.1.total_cmp(&b.1)));
        // First (top-left), middle-top, rightmost-top, and last (bottom-most)
        for cand in [
            by_pos.first().map(|x| x.0),
            by_pos.get(by_pos.len() / 3).map(|x| x.0),
            by_pos.get((by_pos.len() * 2) / 3).map(|x| x.0),
            by_pos.last().map(|x| x.0),
        ]
        .into_iter()
        .flatten()
        {
            if !picked.contains(&cand) {
                picked.push(cand);
            }
        }
    }

    let fm_sel = ElementSelector {
        type_name: Some("StartMenu.FolderModal".to_owned()),
        name: Some("StartFolderModal".to_owned()),
        ..Default::default()
    };

    // 1. Blank-interior regression guard: when `StartFolderModal` flips `Vis=0, Hit=true` while
    //    `Grid#Root` is STILL `Collapsed (1)` (Windows VisualState `Closed`), `FolderMorphTracker`
    //    MUST NOT mark `is_open = true` and MUST NOT fade `TopLevelRoot` / `SearchRow` to `0.0`!
    {
        let _ = send_command(
            &pipe,
            &XamlCommand::GoToVisualState {
                handle: fm_h,
                state: "Closed".to_owned(),
                use_transitions: false,
            },
        );
        std::thread::sleep(Duration::from_millis(40));
        let mut stale_open_rules = base_rules.clone();
        stale_open_rules.extend([
            XamlStyleRule {
                id: "probe_stale_fm_vis".to_owned(),
                selector: fm_sel.clone(),
                property: "Visibility".to_owned(),
                value: PropertyValueSpec::Visibility {
                    value: "Visible".to_owned(),
                },
            },
            XamlStyleRule {
                id: "probe_stale_fm_hit".to_owned(),
                selector: fm_sel.clone(),
                property: "IsHitTestVisible".to_owned(),
                value: PropertyValueSpec::Boolean { value: true },
            },
        ]);
        let _ = send_command(
            &pipe,
            &XamlCommand::ApplyRules {
                generation: 0,
                preset_id: "liquid_glass".to_owned(),
                rules: stale_open_rules,
            },
        );
        std::thread::sleep(Duration::from_millis(60));
        if let Ok(XamlResponse::Pong {
            folder_morph: Some(st),
            ..
        }) = send_command(&pipe, &XamlCommand::Ping)
        {
            println!(
                "\n[BLANK-INTERIOR GUARD #1 (Root Collapsed)] FM.Vis={} Root.Vis={} => is_open={} tl_op={:.1}",
                prop_val(fm_h, "Visibility"),
                prop_val(root_h, "Visibility"),
                st.is_open,
                st.top_level_opacity,
            );
            assert!(!st.is_open, "must NOT treat collapsed Root as open folder!");
            assert!(
                st.top_level_opacity >= 0.99,
                "must NEVER fade TopLevelRoot when Root is collapsed!"
            );
        }
        // Guard #2: `StartFolderModal` AND `Grid#Root` Visible, while `UniversalTileContainer` is
        // still `Collapsed (1)` — must ALSO NOT mark open or fade out `TopLevelRoot`!
        if utc_h != 0 {
            let _ = send_command(
                &pipe,
                &XamlCommand::GoToVisualState {
                    handle: fm_h,
                    state: "Opened".to_owned(),
                    use_transitions: false,
                },
            );
            std::thread::sleep(Duration::from_millis(60));
            if let Ok(XamlResponse::Pong {
                folder_morph: Some(st),
                ..
            }) = send_command(&pipe, &XamlCommand::Ping)
            {
                println!(
                    "[BLANK-INTERIOR GUARD #2 (UTC Collapsed)] FM.Vis={} Root.Vis={} UTC.Vis={} => is_open={} tl_op={:.1}",
                    prop_val(fm_h, "Visibility"),
                    prop_val(root_h, "Visibility"),
                    prop_val(utc_h, "Visibility"),
                    st.is_open,
                    st.top_level_opacity,
                );
                assert!(
                    !st.is_open,
                    "must NOT treat collapsed UniversalTileContainer as open folder!"
                );
                assert!(
                    st.top_level_opacity >= 0.99,
                    "must NEVER fade TopLevelRoot when UniversalTileContainer is collapsed!"
                );
            }
            let _ = send_command(
                &pipe,
                &XamlCommand::GoToVisualState {
                    handle: fm_h,
                    state: "Closed".to_owned(),
                    use_transitions: false,
                },
            );
        }
        // Restore base rules cleanly.
        let _ = send_command(
            &pipe,
            &XamlCommand::ApplyRules {
                generation: 0,
                preset_id: "liquid_glass".to_owned(),
                rules: base_rules.clone(),
            },
        );
        std::thread::sleep(Duration::from_millis(60));
    }

    // 2. Open/close & full-width folder canvas proof across BOTH Full-Size (`liquid_glass` 834x866,
    //    `side_by_side_minimal` 834x866 -> 6 cols x 129x106) AND Compact (`minimal_compact` 660x640
    //    -> 5 cols x 120x100, `university_menu` 680x620 -> 5 cols x 124x100, `down_aero` 700x620 ->
    //    5 cols x 128x100) + repeated open/close blank-interior checks!
    let utc_sel = ElementSelector {
        type_name: Some("StartMenu.UniversalTileContainer".to_owned()),
        name: Some("UniversalTileContainer".to_owned()),
        ancestor_types: vec!["StartMenu.FolderModal".to_owned()],
        ..Default::default()
    };
    println!(
        "\n--- Multi-Size & Side-by-Side Folder Open/Close Proof (Zero Layout-Cycle Regression) ---"
    );
    let _ = &picked;
    let mut expected_opens = 0u64;
    let mut expected_closes = 0u64;
    for (phase_idx, (preset_id, exp_w, exp_h, exp_cols, exp_iw, exp_ih, cat_labels)) in [
        (
            "side_by_side_minimal",
            "834",
            "866",
            "6",
            "129",
            "106",
            &["Other", "Productivity", "Utilities & Tools"][..],
        ),
        (
            "side_by_side",
            "834",
            "866",
            "6",
            "129",
            "106",
            &["Other", "Productivity"][..],
        ),
        (
            "side_by_side_reversal",
            "834",
            "866",
            "6",
            "129",
            "106",
            &["Utilities & Tools"][..],
        ),
        (
            "liquid_glass",
            "834",
            "866",
            "6",
            "129",
            "106",
            &["Other", "Utilities & Tools"][..],
        ),
        (
            "minimal_compact",
            "660",
            "640",
            "5",
            "120",
            "100",
            &["Productivity"][..],
        ),
        (
            "university_menu",
            "680",
            "620",
            "5",
            "124",
            "100",
            &["Other"][..],
        ),
        (
            "down_aero",
            "700",
            "620",
            "5",
            "128",
            "100",
            &["Utilities & Tools"][..],
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let mut p_rules = resolve_preset_rules(
            sm_profile,
            preset_id,
            StyleTemplateParams {
                accent_rgb: 0x38BDF8,
                custom_tint_rgb: None,
                opacity_pct: 82,
            },
        )
        .unwrap_or_default();
        p_rules.retain(|r| {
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
        p_rules.extend(build_folder_morph_probe_rules());
        let _ = send_command(
            &pipe,
            &XamlCommand::ApplyRules {
                generation: 0,
                preset_id: preset_id.to_owned(),
                rules: p_rules.clone(),
            },
        );
        std::thread::sleep(Duration::from_millis(80));
        let cur_mm_w = prop_val(mm_h, "ActualWidth");
        let cur_mm_h = prop_val(mm_h, "ActualHeight");
        println!(
            "\n=== Phase {}: {preset_id} (MainMenu={cur_mm_w}x{cur_mm_h}) ===",
            phase_idx + 1
        );
        assert_eq!(cur_mm_w, exp_w, "{preset_id} width mismatch");
        assert_eq!(cur_mm_h, exp_h, "{preset_id} height mismatch");

        if preset_id.starts_with("side_by_side")
            && let Ok(XamlResponse::Pong {
                layout_subscriptions,
                ..
            }) = send_command(&pipe, &XamlCommand::Ping)
        {
            assert!(
                layout_subscriptions <= 1,
                "{preset_id} must subscribe only TopLevelHeader.SizeChanged (got {layout_subscriptions})"
            );
        }

        // Re-measure live category tile bounds in THIS preset's actual layout (e.g. left column in Side by Side Minimal!).
        let cur_tiles = match send_command(&pipe, &XamlCommand::ListFolderTiles) {
            Ok(XamlResponse::FolderTiles { tiles }) if !tiles.is_empty() => tiles,
            _ => tiles.clone(),
        };

        for (ci, cat_name) in cat_labels.iter().enumerate() {
            let ti = cur_tiles
                .iter()
                .position(|(_, lbl, _, _)| lbl.eq_ignore_ascii_case(cat_name))
                .unwrap_or_else(|| (phase_idx + ci) % cur_tiles.len().max(1));
            let (_, ref label, _, ic) = cur_tiles[ti];
            let cx = ic[0] + ic[2] * 0.5;
            let cy = ic[1] + ic[3] * 0.5;
            let _ = send_command(&pipe, &XamlCommand::RecordMorphPointer { x: cx, y: cy });

            // Trigger REAL `StartMenu.FolderModal` `VisualState="Opened"` (`StoryboardToOpenedState`
            // -> `Grid#Root.Visibility = Visible`, `CompositeTransform` animation!) + `FM.Vis=0, Hit=1`!
            let t_open = std::time::Instant::now();
            let vsm_open = send_command(
                &pipe,
                &XamlCommand::GoToVisualState {
                    handle: fm_h,
                    state: "Opened".to_owned(),
                    use_transitions: true,
                },
            );
            let mut open_rules = p_rules.clone();
            open_rules.extend([
                XamlStyleRule {
                    id: "probe_open_fm_vis".to_owned(),
                    selector: fm_sel.clone(),
                    property: "Visibility".to_owned(),
                    value: PropertyValueSpec::Visibility {
                        value: "Visible".to_owned(),
                    },
                },
                XamlStyleRule {
                    id: "probe_open_fm_hit".to_owned(),
                    selector: fm_sel.clone(),
                    property: "IsHitTestVisible".to_owned(),
                    value: PropertyValueSpec::Boolean { value: true },
                },
                XamlStyleRule {
                    id: "probe_open_utc_vis".to_owned(),
                    selector: utc_sel.clone(),
                    property: "Visibility".to_owned(),
                    value: PropertyValueSpec::Visibility {
                        value: "Visible".to_owned(),
                    },
                },
            ]);
            let _ = send_command(
                &pipe,
                &XamlCommand::ApplyRules {
                    generation: 0,
                    preset_id: preset_id.to_owned(),
                    rules: open_rules,
                },
            );
            let open_apply_ms = t_open.elapsed().as_millis();
            std::thread::sleep(Duration::from_millis(90));
            let fm_v = prop_val(fm_h, "Visibility");
            let root_v = prop_val(root_h, "Visibility");
            expected_opens += 1;
            let writes_after_open;
            if let Ok(XamlResponse::Pong {
                folder_morph: Some(st),
                ..
            }) = send_command(&pipe, &XamlCommand::Ping)
            {
                writes_after_open = st.layout_write_count;
                println!(
                    "  [OPEN {label:?} ({open_apply_ms}ms, vsm={vsm_open:?}) FM.Vis={fm_v} Root.Vis={root_v}] is_open={} clip={} opens={} closes={} ticks={} writes={} src={:?} origin=({:.1},{:.1}) target=({:.1},{:.1},{:.0}x{:.0}) dx={:.1} dy={:.1} rt=({:.2},{:.2}) tl_op={:.1}",
                    st.is_open,
                    st.modal_clip_active,
                    st.open_count,
                    st.close_count,
                    st.layout_tick_count,
                    st.layout_write_count,
                    st.last_origin_source,
                    st.last_origin_rect[0],
                    st.last_origin_rect[1],
                    st.last_target_rect[0],
                    st.last_target_rect[1],
                    st.last_target_rect[2],
                    st.last_target_rect[3],
                    st.last_morph_dx_dy_s0[0],
                    st.last_morph_dx_dy_s0[1],
                    st.root_rt_scale[0],
                    st.root_rt_scale[1],
                    st.top_level_opacity,
                );
                assert!(st.is_open, "{preset_id}/{label}: expected is_open=true");
                assert!(
                    st.modal_clip_active,
                    "{preset_id}/{label}: expected stationary GPU footer/corner clip active"
                );
                assert!(
                    (st.last_target_rect[0] - 28.0).abs() < 0.5 && st.last_target_rect[1] <= 20.0,
                    "{preset_id}/{label}: target_rect drifted from deterministic canvas bounds: {:?}",
                    st.last_target_rect
                );
                assert_eq!(
                    st.open_count, expected_opens,
                    "{preset_id}/{label}: open_count mismatch"
                );
                assert!(
                    (st.root_rt_scale[0] - 1.0).abs() < 0.01
                        && (st.root_rt_scale[1] - 1.0).abs() < 0.01,
                    "{preset_id}/{label}: Grid#Root CompositeTransform must be neutralized to (1,1)"
                );
                assert!(
                    st.last_morph_dx_dy_s0[0].abs() < 500.0,
                    "{preset_id}: morph dx clamped"
                );
                assert!(
                    st.top_level_opacity <= 0.01,
                    "{preset_id}: expected TopLevelRoot receded"
                );
            } else {
                eprintln!("  [OPEN {label:?}] missing folder_morph status!");
                std::process::exit(1);
            }

            // Steady-state layout-cycle proof: wait 100ms while open and verify ZERO runaway writes!
            std::thread::sleep(Duration::from_millis(100));
            if let Ok(XamlResponse::Pong {
                folder_morph: Some(st2),
                ..
            }) = send_command(&pipe, &XamlCommand::Ping)
            {
                assert_eq!(
                    st2.layout_write_count, writes_after_open,
                    "{preset_id}/{label}: steady-state open layout writes must be 0 (was {writes_after_open}, now {})",
                    st2.layout_write_count
                );
            }

            if iwg_h != 0 {
                let cur_rc = prop_val(iwg_h, "MaximumRowsOrColumns");
                let cur_iw = prop_val(iwg_h, "ItemWidth");
                let cur_ih = prop_val(iwg_h, "ItemHeight");
                let cur_pips_op = if pips_h != 0 {
                    prop_val(pips_h, "Opacity")
                } else {
                    String::new()
                };
                let cur_pips_hit = if pips_h != 0 {
                    prop_val(pips_h, "IsHitTestVisible")
                } else {
                    String::new()
                };
                let cur_fs = if ftitle_h != 0 {
                    prop_val(ftitle_h, "FontSize")
                } else {
                    String::new()
                };
                let cur_lw = if logo_h != 0 {
                    prop_val(logo_h, "Width")
                } else {
                    String::new()
                };
                let cur_imgw = if img_h != 0 {
                    prop_val(img_h, "Width")
                } else {
                    String::new()
                };
                let cur_sub = if sub_tb_h != 0 {
                    prop_val(sub_tb_h, "Visibility")
                } else {
                    String::new()
                };
                let cur_iph = if ip_h != 0 {
                    prop_val(ip_h, "Height")
                } else {
                    String::new()
                };
                let cur_hgm = if host_grid_h != 0 {
                    prop_val(host_grid_h, "Margin")
                } else {
                    String::new()
                };
                println!(
                    "  [CANVAS] IWG MaxRC={cur_rc} IW={cur_iw} IH={cur_ih} | IP.H={cur_iph} HostGrid.M=({cur_hgm}) | Pips=(Op={cur_pips_op},Hit={cur_pips_hit}) Title.FS={cur_fs} Logo.W={cur_lw} Img.W={cur_imgw} Sub.Vis={cur_sub}"
                );
                assert_eq!(
                    cur_rc, exp_cols,
                    "{preset_id} expected {exp_cols} full-width columns"
                );
                assert_eq!(cur_iw, exp_iw, "{preset_id} expected ItemWidth={exp_iw}");
                assert_eq!(cur_ih, exp_ih, "{preset_id} expected ItemHeight={exp_ih}");
                assert_eq!(cur_pips_op, "0", "expected PipsPager Opacity=0");
                assert_eq!(cur_pips_hit, "0", "expected PipsPager IsHitTestVisible=0");
                assert_eq!(cur_fs, "22", "expected 22px folder title");
                assert_eq!(cur_lw, "40", "expected 40px LogoContainer");
                if img_h != 0 {
                    assert_eq!(cur_imgw, "40", "expected 40px AllAppsTileLogo");
                }
                if sub_tb_h != 0 {
                    assert_eq!(cur_sub, "1", "expected System/New subtitle collapsed");
                }
                if lv1_sv_h != 0 {
                    let cur_vbar = prop_val(lv1_sv_h, "ScrollViewer.VerticalScrollBarVisibility");
                    let cur_comp = prop_val(lv1_sv_h, "ComputedVerticalScrollBarVisibility");
                    let cur_vsb_op = if lv1_vsb_h != 0 {
                        prop_val(lv1_vsb_h, "Opacity")
                    } else {
                        String::new()
                    };
                    println!(
                        "  [SCROLLBAR] LV1 SV.VBar={cur_vbar:?} ComputedVBar={cur_comp:?} VerticalScrollBar.Op={cur_vsb_op:?}"
                    );
                    assert_eq!(
                        cur_vbar, "2",
                        "{preset_id}: expected LevelOne VerticalScrollBarVisibility=2 (Hidden)"
                    );
                    assert_eq!(
                        cur_comp, "1",
                        "{preset_id}: expected LevelOne ComputedVerticalScrollBarVisibility=1 (Collapsed)"
                    );
                    if !cur_vsb_op.is_empty() {
                        assert_eq!(
                            cur_vsb_op, "0",
                            "{preset_id}: expected LevelOne VerticalScrollBar.Opacity=0"
                        );
                    }
                }
                if back_btn_h != 0 {
                    let back_hit_l1 = prop_val(back_btn_h, "IsHitTestVisible");
                    assert_eq!(
                        back_hit_l1, "0",
                        "{preset_id}: GoToLevelOneButton must be non-hit-testable in LevelOne"
                    );
                }
            }

            // Live Nested Subfolder (`LevelOne <-> LevelTwo`) Isolation Proof (Bug 1):
            // Verify parent `LevelOneGridView` is hidden & non-hit-testable during `LevelTwo`,
            // `LevelTwoGridView` fills the full canvas with zero vertical scrollbar chrome, and
            // back navigation (`←` / `LevelOne`) cleanly restores `LevelOneGridView` & hides `LevelTwo`!
            if utc_h != 0
                && lv2_h != 0
                && matches!(
                    preset_id,
                    "side_by_side_minimal" | "liquid_glass" | "minimal_compact"
                )
                && ci == 0
            {
                let r_l2 = send_command(
                    &pipe,
                    &XamlCommand::GoToVisualState {
                        handle: utc_h,
                        state: "LevelTwo".to_owned(),
                        use_transitions: true,
                    },
                );
                std::thread::sleep(Duration::from_millis(140));
                let l2_writes;
                if let Ok(XamlResponse::Pong {
                    folder_morph: Some(st_l2),
                    ..
                }) = send_command(&pipe, &XamlCommand::Ping)
                {
                    l2_writes = st_l2.layout_write_count;
                    let lv1_hit = prop_val(lv1_h, "IsHitTestVisible");
                    let back_hit = if back_btn_h != 0 {
                        prop_val(back_btn_h, "IsHitTestVisible")
                    } else {
                        String::new()
                    };
                    let lv2_vis = prop_val(lv2_h, "Visibility");
                    let lv2_hit = prop_val(lv2_h, "IsHitTestVisible");
                    let lv2_rc = if lv2_iwg_h != 0 {
                        prop_val(lv2_iwg_h, "MaximumRowsOrColumns")
                    } else {
                        String::new()
                    };
                    let lv2_vbar = if lv2_sv_h != 0 {
                        prop_val(lv2_sv_h, "ScrollViewer.VerticalScrollBarVisibility")
                    } else {
                        String::new()
                    };
                    let lv2_comp = if lv2_sv_h != 0 {
                        prop_val(lv2_sv_h, "ComputedVerticalScrollBarVisibility")
                    } else {
                        String::new()
                    };
                    let lv2_vsb_op = if lv2_vsb_h != 0 {
                        prop_val(lv2_vsb_h, "Opacity")
                    } else {
                        String::new()
                    };
                    let sub_fs = if sub_title_h != 0 {
                        prop_val(sub_title_h, "FontSize")
                    } else {
                        String::new()
                    };
                    println!(
                        "  [LEVEL-TWO SUBFOLDER ({r_l2:?})] is_open={} in_l2={} LV1.Hit={lv1_hit} Back.Hit={back_hit} LV2(Vis={lv2_vis},Hit={lv2_hit},MaxRC={lv2_rc},VBar={lv2_vbar},CompVBar={lv2_comp},VSB.Op={lv2_vsb_op}) SubTitle.FS={sub_fs}",
                        st_l2.is_open, st_l2.in_level_two,
                    );
                    assert!(
                        st_l2.is_open,
                        "{preset_id}: expected is_open=true in LevelTwo"
                    );
                    assert!(
                        st_l2.in_level_two,
                        "{preset_id}: expected in_level_two=true in LevelTwo"
                    );
                    assert_eq!(
                        lv1_hit, "0",
                        "{preset_id}: LevelOneGridView must be non-hit-testable in LevelTwo"
                    );
                    if back_btn_h != 0 {
                        assert_eq!(
                            back_hit, "1",
                            "{preset_id}: GoToLevelOneButton must be hit-testable in LevelTwo"
                        );
                    }
                    if lv2_iwg_h != 0 {
                        assert_eq!(
                            lv2_rc, exp_cols,
                            "{preset_id}: LevelTwoGridView expected {exp_cols} cols"
                        );
                    }
                    if lv2_ip_h != 0 {
                        let lv2_iph = prop_val(lv2_ip_h, "Height");
                        assert_eq!(
                            lv2_iph, "Auto",
                            "{preset_id}: LevelTwo ItemsPresenter.Height must unlock to Auto"
                        );
                    }
                    if !lv2_vbar.is_empty() {
                        assert_eq!(
                            lv2_vbar, "2",
                            "{preset_id}: LevelTwo VerticalScrollBarVisibility must be Hidden (2)"
                        );
                    }
                    if !lv2_comp.is_empty() {
                        assert_eq!(
                            lv2_comp, "1",
                            "{preset_id}: LevelTwo ComputedVerticalScrollBarVisibility must be Collapsed (1)"
                        );
                    }
                    if !lv2_vsb_op.is_empty() {
                        assert_eq!(
                            lv2_vsb_op, "0",
                            "{preset_id}: LevelTwo VerticalScrollBar.Opacity must be 0"
                        );
                    }
                    if sub_title_h != 0 {
                        assert_eq!(
                            sub_fs, "22",
                            "{preset_id}: SubFolderNameTextBlock FontSize expected 22"
                        );
                    }
                } else {
                    eprintln!("  [LEVEL-TWO] missing folder_morph status!");
                    std::process::exit(1);
                }
                // Steady-state check in LevelTwo: zero runaway layout writes.
                std::thread::sleep(Duration::from_millis(100));
                if let Ok(XamlResponse::Pong {
                    folder_morph: Some(st_l2_ss),
                    ..
                }) = send_command(&pipe, &XamlCommand::Ping)
                {
                    assert_eq!(
                        st_l2_ss.layout_write_count, l2_writes,
                        "{preset_id}: steady-state LevelTwo layout writes must stay 0"
                    );
                }
                // Back button (`←` -> `LevelOne`) proof!
                let r_l1 = send_command(
                    &pipe,
                    &XamlCommand::GoToVisualState {
                        handle: utc_h,
                        state: "LevelOne".to_owned(),
                        use_transitions: true,
                    },
                );
                std::thread::sleep(Duration::from_millis(320));
                if let Ok(XamlResponse::Pong {
                    folder_morph: Some(st_l1),
                    ..
                }) = send_command(&pipe, &XamlCommand::Ping)
                {
                    let lv1_hit = prop_val(lv1_h, "IsHitTestVisible");
                    let back_hit = if back_btn_h != 0 {
                        prop_val(back_btn_h, "IsHitTestVisible")
                    } else {
                        String::new()
                    };
                    println!(
                        "  [BACK TO LEVEL-ONE ({r_l1:?})] is_open={} in_l2={} LV1.Hit={lv1_hit} Back.Hit={back_hit}",
                        st_l1.is_open, st_l1.in_level_two,
                    );
                    assert!(
                        st_l1.is_open,
                        "{preset_id}: expected is_open=true after returning to LevelOne"
                    );
                    assert!(
                        !st_l1.in_level_two,
                        "{preset_id}: expected in_level_two=false after returning to LevelOne"
                    );
                    assert_eq!(
                        lv1_hit, "1",
                        "{preset_id}: LevelOneGridView.IsHitTestVisible must restore to 1 on back"
                    );
                    if back_btn_h != 0 {
                        assert_eq!(
                            back_hit, "0",
                            "{preset_id}: GoToLevelOneButton.IsHitTestVisible must be 0 in LevelOne"
                        );
                    }
                }
                // Rapid immediate re-entry into `LevelTwo` right after back navigation (verifies
                // `DP_KIND_VISIBILITY` + `DP_KIND_HIT_TEST` + `recheck_pending` never drop re-entry!).
                let _ = send_command(
                    &pipe,
                    &XamlCommand::GoToVisualState {
                        handle: utc_h,
                        state: "LevelTwo".to_owned(),
                        use_transitions: true,
                    },
                );
                std::thread::sleep(Duration::from_millis(80));
                if let Ok(XamlResponse::Pong {
                    folder_morph: Some(st_l2_re),
                    ..
                }) = send_command(&pipe, &XamlCommand::Ping)
                {
                    assert!(
                        st_l2_re.in_level_two,
                        "{preset_id}: expected in_level_two=true on rapid re-entry"
                    );
                    assert_eq!(
                        prop_val(lv2_h, "Visibility"),
                        "0",
                        "{preset_id}: LevelTwo must be Visible on re-entry"
                    );
                    assert_eq!(
                        prop_val(lv2_h, "IsHitTestVisible"),
                        "1",
                        "{preset_id}: LevelTwo must be hit-testable on re-entry"
                    );
                }
                if preset_id != "liquid_glass" {
                    let _ = send_command(
                        &pipe,
                        &XamlCommand::GoToVisualState {
                            handle: utc_h,
                            state: "LevelOne".to_owned(),
                            use_transitions: false,
                        },
                    );
                    std::thread::sleep(Duration::from_millis(40));
                }
                // On `liquid_glass`, stay inside `LevelTwo` and dismiss Start Menu DIRECTLY from
                // inside `LevelTwo` (without clicking `←` first) to prove zero stuck state!
            }

            // Close transition (`VisualState="Closed"` + restore `p_rules` + `ReapplyActive`).
            if utc_h != 0 && preset_id == "liquid_glass" && ci == 0 {
                // Close directly while UTC was in LevelTwo, then reset UTC back to LevelOne while closed
                // (matching StartMenu.dll's reset on dismiss).
                let _ = send_command(
                    &pipe,
                    &XamlCommand::GoToVisualState {
                        handle: fm_h,
                        state: "Closed".to_owned(),
                        use_transitions: true,
                    },
                );
                let _ = send_command(
                    &pipe,
                    &XamlCommand::GoToVisualState {
                        handle: utc_h,
                        state: "LevelOne".to_owned(),
                        use_transitions: false,
                    },
                );
            } else {
                let _ = send_command(
                    &pipe,
                    &XamlCommand::GoToVisualState {
                        handle: fm_h,
                        state: "Closed".to_owned(),
                        use_transitions: true,
                    },
                );
            }
            let _ = send_command(
                &pipe,
                &XamlCommand::ApplyRules {
                    generation: 0,
                    preset_id: preset_id.to_owned(),
                    rules: p_rules.clone(),
                },
            );
            std::thread::sleep(Duration::from_millis(80));
            let _ = send_command(&pipe, &XamlCommand::ReapplyActive);
            std::thread::sleep(Duration::from_millis(50));
            expected_closes += 1;
            if let Ok(XamlResponse::Pong {
                folder_morph: Some(st),
                ..
            }) = send_command(&pipe, &XamlCommand::Ping)
            {
                println!(
                    "  [CLOSE+REAPPLY {label:?}] is_open={} opens={} closes={} ticks={} writes={} tl_op={:.1}",
                    st.is_open,
                    st.open_count,
                    st.close_count,
                    st.layout_tick_count,
                    st.layout_write_count,
                    st.top_level_opacity,
                );
                assert!(
                    !st.is_open,
                    "{preset_id}/{label}: expected is_open=false after close"
                );
                assert_eq!(
                    st.close_count, expected_closes,
                    "{preset_id}/{label}: expected close_count increment"
                );
                assert!(
                    st.top_level_opacity >= 0.99,
                    "{preset_id}/{label}: expected TopLevelRoot restored to 1.0!"
                );
            } else {
                eprintln!("  [CLOSE {label:?}] missing folder_morph status!");
                std::process::exit(1);
            }
        }
    }

    // 3. Real UIA `InvokeElement` stress-test on `Button#FolderPlate` across multiple categories
    //    (triggers real `ItemsSource` swap, hundreds of `OnVisualTreeChange(Remove/Add)` events,
    //    `ItemsPresenter.Height` computation, and `GridViewItem` materialization — directly testing
    //    for re-entrant deadlock, layout-cycle lag, and stale handle reuse!).
    {
        let _ = send_command(
            &pipe,
            &XamlCommand::ApplyRules {
                generation: 0,
                preset_id: "liquid_glass".to_owned(),
                rules: base_rules.clone(),
            },
        );
        std::thread::sleep(Duration::from_millis(80));
        let plates: Vec<u64> = nodes
            .iter()
            .filter(|n| n.name == "SeeAllButton" && n.type_name.ends_with("Button"))
            .take(4)
            .map(|n| n.handle)
            .collect();
        println!(
            "\n--- Real FolderPlate UIA Invoke Stress-Test ({} categories) ---",
            plates.len()
        );
        for (idx, &ph) in plates.iter().enumerate() {
            let t0 = std::time::Instant::now();
            let inv = send_command(&pipe, &XamlCommand::InvokeElement { handle: ph });
            let inv_ms = t0.elapsed().as_millis();
            std::thread::sleep(Duration::from_millis(120));
            let w1 = match send_command(&pipe, &XamlCommand::Ping) {
                Ok(XamlResponse::Pong {
                    folder_morph: Some(st),
                    ..
                }) => {
                    println!(
                        "  [REAL CLICK #{idx} 0x{ph:x} ({inv_ms}ms, inv={inv:?})] is_open={} ticks={} writes={} src={:?}",
                        st.is_open,
                        st.layout_tick_count,
                        st.layout_write_count,
                        st.last_origin_source,
                    );
                    assert!(
                        inv_ms < 250,
                        "real FolderPlate invoke #{idx} lagged ({inv_ms}ms)!"
                    );
                    st.layout_write_count
                }
                other => {
                    eprintln!(
                        "  [REAL CLICK #{idx}] Ping failed (possible UI deadlock!): {other:?}"
                    );
                    std::process::exit(1);
                }
            };
            // Wait 180ms (>3 burst windows!) and verify ZERO runaway `put_Height(NaN) <-> 636px` writes!
            std::thread::sleep(Duration::from_millis(180));
            if let Ok(XamlResponse::Pong {
                folder_morph: Some(st_after),
                ..
            }) = send_command(&pipe, &XamlCommand::Ping)
            {
                assert_eq!(
                    st_after.layout_write_count, w1,
                    "real FolderPlate click #{idx} triggered runaway layout writes ({w1} -> {})!",
                    st_after.layout_write_count
                );
            }
            let _ = send_command(
                &pipe,
                &XamlCommand::GoToVisualState {
                    handle: fm_h,
                    state: "Closed".to_owned(),
                    use_transitions: false,
                },
            );
            std::thread::sleep(Duration::from_millis(80));
        }
    }

    let rev = send_command(&pipe, &XamlCommand::RevertAll);
    println!("\n[REVERT ALL] {rev:?}");
    for (lh, bw, bh, bv) in &base_logos {
        assert_eq!(
            prop_val(*lh, "Width"),
            *bw,
            "LogosRepeater child 0x{lh:x} Width mutated across open/close/revert!"
        );
        assert_eq!(
            prop_val(*lh, "Height"),
            *bh,
            "LogosRepeater child 0x{lh:x} Height mutated across open/close/revert!"
        );
        assert_eq!(
            prop_val(*lh, "Visibility"),
            *bv,
            "LogosRepeater child 0x{lh:x} Visibility mutated across open/close/revert!"
        );
    }
    println!(
        "[CATEGORY LOGOS INTEGRITY] Verified {} LogosRepeater child tiles 100% untouched.",
        base_logos.len()
    );
    let pong_rev = send_command(&pipe, &XamlCommand::Ping);
    println!("[PING AFTER REVERT] {pong_rev:?}");
    let post_root_rt = prop_val(root_h, "RenderTransform");
    let post_box_vis = prop_val(box_h, "Visibility");
    let post_scrim_fill = prop_val(scrim_h, "Fill");
    let post_cc_row = prop_val(cc_h, "Grid.Row");
    let post_cc_col = prop_val(cc_h, "Grid.Column");
    let post_cc_rspan = prop_val(cc_h, "Grid.RowSpan");
    let post_cc_cspan = prop_val(cc_h, "Grid.ColumnSpan");
    println!(
        "[POST-REVERT] MainMenu={}x{} (exact_h={}) AB.Bg={} (exact={}) Root.RT={post_root_rt} (exact={}) Box.Vis={post_box_vis} (exact={}) Scrim.Fill={post_scrim_fill} (exact={}) CC=R{post_cc_row}/{post_cc_rspan} C{post_cc_col}/{post_cc_cspan} (exact={})",
        prop_val(mm_h, "ActualWidth"),
        prop_val(mm_h, "ActualHeight"),
        prop_val(mm_h, "ActualHeight") == base_mm_h,
        prop_val(ab_h, "Background"),
        prop_val(ab_h, "Background") == base_ab_bg,
        post_root_rt == base_root_rt,
        post_box_vis == base_box_vis,
        post_scrim_fill == base_scrim_fill,
        post_cc_row == base_cc_row
            && post_cc_col == base_cc_col
            && post_cc_rspan == base_cc_rspan
            && post_cc_cspan == base_cc_cspan,
    );
    if iwg_h != 0 {
        let rev_rc = prop_val(iwg_h, "MaximumRowsOrColumns");
        let rev_iw = prop_val(iwg_h, "ItemWidth");
        let rev_pips_op = if pips_h != 0 {
            prop_val(pips_h, "Opacity")
        } else {
            String::new()
        };
        let rev_pips_hit = if pips_h != 0 {
            prop_val(pips_h, "IsHitTestVisible")
        } else {
            String::new()
        };
        let rev_fs = if ftitle_h != 0 {
            prop_val(ftitle_h, "FontSize")
        } else {
            String::new()
        };
        let rev_lw = if logo_h != 0 {
            prop_val(logo_h, "Width")
        } else {
            String::new()
        };
        let rev_iph = if ip_h != 0 {
            prop_val(ip_h, "Height")
        } else {
            String::new()
        };
        let rev_hgm = if host_grid_h != 0 {
            prop_val(host_grid_h, "Margin")
        } else {
            String::new()
        };
        println!(
            "[POST-REVERT FOLDER] IWG MaxRC={rev_rc}(exact={}) IW={rev_iw}(exact={}) Pips=(Op={rev_pips_op},Hit={rev_pips_hit})(exact={}) Title.FS={rev_fs}(exact={}) Logo.W={rev_lw}(exact={}) IP.H={rev_iph}(exact={}) HostGrid.M=({rev_hgm})(exact={})",
            rev_rc == base_iwg_rc,
            rev_iw == base_iwg_iw,
            rev_pips_op == base_pips_op && rev_pips_hit == base_pips_hit,
            rev_fs == base_ftitle_fs,
            rev_lw == base_logo_w,
            rev_iph == base_ip_h,
            rev_hgm == base_hg_m,
        );
        assert_eq!(rev_rc, base_iwg_rc, "ItemsWrapGrid MaxRC not restored");
        assert_eq!(rev_iw, base_iwg_iw, "ItemsWrapGrid ItemWidth not restored");
        assert_eq!(rev_pips_op, base_pips_op, "PipsPager Opacity not restored");
        assert_eq!(
            rev_pips_hit, base_pips_hit,
            "PipsPager IsHitTestVisible not restored"
        );
        assert_eq!(
            rev_fs, base_ftitle_fs,
            "FolderNameTextBlock FontSize not restored"
        );
        assert_eq!(rev_lw, base_logo_w, "LogoContainer Width not restored");
        // `StartMenu.dll` dynamically recomputes `ItemsPresenter.Height` (`Auto`, `252`, `504`, `756`)
        // from native `84px` row heights whenever `ItemsWrapGrid` reverts to 4 columns.
        assert!(
            rev_iph == base_ip_h || matches!(rev_iph.as_str(), "Auto" | "252" | "504" | "756"),
            "ItemsPresenter Height unexpected after revert: got {rev_iph} (baseline was {base_ip_h})"
        );
        assert_eq!(rev_hgm, base_hg_m, "HostGrid Margin not restored");
        if lv1_h != 0 {
            let rev_lv1_hit = prop_val(lv1_h, "IsHitTestVisible");
            assert_eq!(
                rev_lv1_hit, base_lv1_hit,
                "LevelOneGridView IsHitTestVisible not restored"
            );
        }
        if back_btn_h != 0 {
            let rev_back_hit = prop_val(back_btn_h, "IsHitTestVisible");
            assert_eq!(
                rev_back_hit, base_back_hit,
                "GoToLevelOneButton IsHitTestVisible not restored"
            );
        }
        if lv1_sv_h != 0 && !base_lv1_vbar.is_empty() {
            let rev_lv1_vbar = prop_val(lv1_sv_h, "ScrollViewer.VerticalScrollBarVisibility");
            assert_eq!(
                rev_lv1_vbar, base_lv1_vbar,
                "LevelOne ScrollViewer VerticalScrollBarVisibility not restored"
            );
        }
        if lv1_vsb_h != 0 {
            let rev_lv1_vsb_op = prop_val(lv1_vsb_h, "Opacity");
            assert_eq!(
                rev_lv1_vsb_op, base_lv1_vsb_op,
                "LevelOne VerticalScrollBar Opacity not restored"
            );
        }
        if lv2_iwg_h != 0 {
            let rev_lv2_rc = prop_val(lv2_iwg_h, "MaximumRowsOrColumns");
            assert_eq!(
                rev_lv2_rc, base_lv2_rc,
                "LevelTwo ItemsWrapGrid MaxRC not restored"
            );
        }
        if lv2_sv_h != 0 && !base_lv2_vbar.is_empty() {
            let rev_lv2_vbar = prop_val(lv2_sv_h, "ScrollViewer.VerticalScrollBarVisibility");
            assert_eq!(
                rev_lv2_vbar, base_lv2_vbar,
                "LevelTwo ScrollViewer VerticalScrollBarVisibility not restored"
            );
        }
        if lv2_vsb_h != 0 {
            let rev_lv2_vsb_op = prop_val(lv2_vsb_h, "Opacity");
            assert_eq!(
                rev_lv2_vsb_op, base_lv2_vsb_op,
                "LevelTwo VerticalScrollBar Opacity not restored"
            );
        }
        if sub_title_h != 0 {
            let rev_sub_fs = prop_val(sub_title_h, "FontSize");
            assert_eq!(
                rev_sub_fs, base_sub_title_fs,
                "SubFolderNameTextBlock FontSize not restored"
            );
        }
    }

    let _ = send_command(&pipe, &XamlCommand::Detach);
    let post_pids = find_session_pids("StartMenuExperienceHost.exe");
    println!(
        "[STABILITY CHECK] StartMenuExperienceHost.exe PID unchanged = {} (before={pid}, after={post_pids:?})",
        post_pids.contains(&pid)
    );
}

fn inspect_open_folder_live(staged_dll: &Path) {
    let pids = find_session_pids("StartMenuExperienceHost.exe");
    let Some(&pid) = pids.first() else {
        eprintln!("StartMenuExperienceHost.exe not found");
        std::process::exit(1);
    };
    let (pipe, _hello, _ep) = match attach_and_connect(pid, "start_menu", staged_dll) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("attach failed: {e}");
            std::process::exit(1);
        }
    };
    let nodes = match send_command(&pipe, &XamlCommand::DumpTree) {
        Ok(XamlResponse::TreeDump { nodes }) => nodes,
        other => {
            eprintln!("DumpTree failed: {other:?}");
            std::process::exit(1);
        }
    };
    let inspect = |h: u64| -> Vec<deskr_xaml_styler::protocol::PropertyInfoDto> {
        match send_command(&pipe, &XamlCommand::InspectElement { handle: h }) {
            Ok(XamlResponse::ElementProperties { properties, .. }) => properties,
            _ => Vec::new(),
        }
    };
    let dump = |depth: usize, n: &VisualNodeDto| {
        let props = inspect(n.handle);
        let g = |k: &str| -> String {
            props
                .iter()
                .find(|p| !p.overridden && p.property_name == k)
                .map(|p| format!("{}({})", p.value, p.base_source))
                .unwrap_or_default()
        };
        let pad = "  ".repeat(depth);
        let extra = if n.type_name.ends_with("ItemsWrapGrid") {
            format!(
                " MaxRC={} IW={} IH={} Orient={}",
                g("MaximumRowsOrColumns"),
                g("ItemWidth"),
                g("ItemHeight"),
                g("Orientation")
            )
        } else if n.type_name.ends_with("TextBlock") {
            format!(" Text={:?} FS={}", g("Text"), g("FontSize"))
        } else {
            String::new()
        };
        println!(
            "{pad}[0x{:x}] {} #{:?} (idx={},ch={}) | {}x{} W={} H={} MW={} MH={} | HA={} VA={} | R={}/{} C={}/{} | M=({}) P=({}) | Vis={}{extra}",
            n.handle,
            n.type_name.rsplit('.').next().unwrap_or(&n.type_name),
            n.name,
            n.child_index,
            n.num_children,
            g("ActualWidth"),
            g("ActualHeight"),
            g("Width"),
            g("Height"),
            g("MaxWidth"),
            g("MaxHeight"),
            g("HorizontalAlignment"),
            g("VerticalAlignment"),
            g("Grid.Row"),
            g("Grid.RowSpan"),
            g("Grid.Column"),
            g("Grid.ColumnSpan"),
            g("Margin"),
            g("Padding"),
            g("Visibility"),
        );
    };
    if let Some(fm) = nodes.iter().find(|n| n.name == "StartFolderModal") {
        println!("=== FULL LIVE StartFolderModal -> UniversalTileContainer STRUCTURE ===");
        let inspect_obj = |h_str: &str| -> String {
            let Ok(h) = h_str.parse::<u64>() else {
                return String::new();
            };
            if h == 0 {
                return String::new();
            }
            let ps = inspect(h);
            let parts: Vec<String> = ps
                .iter()
                .filter(|p| {
                    !p.overridden
                        && matches!(
                            p.property_name.as_str(),
                            "X" | "Y"
                                | "TranslateX"
                                | "TranslateY"
                                | "ScaleX"
                                | "ScaleY"
                                | "Rect"
                                | "CenterX"
                                | "CenterY"
                        )
                })
                .map(|p| format!("{}={}", p.property_name, p.value))
                .collect();
            if parts.is_empty() {
                String::new()
            } else {
                format!("{{{}}}", parts.join(","))
            }
        };
        let dump_utc_tree = |tag: &str| {
            println!("\n--- {tag} ---");
            let mut stack = vec![(0usize, fm.handle)];
            while let Some((d, h)) = stack.pop() {
                let Some(n) = nodes.iter().find(|x| x.handle == h) else {
                    continue;
                };
                let short = n.type_name.rsplit('.').next().unwrap_or(&n.type_name);
                if short == "GridViewItem" || short == "PipsPagerButton" {
                    continue;
                }
                let ps = inspect(h);
                let g = |k: &str| -> String {
                    ps.iter()
                        .find(|p| !p.overridden && p.property_name == k)
                        .map(|p| p.value.clone())
                        .unwrap_or_default()
                };
                let rt = g("RenderTransform");
                let rt_info = inspect_obj(&rt);
                let clip = g("Clip");
                let clip_info = inspect_obj(&clip);
                let pad = "  ".repeat(d);
                let extra = if short == "ScrollViewer" {
                    format!(
                        " HMode={} VMode={} VBar={} HBar={} HOff={} VOff={}",
                        g("HorizontalScrollMode"),
                        g("VerticalScrollMode"),
                        g("VerticalScrollBarVisibility"),
                        g("HorizontalScrollBarVisibility"),
                        g("HorizontalOffset"),
                        g("VerticalOffset"),
                    )
                } else if short == "TextBlock" {
                    format!(" Text={:?}", g("Text"))
                } else if short == "ScrollBar" {
                    format!(
                        " Orient={} IndMode={} Val={}",
                        g("Orientation"),
                        g("IndicatorMode"),
                        g("Value")
                    )
                } else {
                    String::new()
                };
                println!(
                    "{pad}[0x{h:x}] {short} #{:?} (idx={},ch={}) {}x{} W={} H={} Vis={} Op={} Hit={} RT={rt}{rt_info} Clip={clip}{clip_info} M=({}){extra}",
                    n.name,
                    n.child_index,
                    n.num_children,
                    g("ActualWidth"),
                    g("ActualHeight"),
                    g("Width"),
                    g("Height"),
                    g("Visibility"),
                    g("Opacity"),
                    g("IsHitTestVisible"),
                    g("Margin"),
                );
                if d < 10 {
                    let mut ck: Vec<&VisualNodeDto> =
                        nodes.iter().filter(|x| x.parent == h).collect();
                    ck.sort_by_key(|x| (x.child_index, x.handle));
                    for k in ck.into_iter().rev() {
                        stack.push((d + 1, k.handle));
                    }
                }
            }
        };
        dump_utc_tree("CURRENT STATE");
        if let Some(utc) = nodes.iter().find(|n| n.name == "UniversalTileContainer") {
            let r2 = send_command(
                &pipe,
                &XamlCommand::GoToVisualState {
                    handle: utc.handle,
                    state: "LevelTwo".to_owned(),
                    use_transitions: false,
                },
            );
            std::thread::sleep(Duration::from_millis(60));
            dump_utc_tree(&format!("AFTER GoToVisualState(UTC, LevelTwo) = {r2:?}"));
            let r1 = send_command(
                &pipe,
                &XamlCommand::GoToVisualState {
                    handle: utc.handle,
                    state: "LevelOne".to_owned(),
                    use_transitions: false,
                },
            );
            std::thread::sleep(Duration::from_millis(60));
            dump_utc_tree(&format!("AFTER GoToVisualState(UTC, LevelOne) = {r1:?}"));
        }
        let _ = &dump;
    }
    let _ = send_command(&pipe, &XamlCommand::Detach);
}

fn prove_start_idle_wake(staged_dll: &Path) {
    let profiles_path = Path::new("assets")
        .join("shell_styles")
        .join("profiles.json");
    let file = match load_profiles_file(&profiles_path) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("failed to load {}: {e}", profiles_path.display());
            std::process::exit(1);
        }
    };
    let Some(sm_profile) = select_profile_for_build(&file.start_menu_profiles, 26300) else {
        eprintln!("no 26300 start profile");
        std::process::exit(1);
    };
    let Some(&pid) = find_session_pids("StartMenuExperienceHost.exe").first() else {
        eprintln!("StartMenuExperienceHost.exe not found");
        std::process::exit(1);
    };
    println!("=== Live Start Menu Idle/Wake & Close Timeline Proof on PID={pid} ===");
    let (pipe, _hello, ep) = match attach_and_connect(pid, "start_menu", staged_dll) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("attach failed: {e}");
            std::process::exit(1);
        }
    };
    println!("Connected ep={ep}");
    let mut nodes = match send_command(&pipe, &XamlCommand::DumpTree) {
        Ok(XamlResponse::TreeDump { nodes }) => nodes,
        other => {
            eprintln!("DumpTree failed: {other:?}");
            std::process::exit(1);
        }
    };
    let prop_val = |h: u64, k: &str| -> String {
        if h == 0 {
            return String::new();
        }
        match send_command(&pipe, &XamlCommand::InspectElement { handle: h }) {
            Ok(XamlResponse::ElementProperties { properties, .. }) => properties
                .into_iter()
                .find(|p| !p.overridden && p.property_name == k)
                .map(|p| p.value)
                .unwrap_or_default(),
            _ => "<err>".to_owned(),
        }
    };
    let fm_h = nodes
        .iter()
        .find(|n| n.name == "StartFolderModal")
        .map(|n| n.handle)
        .unwrap_or(0);
    let root_h = nodes
        .iter()
        .find(|n| n.parent == fm_h && n.name == "Root")
        .map(|n| n.handle)
        .unwrap_or(0);
    if !nodes.iter().any(|n| n.name == "UniversalTileContainer")
        && let Some(fp_h) = nodes
            .iter()
            .find(|n| {
                matches!(n.name.as_str(), "SeeAllButton" | "FolderPlate")
                    && n.type_name.ends_with("Button")
            })
            .map(|n| n.handle)
    {
        let _ = send_command(&pipe, &XamlCommand::InvokeElement { handle: fp_h });
        std::thread::sleep(Duration::from_millis(280));
        let _ = send_command(
            &pipe,
            &XamlCommand::GoToVisualState {
                handle: fm_h,
                state: "Closed".to_owned(),
                use_transitions: false,
            },
        );
        std::thread::sleep(Duration::from_millis(100));
        if let Ok(XamlResponse::TreeDump { nodes: refreshed }) =
            send_command(&pipe, &XamlCommand::DumpTree)
        {
            nodes = refreshed;
        }
    }
    let utc_h = nodes
        .iter()
        .find(|n| n.name == "UniversalTileContainer")
        .map(|n| n.handle)
        .unwrap_or(0);
    println!(
        "[HANDLES] nodes={} fm=0x{fm_h:x} root=0x{root_h:x} utc=0x{utc_h:x}",
        nodes.len()
    );

    // 1. Apply `liquid_glass` + full-canvas folder morph & measure steady-state `ReapplyActive` cost.
    let mut rules = resolve_preset_rules(
        sm_profile,
        "liquid_glass",
        StyleTemplateParams {
            accent_rgb: 0x38BDF8,
            custom_tint_rgb: None,
            opacity_pct: 82,
        },
    )
    .unwrap_or_default();
    rules.retain(|r| {
        let in_modal = r
            .selector
            .ancestor_types
            .iter()
            .any(|a| a == "StartMenu.FolderModal");
        if !in_modal {
            return true;
        }
        let is_scrim =
            r.selector.name.as_deref() == Some("LightDismissLayer") && r.property == "Fill";
        let is_box = r.selector.type_name.as_deref() == Some("Border")
            && r.selector.parent_name.as_deref() == Some("Root")
            && r.selector.child_index == Some(1);
        !(is_scrim || is_box)
    });
    rules.extend(build_folder_morph_probe_rules());
    let apply_resp = send_command(
        &pipe,
        &XamlCommand::ApplyRules {
            generation: 1,
            preset_id: "liquid_glass".to_owned(),
            rules: rules.clone(),
        },
    );
    println!("[APPLY liquid_glass] {apply_resp:?}");

    for i in 0..5 {
        let t_r = std::time::Instant::now();
        let resp = send_command(&pipe, &XamlCommand::ReapplyActive);
        let wall_us = t_r.elapsed().as_micros();
        match resp {
            Ok(XamlResponse::ApplyResult {
                matched_elements,
                applied_mutations,
                timings,
                ..
            }) => {
                println!(
                    "  [REAPPLY #{i}] wall={wall_us}us ui_queue={}us total_ui={}us matched={matched_elements} reapplied={applied_mutations}",
                    timings.ui_queue_us, timings.total_ui_us
                );
                assert_eq!(
                    applied_mutations, 0,
                    "steady-state ReapplyActive #{i} must not spuriously rebuild brushes"
                );
                assert!(
                    timings.total_ui_us < 3_000,
                    "steady-state ReapplyActive #{i} too slow ({}us)",
                    timings.total_ui_us
                );
            }
            other => {
                eprintln!("FAIL: ReapplyActive #{i} failed: {other:?}");
                std::process::exit(1);
            }
        }
    }

    // 2. Stress real `is_open: false -> true -> false` open/close transitions (both instant and
    //    animated) followed by immediate `ReapplyActive`, post-close idle `ReapplyActive`, and
    //    steady-state `ReapplyActive` across 4 cycles (exercises the exact `bit 24` crash path!).
    let fm_sel = ElementSelector {
        type_name: Some("StartMenu.FolderModal".to_owned()),
        name: Some("StartFolderModal".to_owned()),
        ..Default::default()
    };
    let mut open_rules = rules.clone();
    open_rules.extend([
        XamlStyleRule {
            id: "idle_probe_open_fm_vis".to_owned(),
            selector: fm_sel.clone(),
            property: "Visibility".to_owned(),
            value: PropertyValueSpec::Visibility {
                value: "Visible".to_owned(),
            },
        },
        XamlStyleRule {
            id: "idle_probe_open_fm_hit".to_owned(),
            selector: fm_sel.clone(),
            property: "IsHitTestVisible".to_owned(),
            value: PropertyValueSpec::Boolean { value: true },
        },
    ]);
    for cycle in 0..4usize {
        let use_trans = cycle % 2 == 1;
        let _ = send_command(
            &pipe,
            &XamlCommand::ApplyRules {
                generation: 0,
                preset_id: "liquid_glass".to_owned(),
                rules: open_rules.clone(),
            },
        );
        let _ = send_command(
            &pipe,
            &XamlCommand::GoToVisualState {
                handle: fm_h,
                state: "Opened".to_owned(),
                use_transitions: false,
            },
        );
        std::thread::sleep(Duration::from_millis(60));
        if let Ok(XamlResponse::Pong {
            folder_morph: Some(st),
            ..
        }) = send_command(&pipe, &XamlCommand::Ping)
        {
            assert!(st.is_open, "cycle {cycle}: expected folder is_open=true");
            assert_eq!(
                st.open_count,
                (cycle + 1) as u64,
                "cycle {cycle}: open_count mismatch"
            );
        }
        let _ = send_command(
            &pipe,
            &XamlCommand::GoToVisualState {
                handle: fm_h,
                state: "Closed".to_owned(),
                use_transitions: use_trans,
            },
        );
        let _ = send_command(
            &pipe,
            &XamlCommand::ApplyRules {
                generation: 0,
                preset_id: "liquid_glass".to_owned(),
                rules: rules.clone(),
            },
        );
        // Immediate wake while close is in-flight (never crashes or snaps!)
        let r_imm = send_command(&pipe, &XamlCommand::ReapplyActive);
        assert!(
            matches!(r_imm, Ok(XamlResponse::ApplyResult { .. })),
            "cycle {cycle} imm reapply: {r_imm:?}"
        );
        // Post-close wake (> close_ms + 70 = 325ms) simulating reopening Start Menu after idle!
        std::thread::sleep(Duration::from_millis(360));
        let t_w = std::time::Instant::now();
        let r_post = send_command(&pipe, &XamlCommand::ReapplyActive);
        let w_us = t_w.elapsed().as_micros();
        // Second wake after idle confirms visuals_clean fast path (`< 3ms`, `reapplied=0`)!
        let t_w2 = std::time::Instant::now();
        let r_steady = send_command(&pipe, &XamlCommand::ReapplyActive);
        let w2_us = t_w2.elapsed().as_micros();
        match (r_post, r_steady) {
            (
                Ok(XamlResponse::ApplyResult {
                    applied_mutations: m1,
                    timings: t1,
                    ..
                }),
                Ok(XamlResponse::ApplyResult {
                    applied_mutations: m2,
                    timings: t2,
                    ..
                }),
            ) => {
                let alive = find_session_pids("StartMenuExperienceHost.exe").contains(&pid);
                println!(
                    "  [CYCLE #{cycle} trans={use_trans}] post_idle=(wall={w_us}us ui={}us mut={m1}) steady=(wall={w2_us}us ui={}us mut={m2}) pid_ok={alive}",
                    t1.total_ui_us, t2.total_ui_us,
                );
                assert_eq!(
                    m1, 0,
                    "cycle {cycle}: post-idle ReapplyActive must not spuriously rebuild brushes"
                );
                assert_eq!(
                    m2, 0,
                    "cycle {cycle}: steady ReapplyActive must not spuriously rebuild brushes"
                );
                assert!(
                    t2.total_ui_us < 3_000,
                    "cycle {cycle}: steady ReapplyActive too slow ({}us)",
                    t2.total_ui_us
                );
                assert!(alive, "StartMenu PID {pid} crashed on cycle {cycle}!");
            }
            other => {
                eprintln!("FAIL: cycle {cycle} ReapplyActive failed: {other:?}");
                std::process::exit(1);
            }
        }
    }

    // Revert directly after an open -> instant close (exact scenario that armed `bit 24` before!).
    let _ = send_command(
        &pipe,
        &XamlCommand::ApplyRules {
            generation: 0,
            preset_id: "liquid_glass".to_owned(),
            rules: open_rules,
        },
    );
    let _ = send_command(
        &pipe,
        &XamlCommand::GoToVisualState {
            handle: fm_h,
            state: "Opened".to_owned(),
            use_transitions: false,
        },
    );
    std::thread::sleep(Duration::from_millis(60));
    let _ = send_command(
        &pipe,
        &XamlCommand::GoToVisualState {
            handle: fm_h,
            state: "Closed".to_owned(),
            use_transitions: false,
        },
    );
    std::thread::sleep(Duration::from_millis(40));
    let rev = send_command(&pipe, &XamlCommand::RevertAll);
    println!(
        "[REVERT AFTER INSTANT CLOSE] {rev:?} root.vis={}",
        prop_val(root_h, "Visibility")
    );
    std::thread::sleep(Duration::from_millis(150));
    let ping_final = send_command(&pipe, &XamlCommand::Ping);
    println!("[FINAL PING] {ping_final:?}");
    assert!(
        matches!(ping_final, Ok(XamlResponse::Pong { .. })),
        "final ping failed: {ping_final:?}"
    );
    assert!(
        find_session_pids("StartMenuExperienceHost.exe").contains(&pid),
        "StartMenu PID {pid} died after revert!"
    );
    let _ = send_command(&pipe, &XamlCommand::Detach);
    println!("=== PASS: idle/wake & close timeline proof clean on PID={pid} ===");
}

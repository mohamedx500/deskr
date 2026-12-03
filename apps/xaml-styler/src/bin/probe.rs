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

    let exe_dir = match std::env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from)) {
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
        "prove-stage2" => prove_stage2_profiles_and_disconnect(&staged_dll),
        "prove-5bugs" => prove_five_bugs(&staged_dll),
        "inspect-pills" => inspect_pills_geometry(&staged_dll),
        "prove-pills" => prove_dynamic_pills(&staged_dll),
        other => {
            eprintln!("unknown mode '{other}'; expected inspect | inspect-taskbar | inspect-start | prove-taskbar | prove-start | prove-stage2");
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
                    println!("\n--- Key Element Property Chains ({} sampled) ---", interesting.len());
                    for elem in interesting {
                        println!(
                            "\n[Element 0x{:x}] type={} name={:?}",
                            elem.handle, elem.type_name, elem.name
                        );
                        match send_command(&pipe, &XamlCommand::InspectElement { handle: elem.handle }) {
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
                                            p.index, p.property_name, p.base_source, p.overridden, p.value_type, p.value
                                        );
                                    }
                                } else {
                                    for p in filtered {
                                        println!(
                                            "  idx={:<4} {:<20} src={:<2} type={:<42} val={}",
                                            p.index, p.property_name, p.base_source, p.value_type, p.value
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
                    return format!("{}={} (src={}, type={})", p.property_name, p.value, p.base_source, p.value_type);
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
        println!("[AFTER transparent_clear] BackgroundFill: {}", read_fill(bf.handle));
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
        println!("[AFTER acrylic_black] BackgroundFill: {}", read_fill(bf.handle));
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
    println!("CONNECTED StartMenuExperienceHost PID={} ep={ep}", hello.pid);
    if let Ok(XamlResponse::TreeDump { nodes }) = send_command(&pipe, &XamlCommand::DumpTree) {
        if let Some(grid) = nodes.iter().find(|n| n.name == "AllAppsGrid") {
            println!("\n--- Subtree of AllAppsGrid (inner sections: Pinned / Recommended / All) ---");
            print_subtree(&nodes, grid.handle, 12, 160);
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
            "MainMenu",
            "AcrylicBorder",
            "AcrylicOverlay",
            "StartDropShadow",
            "MainContent",
            "BorderElement",
            "MoreSuggestionsRoot",
            "NavPanePlaceholder",
            "AllAppsGrid",
        ];
        println!("\n--- Start Menu Backdrop & Container Properties ---");
        for name in target_names {
            if let Some(elem) = nodes.iter().find(|n| n.name == name) {
                println!("\n[Element 0x{:x}] type={} name={:?}", elem.handle, elem.type_name, elem.name);
                if let Ok(XamlResponse::ElementProperties { properties, .. }) =
                    send_command(&pipe, &XamlCommand::InspectElement { handle: elem.handle })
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
                                    | "Visibility"
                            )
                    }) {
                        println!(
                            "  idx={:<4} {:<18} src={:<2} type={:<40} val={}",
                            p.index, p.property_name, p.base_source, p.value_type, p.value
                        );
                    }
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
                    return format!("Background={} (src={}, type={})", p.value, p.base_source, p.value_type);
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
    let profiles_path = Path::new("assets").join("shell_styles").join("profiles.json");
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
    let bg_fill = nodes.iter().find(|n| n.name == "BackgroundFill").map(|n| n.handle);
    let read_prop = |p: &deskr_xaml_styler::host_attach::PipeServerHandle, h: u64, name: &str| -> String {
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
    let baseline_tb = bg_fill.map(|h| read_prop(&pipe, h, "Fill")).unwrap_or_default();
    println!("Taskbar Baseline BackgroundFill.Fill = {baseline_tb}");

    for preset_id in ["bubbles", "dock_like", "matter", "squircle", "window_glass", "acrylic_accented"] {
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
        if let Ok(XamlResponse::ApplyResult { warnings, applied_mutations, .. }) = &resp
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
    let after_tb = bg_fill.map(|h| read_prop(&pipe, h, "Fill")).unwrap_or_default();
    println!("Taskbar After Revert BackgroundFill.Fill = {after_tb} (exact_match={})", after_tb == baseline_tb);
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
    let sm_pid = match find_session_pids("StartMenuExperienceHost.exe").first().copied() {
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
    println!("\n=== Stage 2 Live Start Menu Presets (StartMenuExperienceHost.exe PID={sm_pid}, {sep}) ===");
    let snodes = match send_command(&spipe, &XamlCommand::DumpTree) {
        Ok(XamlResponse::TreeDump { nodes }) => nodes,
        other => {
            eprintln!("Start DumpTree failed: {other:?}");
            std::process::exit(1);
        }
    };
    let ab = snodes.iter().find(|n| n.name == "AcrylicBorder").map(|n| n.handle);
    let baseline_sm = ab.map(|h| read_prop(&spipe, h, "Background")).unwrap_or_default();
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
    let after_sm = ab.map(|h| read_prop(&spipe, h, "Background")).unwrap_or_default();
    println!("Start After Revert AcrylicBorder.Background = {after_sm} (exact_match={})", after_sm == baseline_sm);
    let _ = send_command(&spipe, &XamlCommand::Detach);
    drop(spipe);

    // 3. Live Pipe-Disconnect Auto-Revert Test (simulates TerminateProcess on deskr --host!)
    println!("\n=== Stage 2 Pipe-Disconnect Auto-Revert Proof (Simulated Host TerminateProcess) ===");
    let (pre_kill_val, during_kill_val) = {
        let (p_kill, _, _) = match attach_and_connect(tb_pid, "taskbar", staged_dll) {
            Ok(x) => x,
            Err(e) => {
                eprintln!("attach kill-test failed: {e}");
                std::process::exit(1);
            }
        };
        let _ = send_command(&p_kill, &XamlCommand::DumpTree);
        let pre = bg_fill.map(|h| read_prop(&p_kill, h, "Fill")).unwrap_or_default();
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
        let during = bg_fill.map(|h| read_prop(&p_kill, h, "Fill")).unwrap_or_default();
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
    let post_kill_tb = bg_fill.map(|h| read_prop(&p_verify, h, "Fill")).unwrap_or_default();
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
        let rules = resolve_preset_rules(tb_profile, light_preset, default_params)
            .unwrap_or_default();
        let resp = send_command(
            &pipe,
            &XamlCommand::ApplyRules {
                generation: 1,
                preset_id: light_preset.to_owned(),
                rules,
            },
        );
        std::thread::sleep(Duration::from_millis(80));
        let tb_th = tb_frame.map(|h| read_prop(h, "ActualTheme")).unwrap_or_default();
        let tr_th = tray_grid.map(|h| read_prop(h, "ActualTheme")).unwrap_or_default();
        let wx_th = wx_btn.map(|h| read_prop(h, "ActualTheme")).unwrap_or_default();
        let sb_th = search_btn.map(|h| read_prop(h, "ActualTheme")).unwrap_or_default();
        println!("[Bug 2: {light_preset}] {resp:?}");
        println!("  ActualTheme: TaskbarFrame={tb_th} Tray={tr_th} Weather={wx_th} Search={sb_th}");
    }
    // Bright custom tint on dock_like (0xE2E8F0, luminance > 0.55) -> ActualTheme must be 1 (Light)!
    let bright_params = StyleTemplateParams {
        accent_rgb: 0x0078D4,
        custom_tint_rgb: Some(0xE2E8F0),
        opacity_pct: 84,
    };
    let bright_rules = resolve_preset_rules(tb_profile, "dock_like", bright_params).unwrap_or_default();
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
        tb_frame.map(|h| read_prop(h, "ActualTheme")).unwrap_or_default()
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
    let after_stroke_vis = bg_stroke.map(|h| read_prop(h, "Visibility")).unwrap_or_default();
    let after_theme = tb_frame.map(|h| read_prop(h, "ActualTheme")).unwrap_or_default();
    println!("[Bug 1: RevertAll] {rev:?}");
    println!("  BackgroundFill.Fill={after_fill} (exact_match={})", after_fill == base_fill);
    println!("  BackgroundFill.Margin={after_margin} (exact_match={})", after_margin == base_margin);
    println!("  BackgroundStroke.Visibility={after_stroke_vis}");
    println!("  TaskbarFrame.ActualTheme={after_theme}");

    let _ = send_command(&pipe, &XamlCommand::Detach);
    let post_pids = find_session_pids("explorer.exe");
    println!("[Stability] explorer.exe PID unchanged={} ({pid})", post_pids.contains(&pid));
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
    println!("=== PILLS GEOMETRY INSPECT on explorer.exe PID={pid} ({ep}) nodes={} ===", nodes.len());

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

    for name in ["TaskbarFrame", "RootGrid", "BackgroundControl", "BackgroundFill", "TaskbarFrameRepeater", "SystemTrayFrameGrid"] {
        if let Some(n) = nodes.iter().find(|n| n.name == name) {
            dump_props(&format!("{} ({})", n.name, n.type_name), n.handle);
        }
    }

    if let Some(rep) = nodes.iter().find(|n| n.name == "TaskbarFrameRepeater") {
        println!("\n=== TaskbarFrameRepeater Direct Children ===");
        let mut kids: Vec<&VisualNodeDto> = nodes.iter().filter(|n| n.parent == rep.handle).collect();
        kids.sort_by_key(|n| (n.child_index, n.handle));
        for k in kids {
            let mut summary = Vec::new();
            if let Ok(XamlResponse::ElementProperties { properties, .. }) =
                send_command(&pipe, &XamlCommand::InspectElement { handle: k.handle })
            {
                for want in ["Visibility", "ActualWidth", "ActualHeight", "Margin", "Padding"] {
                    if let Some(p) = properties.iter().find(|p| !p.overridden && p.property_name == want) {
                        summary.push(format!("{want}={}", p.value));
                    }
                }
            }
            println!(
                "  idx={:<2} [0x{:x}] {:<42} #{:?} {}",
                k.child_index, k.handle, k.type_name, k.name, summary.join(" ")
            );
        }
    }

    if let Some(wx) = nodes.iter().find(|n| n.type_name.contains("AugmentedEntryPointButton")) {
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
                cur = nodes.iter().find(|x| x.handle == cur).map_or(0, |x| x.parent);
                if cur == 0 { break; }
            }
            if under_tlb {
                dump_props(&format!("TLB[{ti}] Border idx={} #{:?}", n.child_index, n.name), n.handle);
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
    let tb_profile = select_profile_for_build(&profiles.taskbar_profiles, 26300).unwrap_or_else(|| {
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

    println!("=== LIVE DYNAMIC PILLS PROOF on explorer.exe PID={pid} ({ep}) orig_search={orig_search} ===");
    println!(
        "[Baseline] Fill={base_fill} W={base_width} HAlign={base_halign} Margin={base_margin} WX_Margin={base_wx_margin} WX_Pad={base_wx_pad}"
    );

    let dark_params = StyleTemplateParams {
        accent_rgb: 0x0078D4,
        custom_tint_rgb: None,
        opacity_pct: 84,
    };

    // 1. Apply Bubbles and verify all 3 pills match height=42, TLB plate cleared, and WinRT events subscribed.
    let bub_rules = resolve_preset_rules(tb_profile, "bubbles", dark_params).unwrap_or_default();
    let r_bub = send_command(
        &pipe,
        &XamlCommand::ApplyRules {
            generation: 1,
            preset_id: "bubbles".to_owned(),
            rules: bub_rules,
        },
    );
    std::thread::sleep(Duration::from_millis(200));
    let pong1 = send_command(&pipe, &XamlCommand::Ping);
    println!("[Bubbles Dark] {r_bub:?}");
    println!("  Pong={pong1:?}");
    println!(
        "  Heights: Center={} Weather={} Tray={}",
        read_prop(bg_fill, "ActualHeight"),
        read_prop(wx_bg, "ActualHeight"),
        read_prop(tray_grid, "ActualHeight")
    );
    println!(
        "  Center: HAlign={} W={} Margin={} WX_W={} WX_Margin={}",
        read_prop(bg_fill, "HorizontalAlignment"),
        read_prop(bg_fill, "ActualWidth"),
        read_prop(bg_fill, "Margin"),
        read_prop(wx_bg, "ActualWidth"),
        read_prop(wx_bg, "Margin"),
    );
    println!(
        "  TaskListButton>BackgroundElement: BTh={} Bg={}",
        read_prop(tlb_bg, "BorderThickness"),
        read_prop(tlb_bg, "Background")
    );

    // 2. Check idle stability (zero infinite layout loop!).
    let runs_before_idle = match send_command(&pipe, &XamlCommand::Ping) {
        Ok(XamlResponse::Pong { layout_recalc_runs, .. }) => layout_recalc_runs,
        _ => 0,
    };
    std::thread::sleep(Duration::from_millis(1200));
    let runs_after_idle = match send_command(&pipe, &XamlCommand::Ping) {
        Ok(XamlResponse::Pong { layout_recalc_runs, .. }) => layout_recalc_runs,
        _ => 0,
    };
    println!(
        "[Idle Loop Guard] recalc_runs before={runs_before_idle} after_1200ms={runs_after_idle} delta={}",
        runs_after_idle.saturating_sub(runs_before_idle)
    );

    // 3. LIVE Search Box toggle (Box=2 -> Hidden=0 -> IconOnly=1 -> Box=2) on Bubbles WITHOUT calling ApplyRules!
    println!("[Live Search Toggle on Bubbles (pure WinRT SizeChanged/LayoutUpdated)]");
    for (label, mode) in [("SearchBox(2)", 2u32), ("Hidden(0)", 0), ("IconOnly(1)", 1), ("SearchBox(2)", 2)] {
        reg_set_search_mode(mode);
        std::thread::sleep(Duration::from_millis(1200));
        println!(
            "  {label:<14} -> Center W={:<6} Margin={}",
            read_prop(bg_fill, "ActualWidth"),
            read_prop(bg_fill, "Margin")
        );
    }

    // 4. LIVE open & close 3 distinct visible GUI apps on Bubbles (`ShellExecute` / SW_SHOWNORMAL)!
    let count_rep_kids = || -> usize {
        if let Ok(XamlResponse::TreeDump { nodes: cur }) = send_command(&pipe, &XamlCommand::DumpTree) {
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
            "foreach ($a in 'charmap.exe','mspaint.exe','notepad.exe') { $si = New-Object System.Diagnostics.ProcessStartInfo $a; $si.UseShellExecute = $true; $si.WindowStyle = 'Normal'; [void][System.Diagnostics.Process]::Start($si) }",
        ])
        .output();
    std::thread::sleep(Duration::from_millis(2600));
    let w_with_apps = read_prop(bg_fill, "ActualWidth");
    let m_with_apps = read_prop(bg_fill, "Margin");
    let k_with_apps = count_rep_kids();
    // Verify active/running TaskListButton > BackgroundElement plates are 100% invisible (`Opacity == 0`)!
    let mut visible_tlb_plates = 0usize;
    if let Ok(XamlResponse::TreeDump { nodes: cur }) = send_command(&pipe, &XamlCommand::DumpTree) {
        let mut rep_kids: Vec<&VisualNodeDto> = cur.iter().filter(|n| n.parent == repeater).collect();
        rep_kids.sort_by_key(|n| (n.child_index, n.handle));
        let vis_count = rep_kids
            .iter()
            .filter(|k| read_prop(k.handle, "Visibility") == "0" && read_prop(k.handle, "ActualHeight") == "48")
            .count();
        println!("  Open3 repeater children total={} active_h48={vis_count}", rep_kids.len());
        for n in cur.iter().filter(|n| n.name == "BackgroundElement") {
            let under_tlb = cur
                .iter()
                .find(|p| p.handle == n.parent)
                .and_then(|p| cur.iter().find(|gp| gp.handle == p.parent))
                .is_some_and(|gp| gp.type_name.ends_with("TaskListButton"));
            if under_tlb {
                let op: f64 = read_prop(n.handle, "Opacity").parse().unwrap_or(1.0);
                if op > 0.01 {
                    visible_tlb_plates += 1;
                    println!("    [TLB plate visible] 0x{:x} Opacity={op}", n.handle);
                }
            }
        }
    }
    println!("  Active TLB visible square plates={visible_tlb_plates}");
    for proc_name in ["charmap.exe", "Notepad.exe", "mspaint.exe"] {
        let _ = std::process::Command::new("taskkill")
            .args(["/IM", proc_name, "/F"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output();
    }
    std::thread::sleep(Duration::from_millis(1600));
    let w_after_apps = read_prop(bg_fill, "ActualWidth");
    let m_after_apps = read_prop(bg_fill, "Margin");
    let k_after_apps = count_rep_kids();
    println!("[Live 3-App Open/Close on Bubbles]");
    println!("  Before: kids={k_before_apps} W={w_before_apps} Margin={m_before_apps}");
    println!("  Open3 : kids={k_with_apps} W={w_with_apps} Margin={m_with_apps}");
    println!("  Closed: kids={k_after_apps} W={w_after_apps} Margin={m_after_apps}");

    // 5. Switch to Dock-like + verify Search toggle AND Light tint contrast (`#E2E8F0`) on Weather/Tray/Taskbar!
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
    std::thread::sleep(Duration::from_millis(250));
    println!("[Dock-like Light #E2E8F0] {r_dock:?}");
    println!(
        "  ActualTheme: TaskbarFrame={} Tray={} Weather={}",
        read_prop(tb_frame, "ActualTheme"),
        read_prop(tray_grid, "ActualTheme"),
        read_prop(wx_btn, "ActualTheme"),
    );
    println!(
        "  Heights: Center={} Weather={} Tray={}",
        read_prop(bg_fill, "ActualHeight"),
        read_prop(wx_bg, "ActualHeight"),
        read_prop(tray_grid, "ActualHeight")
    );
    for (label, mode) in [("Hidden(0)", 0u32), ("RestoreOrig", orig_search)] {
        reg_set_search_mode(mode);
        std::thread::sleep(Duration::from_millis(1200));
        println!(
            "  Dock {label:<12} -> Center W={:<6} Margin={}",
            read_prop(bg_fill, "ActualWidth"),
            read_prop(bg_fill, "Margin")
        );
    }

    // 6. RevertAll (`Initial Setting`): verify 0 warnings, 0 active WinRT subscriptions, and 100% baseline match!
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
        "  WeatherBg     : Margin={} Height={after_wx_h} ActualTheme={after_theme} TLB_Opacity={}",
        after_wx_margin,
        read_prop(tlb_bg, "Opacity")
    );

    let _ = send_command(&pipe, &XamlCommand::Detach);
    let post_pids = find_session_pids("explorer.exe");
    println!("[Stability] explorer.exe PID unchanged={} ({pid})", post_pids.contains(&pid));
}

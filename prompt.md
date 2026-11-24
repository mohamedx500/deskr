Master Build Prompt: Desktop Customization Suite (Rust)
Version 1.0 · 24 November 2026 · Audience: autonomous coding agent. Give the agent this whole document as its brief.
0. How you must work
You are the lead engineer for this product: architecture, code, tests, packaging, and docs. Work autonomously, in the phases of §12.
• Evidence over claims. Never say something works until you have built, run, and tested it. Back every performance statement with numbers from a release build. Do not invent APIs or crate features; check docs.rs, the Windows SDK docs, and the compiler.
• Decide, don’t stall. Where this brief is silent, pick the simplest option that meets the constraints, record it as a short ADR in docs/adr/ (context, options, decision, consequences), and continue. Only items marked “owner” in §14 need the owner.
• Plan before code. First write docs/PLAN.md (work breakdown, risks, spikes). Update docs in the same commit as the code they describe.
• Keep the repo green. Every commit builds and passes cargo fmt, clippy -D warnings, and the tests.
• Integrate as you go. Build thin vertical slices that run end to end (UI, core, platform) before widening. Every phase ends with a runnable build.
1. Product vision
A free, ad-free, open-source-ready customization suite for Windows that feels native and costs almost nothing while idle. It organizes the desktop with animated, tabbed boxes (like fences), replaces the Windows 7 gadgets with modern light widgets and a wallpaper engine, and adds an iOS-style depth clock, a genuinely useful live-activity island, custom cursors, one-click themes, and a safe extension system. Think iTop Easy Desktop plus Windhawk-style tweaks plus theme tools, without ads, activation prompts, feature locks, or wasted resources.
Working codename: deskr. Keep every brand string in one place so renaming is a one-line change.
2. Hard constraints
• Platforms: Windows 11 and Windows 10 22H2, x64 and ARM64. Linux later: design for it now (§4), do not ship it in v1.
• Languages: Rust (stable) for everything resident. Other languages only where clearly justified: HLSL/WGSL shaders, TOML/Lua/Rhai for config and scripting, WiX/NSIS for installers, PowerShell/Python for dev tooling only. No Electron, no WebView in the resident process, no .NET/Java/Python runtime for end users.
• Budgets (release build; idle means nothing animating; 3 boxes with 60 icons; clock and weather widgets on):
    ◦ CPU 0.0% idle, at most 1 wakeup/s on average, no polling loops, no system timer-resolution changes.
    ◦ Private working set: 30 MB target with boxes only, 50 MB with widgets and island, 80 MB hard ceiling. Exceeding a figure needs an ADR with data.
    ◦ GPU 0% idle; animations hold the display refresh rate (60 to 240 Hz) on an integrated GPU with at most 2 ms CPU per frame.
    ◦ Disk: no idle writes except debounced atomic state saves (at most one per 10 s). Network: none unless the user enables a feature that needs it (weather, wallpaper providers, update check). No telemetry.
    ◦ First box visible within 500 ms of launch (warm), 1 s (cold). Core executable at most 12 MB stripped; optional components (ML model, extra codecs) install on demand.
• Security: standard-user operation, never needs admin. Default build: no DLL injection or hooking of explorer.exe or other processes, no kernel drivers, no patching of system files. unsafe only in platform crates, each block with a // SAFETY: note behind a safe API. Parse untrusted input (images, cursors, themes, manifests) with memory-safe code and fuzz targets.
• IP and licensing: original code and assets only. Do not copy, decompile, or imitate iTop Easy Desktop, Stardock Fences, Windhawk, or Apple assets, and do not use their names or trademarks (including “Dynamic Island”) in the product; call the feature “Island”. Dependencies must be MIT/Apache-2.0-compatible unless the owner decides otherwise (enforce with cargo-deny). Keep ASSETS.md with provenance and license of every icon, font, and wallpaper.
• Respect the OS: per-monitor DPI v2, light/dark mode, system accent color, the “reduce animations” and “transparency effects” settings, high contrast, text scaling, RTL languages, full keyboard operation.
3. Reference features (match, then improve)
The owner’s reference is iTop Easy Desktop v4.5. Match it and remove its friction (ads, activation prompts, 3-box limit, paywalled features):
• Boxes with an inner tab strip (e.g. “Programming”, “Folders”, “Gaming”), a title bar with menu, in-box search, and collapse. Box menu: Create a Box, View, Sort by, Rules, Settings, Refresh icons, Rename, Freeze, Remove.
• Sort by: None, Name, Size, Item type, Date created, Date modified, Date added, Usage frequency, Reverse order.
• Appearance: per-box color, background transparency, separate transparency when the cursor is away, title font, titles always / on mouseover / never, titles in tab mode.
• Settings areas: Box, Appearance, Organization, Quick Actions, Layout, Snapshot. Personalization: Themes, Taskbar, Start Menu, Desktop Icons, Mouse. Widgets: Schedule, Notes, Clock, Weather, Quick Tools, Pomodoro.
• Paywalled there, free here: unlimited boxes, private boxes, folder portals, auto-arrange, smart search, wallpaper library.
4. Architecture
One executable, four modes. deskr.exe --host is the resident process: boxes, widgets, wallpaper host, island, tray icon, hotkeys, feature modules, IPC server; one UI thread plus a small worker pool; no heavy async runtime unless measurements justify it. --center is the Control Center UI, started on demand and exiting when closed so memory returns to the OS. --guard is a tiny watchdog that waits on the host process handle (zero CPU) and restores system state if the host dies (§8). --worker runs short-lived jobs (depth-matte generation, SVG-to-cursor conversion, wallpaper pre-blur) and exits. One-off heavy jobs never run in the resident process. IPC: per-user named pipe restricted to the current user, versioned protocol.
crates/
  core/              box, tab, item, rule, sort, layout, snapshot, theme logic (no OS types)
  anim/              springs, easings, timelines, interruptible tweens
  ui-kit/            scene graph, layout, text, painting API, design tokens
  platform/          traits only (surfaces, icons, file watching, media, power, cursors, autostart)
  platform-windows/  the ONLY crate with Win32/COM/WinRT code
  platform-linux/    compiling stub for later
  render-*/          renderer backend(s), chosen in spike S2
  features/          boxes, wallpaper, widgets, depth-clock, island, cursors, themes, search
  plugin-api/        stable, versioned extension API and manifest schema
  plugin-host/       extension runtime and sandbox
  ipc/ host/ center/ guard/ worker/ app/ xtask/
Dependency rule. app depends on the mode crates, which depend on features, which depend on core, anim, ui-kit, and the platform traits; platform-windows implements the traits. No Win32 types outside platform-windows and the renderer. CI runs cargo check for core, anim, ui-kit, and plugin-api on a Linux target. (Wayland desktop-layer surfaces rely on layer-shell, which GNOME’s compositor lacks; record this in the Linux ADR.)
Feature-module contract. Every capability implements one Feature trait: manifest (resources needed), init, enable, disable, suspend, resume, event handling, config schema. Built-ins use the same contract as third-party extensions. A disabled feature is not initialized: no memory, threads, or timers.
Demand-driven and event-driven. Shared data providers (time, weather, system stats, media session, power, display) are reference-counted and run only while a visible consumer exists. Use the message loop, ReadDirectoryChangesW, SetWinEventHook, power/display/session notifications, and WinRT events; never poll. Coalesce timers and align them to meaningful boundaries (a clock ticks on the minute unless seconds are shown).
Storage. config.toml (human-editable, schema-validated, hot reload) plus a small embedded store (SQLite or a Rust KV; justify) for membership, tabs, snapshots, and the icon-cache index. Atomic writes with last-known-good backup, versioned migrations, portable mode via a portable.flag file beside the exe.
Rendering and animation (spike S2). Compare (A) Direct2D/DirectWrite + DirectComposition via windows-rs behind a thin backend trait, (B) CPU rasterization (tiny-skia) with dirty rectangles presented through per-pixel-alpha layered windows, (C) Slint with its software renderer (check its license against §2). Decide by measured idle memory, smoothness at 144 Hz, per-pixel alpha on desktop-layer windows, text quality including RTL, and Linux portability. Hypothesis to validate or refute: A for host surfaces, while the short-lived Control Center may use a different toolkit if measurably better. The animation engine (anim) is ours regardless: springs and easings, interruptible with velocity preserved, frames requested only while something animates, so a static desktop produces zero frames.
Frosted glass without live blur. Prefer a cached, pre-blurred crop of the wallpaper behind each box (no per-frame GPU cost, works on any window type). Use OS backdrops (Mica/Acrylic) only where proven stable.
5. Feature specifications
5.1 Boxes (the core)
• Model: Box → Tabs → Items. Items are references (file ID with path fallback), never copies; files stay in the user’s Desktop folders unless the user moves them. Renames keep membership; missing items show as unavailable with one-click cleanup.
• Tab sources: manual; folder portal (live view of any folder, filters, optional recursion); rule-based (extension, type, name pattern, date, size); smart (recent, most used). Canonical demo: one box with a Pictures tab and a Videos tab.
• Desktop integration: the system icon layer is hidden while the host runs and always restored (§8); new desktop items are routed by Rules into a configurable inbox box; Public Desktop supported. Ship an “unboxed icons stay visible” mode only if spike S1 proves it robust.
• Window behavior: desktop-layer windows (above wallpaper, below apps), no taskbar button, absent from Alt+Tab; survive Win+D, Task View, virtual desktops, Explorer restart, display and DPI changes, sleep/resume, and RDP. The desktop window hierarchy has changed across Windows builds, so detect it at runtime and never hard-code it.
• Interaction: OLE drag and drop between boxes, tabs, the desktop, and Explorer (honor move/copy/link modifiers); multi-select; keyboard navigation; rename; the real Explorer context menu (IContextMenu) plus ours; drop a file on a program tile to open with it.
• Animation (interruptible, GPU-composited where possible): create/remove, open/close, roll-up/roll-down, hover peek, tab switch, resize/maximize/restore with live icon reflow, drag reorder, item hover. Durations and springs live in motion.toml, not in code.
• Layout: free positioning with snap to grid, edges, and other boxes; Freeze; per-monitor layouts keyed by monitor topology so docking and undocking restore the right one; named snapshots plus an automatic snapshot before destructive changes; auto-arrange; view modes (icon size, list, names on/off).
• Quick actions: double-click empty desktop to hide or show all boxes, global hotkeys, per-box fade when the cursor is away.
• Sorting and search: all modes from §3, per tab, “None” = manual order. In-box instant filter in memory; global search via the Windows Search index (build no indexer of our own).
• Private boxes: items hidden until unlocked with Windows Hello (UserConsentVerifier), optional at-rest encryption of a vault folder. The UI states plainly what this protects against (casual access, not malware or forensics).
• Icons: IShellItemImageFactory and the thumbnail cache; lazy-load visible items only; bounded on-disk LRU cache; crisp at every DPI; icon-pack overrides.
5.2 Wallpapers
• Static per monitor (fit modes), slideshow (interval, time of day, on login, cross-fade), day/night sets, hardware-decoded video via Media Foundation (30 fps cap, no audio by default), and shader/procedural wallpapers as an extension type.
• Use the OS wallpaper API for plain images (zero resident cost); run our own wallpaper host window only when compositing is needed (video, depth clock, parallax).
• Auto-pause is mandatory: fullscreen apps and games, desktop fully covered, battery saver, screen off or locked, remote session, user idle. Paused means 0% CPU/GPU and the decoder released.
• Sources: local folders and drag-and-drop import; optional providers through official APIs only (e.g. Unsplash, Pexels, NASA APOD; check each ToS and attribution rule). Bundle only a few original or CC0 wallpapers.
5.3 Widgets (Windows 7 gadget spirit, modern execution)
• Built-in: Clock (digital, analog with skins, world clocks), Date/Calendar (agenda via ICS import first), Weather, System monitor (CPU, RAM, disk, network, GPU, battery), Notes, Pomodoro/Timer, Media controller, Quick links, Picture frame.
• A widget is a manifest + declarative layout (+ optional script) + data bindings, drawn by the same renderer as boxes; no per-widget process.
• Weather: provider abstraction; default Open-Meteo (no API key; verify terms and attribution); city search by name; refresh every 30 to 60 min, never while locked or idle; offline cache; no location API unless the user opts in.
• System monitor: sample only while visible, at most 1 Hz, with cheap counters (GetSystemTimes, GlobalMemoryStatusEx, IP Helper, PDH including GPU Engine counters). No drivers; temperatures only if a documented interface provides them, otherwise omit.
5.4 Depth-effect clock (iOS lock-screen style)
• Time and date text is drawn behind the wallpaper’s foreground subject so the subject overlaps the digits. Works for any desktop text item (time, weekday, date, custom text).
• Pipeline: on import, generate a subject matte once (a permissively licensed salient-object or matting model run through ONNX inside the short-lived worker; allow a manual PNG matte override; cache it). The wallpaper host composites wallpaper, then text, then the subject cut-out. Redraw only when the text changes (minute boundary; 1 Hz only if seconds are shown).
• Controls: variable fonts, weight, size, color or auto-contrast, anchor presets, vertical or horizontal layout, Latin or Arabic-Indic numerals, per monitor. Fall back to a normal clock when matte confidence is low. The ML model is never resident: load, infer, exit.
5.5 Island (iOS Dynamic Island style, but useful)
• A floating pill (default top center; configurable edge, offset, monitor) that morphs between hidden, compact, minimal (two activities), and expanded. Spring-driven shape, size, and content transitions that stay smooth when retargeted mid-animation; never steals focus; click-through outside the pill.
• It is a platform, not decoration: a Live Activity API (§5.9) with priority, queueing, lifetimes, and actions. Built-ins that must truly work: Media (System Media Transport Controls: title, artist, artwork, play/pause/seek/next); Timer, Stopwatch, Pomodoro; Battery and charging; Volume and brightness; Upcoming calendar event; Mic/camera-in-use indicator; Bluetooth device connect (with battery when available); File shelf (drop files on the island to park them, drag out later); Quick launcher entry.
• Investigate before committing (may need package identity or be unreliable): mirroring Windows notifications, copy/download progress. Hiding the native volume OSD is opt-in and labeled experimental.
• Rules: Do-Not-Disturb during fullscreen, presentations, and games; per-app allow list; auto-hide; multi-monitor; user-defined activity order.
5.6 Cursors
• Roles: every cursor role Windows exposes (normal select, help, working in background, busy, precision, text, handwriting, unavailable, the resize set, move, alternate select, link select, location select, person select).
• Packs: import .cur/.ani and our own vector format (SVG rasterized per DPI and size by the worker); live preview; per-role override; size scaling; export and share.
• Safety: snapshot the original scheme first; apply through documented per-user APIs; restore on exit, on crash (guard), and via a “Restore default cursors” button and CLI flag. Never leave the user without a visible pointer.
• Stretch: per-application profiles; click-ripple and spotlight overlays (opt-in, zero cost when off).
5.7 Themes and system personalization
• A theme is a bundle: wallpapers, accent, box style, icon pack, cursor pack, widget set, island style, optional taskbar settings. One-click apply and revert; export/import as one .deskrtheme file (zip + manifest + preview).
• Taskbar, desktop icons, launcher: implement only what documented or well-established user-mode mechanisms allow: taskbar alignment, size, auto-hide; transparency where stable; desktop icon size, spacing, label visibility; our own hotkey launcher as the Start menu alternative. Do not replace or hook the OS Start menu.
• Windhawk-style system mods stay out of the default build. Design the extension API so an opt-in “system mods” tier can exist later (separate signed component, crash-isolated, one-click restore of Windows defaults), or document interoperability with Windhawk and TranslucentTB. Write an ADR.
5.8 Search and launcher
Global hotkey popup: apps, files (Windows Search index), items in boxes, settings, extension commands. Keyboard-first, instant, no resident index of our own.
5.9 Extension system
• Types: widget, wallpaper provider or shader, island live activity, cursor pack, theme, data provider, command.
• Package: folder or .deskrext zip with manifest.toml (id, version, API version, permissions, entry points), declarative assets, optional script. Pick the script runtime (Lua via mlua, Rhai, or WASM via wasmi) in spike S5 on binary size, startup, memory, sandboxing, and author ergonomics.
• Permissions: explicit, least-privilege, shown at install (filesystem scopes, network hosts, system data categories, island access); deny by default. Scripts get CPU-time and memory quotas and are suspended when their UI is not visible. An extension crash never takes down the host.
• Deliver a semver-ed plugin-api, docs/PLUGIN_API.md, a JSON Schema for manifests, three example extensions (widget, island activity, theme), and CLI helpers ext new, ext validate, ext pack. Local install in v1; an online gallery (static JSON index) later. No remote code runs without a user action.
6. UI/UX design system
• Principle: calm, precise, native-feeling: Windows 11 Fluent-adjacent with iOS-grade motion. Content first; chrome recedes.
• Restraint rules (nothing that looks like generic AI-generated UI): no emojis anywhere (UI, docs, comments); no rainbow gradients, neon glows, or stacked glassmorphism; one accent color (system accent by default) on neutral surfaces; no decorative illustrations, stock imagery, or lorem ipsum; no marketing copy or exclamation marks; no “AI sparkle” iconography.
• Tokens: one design-tokens file: 4 px spacing grid, radius scale (4/8/12/full), two elevation levels, type scale on the system UI font (Segoe UI Variable on Windows 11, Segoe UI on Windows 10), semantic colors for light, dark, and high contrast. One outline icon family with a permissive license (e.g. Fluent System Icons or Lucide), consistent size and stroke.
• Motion: 120 to 220 ms ease-out for small transitions, low-overshoot springs for boxes and island, nothing over 400 ms, nothing animating while idle; “reduce animations” turns motion into instant changes or cross-fades.
• Control Center: left rail (Boxes, Wallpapers, Themes, Widgets, Island, Cursors, Extensions, Settings), live previews, settings search, simple by default with Advanced collapsed. Every control has a sensible default and visibly does something.
• First run: at most three steps (starting layout: auto-organize by rules or start empty; pick a theme; done). No accounts, nags, ads, or upsell.
• Accessibility and i18n: keyboard everywhere, UI Automation names and roles (AccessKit or equivalent), visible focus, contrast of at least 4.5:1, externalized strings (Fluent .ftl or TOML), English default, RTL mirroring tested with Arabic.
• Deliver docs/DESIGN.md with tokens, components, and screenshots generated by the golden tests.
7. Performance engineering
• Frame on demand: render only on state change; the animation clock runs only while at least one animation is active.
• Release profile: tune opt-level per crate (size for glue, speed for layout and animation hot paths), lto = "fat", codegen-units = 1, panic = "abort" for the resident binary (with crash handler and guard), strip.
• Dependencies: each new crate gets a line in docs/DEPENDENCIES.md (purpose, size cost, license, maintenance). Run cargo bloat and cargo tree -d in CI. Prefer OS facilities (WIC, DirectWrite, WinHTTP, Media Foundation) over bundled libraries in the resident process.
• Allocation discipline: none in per-frame paths; reuse buffers; every cache has a byte budget.
• OS cooperation: Efficiency mode (EcoQoS) when idle or hidden, coalescable timers, low priority for workers, never timeBeginPeriod, never block sleep.
• Measure honestly: report private working set, commit, CPU time, wakeups per second, GPU engine utilization. cargo xtask perf-gate runs scripted scenarios (10 min idle, 100 open/close cycles, a 1,000-item box, all widgets on) and fails CI when a budget regresses. No cosmetic tricks (such as periodic EmptyWorkingSet) to game Task Manager.
8. Reliability and safety (shell-touching software must never trap the user)
• Prefer self-reverting changes (window-level, per-session) over persistent registry edits. Where persistence is unavoidable, journal the original value before changing it (desktop icon visibility, cursor scheme, wallpaper, taskbar options, autostart) and restore on exit, on host crash (guard), on next start (self-heal), and on uninstall. Provide --restore-defaults and a tray item “Restore Windows defaults”.
• Handle Explorer restarts (TaskbarCreated), display/DPI/topology changes, sleep/resume, fast user switching, RDP, and the UAC secure desktop. After three crashes within five minutes, start in safe mode: features off, desktop restored, Control Center explains what failed.
• Extensions run behind quotas and an isolation boundary; their failure never crashes the host.
• Logs and crash dumps stay local, with rotation and a “copy diagnostic report” button; nothing leaves the machine automatically. Single instance via named mutex; clean shutdown.
9. Code quality: no spaghetti
• Layering (§4) is enforced by crate boundaries and a CI check (cargo xtask lint-deps).
• One responsibility per module; files under about 400 lines, functions under about 60; no god objects, global mutable state, or singletons; inject dependencies through traits and constructors.
• Model UI behavior as explicit state machines (island, box, tab, drag) with exhaustive enum matches. Be data-driven where possible: themes, motion, rules, widgets.
• Errors: thiserror in libraries, anyhow only in binaries; no unwrap/expect outside tests and provably safe spots. #![forbid(unsafe_code)] everywhere except platform crates. Logging with tracing, filtered at compile time, warnings to a rotating file by default.
• Document public APIs (cargo doc warning-free). Every crate has a README stating purpose, boundaries, dependencies. Use domain vocabulary consistently: Box, Tab, Item, Rule, Snapshot, Theme, Extension, Activity.
• Refactor as you go: extract on the second use, split modules that outgrow the limits, delete dead code immediately.
• Git: small focused commits, Conventional Commits, CHANGELOG.md (Keep a Changelog), a tag per phase.
10. Testing and CI
• Unit tests for core logic (sorting, rules, layout, snapshot restore, animation math). Property tests (proptest) for invariants: no item lost or duplicated, snapshot-then-restore round-trips. Golden-image tests for UI components in light, dark, RTL, and several DPIs. Fuzz targets for every parser. Integration tests for IPC and persistence. criterion benchmarks for layout and animation.
• docs/QA.md: manual matrix across Windows 10 22H2, newest Windows 11, DPI 100/125/150/200%, mixed-DPI dual monitor, dock/undock, light/dark, high contrast, RTL, Explorer restart, sleep/resume, Win+D, virtual desktops, fullscreen game.
• GitHub Actions: Windows x64 build, ARM64 cross-compile, fmt, clippy, tests, cargo-deny, cargo-audit, Linux check of platform-agnostic crates, perf-gate, release artifacts.
11. Packaging and open-source readiness
• Per release: portable .zip (one folder, portable.flag support); per-user installer needing no admin (MSI via WiX or equivalent); winget manifest; checksums and SBOM. Uninstall restores system state (§8). Auto-start is a per-user toggle. Updates are opt-in: check GitHub Releases, verify signatures, never install silently.
• Signing: document how to sign releases (for example SignPath Foundation for open-source projects); SmartScreen reputation builds slowly. Avoid anything that triggers antivirus heuristics (no injection, no packers).
• Repository: README with short demo GIFs, LICENSE (recommend MIT OR Apache-2.0 after the dependency audit), CONTRIBUTING.md, CODE_OF_CONDUCT.md, SECURITY.md, issue and PR templates, docs/ARCHITECTURE.md with a diagram, a “good first issues” list. A newcomer must build and run with: install Rust, then cargo xtask run. Pin the toolchain (rust-toolchain.toml), commit Cargo.lock.
12. Roadmap and acceptance criteria
• Phase 0, foundation and spikes: workspace, CI, perf harness, then spikes with written findings (ADRs). S1: desktop-layer per-pixel-alpha window surviving Win+D, Explorer restart, and mixed DPI on Windows 10 and 11. S2: renderer comparison with measured idle memory and animation smoothness. S3: icon pipeline and OLE drop from Explorer. S4: wallpaper host plus depth matte on one image. S5: extension runtime choice. S6: perf-gate measuring working set, CPU, wakeups.
• Phase 1, Boxes MVP: everything in §5.1 except private boxes and smart tabs; tray icon, autostart, Control Center skeleton, restore-defaults, installer and portable zip.
• Phase 2, look and feel: appearance settings, themes, cursors, wallpapers with auto-pause.
• Phase 3, widgets and depth clock: widget host, data providers, built-in widgets, depth-effect clock.
• Phase 4, island: state machine, built-in activities, rules, Live Activity API.
• Phase 5, extensions: plugin runtime, SDK and examples, launcher, private boxes, smart tabs.
• Phase 6, hardening: accessibility, localization, installer polish, docs, Linux feasibility ADR, v1.0 release candidate.
A phase is done only when the demo script passes, automated tests pass, the perf-gate is green against §2, docs and CHANGELOG.md are updated, and a tagged runnable build exists.
13. Reporting
After each phase, write a report: what shipped, evidence (test output, measured numbers against budgets, screenshots), deviations with ADR links, known issues, next steps. If a requirement conflicts with a budget or an OS limit, say so with data and propose the closest alternative; never drop it silently.
14. Non-goals (v1) and open decisions
Non-goals: Linux and macOS builds; kernel drivers; injecting into or hooking explorer.exe or other processes; replacing the OS Start menu or shell; patching system files or theme engines; cloud accounts and sync; telemetry; ads, licensing, or activation; AI chat features; screen-capture tools.
Open decisions (the agent decides via ADR unless marked owner): product name (owner; use deskr until chosen); license (default MIT OR Apache-2.0; owner confirms); renderer (S2); script runtime (S5); whether “unboxed icons stay visible” ships (S1); first translation after English (owner; Arabic is the default candidate).
15. Start now
1.  Read this entire brief. 2. Write docs/PLAN.md with the work breakdown, risks, and spike plan. 3. Scaffold the workspace, CI, and xtask. 4. Run spikes S1 to S6 and record ADRs. 5. Report, then begin Phase 1.
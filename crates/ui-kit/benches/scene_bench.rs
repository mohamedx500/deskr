//! Criterion benchmarks for `deskr-ui-kit` RTL-mirrored `build_box_scene` on 1,000 items.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use deskr_core::{BoxId, BoxViewKind, IconSize, ItemId, TabId, TitleVisibility, ViewMode};
use deskr_ui_kit::{
    BoxItemView, BoxSceneInput, BoxTabPillView, Color, DesignTokens, FrameScene, LayoutDirection,
    build_box_scene,
};

fn sample_items() -> Vec<BoxItemView<'static>> {
    (0..1000u64)
        .map(|i| BoxItemView {
            id: ItemId(i + 1),
            label: "item.txt",
            icon: None,
            is_missing: false,
            is_selected: i == 0,
            is_focused: i == 0,
            hover_alpha: 0.0,
            is_renaming: false,
            is_executable: false,
            is_drop_target: false,
        })
        .collect()
}

fn sample_input<'a>(
    tabs: &'a [BoxTabPillView<'a>],
    items: &'a [BoxItemView<'a>],
    view: &'a ViewMode,
) -> BoxSceneInput<'a> {
    BoxSceneInput {
        box_id: BoxId(1),
        title: "صندوق الوسائط",
        width: 420.0,
        height: 360.0,
        animated_height: 360.0,
        surface_opacity: 0.9,
        rolled_up: false,
        frozen: false,
        title_visibility: TitleVisibility::Always,
        pointer_inside: true,
        box_color_rgb: None,
        title_font_family: None,
        title_font_size_dip: None,
        backdrop: None,
        tabs,
        active_tab: TabId(1),
        tab_switch_progress: 1.0,
        tab_renaming: false,
        items,
        view,
        scroll_offset_dip: 180.0,
        filter_text: "",
        filter_focused: false,
        filter_placeholder: "Filter...",
        empty_hint: "Empty",
        rubber_band: None,
        drag_over_box: false,
    }
}

fn bench_box_scene_1000(c: &mut Criterion) {
    let tabs = [
        BoxTabPillView {
            id: TabId(1),
            label: "الوسائط",
        },
        BoxTabPillView {
            id: TabId(2),
            label: "الصور",
        },
    ];
    let items = sample_items();
    let view = ViewMode {
        kind: BoxViewKind::Grid,
        icon_size: IconSize::Medium,
        show_names: true,
    };
    let tokens = DesignTokens::dark(Color::rgb(0x00, 0x78, 0xD4), true);
    let mut scene = FrameScene::default();
    let input = sample_input(&tabs, &items, &view);

    c.bench_function("build_box_scene_1000_rtl", |b| {
        b.iter(|| {
            black_box(build_box_scene(
                black_box(&input),
                black_box(&tokens),
                LayoutDirection::Rtl,
                "ar",
                &mut scene,
            ))
        });
    });
}

criterion_group!(benches, bench_box_scene_1000);
criterion_main!(benches);

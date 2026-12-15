//! Strict 3-pass fixed-slot anchoring layout (zero auto-arrange / zero gap compaction).

use std::collections::{BTreeMap, BTreeSet};

use deskr_core::{MonitorDescriptor, RectI32};

use crate::unboxed_grid::{DesktopGridSpec, lookup_saved_position, record_saved_position};
use crate::unboxed_items::UnboxedDesktopEntry;

struct LayoutWork<'a> {
    entries: &'a [UnboxedDesktopEntry],
    saved: &'a mut BTreeMap<String, (i32, i32)>,
    grid: &'a DesktopGridSpec,
    occupied: BTreeSet<(usize, usize)>,
    placed: Vec<(usize, RectI32)>,
    placed_flags: Vec<bool>,
}

impl<'a> LayoutWork<'a> {
    fn new(
        entries: &'a [UnboxedDesktopEntry],
        saved: &'a mut BTreeMap<String, (i32, i32)>,
        grid: &'a DesktopGridSpec,
    ) -> Self {
        Self {
            entries,
            saved,
            grid,
            occupied: BTreeSet::new(),
            placed: Vec::with_capacity(entries.len()),
            placed_flags: vec![false; entries.len()],
        }
    }

    fn resolve_collisions(&mut self, collisions: &[(usize, usize, usize)]) -> bool {
        let mut mutated = false;
        for &(idx, pc, pr) in collisions {
            if let Some((c, r)) = self.grid.nearest_free_cell(pc, pr, &self.occupied) {
                self.occupied.insert((c, r));
                self.placed.push((idx, self.grid.cell_rect(c, r)));
                self.placed_flags[idx] = true;
                record_saved_position(
                    self.saved,
                    &self.entries[idx].identity,
                    self.grid.cell_screen_origin(c, r),
                );
                mutated = true;
            }
        }
        mutated
    }

    fn run_anchored_pass(&mut self) -> bool {
        let mut collisions = Vec::new();
        for (idx, entry) in self.entries.iter().enumerate() {
            let Some((sx, sy)) = lookup_saved_position(self.saved, &entry.identity) else {
                continue;
            };
            let Some((pc, pr)) = self.grid.captured_pos_to_cell(sx, sy) else {
                continue;
            };
            if self.occupied.insert((pc, pr)) {
                self.placed.push((idx, self.grid.cell_rect(pc, pr)));
                self.placed_flags[idx] = true;
            } else {
                collisions.push((idx, pc, pr));
            }
        }
        self.resolve_collisions(&collisions)
    }

    fn run_native_pass(&mut self) -> bool {
        let mut mutated = false;
        let mut collisions = Vec::new();
        for (idx, entry) in self.entries.iter().enumerate() {
            if self.placed_flags[idx] {
                continue;
            }
            let Some((sx, sy)) = entry.original_pos_px else {
                continue;
            };
            let Some((pc, pr)) = self.grid.captured_pos_to_cell(sx, sy) else {
                continue;
            };
            if self.occupied.insert((pc, pr)) {
                self.placed.push((idx, self.grid.cell_rect(pc, pr)));
                self.placed_flags[idx] = true;
                record_saved_position(
                    self.saved,
                    &entry.identity,
                    self.grid.cell_screen_origin(pc, pr),
                );
                mutated = true;
            } else {
                collisions.push((idx, pc, pr));
            }
        }
        mutated | self.resolve_collisions(&collisions)
    }

    fn run_unknown_pass(&mut self) -> bool {
        let mut mutated = false;
        for (idx, entry) in self.entries.iter().enumerate() {
            if !self.placed_flags[idx]
                && let Some((c, r)) = self.grid.first_free_cell(&self.occupied)
            {
                self.occupied.insert((c, r));
                self.placed.push((idx, self.grid.cell_rect(c, r)));
                self.placed_flags[idx] = true;
                record_saved_position(
                    self.saved,
                    &entry.identity,
                    self.grid.cell_screen_origin(c, r),
                );
                mutated = true;
            }
        }
        mutated
    }
}

/// Strict 3-pass fixed-slot layout (ZERO auto-arrange / ZERO gap compaction):
/// 1. Already-anchored items in `saved_positions` lock their exact stored slot first.
/// 2. Newly captured native Explorer positions anchor to their exact cell (resolving collisions only).
/// 3. Brand-new unknown items take the first free slot and immediately anchor into `saved_positions`.
///
/// Returns `(placed_rects, saved_positions_mutated)`.
pub fn reconcile_unboxed_layout(
    entries: &[UnboxedDesktopEntry],
    saved_positions: &mut BTreeMap<String, (i32, i32)>,
    grid: &DesktopGridSpec,
) -> (Vec<(usize, RectI32)>, bool) {
    if entries.is_empty() || grid.work_area_px.width <= 0 || grid.work_area_px.height <= 0 {
        return (Vec::new(), false);
    }
    let mut work = LayoutWork::new(entries, saved_positions, grid);
    let m1 = work.run_anchored_pass();
    let m2 = work.run_native_pass();
    let m3 = work.run_unknown_pass();
    work.placed.sort_by_key(|(idx, _)| *idx);
    (work.placed, m1 || m2 || m3)
}

/// Read-only layout wrapper evaluating [`reconcile_unboxed_layout`] against a snapshot of `saved_positions`.
#[must_use]
pub fn layout_unboxed_entries_with_saved(
    entries: &[UnboxedDesktopEntry],
    saved_positions: &BTreeMap<String, (i32, i32)>,
    work_area_px: RectI32,
    dpi: u32,
) -> Vec<(usize, RectI32)> {
    let grid = DesktopGridSpec::for_work_area(work_area_px, dpi);
    let mut scratch = saved_positions.clone();
    reconcile_unboxed_layout(entries, &mut scratch, &grid).0
}

/// Returns `true` when `pos_px` falls within any monitor's visible bounds (excluding off-screen parked icons).
#[must_use]
pub fn is_pos_visible_on_monitors(pos_px: (i32, i32), monitors: &[MonitorDescriptor]) -> bool {
    if monitors.is_empty() {
        return true;
    }
    let (x, y) = pos_px;
    monitors.iter().any(|m| {
        let b = m.bounds_px;
        let pad = ((m.dpi.max(96) as i32) * 80) / 96;
        x >= b.x - pad
            && y >= b.y - pad
            && x < b.x.saturating_add(b.width)
            && y < b.y.saturating_add(b.height)
    })
}

/// Allocates `count` non-overlapping desktop grid cells starting from `drop_screen_px` without
/// touching any cell already in `occupied`.
#[must_use]
pub fn allocate_non_overlapping_drop_cells(
    count: usize,
    drop_screen_px: (i32, i32),
    occupied: &mut BTreeSet<(usize, usize)>,
    grid: &DesktopGridSpec,
) -> Vec<((usize, usize), (i32, i32))> {
    let mut out = Vec::with_capacity(count);
    if count == 0 || grid.work_area_px.width <= 0 || grid.work_area_px.height <= 0 {
        return out;
    }
    let (base_c, base_r) = grid.cursor_px_to_cell(drop_screen_px.0, drop_screen_px.1);
    for idx in 0..count {
        let pref_r = (base_r + idx) % grid.rows_per_col.max(1);
        let col_bump = (base_r + idx) / grid.rows_per_col.max(1);
        let pref_c = (base_c + col_bump).min(grid.max_cols.saturating_sub(1));
        if let Some((c, r)) = grid.nearest_free_cell(pref_c, pref_r, occupied) {
            occupied.insert((c, r));
            out.push(((c, r), grid.cell_screen_origin(c, r)));
        }
    }
    out
}

pub(super) fn collect_local_samples(
    work_area_px: RectI32,
    positions_px: &[(i32, i32)],
) -> (Vec<i32>, Vec<i32>) {
    let mut xs = Vec::new();
    let mut ys = Vec::new();
    for &(sx, sy) in positions_px {
        let lx = sx - work_area_px.x;
        let ly = sy - work_area_px.y;
        if lx >= 0 && ly >= 0 && lx < work_area_px.width && ly < work_area_px.height {
            xs.push(lx);
            ys.push(ly);
        }
    }
    (xs, ys)
}

pub(super) fn infer_axis_origin(coords: &[i32], step: i32, fallback_origin: i32) -> i32 {
    if coords.is_empty() || step <= 0 {
        return fallback_origin;
    }
    let mut mod_counts: BTreeMap<i32, usize> = BTreeMap::new();
    for &v in coords {
        *mod_counts.entry(v.rem_euclid(step)).or_insert(0) += 1;
    }
    mod_counts
        .into_iter()
        .max_by(|(r1, c1), (r2, c2)| c1.cmp(c2).then_with(|| r2.cmp(r1)))
        .map_or(fallback_origin, |(r, _)| r)
}

pub(super) fn infer_axis_grid(
    coords: &[i32],
    min_step: i32,
    max_step: i32,
    fallback_origin: i32,
    fallback_step: i32,
) -> (i32, i32) {
    if coords.is_empty() {
        return (fallback_origin, fallback_step);
    }
    let mut uniq: Vec<i32> = coords.to_vec();
    uniq.sort_unstable();
    uniq.dedup();
    let mut all_gcd = 0i32;
    let mut step_counts: BTreeMap<i32, usize> = BTreeMap::new();
    for pair in uniq.windows(2) {
        let diff = pair[1] - pair[0];
        if diff > 0 {
            all_gcd = gcd_i32(all_gcd, diff);
        }
    }
    for (i, &a) in uniq.iter().enumerate() {
        for &b in &uniq[i + 1..] {
            let diff = b - a;
            if diff > max_step {
                break;
            }
            if diff >= min_step {
                *step_counts.entry(diff).or_insert(0) += 1;
            }
        }
    }
    let step = if all_gcd >= min_step && all_gcd <= max_step {
        all_gcd
    } else {
        step_counts
            .into_iter()
            .max_by(|(d1, c1), (d2, c2)| c1.cmp(c2).then_with(|| d2.cmp(d1)))
            .map_or(fallback_step, |(d, _)| d)
    };
    (infer_axis_origin(coords, step, fallback_origin), step)
}

const fn gcd_i32(mut a: i32, mut b: i32) -> i32 {
    while b != 0 {
        let r = a % b;
        a = b;
        b = r;
    }
    a.abs()
}

//! Uniform DPI-scaled desktop icon grid, native Explorer spacing inference,
//! strict fixed-slot anchoring (zero auto-arrange/reflow), and `ShellItemIdentity` keys.

use std::collections::{BTreeMap, BTreeSet};

use deskr_core::{RectI32, ShellItemIdentity, normalize_path_key};

#[path = "unboxed_grid_layout.rs"]
mod layout;

pub use layout::{
    allocate_non_overlapping_drop_cells, is_pos_visible_on_monitors,
    layout_unboxed_entries_with_saved, reconcile_unboxed_layout,
};
use layout::{collect_local_samples, infer_axis_grid, infer_axis_origin};

/// DPI-scaled desktop icon grid strictly inside a monitor work area.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DesktopGridSpec {
    /// Monitor usable work area in virtual-screen physical pixels (excludes taskbar).
    pub work_area_px: RectI32,
    /// Effective monitor DPI (`96` = 100%).
    pub dpi: u32,
    /// Live native Explorer icon glyph edge in physical pixels (`IFolderView2::GetViewModeAndIconSize`).
    pub icon_size_px: i32,
    /// Native Explorer `IFolderView` horizontal icon-anchor origin inside `work_area_px` (e.g. `14` px).
    pub origin_x_px: i32,
    /// Native Explorer `IFolderView` vertical icon-anchor origin inside `work_area_px` (e.g. `2` px).
    pub origin_y_px: i32,
    /// Overlay-local tile horizontal origin centered on `origin_x_px` (e.g. `1` px so icon sits at `14` px).
    pub tile_origin_x_px: i32,
    /// Overlay-local tile vertical origin aligned above `origin_y_px` (e.g. `0` px).
    pub tile_origin_y_px: i32,
    /// Vertical offset in physical pixels from tile top to icon glyph top (`origin_y - tile_y + 4 DIP`).
    pub icon_top_pad_px: i32,
    /// Uniform icon cell width in physical pixels.
    pub cell_w_px: i32,
    /// Uniform icon cell height in physical pixels.
    pub cell_h_px: i32,
    /// Horizontal gap between adjacent cells in physical pixels.
    pub gap_x_px: i32,
    /// Vertical gap between adjacent cells in physical pixels.
    pub gap_y_px: i32,
    /// Horizontal pitch (`cell_w_px + gap_x_px`).
    pub step_x_px: i32,
    /// Vertical pitch (`cell_h_px + gap_y_px`).
    pub step_y_px: i32,
    /// Maximum columns fitting cleanly inside `work_area_px`.
    pub max_cols: usize,
    /// Maximum rows fitting cleanly inside `work_area_px`.
    pub rows_per_col: usize,
}

impl DesktopGridSpec {
    /// Computes standard Windows Explorer Medium-icon DPI-scaled grid (`76 x 100` DIP pitch).
    #[must_use]
    pub fn for_work_area(work_area_px: RectI32, dpi: u32) -> Self {
        let scale = dpi.max(96) as i32;
        let px = |dip: i32| ((dip * scale) + 48) / 96;
        Self::build(
            work_area_px,
            dpi,
            px(48).max(16),
            px(14),
            px(2),
            px(76).max(40),
            px(100).max(48),
        )
    }

    /// Infers exact native Windows Explorer desktop grid origin & pitch from captured `(x, y)`
    /// positions, falling back to DPI-scaled Explorer defaults when fewer than 2 samples exist.
    #[must_use]
    pub fn from_native_positions(
        work_area_px: RectI32,
        dpi: u32,
        positions_px: &[(i32, i32)],
    ) -> Self {
        let scale = dpi.max(96) as i32;
        let icon_px = (((48 * scale) + 48) / 96).max(16);
        Self::from_native_metrics(work_area_px, dpi, icon_px, None, positions_px)
    }

    /// Builds a pixel-exact desktop grid matching live `IFolderView2::GetViewModeAndIconSize`,
    /// `IFolderView::GetSpacing`, and captured `IFolderView::GetItemPosition` anchors.
    #[must_use]
    pub fn from_native_metrics(
        work_area_px: RectI32,
        dpi: u32,
        icon_size_px: i32,
        spacing_px: Option<(i32, i32)>,
        positions_px: &[(i32, i32)],
    ) -> Self {
        let scale = dpi.max(96) as i32;
        let px = |dip: i32| ((dip * scale) + 48) / 96;
        let icon_sz = icon_size_px.clamp(16, 256);
        let default_sx = spacing_px
            .map(|(sx, _)| sx)
            .unwrap_or_else(|| px(76).max(icon_sz + px(28)));
        let default_sy = spacing_px
            .map(|(_, sy)| sy)
            .unwrap_or_else(|| px(100).max(icon_sz + px(52)));
        let default_ox = ((default_sx - icon_sz) / 2).max(0);
        let default_oy = px(2);
        let (xs, ys) = collect_local_samples(work_area_px, positions_px);
        let (ox, step_x) = match spacing_px {
            Some((sx, _)) if (32..=400).contains(&sx) => {
                (infer_axis_origin(&xs, sx, default_ox), sx)
            }
            _ => infer_axis_grid(&xs, px(48).max(icon_sz), px(220), default_ox, default_sx),
        };
        let (oy, step_y) = match spacing_px {
            Some((_, sy)) if (32..=400).contains(&sy) => {
                (infer_axis_origin(&ys, sy, default_oy), sy)
            }
            _ => infer_axis_grid(&ys, px(56).max(icon_sz), px(260), default_oy, default_sy),
        };
        Self::build(work_area_px, dpi, icon_sz, ox, oy, step_x, step_y)
    }

    fn build(
        work_area_px: RectI32,
        dpi: u32,
        icon_size_px: i32,
        origin_x_px: i32,
        origin_y_px: i32,
        step_x_px: i32,
        step_y_px: i32,
    ) -> Self {
        let scale = dpi.max(96) as i32;
        let px = |dip: i32| ((dip * scale) + 48) / 96;
        let icon_sz = icon_size_px.clamp(16, 256);
        let step_x = step_x_px.max(px(48)).max(icon_sz + 4).max(40);
        let step_y = step_y_px.max(px(56)).max(icon_sz + px(20)).max(48);
        let gap_x = px(2).max(2).min(step_x / 4);
        let gap_y = px(4).max(2).min(step_y / 4);
        let cell_w = (step_x - gap_x).max(icon_sz).max(36);
        let cell_h = (step_y - gap_y).max(icon_sz + 16).max(40);
        let ox = origin_x_px.clamp(0, (work_area_px.width - icon_sz).max(0));
        let oy = origin_y_px.clamp(0, (work_area_px.height - icon_sz).max(0));
        let icon_inset_x = ((cell_w - icon_sz) / 2).max(0);
        let tile_ox = (ox - icon_inset_x).clamp(0, (work_area_px.width - cell_w).max(0));
        let tile_oy = (oy - px(2)).clamp(0, (work_area_px.height - cell_h).max(0));
        let icon_top_pad = ((oy - tile_oy) + px(4)).clamp(0, (cell_h - icon_sz).max(0));
        let usable_w = (work_area_px.width - tile_ox).max(cell_w);
        let usable_h = (work_area_px.height - tile_oy).max(cell_h);
        let max_cols = ((usable_w - cell_w) / step_x + 1).max(1) as usize;
        let rows_per_col = ((usable_h - cell_h) / step_y + 1).max(1) as usize;
        Self {
            work_area_px,
            dpi: dpi.max(96),
            icon_size_px: icon_sz,
            origin_x_px: ox,
            origin_y_px: oy,
            tile_origin_x_px: tile_ox,
            tile_origin_y_px: tile_oy,
            icon_top_pad_px: icon_top_pad,
            cell_w_px: cell_w,
            cell_h_px: cell_h,
            gap_x_px: gap_x,
            gap_y_px: gap_y,
            step_x_px: step_x,
            step_y_px: step_y,
            max_cols,
            rows_per_col,
        }
    }

    /// Returns the overlay-local physical pixel tile rectangle centered on grid cell `(col, row)`.
    #[must_use]
    pub fn cell_rect(&self, col: usize, row: usize) -> RectI32 {
        let c = col.min(self.max_cols.saturating_sub(1)) as i32;
        let r = row.min(self.rows_per_col.saturating_sub(1)) as i32;
        RectI32::new(
            self.tile_origin_x_px + c * self.step_x_px,
            self.tile_origin_y_px + r * self.step_y_px,
            self.cell_w_px,
            self.cell_h_px,
        )
    }

    /// Returns the overlay-local physical pixel rectangle of the icon glyph in `(col, row)`.
    #[must_use]
    pub fn icon_rect(&self, col: usize, row: usize) -> RectI32 {
        let r = self.cell_rect(col, row);
        let edge = self.icon_size_px.min(r.width).min(r.height).max(16);
        let inset_x = ((r.width - edge) / 2).max(0);
        RectI32::new(r.x + inset_x, r.y + self.icon_top_pad_px, edge, edge)
    }

    /// Returns the native Explorer `IFolderView` virtual-screen physical pixel anchor for `(col, row)`.
    #[must_use]
    pub fn cell_screen_origin(&self, col: usize, row: usize) -> (i32, i32) {
        let c = col.min(self.max_cols.saturating_sub(1)) as i32;
        let r = row.min(self.rows_per_col.saturating_sub(1)) as i32;
        (
            self.work_area_px.x + self.origin_x_px + c * self.step_x_px,
            self.work_area_px.y + self.origin_y_px + r * self.step_y_px,
        )
    }

    /// Converts an overlay-local tile rectangle (from [`Self::cell_rect`]) back to `(col, row)`.
    #[must_use]
    pub fn tile_rect_to_cell(&self, rect_px: RectI32) -> (usize, usize) {
        let lx = rect_px.x - self.tile_origin_x_px;
        let ly = rect_px.y - self.tile_origin_y_px;
        let col = ((lx + self.step_x_px / 2).max(0) / self.step_x_px) as usize;
        let row = ((ly + self.step_y_px / 2).max(0) / self.step_y_px) as usize;
        (
            col.min(self.max_cols.saturating_sub(1)),
            row.min(self.rows_per_col.saturating_sub(1)),
        )
    }

    /// Converts a virtual-screen native `IFolderView` anchor position to the closest grid `(col, row)`.
    #[must_use]
    pub fn screen_px_to_cell(&self, screen_x: i32, screen_y: i32) -> (usize, usize) {
        let lx = screen_x - self.work_area_px.x - self.origin_x_px;
        let ly = screen_y - self.work_area_px.y - self.origin_y_px;
        let col = ((lx + self.step_x_px / 2).max(0) / self.step_x_px) as usize;
        let row = ((ly + self.step_y_px / 2).max(0) / self.step_y_px) as usize;
        (
            col.min(self.max_cols.saturating_sub(1)),
            row.min(self.rows_per_col.saturating_sub(1)),
        )
    }

    /// Converts a virtual-screen cursor point to the grid `(col, row)` directly under the pointer.
    #[must_use]
    pub fn cursor_px_to_cell(&self, screen_x: i32, screen_y: i32) -> (usize, usize) {
        let lx = screen_x - self.work_area_px.x - self.tile_origin_x_px;
        let ly = screen_y - self.work_area_px.y - self.tile_origin_y_px;
        let col = (lx.max(0) / self.step_x_px) as usize;
        let row = (ly.max(0) / self.step_y_px) as usize;
        (
            col.min(self.max_cols.saturating_sub(1)),
            row.min(self.rows_per_col.saturating_sub(1)),
        )
    }

    /// Converts a virtual-screen icon top-left position to its nearest grid cell if inside work area.
    #[must_use]
    pub fn captured_pos_to_cell(&self, screen_x: i32, screen_y: i32) -> Option<(usize, usize)> {
        let lx = screen_x - self.work_area_px.x;
        let ly = screen_y - self.work_area_px.y;
        if lx < -self.cell_w_px
            || ly < -self.cell_h_px
            || lx > self.work_area_px.width
            || ly > self.work_area_px.height
        {
            return None;
        }
        Some(self.screen_px_to_cell(screen_x, screen_y))
    }

    /// Finds the nearest unoccupied grid cell to `(pref_col, pref_row)` by Euclidean distance.
    #[must_use]
    pub fn nearest_free_cell(
        &self,
        pref_col: usize,
        pref_row: usize,
        occupied: &BTreeSet<(usize, usize)>,
    ) -> Option<(usize, usize)> {
        let pc = pref_col.min(self.max_cols.saturating_sub(1));
        let pr = pref_row.min(self.rows_per_col.saturating_sub(1));
        if !occupied.contains(&(pc, pr)) {
            return Some((pc, pr));
        }
        let mut best: Option<(usize, usize, i64)> = None;
        for col in 0..self.max_cols {
            for row in 0..self.rows_per_col {
                if occupied.contains(&(col, row)) {
                    continue;
                }
                let dc = col as i64 - pc as i64;
                let dr = row as i64 - pr as i64;
                let dist2 = dc * dc + dr * dr;
                let better = best.is_none_or(|(bc, br, bd)| {
                    dist2 < bd || (dist2 == bd && (col, row) < (bc, br))
                });
                if better {
                    best = Some((col, row, dist2));
                }
            }
        }
        best.map(|(c, r, _)| (c, r))
    }

    /// Finds the first unoccupied column-major grid cell.
    #[must_use]
    pub fn first_free_cell(&self, occupied: &BTreeSet<(usize, usize)>) -> Option<(usize, usize)> {
        for col in 0..self.max_cols {
            for row in 0..self.rows_per_col {
                if !occupied.contains(&(col, row)) {
                    return Some((col, row));
                }
            }
        }
        None
    }
}

/// Builds a deterministic persistent storage key from a [`ShellItemIdentity`].
#[must_use]
pub fn stable_identity_key(identity: &ShellItemIdentity) -> String {
    match identity {
        ShellItemIdentity::FileSystem {
            file_id: Some(fid), ..
        } => {
            format!("fid:{:016x}:{:032x}", fid.volume_serial, fid.file_id_128)
        }
        ShellItemIdentity::FileSystem {
            file_id: None,
            canonical_path,
            ..
        } => {
            format!("path:{}", normalize_path_key(canonical_path))
        }
        ShellItemIdentity::Shortcut {
            link_file_id: Some(fid),
            ..
        } => {
            format!("lnk:{:016x}:{:032x}", fid.volume_serial, fid.file_id_128)
        }
        ShellItemIdentity::Shortcut {
            link_file_id: None,
            link_path,
            ..
        } => {
            format!("path:{}", normalize_path_key(link_path))
        }
        ShellItemIdentity::VirtualShell {
            clsid: Some(clsid), ..
        } => {
            format!("clsid:{}", clsid.to_ascii_uppercase())
        }
        ShellItemIdentity::VirtualShell {
            clsid: None,
            parsing_name,
            ..
        } => {
            format!("virt:{}", parsing_name.to_ascii_uppercase())
        }
    }
}

/// Looks up a persisted desktop position for `identity` (exact key, FileId alias, then path fallback).
#[must_use]
pub fn lookup_saved_position(
    saved: &BTreeMap<String, (i32, i32)>,
    identity: &ShellItemIdentity,
) -> Option<(i32, i32)> {
    let key = stable_identity_key(identity);
    if let Some(&pos) = saved.get(&key) {
        return Some(pos);
    }
    if let Some(fid) = identity.primary_file_id() {
        let fid_key = format!("fid:{:016x}:{:032x}", fid.volume_serial, fid.file_id_128);
        if let Some(&pos) = saved.get(&fid_key) {
            return Some(pos);
        }
    }
    let fallback = format!("path:{}", normalize_path_key(identity.resolvable_name()));
    saved.get(&fallback).copied()
}

/// Records a fixed desktop screen origin for `identity` across its stable key and aliases.
pub fn record_saved_position(
    saved: &mut BTreeMap<String, (i32, i32)>,
    identity: &ShellItemIdentity,
    origin_px: (i32, i32),
) {
    let primary = stable_identity_key(identity);
    saved.insert(primary, origin_px);
    if let Some(fid) = identity.primary_file_id() {
        saved.insert(
            format!("fid:{:016x}:{:032x}", fid.volume_serial, fid.file_id_128),
            origin_px,
        );
    }
    if !identity.is_virtual() {
        let norm = normalize_path_key(identity.resolvable_name());
        if !norm.is_empty() {
            saved.insert(format!("path:{norm}"), origin_px);
        }
    }
}

#[cfg(test)]
#[path = "unboxed_grid_tests.rs"]
mod tests;

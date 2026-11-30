//! Keyboard focus ring traversal, auto-scroll-into-view, and search input for `--center`.

use crate::bridge::CenterPlatformBridge;
use crate::scene::CenterHitEntry;
use crate::state::{CenterAction, CenterState};
use crate::{compute_max_scroll, run_center_action_safe};

pub(crate) fn handle_center_char(state: &mut CenterState, ch: char) -> bool {
    if !state.config.general.first_run_completed || ch.is_control() {
        return false;
    }
    if !state.search_focused && ch == '/' {
        state.search_focused = true;
        return true;
    }
    if state.search_focused && state.search_query.len() + ch.len_utf8() <= 96 {
        state.search_query.push(ch);
        state.scroll_y = 0.0;
        return true;
    }
    false
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn handle_center_key(
    state: &mut CenterState,
    hits: &[CenterHitEntry],
    vk: u16,
    shift: bool,
    h_px: u32,
    dpi: u32,
    bridge: &mut dyn CenterPlatformBridge,
) -> (bool, bool) {
    match vk {
        0x08 if state.search_focused => {
            let _ = state.search_query.pop();
            (true, false)
        }
        0x1B => {
            if !state.search_query.is_empty() || state.search_focused {
                state.search_query.clear();
                state.search_focused = false;
                (true, false)
            } else if state.focused_idx.take().is_some() {
                (true, false)
            } else {
                (false, false)
            }
        }
        0x21..=0x24 if !state.search_focused => {
            (scroll_by_page_or_edge(state, hits, vk, h_px, dpi), false)
        }
        0x09 | 0x28 | 0x26 if !hits.is_empty() => {
            let len = hits.len();
            let backwards = (vk == 0x09 && shift) || vk == 0x26;
            let next = match state.focused_idx {
                Some(cur) if backwards => (cur + len - 1) % len,
                Some(cur) => (cur + 1) % len,
                None if backwards => len - 1,
                None => 0,
            };
            state.focused_idx = Some(next);
            state.search_focused = matches!(hits[next].action, CenterAction::FocusSearch);
            scroll_focused_into_view(state, &hits[next], hits, h_px, dpi);
            (true, false)
        }
        0x0D | 0x20 if !(vk == 0x20 && state.search_focused) => {
            if let Some(idx) = state.focused_idx
                && let Some(entry) = hits.get(idx)
            {
                run_center_action_safe(state, entry.action.clone(), bridge);
                return (true, false);
            }
            (false, false)
        }
        _ => (false, false),
    }
}

fn scroll_by_page_or_edge(
    state: &mut CenterState,
    hits: &[CenterHitEntry],
    vk: u16,
    h_px: u32,
    dpi: u32,
) -> bool {
    let max_sc = compute_max_scroll(hits, state.scroll_y, h_px, dpi);
    let page = (h_px.max(1) as f32 * (96.0 / dpi.max(96) as f32) * 0.75).max(120.0);
    let next = match vk {
        0x21 => (state.scroll_y - page).clamp(0.0, max_sc),
        0x22 => (state.scroll_y + page).clamp(0.0, max_sc),
        0x24 => 0.0,
        0x23 => max_sc,
        _ => state.scroll_y,
    };
    let changed = (next - state.scroll_y).abs() > 0.5;
    state.scroll_y = next;
    changed
}

fn scroll_focused_into_view(
    state: &mut CenterState,
    focused: &CenterHitEntry,
    hits: &[CenterHitEntry],
    h_px: u32,
    dpi: u32,
) {
    if matches!(
        focused.action,
        CenterAction::SelectNav(_) | CenterAction::FocusSearch
    ) {
        return;
    }
    let view_h = h_px.max(1) as f32 * (96.0 / dpi.max(96) as f32);
    let max_sc = compute_max_scroll(hits, state.scroll_y, h_px, dpi);
    if focused.rect.y < 64.0 {
        state.scroll_y = (state.scroll_y - (64.0 - focused.rect.y)).clamp(0.0, max_sc);
    } else if focused.rect.bottom() > view_h - 24.0 {
        state.scroll_y =
            (state.scroll_y + (focused.rect.bottom() - (view_h - 24.0))).clamp(0.0, max_sc);
    }
}

//! Pointer and keyboard input handling for single-process desktop widgets (`M3`).
#![cfg(windows)]

use std::time::Duration;

use deskr_core::{BoxId, Config, MonitorDescriptor, WidgetId};
use deskr_features::widget_host::WidgetHost;
use deskr_platform::{HostInputEvent, MouseButton};
use deskr_ui_kit::Point;

use super::HostWidgetSurfaces;
use crate::host_widgets_ops::{
    apply_drag_move, dispatch_widget_hit_action, on_note_char, on_note_key,
};

impl HostWidgetSurfaces {
    pub(crate) fn drain_inputs(
        &mut self,
        config: &mut Config,
        widget_host: &mut WidgetHost,
        monitors: &[MonitorDescriptor],
        now_mono: Duration,
    ) -> bool {
        let mut mutated = false;
        while let Ok(ev) = self.input_rx.try_recv() {
            if self.apply_single_input(ev, config, widget_host, monitors, now_mono) {
                mutated = true;
                self.dirty = true;
            }
        }
        mutated
    }

    fn apply_single_input(
        &mut self,
        ev: HostInputEvent,
        config: &mut Config,
        widget_host: &mut WidgetHost,
        monitors: &[MonitorDescriptor],
        now_mono: Duration,
    ) -> bool {
        match ev {
            HostInputEvent::MouseDownBox {
                box_id,
                button: MouseButton::Left,
                x_dip,
                y_dip,
                ..
            } => self.on_mouse_down(
                WidgetId(box_id.0),
                x_dip,
                y_dip,
                config,
                widget_host,
                now_mono,
            ),
            HostInputEvent::PointerMovedBox {
                box_id,
                x_dip,
                y_dip,
                ..
            } => apply_drag_move(
                &mut self.drag,
                WidgetId(box_id.0),
                x_dip,
                y_dip,
                config,
                &self.manager,
                monitors,
            ),
            HostInputEvent::MouseUpBox {
                button: MouseButton::Left,
                ..
            } => self.drag.take().is_some(),
            HostInputEvent::CharBox { box_id, ch } => {
                on_note_char(WidgetId(box_id.0), ch, config, widget_host)
            }
            HostInputEvent::KeyDownBox { box_id, key, .. } => {
                on_note_key(WidgetId(box_id.0), key, config, widget_host)
            }
            HostInputEvent::FocusLostBox { box_id }
                if widget_host.focused_note() == Some(WidgetId(box_id.0)) =>
            {
                widget_host.set_focused_note(None);
                self.dirty = true;
                false
            }
            _ => false,
        }
    }

    fn on_mouse_down(
        &mut self,
        wid: WidgetId,
        x_dip: f32,
        y_dip: f32,
        config: &mut Config,
        widget_host: &mut WidgetHost,
        now_mono: Duration,
    ) -> bool {
        let Some(hit_list) = self.hits.get(&wid) else {
            return false;
        };
        let Some(hit) = hit_list
            .iter()
            .find(|h| h.rect.contains(Point::new(x_dip, y_dip)))
        else {
            return false;
        };
        let owner = self.manager.get(BoxId(wid.0)).map_or(0, |w| w.raw_hwnd());
        dispatch_widget_hit_action(
            hit.action,
            wid,
            x_dip,
            y_dip,
            owner,
            &mut self.drag,
            &mut self.dirty,
            config,
            widget_host,
            now_mono,
        )
    }
}

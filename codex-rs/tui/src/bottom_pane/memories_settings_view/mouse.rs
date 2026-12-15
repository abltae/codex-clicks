//! Pointer support for [`MemoriesSettingsView`].
//!
//! - Clicking a setting row toggles it, like focusing it and pressing Space.
//! - Clicking the `Reset all memories` action row, or a row of the reset confirmation, acts like
//!   focusing it and pressing accept.
//! - Clicking the footer's accept hint (`enter save/select` / `enter select`) acts like accept;
//!   the cancel hint (`esc cancel` / `esc back`) like cancel.
//! - A wheel tick over the list moves the highlight by one row without wrapping.

use crossterm::event::MouseEvent;
use ratatui::layout::Position;
use ratatui::layout::Rect;

use super::MemoriesMenuItem;
use super::MemoriesSettingsView;
use crate::bottom_pane::mouse_hits::RowHit;
use crate::bottom_pane::picker_rows;
use crate::bottom_pane::popup_consts::MAX_POPUP_ROWS;
use crate::bottom_pane::selection_popup_common::wrap_styled_line;
use crate::bottom_pane::toggle_list_mouse::ListPointerAction;
use crate::bottom_pane::toggle_list_mouse::ListTarget;
use crate::bottom_pane::toggle_list_mouse::hint_segment;
use crate::bottom_pane::toggle_list_mouse::hint_segment_hits;
use crate::bottom_pane::toggle_list_mouse::step_selection;
use crate::keymap::ListAction;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Hint {
    Accept,
    Cancel,
}

impl MemoriesSettingsView {
    pub(super) fn handle_pointer(&mut self, event: MouseEvent) -> bool {
        if self.complete {
            return false;
        }
        let mut pointer = std::mem::take(&mut self.pointer);
        let action = pointer.handle(event, |list_area, hint_area| {
            (self.row_hits(list_area), self.hint_hits(hint_area))
        });
        self.pointer = pointer;
        match action {
            ListPointerAction::Wheel(delta) => {
                let len = self.visible_len();
                step_selection(self.active_state_mut(), len, MAX_POPUP_ROWS.min(len), delta);
                true
            }
            ListPointerAction::Click(ListTarget::Row(idx)) => {
                let len = self.visible_len();
                if idx >= len {
                    return true;
                }
                let state = self.active_state_mut();
                state.selected_idx = Some(idx);
                state.ensure_visible(len, MAX_POPUP_ROWS.min(len));
                let is_setting = self.reset_confirmation.is_none()
                    && matches!(self.items.get(idx), Some(MemoriesMenuItem::Setting { .. }));
                if is_setting {
                    self.toggle_selected();
                } else {
                    self.save();
                }
                true
            }
            ListPointerAction::Click(ListTarget::Hint(Hint::Accept)) => {
                self.save();
                true
            }
            ListPointerAction::Click(ListTarget::Hint(Hint::Cancel)) => {
                self.cancel();
                true
            }
            ListPointerAction::Pressed => true,
            ListPointerAction::Ignored => false,
        }
    }

    pub(super) fn pointer_hover_area(&self, point: Position) -> Option<Rect> {
        if self.complete {
            return None;
        }
        self.pointer.hover_area(point, |list, hint| {
            (self.row_hits(list), self.hint_hits(hint))
        })
    }

    fn row_hits(&self, list_area: Rect) -> Vec<RowHit> {
        let rows = self.build_rows();
        picker_rows::row_hits(list_area, &rows, self.active_state(), MAX_POPUP_ROWS)
            .into_iter()
            .filter(|hit| rows.get(hit.index).is_some_and(|row| !row.is_disabled))
            .collect()
    }

    fn hint_hits(&self, hint_area: Rect) -> Vec<(Hint, Rect)> {
        let (accept_label, cancel_label) = if self.reset_confirmation.is_some() {
            ("select", "back")
        } else {
            ("save/select", "cancel")
        };
        let mut segments = Vec::new();
        if let Some(hint) = self.keymap.primary_hint(ListAction::Accept) {
            segments.push((Hint::Accept, hint_segment(hint, accept_label)));
        }
        if let Some(hint) = self.keymap.primary_hint(ListAction::Cancel) {
            segments.push((Hint::Cancel, hint_segment(hint, cancel_label)));
        }
        let hint = self.footer_hint();
        let lines = wrap_styled_line(&hint, hint_area.width);
        hint_segment_hits(&lines, hint_area, &segments)
    }
}

#[cfg(test)]
#[path = "mouse_tests.rs"]
mod tests;

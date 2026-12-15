//! Pointer support for [`SkillsToggleView`]: clicking a row toggles that skill (like focusing it
//! and pressing Space), clicking the footer's `esc close` hint closes the view, and a wheel tick
//! over the list moves the highlight by one row without wrapping.

use crossterm::event::MouseEvent;
use ratatui::layout::Rect;

use super::SkillsToggleView;
use crate::bottom_pane::bottom_pane_view::BottomPaneView;
use crate::bottom_pane::picker_rows;
use crate::bottom_pane::toggle_list_mouse::ListPointerAction;
use crate::bottom_pane::toggle_list_mouse::ListTarget;
use crate::bottom_pane::toggle_list_mouse::hint_segment;
use crate::bottom_pane::toggle_list_mouse::hint_segment_hits;
use crate::bottom_pane::toggle_list_mouse::step_selection;
use crate::keymap::ListAction;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Hint {
    Close,
}

impl SkillsToggleView {
    pub(super) fn pointer_hover_area(&self, point: ratatui::layout::Position) -> Option<Rect> {
        self.pointer.hover_area(point, |list, hint| {
            (self.row_hits(list), self.hint_hits(hint))
        })
    }

    fn row_hits(&self, area: Rect) -> Vec<crate::bottom_pane::mouse_hits::RowHit> {
        picker_rows::row_hits_single_line(
            area,
            &self.build_rows(),
            &self.state,
            usize::from(area.height),
        )
    }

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
                step_selection(&mut self.state, len, Self::max_visible_rows(len), delta);
                true
            }
            ListPointerAction::Click(ListTarget::Row(visible_idx)) => {
                let len = self.visible_len();
                if visible_idx < len {
                    self.state.selected_idx = Some(visible_idx);
                    self.state.ensure_visible(len, Self::max_visible_rows(len));
                    self.toggle_selected();
                }
                true
            }
            ListPointerAction::Click(ListTarget::Hint(Hint::Close)) => {
                self.on_ctrl_c();
                true
            }
            ListPointerAction::Pressed => true,
            ListPointerAction::Ignored => false,
        }
    }

    fn hint_hits(&self, hint_area: Rect) -> Vec<(Hint, Rect)> {
        let Some(cancel) = self.keymap.primary_hint(ListAction::Cancel) else {
            return Vec::new();
        };
        let lines = crate::bottom_pane::selection_popup_common::wrap_styled_line(
            &self.footer_hint,
            hint_area.width,
        );
        hint_segment_hits(
            &lines,
            hint_area,
            &[(Hint::Close, hint_segment(cancel, "close"))],
        )
    }
}

#[cfg(test)]
#[path = "mouse_tests.rs"]
mod tests;

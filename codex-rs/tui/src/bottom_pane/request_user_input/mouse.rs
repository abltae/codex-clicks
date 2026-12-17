//! Pointer support for [`RequestUserInputOverlay`].
//!
//! Clicks replay the keys a keyboard user would press, so every rule (committing the answer,
//! opening notes for "None of the above", advancing or submitting, snoozing auto-resolution)
//! stays in `handle_key_event`:
//! - clicking an option focuses it and presses Enter (select and advance; on the free-text
//!   "None of the above" row that opens the notes input),
//! - clicking the visible notes input while the options have focus presses Tab (focus notes),
//! - clicking a row of the "Submit with unanswered questions?" confirmation focuses it and
//!   presses Enter,
//! - a wheel tick over the options (or the confirmation rows) moves the highlight by one row
//!   without wrapping.

use crossterm::event::KeyCode;
use crossterm::event::KeyEvent;
use crossterm::event::KeyModifiers;
use crossterm::event::MouseEvent;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use super::Focus;
use super::RequestUserInputOverlay;
use crate::bottom_pane::bottom_pane_view::BottomPaneView;
use crate::bottom_pane::mouse_hits::RowHit;
use crate::bottom_pane::selection_popup_common::render_rows;
use crate::bottom_pane::selection_popup_common::row_hits;
use crate::bottom_pane::toggle_list_mouse::ListPointer;
use crate::bottom_pane::toggle_list_mouse::ListPointerAction;
use crate::bottom_pane::toggle_list_mouse::ListTarget;
use crate::bottom_pane::toggle_list_mouse::step_selection;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Extra {
    Notes,
}

/// Geometry of the last render: the list area is the options area (or the confirmation rows),
/// the extra area is the notes input when it was painted.
pub(super) type OverlayPointer = ListPointer<Extra>;

const CONFIRM_ROWS: usize = 2;

impl RequestUserInputOverlay {
    pub(super) fn pointer_hover_area(&self, point: ratatui::layout::Position) -> Option<Rect> {
        self.pointer
            .hover_area(point, |list, notes| self.pointer_hits(list, notes))
    }

    fn pointer_hits(&self, list: Rect, notes: Rect) -> (Vec<RowHit>, Vec<(Extra, Rect)>) {
        if self.confirm_unanswered_active() {
            (self.confirm_row_hits(list), Vec::new())
        } else {
            let notes = (self.focus == Focus::Options && !notes.is_empty())
                .then_some((Extra::Notes, notes));
            (self.option_hits(list), notes.into_iter().collect())
        }
    }

    pub(super) fn handle_pointer(&mut self, event: MouseEvent) -> bool {
        if self.done {
            return false;
        }
        let mut pointer = std::mem::take(&mut self.pointer);
        let action =
            pointer.handle_same_target(event, |list, notes| self.pointer_hits(list, notes));
        self.pointer = pointer;
        match action {
            ListPointerAction::Wheel(delta) => {
                self.wheel(delta);
                true
            }
            ListPointerAction::Click(ListTarget::Row(idx)) => {
                if let Some(state) = self.confirm_unanswered.as_mut() {
                    state.selected_idx = Some(idx.min(CONFIRM_ROWS - 1));
                } else {
                    if idx >= self.options_len() {
                        return true;
                    }
                    if let Some(answer) = self.current_answer_mut() {
                        answer.options_state.selected_idx = Some(idx);
                        answer.answer_committed = false;
                    }
                    if self.focus == Focus::Notes {
                        // The click moves focus back to the options; the notes draft is kept.
                        self.focus = Focus::Options;
                    }
                    self.sync_composer_placeholder();
                }
                self.handle_key_event(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
                true
            }
            ListPointerAction::Click(ListTarget::Hint(Extra::Notes)) => {
                self.handle_key_event(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
                true
            }
            ListPointerAction::Pressed => true,
            ListPointerAction::Ignored => false,
        }
    }

    fn wheel(&mut self, delta: isize) {
        self.snooze_auto_resolution();
        if let Some(state) = self.confirm_unanswered.as_mut() {
            step_selection(state, CONFIRM_ROWS, CONFIRM_ROWS, delta);
            return;
        }
        if !self.has_options() {
            return;
        }
        let len = self.options_len();
        let visible = usize::from(self.pointer.list_area().height);
        let moved = self
            .current_answer_mut()
            .is_some_and(|answer| step_selection(&mut answer.options_state, len, visible, delta));
        if moved {
            if let Some(answer) = self.current_answer_mut() {
                answer.answer_committed = false;
            }
            self.sync_composer_placeholder();
        }
    }

    /// Option rows as `render_rows_bottom_aligned` paints them into `area`.
    fn option_hits(&self, area: Rect) -> Vec<RowHit> {
        if area.width == 0 || area.height == 0 || !self.has_options() {
            return Vec::new();
        }
        let rows = self.option_rows();
        let mut state = self
            .current_answer()
            .map(|answer| answer.options_state)
            .unwrap_or_default();
        state.ensure_visible(rows.len(), usize::from(area.height));
        let max_results = rows.len().max(1);
        let scratch_area = Rect::new(0, 0, area.width, area.height);
        let mut scratch = Buffer::empty(scratch_area);
        let rendered = render_rows(scratch_area, &mut scratch, &rows, &state, max_results, "");
        let y_offset = area.height.saturating_sub(rendered.min(area.height));
        row_hits(scratch_area, &rows, &state, max_results)
            .into_iter()
            .filter_map(|hit| {
                let moved = Rect::new(
                    area.x + hit.area.x,
                    area.y + y_offset + hit.area.y,
                    hit.area.width,
                    hit.area.height,
                )
                .intersection(area);
                (!moved.is_empty()).then_some(RowHit {
                    index: hit.index,
                    area: moved,
                })
            })
            .collect()
    }

    fn confirm_row_hits(&self, area: Rect) -> Vec<RowHit> {
        let rows = self.unanswered_confirmation_rows();
        let state = self.confirm_unanswered.unwrap_or_default();
        row_hits(area, &rows, &state, rows.len().max(1))
    }
}

#[cfg(test)]
#[path = "mouse_tests.rs"]
mod tests;

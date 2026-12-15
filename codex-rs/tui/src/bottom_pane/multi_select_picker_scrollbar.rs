//! Scrollbar glue for [`MultiSelectPicker`].
//!
//! The picker paints section-break separator rows between items, so the scrollbar works in
//! painted-row space (separators count as disabled rows) and the result maps back to the
//! picker's item-space `ScrollState`.

use std::time::Instant;

use crossterm::event::MouseEvent;

use super::GenericDisplayRow;
use super::MultiSelectPicker;
use crate::bottom_pane::list_scrollbar::ScrollbarResponse;
use crate::bottom_pane::scroll_state::ScrollState;

impl MultiSelectPicker {
    /// Feed a pointer event to the scrollbar before any row handling.
    pub(super) fn handle_scrollbar_mouse(&mut self, event: MouseEvent) -> ScrollbarResponse {
        let built = self.build_rows();
        let mut row_state = built.state;
        let rows = &built.rows;
        let response = self
            .scrollbar
            .handle_mouse(event, &mut row_state, |idx| row_is_disabled(rows, idx));
        if row_state != built.state {
            self.apply_row_state(rows, built.state, row_state);
        }
        response
    }

    /// Advance a held scrollbar arrow; returns whether the view should redraw.
    pub(super) fn tick_scrollbar(&mut self, now: Instant) -> bool {
        if self.scrollbar.next_frame_delay().is_none() {
            return false;
        }
        let built = self.build_rows();
        let mut row_state = built.state;
        let rows = &built.rows;
        let response = self
            .scrollbar
            .tick(now, &mut row_state, |idx| row_is_disabled(rows, idx));
        if row_state != built.state {
            self.apply_row_state(rows, built.state, row_state);
        }
        response.redraw
    }

    /// Map a painted-row `ScrollState` back to item indices.
    fn apply_row_state(
        &mut self,
        rows: &[GenericDisplayRow],
        before: ScrollState,
        after: ScrollState,
    ) {
        let items_before =
            |row: usize| rows.iter().take(row).filter(|row| !row.is_disabled).count();
        let last_item = self.visible_len().saturating_sub(1);
        self.state.selected_idx = after
            .selected_idx
            .map(|row| items_before(row).min(last_item));
        // A separator at the top maps to the item scrolled toward, so one-row steps never stall.
        let top = after.scroll_top;
        self.state.scroll_top = if row_is_disabled(rows, top) && top < before.scroll_top {
            items_before(top).saturating_sub(1)
        } else {
            items_before(top)
        }
        .min(last_item);
    }
}

fn row_is_disabled(rows: &[GenericDisplayRow], idx: usize) -> bool {
    rows.get(idx).is_some_and(|row| row.is_disabled)
}

#[cfg(test)]
#[path = "multi_select_picker_scrollbar_tests.rs"]
mod tests;

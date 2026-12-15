//! Scrollbar glue for [`ListSelectionView`]: routes pointer events and repeat ticks to the
//! shared [`super::ListScrollbar`] and fires the selection-changed hook when scrolling pulls the
//! selection into the new window.

use std::time::Instant;

use crossterm::event::MouseEvent;

use super::ListSelectionView;
use crate::bottom_pane::list_scrollbar::ScrollbarResponse;

impl ListSelectionView {
    /// Feed a pointer event to the scrollbar before any row handling.
    pub(super) fn handle_scrollbar_mouse(&mut self, event: MouseEvent) -> ScrollbarResponse {
        let before = self.selected_actual_idx();
        let disabled = self.scrollbar_disabled_rows();
        let response = self.scrollbar.handle_mouse(event, &mut self.state, |idx| {
            disabled.get(idx).copied().unwrap_or(false)
        });
        self.after_scrollbar_scroll(before, response);
        response
    }

    /// Advance a held scrollbar arrow; returns whether the view should redraw.
    pub(super) fn tick_scrollbar(&mut self, now: Instant) -> bool {
        let before = self.selected_actual_idx();
        let disabled = self.scrollbar_disabled_rows();
        let response = self.scrollbar.tick(now, &mut self.state, |idx| {
            disabled.get(idx).copied().unwrap_or(false)
        });
        self.after_scrollbar_scroll(before, response);
        response.redraw
    }

    fn scrollbar_disabled_rows(&self) -> Vec<bool> {
        (0..self.visible_len())
            .map(|idx| self.visible_idx_is_disabled(idx))
            .collect()
    }

    fn after_scrollbar_scroll(&self, before: Option<usize>, response: ScrollbarResponse) {
        if response.selection_changed && self.selected_actual_idx() != before {
            self.fire_selection_changed();
        }
    }
}

#[cfg(test)]
#[path = "list_selection_view_scrollbar_tests.rs"]
mod tests;

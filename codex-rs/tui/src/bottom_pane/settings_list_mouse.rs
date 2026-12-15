//! Pointer support for dedicated settings lists rendered through `picker_rows`.
//!
//! Views record the area they painted and the area they passed to `picker_rows::render_rows`.
//! Row rectangles come from `picker_rows::row_hits` with the view's current rows, so they match
//! the painted rows exactly. Disabled rows are not click targets. The wheel moves the selection
//! one row per event without wrapping.

use std::cell::Cell;

use crossterm::event::MouseEvent;
use crossterm::event::MouseEventKind;
use ratatui::layout::Position;
use ratatui::layout::Rect;

use super::mouse_hits::row_at;
use super::picker_rows;
use super::pointer_click::PlainClick;
use super::pointer_click::PointerOutcome;
use super::scroll_state::ScrollState;
use super::selection_popup_common::GenericDisplayRow;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SettingsListPointer {
    /// Not ours; let other handlers see it.
    Ignored,
    /// Part of a row press (the press itself, a drag, or a cancelled release).
    Consumed,
    /// A completed plain click on the row with this index.
    Clicked(usize),
    /// One wheel step: `-1` moves the selection up, `1` down.
    Wheel(isize),
}

#[derive(Debug, Default)]
pub(crate) struct SettingsListMouse {
    view_area: Cell<Rect>,
    rows_area: Cell<Rect>,
    clicks: PlainClick<usize>,
}

impl SettingsListMouse {
    /// Remember what the last render painted; pass `Rect::default()` for rows that were not drawn.
    pub(crate) fn record(&self, view_area: Rect, rows_area: Rect) {
        self.view_area.set(view_area);
        self.rows_area.set(rows_area);
    }

    /// Classify a pointer event against the rows the view would paint right now.
    pub(crate) fn handle(
        &mut self,
        event: MouseEvent,
        rows: &[GenericDisplayRow],
        state: &ScrollState,
        max_results: usize,
    ) -> SettingsListPointer {
        let step = match event.kind {
            MouseEventKind::ScrollUp => -1,
            MouseEventKind::ScrollDown => 1,
            _ => {
                let rows_area = self.rows_area.get();
                let hits = if rows_area.is_empty() {
                    Vec::new()
                } else {
                    picker_rows::row_hits(rows_area, rows, state, max_results)
                };
                return match self.clicks.handle(event, |column, row| {
                    row_at(&hits, column, row)
                        .filter(|idx| rows.get(*idx).is_some_and(|row| !row.is_disabled))
                }) {
                    PointerOutcome::Ignored => SettingsListPointer::Ignored,
                    PointerOutcome::Consumed => SettingsListPointer::Consumed,
                    PointerOutcome::Clicked(idx) => SettingsListPointer::Clicked(idx),
                };
            }
        };
        let inside = self
            .view_area
            .get()
            .contains(Position::new(event.column, event.row));
        if event.modifiers.is_empty() && inside {
            SettingsListPointer::Wheel(step)
        } else {
            SettingsListPointer::Ignored
        }
    }
}

/// Move the selection by `step` rows, stopping at either end, and keep it visible.
pub(crate) fn step_selection(
    state: &mut ScrollState,
    len: usize,
    visible_rows: usize,
    step: isize,
) {
    if len == 0 {
        return;
    }
    let current = state.selected_idx.unwrap_or(0).min(len - 1);
    state.selected_idx = Some(current.saturating_add_signed(step).min(len - 1));
    state.ensure_visible(len, visible_rows);
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn mouse_step_selection_stops_at_ends() {
        let mut state = ScrollState::new();
        state.selected_idx = Some(0);
        step_selection(
            &mut state, /*len*/ 3, /*visible_rows*/ 2, /*step*/ -1,
        );
        assert_eq!(state.selected_idx, Some(0));
        step_selection(
            &mut state, /*len*/ 3, /*visible_rows*/ 2, /*step*/ 1,
        );
        step_selection(
            &mut state, /*len*/ 3, /*visible_rows*/ 2, /*step*/ 1,
        );
        assert_eq!((state.selected_idx, state.scroll_top), (Some(2), 1));
        step_selection(
            &mut state, /*len*/ 3, /*visible_rows*/ 2, /*step*/ 1,
        );
        assert_eq!(state.selected_idx, Some(2));
    }
}

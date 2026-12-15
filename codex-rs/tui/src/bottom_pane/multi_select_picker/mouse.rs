//! Pointer support for [`MultiSelectPicker`].
//!
//! - Clicking a checkbox row toggles it, exactly like focusing it and pressing Space.
//! - Clicking an action row (no checkbox) activates it, like focusing it and pressing accept.
//! - Clicking the footer's accept hint (`enter save` / `enter select`) acts like accept, and the
//!   cancel hint (`esc cancel` / `esc back`) like cancel.
//! - A wheel tick over the list moves the highlight by one row without wrapping.
//!
//! Section dividers are disabled rows and ignore clicks.

use std::cell::Cell;

use crossterm::event::MouseEvent;
use ratatui::layout::Rect;

use super::MultiSelectPicker;
use crate::bottom_pane::mouse_hits::RowHit;
use crate::bottom_pane::selection_popup_common::ColumnWidthConfig;
use crate::bottom_pane::selection_popup_common::row_hits_single_line_with_col_width_mode;
use crate::bottom_pane::toggle_list_mouse::ListPointer;
use crate::bottom_pane::toggle_list_mouse::ListPointerAction;
use crate::bottom_pane::toggle_list_mouse::ListTarget;
use crate::bottom_pane::toggle_list_mouse::accept_binding;
use crate::bottom_pane::toggle_list_mouse::hint_segment;
use crate::bottom_pane::toggle_list_mouse::hint_segment_hits;
use crate::bottom_pane::toggle_list_mouse::step_selection;
use crate::keymap::ListAction;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Hint {
    Accept,
    Cancel,
}

/// Geometry from the last render plus the in-flight click.
#[derive(Default)]
pub(super) struct PickerMouse {
    /// Whole list region including the overflow spacer rows (wheel target), and the footer.
    pointer: ListPointer<Hint>,
    /// Area handed to the row renderer, inside the spacer rows.
    rows_area: Cell<Rect>,
}

impl PickerMouse {
    pub(super) fn record_list(&self, list_area: Rect, rows_area: Rect) {
        self.pointer.record_list(list_area);
        self.rows_area.set(rows_area);
    }

    pub(super) fn record_hint(&self, hint_area: Rect) {
        self.pointer.record_hint(hint_area);
    }
}

impl MultiSelectPicker {
    pub(super) fn pointer_hover_area(&self, point: ratatui::layout::Position) -> Option<Rect> {
        self.mouse.pointer.hover_area(point, |_, hint| {
            (
                self.item_hits(self.mouse.rows_area.get()),
                self.hint_hits(hint),
            )
        })
    }

    pub(super) fn handle_pointer(&mut self, event: MouseEvent) -> bool {
        if self.complete {
            return false;
        }
        let rows_area = self.mouse.rows_area.get();
        let mut pointer = std::mem::take(&mut self.mouse.pointer);
        let action = pointer.handle(event, |_, hint_area| {
            (self.item_hits(rows_area), self.hint_hits(hint_area))
        });
        self.mouse.pointer = pointer;
        match action {
            ListPointerAction::Wheel(delta) => {
                let len = self.visible_len();
                step_selection(&mut self.state, len, Self::max_visible_rows(len), delta);
                true
            }
            ListPointerAction::Click(target) => {
                self.activate(target);
                true
            }
            ListPointerAction::Pressed => true,
            ListPointerAction::Ignored => false,
        }
    }

    fn activate(&mut self, target: ListTarget<Hint>) {
        match target {
            ListTarget::Row(visible_idx) => {
                let len = self.visible_len();
                if visible_idx >= len {
                    return;
                }
                self.state.selected_idx = Some(visible_idx);
                self.state.ensure_visible(len, Self::max_visible_rows(len));
                let is_action = self
                    .filtered_indices
                    .get(visible_idx)
                    .and_then(|idx| self.items.get(*idx))
                    .is_some_and(|item| item.on_activate.is_some());
                if is_action {
                    self.confirm_selection(accept_binding(&self.keymap));
                } else {
                    self.toggle_selected();
                }
            }
            ListTarget::Hint(Hint::Accept) => self.confirm_selection(accept_binding(&self.keymap)),
            ListTarget::Hint(Hint::Cancel) => self.close(),
        }
    }

    /// Painted rows keyed by visible item index; dividers are left out.
    fn item_hits(&self, rows_area: Rect) -> Vec<RowHit> {
        let rows = self.build_rows();
        let mut hits = row_hits_single_line_with_col_width_mode(
            rows_area,
            &rows.rows,
            &rows.state,
            usize::from(rows_area.height),
            ColumnWidthConfig::default(),
        );
        self.scrollbar.clip_row_hits(&mut hits);
        // Every visible item paints exactly one enabled row; dividers are disabled rows.
        let mut row_items = Vec::with_capacity(rows.rows.len());
        let mut visible_idx = 0;
        for row in &rows.rows {
            if row.is_disabled {
                row_items.push(None);
            } else {
                row_items.push(Some(visible_idx));
                visible_idx += 1;
            }
        }
        hits.into_iter()
            .filter_map(|hit| {
                let index = row_items.get(hit.index).copied().flatten()?;
                Some(RowHit {
                    index,
                    area: hit.area,
                })
            })
            .collect()
    }

    fn hint_hits(&self, hint_area: Rect) -> Vec<(Hint, Rect)> {
        let focused_is_action = self
            .state
            .selected_idx
            .and_then(|index| self.filtered_indices.get(index))
            .is_some_and(|index| self.items[*index].on_activate.is_some());
        let (accept_label, cancel_label) = if focused_is_action {
            ("select", "back")
        } else {
            ("save", "cancel")
        };
        let mut segments = Vec::new();
        if let Some(hint) = self.keymap.primary_hint(ListAction::Accept) {
            segments.push((Hint::Accept, hint_segment(hint, accept_label)));
        }
        if let Some(hint) = self.keymap.primary_hint(ListAction::Cancel) {
            segments.push((Hint::Cancel, hint_segment(hint, cancel_label)));
        }
        // `render` wraps the footer at the full width minus the two-column indent it paints at.
        let footer = self.footer_lines(hint_area.width.saturating_add(2));
        hint_segment_hits(&footer, hint_area, &segments)
    }
}

#[cfg(test)]
#[path = "mouse_tests.rs"]
mod tests;

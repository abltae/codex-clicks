//! Pointer support for `ListSelectionView`.
//!
//! Render records the rectangle and layout mode handed to the shared row renderer; pointer
//! events re-run the matching `row_hits*` helper against the current rows. Pressing an enabled
//! row selects it, a click (press and release on the same cell) then runs the same accept path
//! as the primary accept key, and the wheel moves the selection one row without wrapping.

use super::ListSelectionView;
use super::SelectionActionKind;
use super::SelectionRowDisplay;
use crate::bottom_pane::mouse_hits::ClickOutcome;
use crate::bottom_pane::mouse_hits::ClickTracker;
use crate::bottom_pane::mouse_hits::RowHit;
use crate::bottom_pane::mouse_hits::row_at;
use crate::bottom_pane::scroll_state::wheel_rows_in;
use crate::bottom_pane::selection_popup_common::ColumnWidthConfig;
use crate::bottom_pane::selection_popup_common::row_hits_single_line_with_col_width_mode;
use crate::bottom_pane::selection_popup_common::row_hits_with_col_width_mode;
use crate::key_hint;
use crate::key_hint::KeyBinding;
use crossterm::event::KeyCode;
use crossterm::event::MouseButton;
use crossterm::event::MouseEvent;
use crossterm::event::MouseEventKind;
use ratatui::layout::Rect;
use std::cell::Cell;

/// What the last render handed to the shared row renderer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct RenderedRows {
    pub(super) area: Rect,
    pub(super) display: SelectionRowDisplay,
    pub(super) column_width: ColumnWidthConfig,
}

/// Per-view pointer state. A fresh view never treats a release without its own press as a
/// click, so the release of a click that opened this view cannot accept anything here.
#[derive(Default)]
pub(super) struct ListMouseState {
    rendered: Cell<Option<RenderedRows>>,
    clicks: ClickTracker<usize>,
    /// Row geometry when the pending press landed. Selecting the pressed row can rewrap or
    /// scroll the list; the release still belongs to the row the user pressed.
    press_hits: Option<Vec<RowHit>>,
}

impl ListMouseState {
    pub(super) fn record_rows(&self, rendered: Option<RenderedRows>) {
        self.rendered.set(rendered);
    }
}

impl ListSelectionView {
    pub(super) fn row_hover_area(&self, point: ratatui::layout::Position) -> Option<Rect> {
        let rendered = self.mouse.rendered.get()?;
        if !rendered.area.contains(point) {
            return None;
        }
        let hits = self.row_hits(rendered);
        let index = self.enabled_row_at(&hits, point.x, point.y)?;
        hits.into_iter()
            .find(|hit| hit.index == index && hit.area.contains(point))
            .map(|hit| hit.area)
    }

    pub(super) fn handle_list_mouse(&mut self, event: MouseEvent) -> bool {
        let Some(rendered) = self.mouse.rendered.get() else {
            self.mouse.clicks.reset();
            self.mouse.press_hits = None;
            return false;
        };
        if let Some(rows) = wheel_rows_in(event, rendered.area) {
            self.mouse.clicks.reset();
            self.mouse.press_hits = None;
            self.wheel_step(/*down*/ rows > 0);
            return true;
        }
        if !event.modifiers.is_empty() {
            self.mouse.clicks.reset();
            self.mouse.press_hits = None;
            return false;
        }
        match event.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                let hits = self.row_hits(rendered);
                let outcome = self.track_click(event, &hits);
                if let ClickOutcome::Pressed(visible_idx) = outcome {
                    self.mouse.press_hits = Some(hits);
                    self.select_visible_idx(visible_idx);
                    true
                } else {
                    self.mouse.press_hits = None;
                    false
                }
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                let pressed = self.mouse.press_hits.is_some();
                self.mouse.clicks.handle(event, |_, _| None);
                pressed
            }
            MouseEventKind::Up(MouseButton::Left) => {
                let Some(hits) = self.mouse.press_hits.take() else {
                    self.mouse.clicks.reset();
                    return false;
                };
                let outcome = self.track_click(event, &hits);
                if let ClickOutcome::Clicked(visible_idx) = outcome
                    && !self.visible_idx_is_disabled(visible_idx)
                    && visible_idx < self.visible_len()
                {
                    self.select_visible_idx(visible_idx);
                    let key = self.primary_accept_key();
                    self.accept(SelectionActionKind::Primary, key);
                }
                true
            }
            _ => false,
        }
    }

    fn track_click(&mut self, event: MouseEvent, hits: &[RowHit]) -> ClickOutcome<usize> {
        let mut clicks = std::mem::take(&mut self.mouse.clicks);
        let outcome = clicks.handle(event, |column, row| self.enabled_row_at(hits, column, row));
        self.mouse.clicks = clicks;
        outcome
    }

    fn row_hits(&self, rendered: RenderedRows) -> Vec<RowHit> {
        let rows = self.build_rows();
        let max_results = rendered.area.height as usize;
        let mut hits = match rendered.display {
            SelectionRowDisplay::Wrapped => row_hits_with_col_width_mode(
                rendered.area,
                &rows,
                &self.state,
                max_results,
                rendered.column_width,
            ),
            SelectionRowDisplay::SingleLine => row_hits_single_line_with_col_width_mode(
                rendered.area,
                &rows,
                &self.state,
                max_results,
                rendered.column_width,
            ),
        };
        self.scrollbar.clip_row_hits(&mut hits);
        hits
    }

    fn enabled_row_at(&self, hits: &[RowHit], column: u16, row: u16) -> Option<usize> {
        row_at(hits, column, row).filter(|visible_idx| {
            *visible_idx < self.visible_len() && !self.visible_idx_is_disabled(*visible_idx)
        })
    }

    /// The binding a click stands in for: the first configured list accept key.
    fn primary_accept_key(&self) -> KeyBinding {
        self.keymap
            .accept
            .first()
            .copied()
            .unwrap_or_else(|| key_hint::plain(KeyCode::Enter))
    }

    fn select_visible_idx(&mut self, visible_idx: usize) {
        let before = self.selected_actual_idx();
        let len = self.visible_len();
        self.state.selected_idx = Some(visible_idx);
        self.state.ensure_visible(len, self.visible_rows(len));
        if self.selected_actual_idx() != before {
            self.fire_selection_changed();
        }
    }

    /// One enabled row per wheel event, stopping at either end.
    fn wheel_step(&mut self, down: bool) {
        let len = self.visible_len();
        let next = match self.state.selected_idx {
            None => self.first_enabled_visible_idx(),
            Some(current) if down => {
                ((current + 1)..len).find(|idx| !self.visible_idx_is_disabled(*idx))
            }
            Some(current) => (0..current)
                .rev()
                .find(|idx| !self.visible_idx_is_disabled(*idx)),
        };
        if let Some(next) = next {
            self.select_visible_idx(next);
        }
    }
}

#[cfg(test)]
#[path = "list_selection_view_mouse_tests.rs"]
mod tests;

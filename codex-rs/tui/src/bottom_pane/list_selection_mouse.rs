//! Pointer support for `ListSelectionView`.
//!
//! Render records the painted row hitboxes. Pressing an enabled row selects it, and a release
//! on the same row then runs the same accept path
//! as the primary accept key, and the wheel moves the selection one row without wrapping.

use super::ListSelectionView;
use super::SelectionActionKind;
use crate::bottom_pane::bottom_pane_view::BottomPaneView;
use crate::bottom_pane::mouse_hits::ClickOutcome;
use crate::bottom_pane::mouse_hits::ClickTracker;
use crate::bottom_pane::mouse_hits::RowHit;
use crate::bottom_pane::mouse_hits::row_at;
use crate::bottom_pane::pointer_click::PlainClick;
use crate::bottom_pane::pointer_click::PointerOutcome;
use crate::bottom_pane::scroll_state::wheel_rows_in;
use crate::key_hint;
use crate::key_hint::KeyBinding;
use crate::key_hint::ShortcutHint;
use crate::keymap::ListAction;
use crossterm::event::KeyCode;
use crossterm::event::KeyEvent;
use crossterm::event::MouseButton;
use crossterm::event::MouseEvent;
use crossterm::event::MouseEventKind;
use ratatui::layout::Position;
use ratatui::layout::Rect;
use ratatui::text::Line;
use std::cell::Cell;
use std::cell::RefCell;

/// Per-view pointer state. A fresh view never treats a release without its own press as a
/// click, so the release of a click that opened this view cannot accept anything here.
#[derive(Default)]
pub(super) struct ListMouseState {
    area: Cell<Rect>,
    rows: RefCell<Vec<RowHit>>,
    footer: RefCell<Vec<(KeyBinding, Rect)>>,
    footer_click: PlainClick<KeyBinding>,
    clicks: ClickTracker<usize>,
    pressed_row: bool,
}

impl ListMouseState {
    pub(super) fn record_rows(&self, area: Rect, rows: Vec<RowHit>) {
        self.area.set(area);
        *self.rows.borrow_mut() = rows;
    }

    pub(super) fn reset_row_click(&mut self) {
        self.clicks.reset();
        self.pressed_row = false;
    }

    pub(super) fn clear_footer(&self) {
        self.footer.borrow_mut().clear();
    }
}

impl ListSelectionView {
    pub(crate) fn reset_pointer_clicks(&mut self) {
        self.mouse.reset_row_click();
        self.mouse.footer_click.reset();
    }

    pub(super) fn record_footer_mouse(&self, area: Rect, lines: &[Line<'_>]) {
        let mut bindings = [ListAction::Accept, ListAction::Cancel]
            .into_iter()
            .filter(|action| *action != ListAction::Cancel || self.allow_cancel)
            .filter_map(|action| match self.keymap.primary_hint(action)? {
                ShortcutHint::Single(binding) => Some(binding),
                ShortcutHint::Chord { .. } => None,
            })
            .collect::<Vec<_>>();
        if let Some(action) = self
            .selected_actual_idx()
            .and_then(|idx| self.active_items().get(idx))
            .and_then(|item| item.secondary_action.as_ref())
        {
            bindings.push(action.key);
        }
        let mut hits = self.mouse.footer.borrow_mut();
        for (y, line) in (area.y..area.bottom()).zip(lines) {
            let mut x = area.x;
            for (index, span) in line.spans.iter().enumerate() {
                let width = u16::try_from(span.width()).unwrap_or(u16::MAX);
                if let Some(binding) = bindings.iter().find(|binding| {
                    span.style
                        .add_modifier
                        .contains(ratatui::style::Modifier::BOLD)
                        && span.content == binding.display_label()
                }) {
                    let description = line.spans.get(index + 1).map_or("", |s| {
                        s.content
                            .split(" · ")
                            .next()
                            .unwrap_or_default()
                            .split(" or ")
                            .next()
                            .unwrap_or_default()
                            .trim_end()
                    });
                    let description_width =
                        u16::try_from(unicode_width::UnicodeWidthStr::width(description))
                            .unwrap_or(u16::MAX);
                    let right = x.saturating_add(width).saturating_add(description_width);
                    if right <= area.right() {
                        hits.push((*binding, Rect::new(x, y, right - x, 1)));
                    }
                }
                x = x.saturating_add(width);
            }
        }
    }

    pub(super) fn footer_hover_area(&self, point: Position) -> Option<Rect> {
        self.mouse
            .footer
            .borrow()
            .iter()
            .find_map(|(_, area)| area.contains(point).then_some(*area))
    }

    pub(super) fn handle_footer_mouse(&mut self, event: MouseEvent) -> bool {
        let outcome = {
            let hits = self.mouse.footer.borrow();
            self.mouse.footer_click.handle_same_target(event, |x, y| {
                crate::bottom_pane::toggle_list_mouse::segment_at(&hits, x, y)
            })
        };
        match outcome {
            PointerOutcome::Clicked(binding) => {
                let (code, modifiers) = binding.parts();
                self.handle_key_event_with_activation_key(
                    KeyEvent::new(code, modifiers),
                    Some(binding),
                );
                true
            }
            PointerOutcome::Consumed => true,
            PointerOutcome::Ignored => false,
        }
    }

    pub(super) fn row_hover_area(&self, point: ratatui::layout::Position) -> Option<Rect> {
        let hits = self.row_hits();
        let index = self.enabled_row_at(&hits, point.x, point.y)?;
        hits.into_iter()
            .find(|hit| hit.index == index && hit.area.contains(point))
            .map(|hit| hit.area)
    }

    pub(super) fn handle_list_mouse(&mut self, event: MouseEvent) -> bool {
        if let Some(rows) = wheel_rows_in(event, self.mouse.area.get()) {
            self.mouse.reset_row_click();
            self.wheel_step(/*down*/ rows > 0);
            return true;
        }
        if !event.modifiers.is_empty() {
            self.mouse.reset_row_click();
            return false;
        }
        match event.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                let hits = self.row_hits();
                let outcome = self.track_click(event, &hits);
                if let ClickOutcome::Pressed(visible_idx) = outcome {
                    self.mouse.pressed_row = true;
                    self.select_visible_idx(visible_idx);
                    true
                } else {
                    self.mouse.pressed_row = false;
                    false
                }
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                if self.mouse.pressed_row {
                    self.track_click(event, &self.row_hits());
                }
                self.mouse.pressed_row
            }
            MouseEventKind::Up(MouseButton::Left) => {
                if !std::mem::take(&mut self.mouse.pressed_row) {
                    self.mouse.clicks.reset();
                    return false;
                }
                if let ClickOutcome::Clicked(visible_idx) =
                    self.track_click(event, &self.row_hits())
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
        let outcome =
            clicks.handle_same_target(event, |column, row| self.enabled_row_at(hits, column, row));
        self.mouse.clicks = clicks;
        outcome
    }

    fn row_hits(&self) -> Vec<RowHit> {
        let mut hits = self.mouse.rows.borrow().clone();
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

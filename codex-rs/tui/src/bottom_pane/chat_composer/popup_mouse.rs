//! Pointer support for the suggestion popups that open inside the composer.
//!
//! The composer records the rectangle it last painted the active popup into. Pointer events over
//! that rectangle are resolved to popup rows before the textarea sees them:
//! - a click (left press and release on the same row) highlights the row and replays the popup's
//!   accept key through the ordinary key path, so completion and dispatch logic live in one place;
//! - motion over a row moves the highlight there;
//! - each wheel tick moves the highlight by one row, without wrapping.
//!
//! Events outside the popup, and gestures that started outside it, keep their existing behavior.

use std::cell::Cell;

use crossterm::event::KeyCode;
use crossterm::event::KeyEvent;
use crossterm::event::KeyModifiers;
use crossterm::event::MouseButton;
use crossterm::event::MouseEvent;
use crossterm::event::MouseEventKind;
use ratatui::layout::Position;
use ratatui::layout::Rect;

use super::ActivePopup;
use super::ChatComposer;
use super::InputResult;
use crate::bottom_pane::mouse_hits::ClickOutcome;
use crate::bottom_pane::mouse_hits::ClickTracker;
use crate::bottom_pane::mouse_hits::RowHit;
use crate::bottom_pane::mouse_hits::row_at;
use crate::key_hint::KeyBinding;

/// Row geometry and selection hooks that a composer popup exposes to pointer handling.
pub(in crate::bottom_pane) trait PopupRows {
    /// Rows painted when the popup renders into `area`. Rows that ignore clicks are omitted.
    fn row_hits(&self, area: Rect) -> Vec<RowHit>;

    /// Number of rows the popup can select, including rows scrolled out of view.
    fn row_count(&self) -> usize;

    fn selected_row(&self) -> Option<usize>;

    /// Whether keyboard navigation could land on `index`.
    fn row_selectable(&self, _index: usize) -> bool {
        true
    }

    /// Highlight `index` and keep it visible.
    fn select_row(&mut self, index: usize);
}

/// Pointer bookkeeping for the active composer popup.
#[derive(Default)]
pub(super) struct PopupPointer {
    /// Where the active popup was last painted; empty when it was hidden.
    area: Cell<Rect>,
    click: ClickTracker<usize>,
    pub(super) clicks_disabled: bool,
    /// A left press landed in the popup, so the following drag and release belong to it too.
    owns_gesture: bool,
    /// The input result of the last click-accept, for the caller that routes composer results.
    accepted: Option<InputResult>,
}

impl PopupPointer {
    pub(super) fn set_area(&self, area: Rect) {
        self.area.set(area);
    }
}

impl ActivePopup {
    fn rows(&self) -> Option<&dyn PopupRows> {
        match self {
            Self::None => None,
            Self::Command(popup) => Some(popup),
            Self::Argument(popup) => Some(popup),
            Self::File(popup) => Some(popup),
            Self::Skill(popup) => Some(popup),
            Self::MentionV2(popup) => Some(popup),
        }
    }

    fn rows_mut(&mut self) -> Option<&mut dyn PopupRows> {
        match self {
            Self::None => None,
            Self::Command(popup) => Some(popup),
            Self::Argument(popup) => Some(popup),
            Self::File(popup) => Some(popup),
            Self::Skill(popup) => Some(popup),
            Self::MentionV2(popup) => Some(popup),
        }
    }
}

impl ChatComposer {
    pub(crate) fn set_popup_mouse_clicks_enabled(&mut self, enabled: bool) {
        self.popups.pointer.clicks_disabled = !enabled;
        if !enabled {
            self.attachment_pointer.reset();
            self.reset_history_search_click();
            self.popups.pointer.click.reset();
            self.popups.pointer.owns_gesture = false;
        }
    }

    /// Take the input result produced by the last popup click, if any. The caller must route it
    /// exactly like the result of a key event.
    pub(crate) fn take_popup_input_result(&mut self) -> Option<InputResult> {
        self.popups.pointer.accepted.take()
    }

    /// Route a pointer event to the active popup. `None` means the popup does not own the event
    /// and it should continue to the textarea; `Some(handled)` ends dispatch.
    pub(super) fn handle_popup_mouse(&mut self, event: MouseEvent) -> Option<bool> {
        if !event.modifiers.is_empty()
            || (self.popups.pointer.clicks_disabled
                && !crate::bottom_pane::is_vertical_wheel(event))
        {
            self.popups.pointer.click.reset();
            self.popups.pointer.owns_gesture = false;
            return None;
        }
        let area = self.popups.pointer.area.get();
        let inside = self.popups.active() && area.contains(Position::new(event.column, event.row));
        let hits = || {
            self.popups
                .active
                .rows()
                .map(|rows| rows.row_hits(area))
                .unwrap_or_default()
        };
        match event.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                if !inside {
                    self.popups.pointer.click.reset();
                    self.popups.pointer.owns_gesture = false;
                    return None;
                }
                let hits = hits();
                self.popups.pointer.owns_gesture = true;
                if let ClickOutcome::Pressed(index) = self
                    .popups
                    .pointer
                    .click
                    .handle(event, |column, row| row_at(&hits, column, row))
                {
                    self.select_popup_row(index);
                }
                Some(true)
            }
            MouseEventKind::Drag(MouseButton::Left) if self.popups.pointer.owns_gesture => {
                let hits = hits();
                self.popups
                    .pointer
                    .click
                    .handle(event, |column, row| row_at(&hits, column, row));
                Some(true)
            }
            MouseEventKind::Up(MouseButton::Left) if self.popups.pointer.owns_gesture => {
                self.popups.pointer.owns_gesture = false;
                let hits = hits();
                if let ClickOutcome::Clicked(index) = self
                    .popups
                    .pointer
                    .click
                    .handle(event, |column, row| row_at(&hits, column, row))
                {
                    self.accept_popup_row(index);
                }
                Some(true)
            }
            MouseEventKind::Moved if inside => {
                let changed = row_at(&hits(), event.column, event.row)
                    .is_some_and(|index| self.select_popup_row(index));
                Some(changed)
            }
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown if inside => {
                self.popups.pointer.click.reset();
                self.step_popup_selection(event.kind == MouseEventKind::ScrollDown);
                Some(true)
            }
            _ => None,
        }
    }

    pub(in crate::bottom_pane) fn popup_hover_area(&self, point: Position) -> Option<Rect> {
        if self.popups.pointer.clicks_disabled {
            return None;
        }
        if let Some(area) = self.history_search_hover_area(point) {
            return Some(area);
        }
        if let Some(area) = self.attachment_pointer.hover_area(point) {
            return Some(area);
        }
        let area = self.popups.pointer.area.get();
        if !area.contains(point) {
            return None;
        }
        let rows = self.popups.active.rows()?;
        rows.row_hits(area)
            .into_iter()
            .find(|hit| hit.area.contains(point) && rows.row_selectable(hit.index))
            .map(|hit| hit.area)
    }

    /// Highlight a selectable row; returns whether the highlight moved.
    fn select_popup_row(&mut self, index: usize) -> bool {
        let Some(rows) = self.popups.active.rows_mut() else {
            return false;
        };
        if rows.selected_row() == Some(index) || !rows.row_selectable(index) {
            return false;
        }
        rows.select_row(index);
        true
    }

    /// Move the highlight one selectable row up or down, stopping at either end.
    fn step_popup_selection(&mut self, down: bool) {
        let Some(rows) = self.popups.active.rows_mut() else {
            return;
        };
        let len = rows.row_count();
        let next = match (rows.selected_row(), down) {
            (None, true) => (0..len).find(|&index| rows.row_selectable(index)),
            (None, false) => None,
            (Some(current), true) => (current + 1..len).find(|&index| rows.row_selectable(index)),
            (Some(current), false) => (0..current.min(len))
                .rev()
                .find(|&index| rows.row_selectable(index)),
        };
        if let Some(index) = next {
            rows.select_row(index);
        }
    }

    /// Accept a clicked row exactly as navigating to it and pressing the popup's accept key would.
    fn accept_popup_row(&mut self, index: usize) {
        let Some(rows) = self.popups.active.rows_mut() else {
            return;
        };
        if !rows.row_selectable(index) {
            return;
        }
        rows.select_row(index);
        let key = self.popup_accept_key();
        let result = match self.popups.restricted_input_mode {
            Some(mode) => self.handle_restricted_key(key, mode),
            None => self.handle_key_event(key).0,
        };
        self.popups.pointer.accepted = Some(result);
    }

    /// The key that accepts the highlighted row: Enter runs a slash command, Tab completes the
    /// other popups (Tab and Enter agree for file and mention rows that have a selection).
    fn popup_accept_key(&self) -> KeyEvent {
        match self.popups.active {
            ActivePopup::Command(_) => {
                // Restricted routing accepts commands with the configured submit shortcut.
                let (code, modifiers) = self
                    .popups
                    .restricted_input_mode
                    .and_then(|_| self.submit_keys.first())
                    .map(KeyBinding::parts)
                    .unwrap_or((KeyCode::Enter, KeyModifiers::NONE));
                KeyEvent::new(code, modifiers)
            }
            ActivePopup::None
            | ActivePopup::Argument(_)
            | ActivePopup::File(_)
            | ActivePopup::Skill(_)
            | ActivePopup::MentionV2(_) => KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE),
        }
    }
}

#[cfg(test)]
#[path = "popup_mouse_tests.rs"]
mod tests;

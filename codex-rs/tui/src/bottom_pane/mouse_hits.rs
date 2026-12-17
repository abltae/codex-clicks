//! Shared pointer hit-testing for bottom-pane lists and popups.
//!
//! Lists rendered through `selection_popup_common` can report the screen rectangle of every
//! painted row (`row_hits*`). Views remember the area they rendered into, then map pointer
//! events back to row indices here. A click requires a left press and release on the same
//! target; controls can also require both events on the same cell.

use crossterm::event::MouseButton;
use crossterm::event::MouseEvent;
use crossterm::event::MouseEventKind;
use ratatui::layout::Position;
use ratatui::layout::Rect;

/// One painted row: `index` into the rows passed to the renderer, `area` covering all of its
/// wrapped lines (clipped to the render area).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RowHit {
    pub(crate) index: usize,
    pub(crate) area: Rect,
}

/// Row index under `(column, row)`, if any.
pub(crate) fn row_at(hits: &[RowHit], column: u16, row: u16) -> Option<usize> {
    let position = Position::new(column, row);
    hits.iter()
        .find(|hit| hit.area.contains(position))
        .map(|hit| hit.index)
}

/// What a pointer event means for a clickable target of type `T`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ClickOutcome<T> {
    /// Left button pressed on a target; views may highlight it.
    Pressed(T),
    /// Completed left press and release on the same target.
    Clicked(T),
    /// Anything else (press elsewhere, drag, release elsewhere, other buttons).
    None,
}

/// Turns raw press/release pairs into clicks.
#[derive(Debug)]
pub(crate) struct ClickTracker<T> {
    pressed: Option<(u16, u16, T)>,
}

impl<T> Default for ClickTracker<T> {
    fn default() -> Self {
        Self { pressed: None }
    }
}

impl<T: Copy + PartialEq> ClickTracker<T> {
    /// Feed every mouse event; `target_at` resolves a screen cell to a target.
    pub(crate) fn handle(
        &mut self,
        event: MouseEvent,
        target_at: impl Fn(u16, u16) -> Option<T>,
    ) -> ClickOutcome<T> {
        self.handle_click(event, /*same_cell*/ true, target_at)
    }

    pub(crate) fn handle_same_target(
        &mut self,
        event: MouseEvent,
        target_at: impl Fn(u16, u16) -> Option<T>,
    ) -> ClickOutcome<T> {
        self.handle_click(event, /*same_cell*/ false, target_at)
    }

    fn handle_click(
        &mut self,
        event: MouseEvent,
        same_cell: bool,
        target_at: impl Fn(u16, u16) -> Option<T>,
    ) -> ClickOutcome<T> {
        let at_press = |column, row, target| {
            (!same_cell || (column, row) == (event.column, event.row))
                && target_at(event.column, event.row) == Some(target)
        };
        match event.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                self.pressed = target_at(event.column, event.row)
                    .map(|target| (event.column, event.row, target));
                match self.pressed {
                    Some((_, _, target)) => ClickOutcome::Pressed(target),
                    None => ClickOutcome::None,
                }
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                if self.pressed.is_some_and(|(column, row, target)| {
                    if same_cell {
                        (column, row) != (event.column, event.row)
                    } else {
                        !at_press(column, row, target)
                    }
                }) {
                    self.pressed = None;
                }
                ClickOutcome::None
            }
            MouseEventKind::Up(MouseButton::Left) => match self.pressed.take() {
                Some((column, row, target)) if at_press(column, row, target) => {
                    ClickOutcome::Clicked(target)
                }
                _ => ClickOutcome::None,
            },
            _ => ClickOutcome::None,
        }
    }

    /// Forget a pending press, e.g. when the view's contents change.
    pub(crate) fn reset(&mut self) {
        self.pressed = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyModifiers;
    use pretty_assertions::assert_eq;

    fn mouse(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
        MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        }
    }

    #[test]
    fn row_at_finds_wrapped_rows() {
        let hits = [
            RowHit {
                index: 3,
                area: Rect::new(2, 5, 10, 2),
            },
            RowHit {
                index: 4,
                area: Rect::new(2, 7, 10, 1),
            },
        ];
        assert_eq!(row_at(&hits, 4, 6), Some(3));
        assert_eq!(row_at(&hits, 4, 7), Some(4));
        assert_eq!(row_at(&hits, 1, 6), None);
        assert_eq!(row_at(&hits, 4, 8), None);
    }

    #[test]
    fn press_and_release_on_same_cell_clicks() {
        let mut tracker = ClickTracker::default();
        let target = |_c: u16, r: u16| (r == 1).then_some(7usize);
        assert_eq!(
            tracker.handle(mouse(MouseEventKind::Down(MouseButton::Left), 3, 1), target),
            ClickOutcome::Pressed(7)
        );
        assert_eq!(
            tracker.handle(mouse(MouseEventKind::Up(MouseButton::Left), 3, 1), target),
            ClickOutcome::Clicked(7)
        );
    }

    #[test]
    fn drag_away_cancels_click() {
        let mut tracker = ClickTracker::default();
        let target = |_c: u16, _r: u16| Some(1usize);
        tracker.handle(mouse(MouseEventKind::Down(MouseButton::Left), 3, 1), target);
        tracker.handle(mouse(MouseEventKind::Drag(MouseButton::Left), 4, 1), target);
        assert_eq!(
            tracker.handle(mouse(MouseEventKind::Up(MouseButton::Left), 3, 1), target),
            ClickOutcome::None
        );
    }
}

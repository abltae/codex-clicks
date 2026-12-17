//! Plain-click tracking that also reports which pointer events a view consumed.
//!
//! [`ClickTracker`] only reports presses and completed clicks. Views that share a pointer stream
//! with other handlers (for example a tab strip above a list) also need to know whether a drag
//! or release belongs to a press they own, so they can stop it from reaching the next handler.
//! Modifier-held presses are never plain clicks; they are left to link and selection handling.

use crossterm::event::MouseButton;
use crossterm::event::MouseEvent;
use crossterm::event::MouseEventKind;

use super::mouse_hits::ClickOutcome;
use super::mouse_hits::ClickTracker;

/// What a pointer event meant for one clickable surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PointerOutcome<T> {
    /// Not ours; let other handlers see it.
    Ignored,
    /// Part of a press this surface owns (the press itself, a drag, or a cancelled release).
    Consumed,
    /// A completed plain click on `T`.
    Clicked(T),
}

#[derive(Debug)]
pub(crate) struct PlainClick<T> {
    tracker: ClickTracker<T>,
    pending: bool,
}

impl<T> Default for PlainClick<T> {
    fn default() -> Self {
        Self {
            tracker: ClickTracker::default(),
            pending: false,
        }
    }
}

impl<T: Copy + PartialEq> PlainClick<T> {
    /// Feed every pointer event; `target_at` resolves a screen cell to a clickable target.
    pub(crate) fn handle(
        &mut self,
        event: MouseEvent,
        target_at: impl Fn(u16, u16) -> Option<T>,
    ) -> PointerOutcome<T> {
        self.handle_with(event, target_at, ClickTracker::handle)
    }

    pub(crate) fn handle_same_target(
        &mut self,
        event: MouseEvent,
        target_at: impl Fn(u16, u16) -> Option<T>,
    ) -> PointerOutcome<T> {
        self.handle_with(event, target_at, ClickTracker::handle_same_target)
    }

    fn handle_with<F: Fn(u16, u16) -> Option<T>>(
        &mut self,
        event: MouseEvent,
        target_at: F,
        track: impl FnOnce(&mut ClickTracker<T>, MouseEvent, F) -> ClickOutcome<T>,
    ) -> PointerOutcome<T> {
        if !event.modifiers.is_empty() {
            self.reset();
            return PointerOutcome::Ignored;
        }
        match event.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                self.pending = matches!(
                    track(&mut self.tracker, event, target_at),
                    ClickOutcome::Pressed(_)
                );
                if self.pending {
                    PointerOutcome::Consumed
                } else {
                    PointerOutcome::Ignored
                }
            }
            MouseEventKind::Drag(MouseButton::Left) | MouseEventKind::Up(MouseButton::Left) => {
                let pending = self.pending;
                let outcome = track(&mut self.tracker, event, target_at);
                if matches!(event.kind, MouseEventKind::Up(_)) {
                    self.pending = false;
                }
                match outcome {
                    ClickOutcome::Clicked(target) => PointerOutcome::Clicked(target),
                    ClickOutcome::Pressed(_) | ClickOutcome::None if pending => {
                        PointerOutcome::Consumed
                    }
                    ClickOutcome::Pressed(_) | ClickOutcome::None => PointerOutcome::Ignored,
                }
            }
            _ => PointerOutcome::Ignored,
        }
    }

    /// Forget a pending press, e.g. when the surface's contents change.
    pub(crate) fn reset(&mut self) {
        self.tracker.reset();
        self.pending = false;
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

    const DOWN: MouseEventKind = MouseEventKind::Down(MouseButton::Left);
    const UP: MouseEventKind = MouseEventKind::Up(MouseButton::Left);
    const DRAG: MouseEventKind = MouseEventKind::Drag(MouseButton::Left);

    fn target(column: u16, _row: u16) -> Option<usize> {
        (column < 5).then_some(column as usize)
    }

    #[test]
    fn mouse_plain_click_reports_press_and_click() {
        let mut click = PlainClick::default();
        assert_eq!(
            click.handle(mouse(DOWN, 2, 0), target),
            PointerOutcome::Consumed
        );
        assert_eq!(
            click.handle(mouse(UP, 2, 0), target),
            PointerOutcome::Clicked(2)
        );
        assert_eq!(
            click.handle(mouse(UP, 2, 0), target),
            PointerOutcome::Ignored
        );
    }

    #[test]
    fn mouse_plain_click_drag_off_consumes_without_clicking() {
        let mut click = PlainClick::default();
        click.handle(mouse(DOWN, 2, 0), target);
        assert_eq!(
            click.handle(mouse(DRAG, 3, 0), target),
            PointerOutcome::Consumed
        );
        assert_eq!(
            click.handle(mouse(UP, 2, 0), target),
            PointerOutcome::Consumed
        );
    }

    #[test]
    fn mouse_plain_click_ignores_misses_and_modifiers() {
        let mut click = PlainClick::default();
        assert_eq!(
            click.handle(mouse(DOWN, 9, 0), target),
            PointerOutcome::Ignored
        );
        assert_eq!(
            click.handle(mouse(UP, 9, 0), target),
            PointerOutcome::Ignored
        );
        let modified = MouseEvent {
            modifiers: KeyModifiers::CONTROL,
            ..mouse(DOWN, 2, 0)
        };
        assert_eq!(click.handle(modified, target), PointerOutcome::Ignored);
        assert_eq!(
            click.handle(mouse(UP, 2, 0), target),
            PointerOutcome::Ignored
        );
        click.handle(mouse(DOWN, 2, 0), target);
        assert_eq!(
            click.handle(
                MouseEvent {
                    kind: UP,
                    ..modified
                },
                target
            ),
            PointerOutcome::Ignored
        );
    }
}

//! Pointer behavior shared by checkbox / toggle lists and single-choice option lists.
//!
//! Views keep their own key handling; these helpers only translate pointer events into the
//! same state transitions the keys already drive:
//! - a plain left click (no modifiers) resolves to a target via [`PlainClick`],
//! - a wheel tick over the list moves the highlight by one row without wrapping,
//! - footer key hints such as `enter save` can be hit-tested so clicking them acts like the key.

use std::cell::Cell;

use crossterm::event::MouseButton;
use crossterm::event::MouseEvent;
use crossterm::event::MouseEventKind;
use ratatui::layout::Position;
use ratatui::layout::Rect;
use ratatui::text::Line;
use unicode_width::UnicodeWidthStr;

use super::mouse_hits::RowHit;
use super::mouse_hits::row_at;
use super::pointer_click::PlainClick;
use super::pointer_click::PointerOutcome;
use super::scroll_state::ScrollState;
use crate::key_hint::KeyBinding;
use crate::key_hint::ShortcutHint;
use crate::keymap::ListKeymap;

/// Whether `event` can start, cancel or finish a click; other events need no hit-testing.
pub(crate) fn is_left_button(event: MouseEvent) -> bool {
    matches!(
        event.kind,
        MouseEventKind::Down(MouseButton::Left)
            | MouseEventKind::Up(MouseButton::Left)
            | MouseEventKind::Drag(MouseButton::Left)
    )
}

/// A clickable thing in a list view: a row (index into the view's own rows) or a footer hint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ListTarget<A> {
    Row(usize),
    Hint(A),
}

/// What a pointer event means for a list view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ListPointerAction<A> {
    /// Move the highlight by this many rows (no wrap-around).
    Wheel(isize),
    /// A completed plain click.
    Click(ListTarget<A>),
    /// The event belongs to this list, but did not complete a click.
    Pressed,
    Ignored,
}

/// Geometry a list view recorded during its last render, plus the in-flight click.
pub(crate) struct ListPointer<A> {
    list_area: Cell<Rect>,
    wheel_area: Cell<Option<Rect>>,
    hint_area: Cell<Rect>,
    click: PlainClick<ListTarget<A>>,
}

impl<A> Default for ListPointer<A> {
    fn default() -> Self {
        Self {
            list_area: Cell::default(),
            wheel_area: Cell::default(),
            hint_area: Cell::default(),
            click: PlainClick::default(),
        }
    }
}

impl<A: Copy + PartialEq> ListPointer<A> {
    /// Remember the area handed to the row renderer (also the wheel target).
    pub(crate) fn record_list(&self, area: Rect) {
        self.list_area.set(area);
    }

    pub(crate) fn record_wheel_area(&self, area: Rect) {
        self.wheel_area.set(Some(area));
    }

    /// Remember the area the footer hint lines were painted into.
    pub(crate) fn record_hint(&self, area: Rect) {
        self.hint_area.set(area);
    }

    pub(crate) fn list_area(&self) -> Rect {
        self.list_area.get()
    }

    #[cfg(test)]
    pub(crate) fn hint_area(&self) -> Rect {
        self.hint_area.get()
    }

    pub(crate) fn hover_area(
        &self,
        point: Position,
        targets: impl FnOnce(Rect, Rect) -> (Vec<RowHit>, Vec<(A, Rect)>),
    ) -> Option<Rect> {
        let list = self.list_area.get();
        let hint = self.hint_area.get();
        if !list.contains(point) && !hint.contains(point) {
            return None;
        }
        let (rows, hints) = targets(list, hint);
        rows.into_iter()
            .map(|hit| hit.area)
            .chain(hints.into_iter().map(|(_, area)| area))
            .find(|area| area.contains(point))
    }

    /// Classify `event`. Call `targets` lazily only for button events, so plain motion stays cheap.
    pub(crate) fn handle(
        &mut self,
        event: MouseEvent,
        targets: impl FnOnce(Rect, Rect) -> (Vec<RowHit>, Vec<(A, Rect)>),
    ) -> ListPointerAction<A> {
        self.handle_click(event, /*same_cell*/ true, targets)
    }

    pub(crate) fn handle_same_target(
        &mut self,
        event: MouseEvent,
        targets: impl FnOnce(Rect, Rect) -> (Vec<RowHit>, Vec<(A, Rect)>),
    ) -> ListPointerAction<A> {
        self.handle_click(event, /*same_cell*/ false, targets)
    }

    fn handle_click(
        &mut self,
        event: MouseEvent,
        same_cell: bool,
        targets: impl FnOnce(Rect, Rect) -> (Vec<RowHit>, Vec<(A, Rect)>),
    ) -> ListPointerAction<A> {
        let wheel_area = self
            .wheel_area
            .get()
            .unwrap_or_else(|| self.list_area.get());
        if let Some(delta) = wheel_step(event, wheel_area) {
            self.click.reset();
            return ListPointerAction::Wheel(delta);
        }
        if !is_left_button(event) {
            return ListPointerAction::Ignored;
        }
        let (rows, hints) = targets(self.list_area.get(), self.hint_area.get());
        let target_at = |column, row| {
            row_at(&rows, column, row)
                .map(ListTarget::Row)
                .or_else(|| segment_at(&hints, column, row).map(ListTarget::Hint))
        };
        let outcome = if same_cell {
            self.click.handle(event, target_at)
        } else {
            self.click.handle_same_target(event, target_at)
        };
        match outcome {
            PointerOutcome::Consumed => ListPointerAction::Pressed,
            PointerOutcome::Clicked(target) => ListPointerAction::Click(target),
            PointerOutcome::Ignored => ListPointerAction::Ignored,
        }
    }
}

/// One row per unmodified wheel tick over `area`: `-1` up, `1` down.
pub(crate) fn wheel_step(event: MouseEvent, area: Rect) -> Option<isize> {
    if !event.modifiers.is_empty() || !area.contains(Position::new(event.column, event.row)) {
        return None;
    }
    match event.kind {
        MouseEventKind::ScrollUp => Some(-1),
        MouseEventKind::ScrollDown => Some(1),
        _ => None,
    }
}

/// Move the highlight by `delta` rows, stopping at either end. Returns whether it moved.
pub(crate) fn step_selection(
    state: &mut ScrollState,
    len: usize,
    visible_rows: usize,
    delta: isize,
) -> bool {
    if len == 0 {
        return false;
    }
    let current = state.selected_idx.unwrap_or(0).min(len - 1);
    let next = current.saturating_add_signed(delta).min(len - 1);
    let moved = state.selected_idx != Some(next);
    state.selected_idx = Some(next);
    state.ensure_visible(len, visible_rows.max(1));
    moved
}

/// The key a click on an accept target stands in for (used when an action wants the key that
/// activated it).
pub(crate) fn accept_binding(keymap: &ListKeymap) -> KeyBinding {
    keymap.accept.first().copied().unwrap_or_else(|| {
        KeyBinding::new(
            crossterm::event::KeyCode::Enter,
            crossterm::event::KeyModifiers::NONE,
        )
    })
}

/// Text a footer hint paints for `hint` followed by ` label`, e.g. `enter save`.
pub(crate) fn hint_segment(hint: ShortcutHint, label: &str) -> String {
    let mut text: String = hint
        .spans()
        .iter()
        .map(|span| span.content.as_ref())
        .collect();
    text.push(' ');
    text.push_str(label);
    text
}

/// Screen rectangles of `segments` inside footer `lines` painted from `area`'s top-left, one
/// line per row. A segment split across wrapped lines is not clickable.
pub(crate) fn hint_segment_hits<T: Copy>(
    lines: &[Line<'_>],
    area: Rect,
    segments: &[(T, String)],
) -> Vec<(T, Rect)> {
    let mut hits = Vec::new();
    for (offset, line) in lines.iter().enumerate() {
        let Ok(offset) = u16::try_from(offset) else {
            break;
        };
        if offset >= area.height {
            break;
        }
        let text: String = line
            .spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect();
        for (target, segment) in segments {
            if segment.is_empty() {
                continue;
            }
            let Some(start) = text.find(segment.as_str()) else {
                continue;
            };
            let column = UnicodeWidthStr::width(&text[..start]);
            let width = UnicodeWidthStr::width(segment.as_str());
            let x = area
                .x
                .saturating_add(u16::try_from(column).unwrap_or(u16::MAX));
            if x >= area.right() {
                continue;
            }
            let width = u16::try_from(width)
                .unwrap_or(u16::MAX)
                .min(area.right() - x);
            hits.push((*target, Rect::new(x, area.y + offset, width, 1)));
        }
    }
    hits
}

/// Target of `segment_hits` under `(column, row)`.
pub(crate) fn segment_at<T: Copy>(hits: &[(T, Rect)], column: u16, row: u16) -> Option<T> {
    let position = Position::new(column, row);
    hits.iter()
        .find(|(_, area)| area.contains(position))
        .map(|(target, _)| *target)
}

/// Helpers for view-level pointer tests.
#[cfg(test)]
pub(crate) mod test_support {
    use crossterm::event::KeyModifiers;
    use crossterm::event::MouseButton;
    use crossterm::event::MouseEvent;
    use crossterm::event::MouseEventKind;
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;

    use crate::bottom_pane::bottom_pane_view::BottomPaneView;

    /// Render `view` at a non-zero origin so hit-testing must use absolute coordinates.
    pub(crate) fn render_at(view: &dyn BottomPaneView, origin: (u16, u16), width: u16) -> Buffer {
        let area = Rect::new(origin.0, origin.1, width, view.desired_height(width));
        let mut buf = Buffer::empty(Rect::new(0, 0, area.right(), area.bottom()));
        view.render(area, &mut buf);
        buf
    }

    /// Screen cell where `needle` first appears.
    pub(crate) fn find(buf: &Buffer, needle: &str) -> (u16, u16) {
        try_find(buf, needle).unwrap_or_else(|| panic!("{needle:?} not rendered"))
    }

    pub(crate) fn try_find(buf: &Buffer, needle: &str) -> Option<(u16, u16)> {
        let area = buf.area;
        (area.top()..area.bottom()).find_map(|y| {
            let line: String = (area.left()..area.right())
                .map(|x| buf[(x, y)].symbol())
                .collect();
            line.find(needle).map(|byte| {
                let column = unicode_width::UnicodeWidthStr::width(&line[..byte]) as u16;
                (area.x + column, y)
            })
        })
    }

    pub(crate) fn mouse(kind: MouseEventKind, (column, row): (u16, u16)) -> MouseEvent {
        MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        }
    }

    pub(crate) fn down(at: (u16, u16)) -> MouseEvent {
        mouse(MouseEventKind::Down(MouseButton::Left), at)
    }

    pub(crate) fn up(at: (u16, u16)) -> MouseEvent {
        mouse(MouseEventKind::Up(MouseButton::Left), at)
    }

    pub(crate) fn drag(at: (u16, u16)) -> MouseEvent {
        mouse(MouseEventKind::Drag(MouseButton::Left), at)
    }

    /// Plain left click; asserts the view consumed both halves.
    pub(crate) fn click(view: &mut dyn BottomPaneView, at: (u16, u16)) {
        assert!(view.handle_mouse(down(at)), "press at {at:?} not consumed");
        assert!(view.handle_mouse(up(at)), "release at {at:?} not consumed");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyModifiers;
    use pretty_assertions::assert_eq;
    use ratatui::text::Span;

    fn mouse(kind: MouseEventKind, column: u16, row: u16, modifiers: KeyModifiers) -> MouseEvent {
        MouseEvent {
            kind,
            column,
            row,
            modifiers,
        }
    }

    #[test]
    fn modified_press_is_not_a_click() {
        let mut pointer = ListPointer::<()>::default();
        let targets = |_, _| {
            (
                vec![RowHit {
                    index: 1,
                    area: Rect::new(1, 1, 1, 1),
                }],
                Vec::new(),
            )
        };
        let down = mouse(
            MouseEventKind::Down(MouseButton::Left),
            1,
            1,
            KeyModifiers::CONTROL,
        );
        assert_eq!(pointer.handle(down, targets), ListPointerAction::Ignored);
        let up = mouse(
            MouseEventKind::Up(MouseButton::Left),
            1,
            1,
            KeyModifiers::NONE,
        );
        assert_eq!(pointer.handle(up, targets), ListPointerAction::Ignored);
    }

    #[test]
    fn step_selection_clamps_without_wrapping() {
        let mut state = ScrollState {
            selected_idx: Some(0),
            scroll_top: 0,
        };
        assert!(!step_selection(&mut state, 3, 3, -1));
        assert_eq!(state.selected_idx, Some(0));
        assert!(step_selection(&mut state, 3, 3, 1));
        assert!(step_selection(&mut state, 3, 3, 1));
        assert!(!step_selection(&mut state, 3, 3, 1));
        assert_eq!(state.selected_idx, Some(2));
    }

    #[test]
    fn wheel_step_requires_pointer_over_area() {
        let area = Rect::new(2, 2, 4, 2);
        let over = mouse(MouseEventKind::ScrollDown, 3, 3, KeyModifiers::NONE);
        let outside = mouse(MouseEventKind::ScrollDown, 9, 3, KeyModifiers::NONE);
        let shifted = mouse(MouseEventKind::ScrollUp, 3, 3, KeyModifiers::SHIFT);
        assert_eq!(wheel_step(over, area), Some(1));
        assert_eq!(wheel_step(outside, area), None);
        assert_eq!(wheel_step(shifted, area), None);
    }

    #[test]
    fn hint_segments_map_to_painted_columns() {
        let lines = vec![
            Line::from(vec![
                Span::from("space"),
                Span::from(" toggle · "),
                Span::from("enter"),
                Span::from(" save"),
            ]),
            Line::from("esc cancel"),
        ];
        let hits = hint_segment_hits(
            &lines,
            Rect::new(2, 10, 40, 2),
            &[(1, "enter save".to_string()), (2, "esc cancel".to_string())],
        );
        assert_eq!(
            hits,
            vec![(1, Rect::new(17, 10, 10, 1)), (2, Rect::new(2, 11, 10, 1))]
        );
        assert_eq!(segment_at(&hits, 17, 10), Some(1));
        assert_eq!(segment_at(&hits, 16, 10), None);
    }
}

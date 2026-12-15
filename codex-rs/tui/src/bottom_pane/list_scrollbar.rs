//! Hover scrollbar for overflowing bottom-pane lists.
//!
//! The bar is an overlay: it paints over the rightmost column of a list's rows area only while
//! the pointer is over the list (or while the thumb is dragged / an arrow is held), so default
//! rendering is unchanged. Layout, top to bottom: `↑` arrow, track with thumb, `↓` arrow.
//!
//! Positions are measured in list items (not terminal lines): `total` rows, the first painted
//! row index, and the number of painted rows. The owning view reports those every frame through
//! [`ListScrollbar::render`], which also records the geometry later mouse events hit-test against.
//!
//! The shared renderer always derives its window from `ScrollState::selected_idx`, so scrolling
//! moves `scroll_top` and pulls the selection into the new window (it stays on the same row when
//! that row is still visible, otherwise it clamps to the nearest window edge, skipping disabled
//! rows). Views fire their selection-changed hook when [`ScrollbarResponse::selection_changed`].

use std::cell::Cell;
use std::time::Duration;
use std::time::Instant;

use crossterm::event::MouseButton;
use crossterm::event::MouseEvent;
use crossterm::event::MouseEventKind;
use ratatui::buffer::Buffer;
use ratatui::layout::Position;
use ratatui::layout::Rect;
use ratatui::style::Style;

use super::mouse_hits::ClickOutcome;
use super::mouse_hits::ClickTracker;
use super::mouse_hits::RowHit;
use super::scroll_state::ScrollState;

/// Delay before a held arrow starts repeating.
pub(crate) const SCROLLBAR_REPEAT_INITIAL_DELAY: Duration = Duration::from_millis(300);
/// Interval between repeated scrolls while an arrow stays held.
pub(crate) const SCROLLBAR_REPEAT_INTERVAL: Duration = Duration::from_millis(50);

const ARROW_UP: &str = "↑";
const ARROW_DOWN: &str = "↓";
const TRACK: &str = "│";
const THUMB: &str = "█";

/// What the scrollbar did with an event or tick.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ScrollbarResponse {
    /// The event belonged to the scrollbar; the view must not handle it as a row event.
    pub(crate) consumed: bool,
    /// The bar appeared/disappeared or scrolled; the view should redraw.
    pub(crate) redraw: bool,
    /// `ScrollState::selected_idx` changed; the view should fire its selection-changed hook.
    pub(crate) selection_changed: bool,
}

/// Geometry recorded by the last `render` call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Geometry {
    rows_area: Rect,
    total: usize,
    first: usize,
    visible: usize,
}

impl Geometry {
    fn overflowing(&self) -> bool {
        self.visible < self.total && self.rows_area.height >= 2 && self.rows_area.width >= 1
    }

    fn max_first(&self) -> usize {
        self.total.saturating_sub(self.visible)
    }

    fn column(&self) -> u16 {
        self.rows_area.right().saturating_sub(1)
    }

    fn track_top(&self) -> u16 {
        self.rows_area.y.saturating_add(1)
    }

    fn track_len(&self) -> u16 {
        self.rows_area.height.saturating_sub(2)
    }

    /// `(thumb offset within the track, thumb length)`; length 0 when there is no track.
    fn thumb(&self) -> (u16, u16) {
        let track = usize::from(self.track_len());
        if track == 0 || self.total == 0 {
            return (0, 0);
        }
        let len = ((track * self.visible + self.total / 2) / self.total).clamp(1, track);
        let max_first = self.max_first();
        let start = ((track - len) * self.first.min(max_first) + max_first / 2)
            .checked_div(max_first)
            .unwrap_or(0);
        (start as u16, len as u16)
    }

    /// First visible row that puts the thumb at `thumb_start` (clamped to the track).
    fn first_for_thumb_start(&self, thumb_start: i32) -> usize {
        let (_, len) = self.thumb();
        let free = i32::from(self.track_len()) - i32::from(len);
        if free <= 0 {
            return 0;
        }
        let start = thumb_start.clamp(0, free) as usize;
        let free = free as usize;
        (start * self.max_first() + free / 2) / free
    }

    fn part_at(&self, column: u16, row: u16) -> Option<Part> {
        if column != self.column() || row < self.rows_area.y || row >= self.rows_area.bottom() {
            return None;
        }
        if row == self.rows_area.y {
            return Some(Part::UpArrow);
        }
        if row == self.rows_area.bottom() - 1 {
            return Some(Part::DownArrow);
        }
        let offset = row - self.track_top();
        let (start, len) = self.thumb();
        if offset >= start && offset < start + len {
            Some(Part::Thumb(offset - start))
        } else {
            Some(Part::Track(offset))
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    UpArrow,
    DownArrow,
    /// Offset of the pointer within the thumb.
    Thumb(u16),
    /// Offset of the pointer within the track.
    Track(u16),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Repeat {
    /// -1 for the up arrow, +1 for the down arrow.
    step: i8,
    deadline: Instant,
}

/// Hover/drag/repeat state for one list's scrollbar.
#[derive(Debug, Default)]
pub(crate) struct ListScrollbar {
    geometry: Cell<Option<Geometry>>,
    hovered: bool,
    clicks: ClickTracker<Part>,
    owns_press: bool,
    /// Pointer offset within the thumb while dragging it.
    drag_grab: Option<u16>,
    repeat: Option<Repeat>,
}

impl ListScrollbar {
    /// Record this frame's list geometry and, while hovered or active, paint the bar over the
    /// rightmost column of `rows_area`. Call after the rows are drawn, every frame.
    pub(crate) fn render(
        &self,
        rows_area: Rect,
        total: usize,
        first_visible: usize,
        visible: usize,
        buf: &mut Buffer,
    ) {
        let geometry = Geometry {
            rows_area,
            total,
            first: first_visible,
            visible,
        };
        self.geometry.set(Some(geometry));
        if !self.is_visible() {
            return;
        }
        let x = geometry.column();
        let arrow_style = Style::default().dim();
        buf[(x, rows_area.y)]
            .set_symbol(ARROW_UP)
            .set_style(arrow_style);
        buf[(x, rows_area.bottom() - 1)]
            .set_symbol(ARROW_DOWN)
            .set_style(arrow_style);
        let (thumb_start, thumb_len) = geometry.thumb();
        for offset in 0..geometry.track_len() {
            let in_thumb = offset >= thumb_start && offset < thumb_start + thumb_len;
            let cell = &mut buf[(x, geometry.track_top() + offset)];
            if in_thumb {
                cell.set_symbol(THUMB).set_style(Style::default());
            } else {
                cell.set_symbol(TRACK).set_style(Style::default().dim());
            }
        }
    }

    /// Forget the recorded geometry, e.g. when a frame does not draw the list.
    pub(crate) fn forget_geometry(&self) {
        self.geometry.set(None);
    }

    /// Whether the bar is currently painted (overflowing and hovered, dragged or held).
    pub(crate) fn is_visible(&self) -> bool {
        self.geometry.get().is_some_and(|g| g.overflowing())
            && (self.hovered || self.drag_grab.is_some() || self.repeat.is_some())
    }

    pub(crate) fn hover_area(&self, point: Position) -> Option<Rect> {
        if !self.is_visible() {
            return None;
        }
        let geometry = self.geometry.get()?;
        let (y, height) = match geometry.part_at(point.x, point.y)? {
            Part::Thumb(_) => {
                let (start, len) = geometry.thumb();
                (geometry.track_top() + start, len)
            }
            Part::UpArrow | Part::DownArrow | Part::Track(_) => (point.y, 1),
        };
        Some(Rect::new(point.x, y, 1, height))
    }

    /// Screen column the bar occupies while visible.
    pub(crate) fn bar_column(&self) -> Option<u16> {
        self.is_visible()
            .then(|| self.geometry.get().map(|g| g.column()))
            .flatten()
    }

    /// Rows area recorded by the last `render`.
    #[cfg(test)]
    pub(crate) fn rows_area(&self) -> Option<Rect> {
        self.geometry.get().map(|g| g.rows_area)
    }

    /// Exclude the bar column from row hit rectangles while the bar is visible.
    pub(crate) fn clip_row_hits(&self, hits: &mut [RowHit]) {
        let Some(column) = self.bar_column() else {
            return;
        };
        for hit in hits {
            if hit.area.width > 0 && hit.area.right() == column + 1 {
                hit.area.width -= 1;
            }
        }
    }

    /// Feed every mouse event before row handling; see [`Self::handle_mouse_at`].
    pub(crate) fn handle_mouse(
        &mut self,
        event: MouseEvent,
        state: &mut ScrollState,
        is_disabled: impl Fn(usize) -> bool,
    ) -> ScrollbarResponse {
        self.handle_mouse_at(event, Instant::now(), state, is_disabled)
    }

    /// Track hover, and handle presses/drags on the bar. `is_disabled(i)` reports rows the
    /// selection must skip. Modifier-held presses are left to the view.
    pub(crate) fn handle_mouse_at(
        &mut self,
        event: MouseEvent,
        now: Instant,
        state: &mut ScrollState,
        is_disabled: impl Fn(usize) -> bool,
    ) -> ScrollbarResponse {
        if super::is_vertical_wheel(event) {
            return ScrollbarResponse::default();
        }
        if !event.modifiers.is_empty() {
            self.clicks.reset();
            self.owns_press = false;
            self.drag_grab = None;
            self.repeat = None;
            return ScrollbarResponse::default();
        }
        let Some(geometry) = self.geometry.get() else {
            return ScrollbarResponse::default();
        };
        let was_visible = self.is_visible();
        self.hovered = geometry
            .rows_area
            .contains(Position::new(event.column, event.row));
        let mut response = ScrollbarResponse::default();
        let part = geometry
            .overflowing()
            .then(|| geometry.part_at(event.column, event.row))
            .flatten();

        match event.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                self.drag_grab = None;
                self.repeat = None;
                let pressed = self.clicks.handle(event, |_, _| part);
                self.owns_press = matches!(pressed, ClickOutcome::Pressed(_));
                response.consumed = self.owns_press;
                if let ClickOutcome::Pressed(part) = pressed {
                    match part {
                        Part::UpArrow | Part::DownArrow => {
                            self.repeat = Some(Repeat {
                                step: if part == Part::UpArrow { -1 } else { 1 },
                                deadline: now + SCROLLBAR_REPEAT_INITIAL_DELAY,
                            });
                        }
                        Part::Thumb(grab) => self.drag_grab = Some(grab),
                        Part::Track(_) => {}
                    }
                }
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                self.clicks.handle(event, |_, _| None);
                response.consumed = self.owns_press;
                if let Some(grab) = self.drag_grab {
                    let offset = i32::from(event.row) - i32::from(geometry.track_top());
                    let first = geometry.first_for_thumb_start(offset - i32::from(grab));
                    response.selection_changed = self.scroll_to(first, state, &is_disabled);
                } else if let Some(repeat) = self.repeat {
                    let arrow = if repeat.step < 0 {
                        Part::UpArrow
                    } else {
                        Part::DownArrow
                    };
                    if part != Some(arrow) {
                        self.repeat = None;
                    }
                }
            }
            MouseEventKind::Up(MouseButton::Left) => {
                response.consumed = std::mem::take(&mut self.owns_press);
                self.drag_grab = None;
                self.repeat = None;
                if let ClickOutcome::Clicked(target) = self.clicks.handle(event, |_, _| part) {
                    response.selection_changed = match target {
                        Part::UpArrow => self.scroll_by(-1, state, &is_disabled),
                        Part::DownArrow => self.scroll_by(1, state, &is_disabled),
                        Part::Track(offset) => {
                            let (_, len) = geometry.thumb();
                            let start = i32::from(offset) - i32::from(len / 2);
                            let first = geometry.first_for_thumb_start(start);
                            self.scroll_to(first, state, &is_disabled)
                        }
                        Part::Thumb(_) => false,
                    };
                }
            }
            _ => {}
        }

        response.redraw = response.consumed || was_visible != self.is_visible();
        response
    }

    /// Advance a held arrow's auto-repeat; call from `BottomPaneView::pre_draw_tick`.
    pub(crate) fn tick(
        &mut self,
        now: Instant,
        state: &mut ScrollState,
        is_disabled: impl Fn(usize) -> bool,
    ) -> ScrollbarResponse {
        let Some(repeat) = self.repeat else {
            return ScrollbarResponse::default();
        };
        if now < repeat.deadline {
            return ScrollbarResponse::default();
        }
        self.clicks.reset();
        let before = self.geometry.get().map(|g| g.first);
        let selection_changed = self.scroll_by(repeat.step, state, &is_disabled);
        let after = self.geometry.get().map(|g| g.first);
        if before == after
            || self.geometry.get().is_some_and(|geometry| {
                if repeat.step < 0 {
                    geometry.first == 0
                } else {
                    geometry.first == geometry.max_first()
                }
            })
        {
            // Reached the end of the list: stop scheduling frames.
            self.repeat = None;
            return ScrollbarResponse {
                selection_changed,
                redraw: before != after || selection_changed,
                ..Default::default()
            };
        }
        self.repeat = Some(Repeat {
            step: repeat.step,
            deadline: now + SCROLLBAR_REPEAT_INTERVAL,
        });
        ScrollbarResponse {
            consumed: false,
            redraw: true,
            selection_changed,
        }
    }

    /// Time until the next auto-repeat; return from `BottomPaneView::next_frame_delay`.
    pub(crate) fn next_frame_delay(&self) -> Option<Duration> {
        self.next_frame_delay_at(Instant::now())
    }

    pub(crate) fn next_frame_delay_at(&self, now: Instant) -> Option<Duration> {
        self.repeat
            .map(|repeat| repeat.deadline.saturating_duration_since(now))
    }

    fn scroll_by(
        &mut self,
        step: i8,
        state: &mut ScrollState,
        is_disabled: &impl Fn(usize) -> bool,
    ) -> bool {
        let Some(geometry) = self.geometry.get() else {
            return false;
        };
        let first = if step < 0 {
            geometry.first.saturating_sub(1)
        } else {
            geometry.first.saturating_add(1)
        };
        self.scroll_to(first, state, is_disabled)
    }

    /// Show rows from `first`, pulling the selection into the new window. Returns whether the
    /// selection changed.
    fn scroll_to(
        &mut self,
        first: usize,
        state: &mut ScrollState,
        is_disabled: &impl Fn(usize) -> bool,
    ) -> bool {
        let Some(mut geometry) = self.geometry.get() else {
            return false;
        };
        let first = first.min(geometry.max_first());
        if first == geometry.first || geometry.total == 0 || geometry.visible == 0 {
            return false;
        }
        let before = state.selected_idx;
        let last = (first + geometry.visible).min(geometry.total) - 1;
        let current = before.unwrap_or(first);
        let target = current.clamp(first, last);
        let selected = if target != current || is_disabled(target) {
            // Prefer enabled rows inside the window, nearest the clamped position first.
            let downward = first > geometry.first;
            let toward = |mut range: &mut dyn Iterator<Item = usize>| {
                Iterator::find(&mut range, |i| !is_disabled(*i))
            };
            let (forward, backward) = if downward {
                (
                    toward(&mut (target..=last)),
                    toward(&mut (first..target).rev()),
                )
            } else {
                (
                    toward(&mut (first..=target).rev()),
                    toward(&mut ((target + 1)..=last)),
                )
            };
            forward
                .or(backward)
                .or_else(|| {
                    // No enabled row in the window: keep the nearest enabled row anywhere.
                    let below = toward(&mut ((last + 1)..geometry.total));
                    let above = toward(&mut (0..first).rev());
                    if downward {
                        below.or(above)
                    } else {
                        above.or(below)
                    }
                })
                .unwrap_or(target)
        } else {
            target
        };
        state.selected_idx = Some(selected);
        state.scroll_top = first;
        geometry.first = first;
        self.geometry.set(Some(geometry));
        state.selected_idx != before
    }
}

#[cfg(test)]
#[path = "list_scrollbar_tests.rs"]
mod tests;

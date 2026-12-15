use super::*;
use crossterm::event::KeyModifiers;
use pretty_assertions::assert_eq;

/// Rows area: x 0..10, y 0..6 → bar column 9, arrows at rows 0 and 5, track rows 1..=4.
const AREA: Rect = Rect::new(0, 0, 10, 6);
const BAR: u16 = 9;

fn mouse(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
    MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    }
}

fn down(column: u16, row: u16) -> MouseEvent {
    mouse(MouseEventKind::Down(MouseButton::Left), column, row)
}

fn drag(column: u16, row: u16) -> MouseEvent {
    mouse(MouseEventKind::Drag(MouseButton::Left), column, row)
}

fn up(column: u16, row: u16) -> MouseEvent {
    mouse(MouseEventKind::Up(MouseButton::Left), column, row)
}

fn moved(column: u16, row: u16) -> MouseEvent {
    mouse(MouseEventKind::Moved, column, row)
}

fn never_disabled(_: usize) -> bool {
    false
}

/// Render a 20-row list showing 6 rows starting at `state.scroll_top`.
fn render(bar: &ListScrollbar, state: &ScrollState, total: usize) -> Buffer {
    let mut buf = Buffer::empty(AREA);
    bar.render(AREA, total, state.scroll_top, 6, &mut buf);
    buf
}

fn column(buf: &Buffer, x: u16) -> String {
    (0..buf.area.height)
        .map(|y| buf[(x, y)].symbol().to_string())
        .collect()
}

fn state(selected: usize, scroll_top: usize) -> ScrollState {
    ScrollState {
        selected_idx: Some(selected),
        scroll_top,
    }
}

#[test]
fn hidden_by_default_and_shown_on_hover_when_overflowing() {
    let mut bar = ListScrollbar::default();
    let mut s = state(0, 0);
    assert_eq!(column(&render(&bar, &s, 20), BAR), "      ");

    let response = bar.handle_mouse(moved(3, 2), &mut s, never_disabled);
    assert_eq!(
        response,
        ScrollbarResponse {
            consumed: false,
            redraw: true,
            selection_changed: false,
        }
    );
    // 4-row track, thumb = round(4 * 6 / 20) = 1 row at the top.
    assert_eq!(column(&render(&bar, &s, 20), BAR), "↑█│││↓");

    let response = bar.handle_mouse(moved(3, 7), &mut s, never_disabled);
    assert!(response.redraw);
    assert_eq!(column(&render(&bar, &s, 20), BAR), "      ");
}

#[test]
fn not_shown_when_list_fits() {
    let mut bar = ListScrollbar::default();
    let mut s = state(0, 0);
    render(&bar, &s, 6);
    let response = bar.handle_mouse(moved(3, 2), &mut s, never_disabled);
    assert_eq!(response, ScrollbarResponse::default());
    assert_eq!(column(&render(&bar, &s, 6), BAR), "      ");
    // Presses on the would-be bar column belong to rows.
    assert!(
        !bar.handle_mouse(down(BAR, 0), &mut s, never_disabled)
            .consumed
    );
}

#[test]
fn track_click_jumps_and_keeps_selection_visible() {
    let mut bar = ListScrollbar::default();
    let mut s = state(2, 0);
    render(&bar, &s, 20);
    // Bottom of the track: the thumb moves to the end, the list scrolls to the last page.
    let response = bar.handle_mouse(down(BAR, 4), &mut s, never_disabled);
    assert!(response.consumed);
    assert_eq!(s.scroll_top, 0);
    let response = bar.handle_mouse(up(BAR, 4), &mut s, never_disabled);
    assert!(response.consumed);
    assert!(response.selection_changed);
    assert_eq!(s.scroll_top, 14);
    assert_eq!(s.selected_idx, Some(14));
    assert_eq!(column(&render(&bar, &s, 20), BAR), "↑│││█↓");
}

#[test]
fn thumb_drag_scrolls_proportionally() {
    let mut bar = ListScrollbar::default();
    let mut s = state(3, 0);
    render(&bar, &s, 20);
    assert!(
        bar.handle_mouse(down(BAR, 1), &mut s, never_disabled)
            .consumed
    );
    assert_eq!(s.scroll_top, 0);

    // Thumb offset 1 of 3 free cells → 14 * 1 / 3 ≈ 5.
    let response = bar.handle_mouse(drag(BAR, 2), &mut s, never_disabled);
    assert!(response.consumed);
    assert_eq!(s.scroll_top, 5);
    assert_eq!(s.selected_idx, Some(5));
    render(&bar, &s, 20);

    // Dragging past the end clamps; the pointer may leave the bar column.
    bar.handle_mouse(drag(2, 30), &mut s, never_disabled);
    assert_eq!(s.scroll_top, 14);
    render(&bar, &s, 20);
    bar.handle_mouse(drag(2, 3), &mut s, never_disabled);
    assert_eq!(s.scroll_top, 9);
    assert_eq!(s.selected_idx, Some(14));

    assert!(bar.handle_mouse(up(2, 3), &mut s, never_disabled).consumed);
    let response = bar.handle_mouse(drag(BAR, 1), &mut s, never_disabled);
    assert!(!response.consumed);
}

#[test]
fn arrow_click_scrolls_one_row_and_selection_follows_only_when_needed() {
    let mut bar = ListScrollbar::default();
    let mut s = state(3, 0);
    render(&bar, &s, 20);
    let response = bar.handle_mouse(down(BAR, 5), &mut s, never_disabled);
    assert!(response.consumed);
    assert_eq!(s.scroll_top, 0);
    let response = bar.handle_mouse(up(BAR, 5), &mut s, never_disabled);
    assert!(!response.selection_changed);
    assert_eq!(s.scroll_top, 1);
    assert_eq!(s.selected_idx, Some(3));
    render(&bar, &s, 20);

    // The up arrow scrolls back; at the top edge it does nothing.
    bar.handle_mouse(down(BAR, 0), &mut s, never_disabled);
    bar.handle_mouse(up(BAR, 0), &mut s, never_disabled);
    assert_eq!(s.scroll_top, 0);
    render(&bar, &s, 20);
    bar.handle_mouse(down(BAR, 0), &mut s, never_disabled);
    assert_eq!(s.scroll_top, 0);
}

#[test]
fn held_arrow_repeats_until_release() {
    let mut bar = ListScrollbar::default();
    let mut s = state(0, 0);
    render(&bar, &s, 20);
    let t0 = Instant::now();
    bar.handle_mouse_at(down(BAR, 5), t0, &mut s, never_disabled);
    assert_eq!(s.scroll_top, 0);
    assert_eq!(s.selected_idx, Some(0));
    assert_eq!(
        bar.next_frame_delay_at(t0),
        Some(SCROLLBAR_REPEAT_INITIAL_DELAY)
    );

    // Before the deadline nothing happens.
    assert_eq!(
        bar.tick(t0 + Duration::from_millis(10), &mut s, never_disabled),
        ScrollbarResponse::default()
    );
    let t1 = t0 + SCROLLBAR_REPEAT_INITIAL_DELAY;
    let response = bar.tick(t1, &mut s, never_disabled);
    assert!(response.redraw);
    assert_eq!(s.scroll_top, 1);
    assert_eq!(bar.next_frame_delay_at(t1), Some(SCROLLBAR_REPEAT_INTERVAL));
    bar.tick(t1 + SCROLLBAR_REPEAT_INTERVAL, &mut s, never_disabled);
    assert_eq!(s.scroll_top, 2);
    // Still visible while held even if the pointer report says otherwise.
    assert!(bar.is_visible());

    assert!(
        bar.handle_mouse(up(BAR, 5), &mut s, never_disabled)
            .consumed
    );
    assert_eq!(bar.next_frame_delay_at(t1), None);
    bar.tick(t1 + Duration::from_secs(5), &mut s, never_disabled);
    assert_eq!(s.scroll_top, 2);
}

#[test]
fn held_arrow_stops_at_the_end_and_when_dragged_off() {
    let mut bar = ListScrollbar::default();
    let mut s = state(13, 13);
    render(&bar, &s, 20);
    let t0 = Instant::now();
    bar.handle_mouse_at(down(BAR, 5), t0, &mut s, never_disabled);
    assert_eq!(s.scroll_top, 13);
    bar.tick(t0 + SCROLLBAR_REPEAT_INITIAL_DELAY, &mut s, never_disabled);
    assert_eq!(s.scroll_top, 14);
    assert_eq!(bar.next_frame_delay_at(t0), None);

    let mut s = state(0, 0);
    render(&bar, &s, 20);
    bar.handle_mouse_at(down(BAR, 5), t0, &mut s, never_disabled);
    bar.handle_mouse_at(drag(BAR, 4), t0, &mut s, never_disabled);
    assert_eq!(bar.next_frame_delay_at(t0), None);
    assert!(
        bar.handle_mouse(up(BAR, 5), &mut s, never_disabled)
            .consumed
    );
    assert_eq!(s.scroll_top, 0);
}

#[test]
fn scrolling_skips_disabled_rows() {
    let mut bar = ListScrollbar::default();
    let mut s = state(0, 0);
    render(&bar, &s, 20);
    // Row 1 is disabled: scrolling down one row lands the selection on row 2.
    let disabled = |i: usize| i == 1;
    bar.handle_mouse(down(BAR, 5), &mut s, disabled);
    bar.handle_mouse(up(BAR, 5), &mut s, disabled);
    assert_eq!(s.scroll_top, 1);
    assert_eq!(s.selected_idx, Some(2));
}

#[test]
fn modified_presses_are_left_to_the_view() {
    let mut bar = ListScrollbar::default();
    let mut s = state(0, 0);
    render(&bar, &s, 20);
    let mut event = down(BAR, 5);
    event.modifiers = KeyModifiers::SHIFT;
    assert!(!bar.handle_mouse(event, &mut s, never_disabled).consumed);
    assert_eq!(s.scroll_top, 0);
}

#[test]
fn clip_row_hits_excludes_the_visible_bar_column() {
    let mut bar = ListScrollbar::default();
    let mut s = state(0, 0);
    render(&bar, &s, 20);
    let mut hits = vec![RowHit {
        index: 0,
        area: Rect::new(0, 0, 10, 1),
    }];
    bar.clip_row_hits(&mut hits);
    assert_eq!(hits[0].area.width, 10);

    bar.handle_mouse(moved(3, 0), &mut s, never_disabled);
    bar.clip_row_hits(&mut hits);
    assert_eq!(hits[0].area, Rect::new(0, 0, 9, 1));
}

use std::time::Duration;
use std::time::Instant;

use crossterm::event::KeyModifiers;
use crossterm::event::MouseButton;
use crossterm::event::MouseEvent;
use crossterm::event::MouseEventKind;
use pretty_assertions::assert_eq;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::mpsc::unbounded_channel;

use super::super::ListSelectionView;
use super::super::SelectionItem;
use super::super::SelectionViewParams;
use crate::app_event::AppEvent;
use crate::app_event_sender::AppEventSender;
use crate::bottom_pane::bottom_pane_view::BottomPaneView;
use crate::bottom_pane::list_scrollbar::SCROLLBAR_REPEAT_INITIAL_DELAY;
use crate::render::renderable::Renderable;

const WIDTH: u16 = 60;

fn view_with(count: usize) -> (ListSelectionView, UnboundedReceiver<AppEvent>) {
    let (tx_raw, rx) = unbounded_channel::<AppEvent>();
    let tx = AppEventSender::new(tx_raw);
    let view = ListSelectionView::new(
        SelectionViewParams {
            title: Some("Pick one".to_string()),
            items: (0..count)
                .map(|idx| SelectionItem {
                    name: format!("Item {idx}"),
                    is_disabled: idx == 9,
                    dismiss_on_select: true,
                    ..Default::default()
                })
                .collect(),
            on_selection_changed: Some(Box::new(|_idx, tx: &_| {
                tx.send(AppEvent::OpenApprovalsPopup);
            })),
            ..Default::default()
        },
        tx,
        crate::keymap::RuntimeKeymap::defaults().list,
    );
    (view, rx)
}

fn render(view: &ListSelectionView) -> Buffer {
    let area = Rect::new(0, 0, WIDTH, view.desired_height(WIDTH));
    let mut buf = Buffer::empty(area);
    view.render(area, &mut buf);
    buf
}

fn mouse(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
    MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    }
}

fn click(view: &mut ListSelectionView, column: u16, row: u16) -> bool {
    let pressed = view.handle_mouse(mouse(MouseEventKind::Down(MouseButton::Left), column, row));
    let released = view.handle_mouse(mouse(MouseEventKind::Up(MouseButton::Left), column, row));
    pressed && released
}

fn rows_area(view: &ListSelectionView) -> Rect {
    view.scrollbar.rows_area().expect("list rows rendered")
}

fn bar_symbols(buf: &Buffer, area: Rect) -> String {
    let x = area.right() - 1;
    (area.y..area.bottom())
        .map(|y| buf[(x, y)].symbol().to_string())
        .collect()
}

fn drain_selection_events(rx: &mut UnboundedReceiver<AppEvent>) -> usize {
    let mut count = 0;
    while let Ok(event) = rx.try_recv() {
        if matches!(event, AppEvent::OpenApprovalsPopup) {
            count += 1;
        }
    }
    count
}

fn assert_selection_visible(view: &ListSelectionView) {
    let selected = view.state.selected_idx.expect("selection");
    assert!(!view.visible_idx_is_disabled(selected));
    let buf = render(view);
    let area = rows_area(view);
    let selected_label = selected.to_string();
    let visible = (area.y..area.bottom()).any(|y| {
        let line = (area.x..area.right())
            .map(|x| buf[(x, y)].symbol())
            .collect::<String>();
        let words = line.split_whitespace().collect::<Vec<_>>();
        line.contains('›')
            && words
                .windows(2)
                .any(|pair| pair == ["Item", selected_label.as_str()])
    });
    assert!(
        visible,
        "selected row Item {selected_label} should be painted"
    );
}

#[test]
fn bar_is_hidden_until_hover_and_render_is_unchanged() {
    let (mut view, _rx) = view_with(/*count*/ 20);
    let fresh = render(&view);
    let area = rows_area(&view);
    assert_eq!(area.height, 8);

    // Hovering shows the bar over the rows' rightmost column.
    assert!(view.handle_mouse(mouse(MouseEventKind::Moved, area.x + 3, area.y + 2)));
    let hovered = render(&view);
    assert_eq!(bar_symbols(&hovered, area), "↑██││││↓");

    // Leaving the list hides it and restores the exact default rendering.
    assert!(view.handle_mouse(mouse(MouseEventKind::Moved, area.x + 3, area.bottom() + 3)));
    assert_eq!(render(&view), fresh);
}

#[test]
fn short_lists_never_show_the_bar() {
    let (mut view, _rx) = view_with(/*count*/ 4);
    let fresh = render(&view);
    let area = rows_area(&view);
    assert!(!view.handle_mouse(mouse(MouseEventKind::Moved, area.x + 3, area.y)));
    assert!(!click(&mut view, area.right() - 1, area.y));
    assert_eq!(render(&view), fresh);
}

#[test]
fn track_click_jumps_and_keeps_selection_visible() {
    let (mut view, mut rx) = view_with(/*count*/ 20);
    render(&view);
    drain_selection_events(&mut rx);
    let area = rows_area(&view);
    let bar = area.right() - 1;

    assert!(click(&mut view, bar, area.bottom() - 2));
    assert_eq!(view.state.scroll_top, 12);
    assert_eq!(view.state.selected_idx, Some(12));
    assert!(!view.is_complete(), "bar clicks never accept a row");
    assert_eq!(drain_selection_events(&mut rx), 1);
    assert_selection_visible(&view);
    assert_eq!(bar_symbols(&render(&view), area), "↑││││██↓");
}

#[test]
fn thumb_drag_scrolls_proportionally() {
    let (mut view, _rx) = view_with(/*count*/ 20);
    render(&view);
    let area = rows_area(&view);
    let bar = area.right() - 1;

    // Thumb is 2 rows (6 * 8 / 20) at the top of the 6-row track.
    assert!(view.handle_mouse(mouse(
        MouseEventKind::Down(MouseButton::Left),
        bar,
        area.y + 1
    )));
    // Two of four free cells → half of the 12 scrollable rows.
    assert!(view.handle_mouse(mouse(
        MouseEventKind::Drag(MouseButton::Left),
        bar,
        area.y + 3
    )));
    assert_eq!(view.state.scroll_top, 6);
    assert!(view.handle_mouse(mouse(
        MouseEventKind::Up(MouseButton::Left),
        bar,
        area.y + 3
    )));
    assert_selection_visible(&view);
}

#[test]
fn arrow_clicks_scroll_one_row() {
    let (mut view, _rx) = view_with(/*count*/ 20);
    render(&view);
    let area = rows_area(&view);
    let bar = area.right() - 1;

    assert!(click(&mut view, bar, area.bottom() - 1));
    assert_eq!(view.state.scroll_top, 1);
    assert_selection_visible(&view);
    assert!(click(&mut view, bar, area.y));
    assert_eq!(view.state.scroll_top, 0);
    assert_selection_visible(&view);
}

#[test]
fn held_arrow_repeats_on_tick_and_stops_on_release() {
    let (mut view, _rx) = view_with(/*count*/ 20);
    render(&view);
    let area = rows_area(&view);
    let bar = area.right() - 1;
    let down_arrow = area.bottom() - 1;

    assert!(view.handle_mouse(mouse(
        MouseEventKind::Down(MouseButton::Left),
        bar,
        down_arrow
    )));
    assert_eq!(view.state.scroll_top, 1);
    let delay = view.next_frame_delay().expect("repeat scheduled");
    assert!(delay <= SCROLLBAR_REPEAT_INITIAL_DELAY);

    let later = Instant::now() + Duration::from_secs(1);
    assert!(view.pre_draw_tick(later));
    assert_eq!(view.state.scroll_top, 2);
    render(&view);
    assert!(view.pre_draw_tick(later + Duration::from_secs(1)));
    assert_eq!(view.state.scroll_top, 3);
    assert_selection_visible(&view);

    assert!(view.handle_mouse(mouse(
        MouseEventKind::Up(MouseButton::Left),
        bar,
        down_arrow
    )));
    assert_eq!(view.next_frame_delay(), None);
    assert!(!view.pre_draw_tick(later + Duration::from_secs(5)));
    assert_eq!(view.state.scroll_top, 3);
}

#[test]
fn scrolling_skips_disabled_rows() {
    let (mut view, _rx) = view_with(/*count*/ 20);
    render(&view);
    let area = rows_area(&view);
    let bar = area.right() - 1;

    // Window 2..=9 pulls the selection to row 2; keep scrolling until row 9 (disabled) would
    // be the clamped target, which must be skipped.
    view.state.selected_idx = Some(0);
    view.state.scroll_top = 0;
    render(&view);
    for _ in 0..9 {
        click(&mut view, bar, area.bottom() - 1);
        render(&view);
    }
    assert_eq!(view.state.scroll_top, 9);
    assert_eq!(view.state.selected_idx, Some(10));
    assert_selection_visible(&view);
}

#[test]
fn row_hits_exclude_the_visible_bar_column() {
    let (mut view, _rx) = view_with(/*count*/ 20);
    render(&view);
    let area = rows_area(&view);
    let mut hits = vec![crate::bottom_pane::mouse_hits::RowHit {
        index: 0,
        area: Rect::new(area.x, area.y, area.width, 1),
    }];
    view.handle_mouse(mouse(MouseEventKind::Moved, area.x + 1, area.y));
    view.scrollbar.clip_row_hits(&mut hits);
    assert_eq!(hits[0].area.right(), area.right() - 1);
}

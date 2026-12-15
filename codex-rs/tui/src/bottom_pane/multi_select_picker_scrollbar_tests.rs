use std::time::Duration;
use std::time::Instant;

use crossterm::event::KeyModifiers;
use crossterm::event::MouseButton;
use crossterm::event::MouseEvent;
use crossterm::event::MouseEventKind;
use pretty_assertions::assert_eq;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use tokio::sync::mpsc::unbounded_channel;

use super::super::MultiSelectItem;
use super::super::MultiSelectPicker;
use crate::app_event::AppEvent;
use crate::app_event_sender::AppEventSender;
use crate::bottom_pane::bottom_pane_view::BottomPaneView;
use crate::render::renderable::Renderable;

const WIDTH: u16 = 60;

/// `count` items; a section break follows item `break_after`, if any.
fn picker(count: usize, break_after: Option<usize>) -> MultiSelectPicker {
    let (tx, _rx) = unbounded_channel::<AppEvent>();
    MultiSelectPicker::builder(
        "Test".to_string(),
        /*subtitle*/ None,
        AppEventSender::new(tx),
    )
    .items(
        (0..count)
            .map(|idx| MultiSelectItem {
                id: format!("item-{idx:02}"),
                name: format!("item-{idx:02}"),
                section_break_after: Some(idx) == break_after,
                ..Default::default()
            })
            .collect(),
    )
    .build()
}

fn render(picker: &MultiSelectPicker) -> Buffer {
    let area = Rect::new(0, 0, WIDTH, picker.desired_height(WIDTH));
    let mut buf = Buffer::empty(area);
    picker.render(area, &mut buf);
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

fn click(picker: &mut MultiSelectPicker, column: u16, row: u16) -> bool {
    let pressed = picker.handle_mouse(mouse(MouseEventKind::Down(MouseButton::Left), column, row));
    let released = picker.handle_mouse(mouse(MouseEventKind::Up(MouseButton::Left), column, row));
    pressed && released
}

fn rows_area(picker: &MultiSelectPicker) -> Rect {
    picker.scrollbar.rows_area().expect("rows rendered")
}

fn bar_symbols(buf: &Buffer, area: Rect) -> String {
    let x = area.right() - 1;
    (area.y..area.bottom())
        .map(|y| buf[(x, y)].symbol().to_string())
        .collect()
}

fn selected_line_visible(picker: &MultiSelectPicker) -> bool {
    let selected = picker.state.selected_idx.expect("selection");
    let name = format!("item-{:02}", picker.filtered_indices[selected]);
    let buf = render(picker);
    let area = rows_area(picker);
    (area.y..area.bottom()).any(|y| {
        let line = (area.x..area.right())
            .map(|x| buf[(x, y)].symbol())
            .collect::<String>();
        line.contains('›') && line.contains(&name)
    })
}

#[test]
fn bar_appears_on_hover_only_and_render_is_unchanged() {
    let mut picker = picker(/*count*/ 20, /*break_after*/ None);
    let fresh = render(&picker);
    let area = rows_area(&picker);
    assert_eq!(area.height, 8);

    assert!(picker.handle_mouse(mouse(MouseEventKind::Moved, area.x + 2, area.y + 1)));
    assert_eq!(bar_symbols(&render(&picker), area), "↑██││││↓");
    assert!(picker.handle_mouse(mouse(MouseEventKind::Moved, area.x + 2, area.bottom() + 4)));
    assert_eq!(render(&picker), fresh);
}

#[test]
fn track_click_jumps_and_bar_clicks_never_toggle_rows() {
    let mut picker = picker(/*count*/ 20, /*break_after*/ None);
    render(&picker);
    let area = rows_area(&picker);
    assert!(click(&mut picker, area.right() - 1, area.bottom() - 2));
    assert_eq!(picker.state.scroll_top, 12);
    assert_eq!(picker.state.selected_idx, Some(12));
    assert!(picker.items.iter().all(|item| !item.enabled));
    assert!(!picker.complete);
    assert!(selected_line_visible(&picker));
}

#[test]
fn arrows_step_over_section_breaks() {
    // Rows: items 0..=3, separator (row 4), items 4..=11 → 13 painted rows, 8 visible.
    let mut picker = picker(/*count*/ 12, /*break_after*/ Some(3));
    render(&picker);
    let area = rows_area(&picker);
    let bar = area.right() - 1;
    let mut tops = Vec::new();
    for _ in 0..6 {
        click(&mut picker, bar, area.bottom() - 1);
        render(&picker);
        tops.push(picker.state.scroll_top);
        assert!(selected_line_visible(&picker));
    }
    // Painted window starts 1,2,3 then skips the separator row; ends at the last page.
    assert_eq!(tops, vec![1, 2, 3, 4, 4, 4]);
    for _ in 0..6 {
        click(&mut picker, bar, area.y);
        render(&picker);
        assert!(selected_line_visible(&picker));
    }
    assert_eq!(picker.state.scroll_top, 0);
}

#[test]
fn held_arrow_repeats_until_release() {
    let mut picker = picker(/*count*/ 20, /*break_after*/ None);
    render(&picker);
    let area = rows_area(&picker);
    let (bar, arrow) = (area.right() - 1, area.bottom() - 1);
    assert!(picker.handle_mouse(mouse(MouseEventKind::Down(MouseButton::Left), bar, arrow)));
    assert_eq!(picker.state.scroll_top, 1);
    assert!(picker.next_frame_delay().is_some());
    assert!(picker.pre_draw_tick(Instant::now() + Duration::from_secs(1)));
    assert_eq!(picker.state.scroll_top, 2);
    assert!(picker.handle_mouse(mouse(MouseEventKind::Up(MouseButton::Left), bar, arrow)));
    assert_eq!(picker.next_frame_delay(), None);
    assert!(!picker.pre_draw_tick(Instant::now() + Duration::from_secs(5)));
    assert_eq!(picker.state.scroll_top, 2);
}

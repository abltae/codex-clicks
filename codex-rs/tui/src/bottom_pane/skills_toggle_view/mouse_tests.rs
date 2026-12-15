use crossterm::event::MouseButton;
use crossterm::event::MouseEventKind;
use pretty_assertions::assert_eq;
use ratatui::buffer::Buffer;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::mpsc::unbounded_channel;

use super::super::SkillsToggleItem;
use super::super::SkillsToggleView;
use crate::app_event::AppEvent;
use crate::app_event_sender::AppEventSender;
use crate::bottom_pane::bottom_pane_view::BottomPaneView;
use crate::bottom_pane::toggle_list_mouse::hint_segment;
use crate::bottom_pane::toggle_list_mouse::test_support::click;
use crate::bottom_pane::toggle_list_mouse::test_support::find;
use crate::bottom_pane::toggle_list_mouse::test_support::mouse;
use crate::bottom_pane::toggle_list_mouse::test_support::render_at;
use crate::keymap::ListAction;
use crate::keymap::RuntimeKeymap;
use crate::test_support::PathBufExt;
use crate::test_support::test_path_buf;

const ORIGIN_X: u16 = 2;
const ORIGIN_Y: u16 = 4;
const WIDTH: u16 = 72;

fn view(count: usize) -> (SkillsToggleView, UnboundedReceiver<AppEvent>) {
    let (tx, rx) = unbounded_channel::<AppEvent>();
    let items = (0..count)
        .map(|idx| SkillsToggleItem {
            name: format!("skill-{idx:02}"),
            skill_name: format!("skill_{idx:02}"),
            description: "Does things".to_string(),
            enabled: false,
            path: test_path_buf(&format!("/tmp/skills/skill-{idx:02}/SKILL.md"))
                .abs()
                .into(),
        })
        .collect();
    let view = SkillsToggleView::new(
        items,
        AppEventSender::new(tx),
        RuntimeKeymap::defaults().list,
    );
    (view, rx)
}

fn render(view: &SkillsToggleView) -> Buffer {
    render_at(view, (ORIGIN_X, ORIGIN_Y), WIDTH)
}

fn enabled(view: &SkillsToggleView) -> Vec<&str> {
    view.items
        .iter()
        .filter(|item| item.enabled)
        .map(|item| item.name.as_str())
        .collect()
}

fn drain(rx: &mut UnboundedReceiver<AppEvent>) -> Vec<AppEvent> {
    std::iter::from_fn(|| rx.try_recv().ok()).collect()
}

#[test]
fn click_row_toggles_skill() {
    let (mut view, mut rx) = view(/*count*/ 3);
    let buf = render(&view);

    click(&mut view, find(&buf, "skill-01"));
    assert_eq!(enabled(&view), vec!["skill-01"]);
    assert_eq!(view.state.selected_idx, Some(1));
    let events = drain(&mut rx);
    assert!(
        matches!(
            events.as_slice(),
            [AppEvent::SetSkillEnabled { enabled: true, .. }]
        ),
        "unexpected events"
    );
    assert!(!view.complete);
}

#[test]
fn drag_off_row_cancels_toggle() {
    let (mut view, mut rx) = view(/*count*/ 2);
    let buf = render(&view);
    let row = find(&buf, "skill-00");

    view.handle_mouse(mouse(MouseEventKind::Down(MouseButton::Left), row));
    view.handle_mouse(mouse(
        MouseEventKind::Drag(MouseButton::Left),
        (row.0, row.1 + 1),
    ));
    assert!(!view.handle_mouse(mouse(MouseEventKind::Up(MouseButton::Left), row)));
    assert_eq!(enabled(&view), Vec::<&str>::new());
    assert!(drain(&mut rx).is_empty());
}

#[test]
fn click_close_hint_closes() {
    let (mut view, mut rx) = view(/*count*/ 1);
    let buf = render(&view);
    let keymap = RuntimeKeymap::defaults().list;
    let close = hint_segment(keymap.primary_hint(ListAction::Cancel).unwrap(), "close");

    click(&mut view, find(&buf, &close));
    assert!(view.complete);
    assert!(matches!(
        drain(&mut rx).as_slice(),
        [AppEvent::ManageSkillsClosed]
    ));
}

#[test]
fn wheel_moves_highlight_without_wrapping() {
    let (mut view, _rx) = view(/*count*/ 10);
    let buf = render(&view);
    let over = find(&buf, "skill-02");

    assert!(view.handle_mouse(mouse(MouseEventKind::ScrollUp, over)));
    assert_eq!(view.state.selected_idx, Some(0));
    for _ in 0..15 {
        view.handle_mouse(mouse(MouseEventKind::ScrollDown, over));
    }
    assert_eq!(view.state.selected_idx, Some(9));

    // Clicking after scrolling still maps to the painted row.
    let buf = render(&view);
    click(&mut view, find(&buf, "skill-07"));
    assert_eq!(enabled(&view), vec!["skill-07"]);
}

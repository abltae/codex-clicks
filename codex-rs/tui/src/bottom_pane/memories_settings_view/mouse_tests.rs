use crossterm::event::MouseEventKind;
use pretty_assertions::assert_eq;
use ratatui::buffer::Buffer;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::mpsc::unbounded_channel;

use super::super::MemoriesSetting;
use super::super::MemoriesSettingsView;
use crate::app_event::AppEvent;
use crate::app_event_sender::AppEventSender;
use crate::bottom_pane::bottom_pane_view::BottomPaneView;
use crate::bottom_pane::toggle_list_mouse::hint_segment;
use crate::bottom_pane::toggle_list_mouse::test_support::click;
use crate::bottom_pane::toggle_list_mouse::test_support::down;
use crate::bottom_pane::toggle_list_mouse::test_support::drag;
use crate::bottom_pane::toggle_list_mouse::test_support::find;
use crate::bottom_pane::toggle_list_mouse::test_support::mouse;
use crate::bottom_pane::toggle_list_mouse::test_support::render_at;
use crate::bottom_pane::toggle_list_mouse::test_support::up;
use crate::keymap::ListAction;
use crate::keymap::RuntimeKeymap;

fn view() -> (MemoriesSettingsView, UnboundedReceiver<AppEvent>) {
    let (tx, rx) = unbounded_channel::<AppEvent>();
    let view = MemoriesSettingsView::new(
        /*use_memories*/ false,
        /*generate_memories*/ false,
        AppEventSender::new(tx),
        RuntimeKeymap::defaults().list,
    );
    (view, rx)
}

fn render(view: &MemoriesSettingsView) -> Buffer {
    render_at(view, (/*x*/ 1, /*y*/ 3), /*width*/ 90)
}

fn hint(action: ListAction, label: &str) -> String {
    let keymap = RuntimeKeymap::defaults().list;
    hint_segment(keymap.primary_hint(action).unwrap(), label)
}

fn drain(rx: &mut UnboundedReceiver<AppEvent>) -> Vec<AppEvent> {
    std::iter::from_fn(|| rx.try_recv().ok()).collect()
}

#[test]
fn click_setting_row_toggles_it() {
    let (mut view, mut rx) = view();
    let buf = render(&view);

    click(&mut view, find(&buf, "Generate memories"));
    assert!(view.current_setting(MemoriesSetting::Generate));
    assert!(!view.current_setting(MemoriesSetting::Use));
    assert_eq!(view.state.selected_idx, Some(1));
    assert!(!view.complete);
    assert!(drain(&mut rx).is_empty());
}

#[test]
fn drag_off_setting_row_does_not_toggle() {
    let (mut view, _rx) = view();
    let buf = render(&view);
    let row = find(&buf, "Use memories");

    view.handle_mouse(down(row));
    view.handle_mouse(drag((row.0 + 2, row.1)));
    assert!(!view.handle_mouse(up(row)));
    assert!(!view.current_setting(MemoriesSetting::Use));
}

#[test]
fn click_save_hint_saves_settings() {
    let (mut view, mut rx) = view();
    let buf = render(&view);
    click(&mut view, find(&buf, "Use memories"));
    let buf = render(&view);

    click(
        &mut view,
        find(&buf, &hint(ListAction::Accept, "save/select")),
    );
    assert!(view.complete);
    assert!(matches!(
        drain(&mut rx).as_slice(),
        [AppEvent::UpdateMemorySettings {
            use_memories: true,
            generate_memories: false,
        }]
    ));
}

#[test]
fn click_cancel_hint_closes_without_saving() {
    let (mut view, mut rx) = view();
    let buf = render(&view);

    click(&mut view, find(&buf, &hint(ListAction::Cancel, "cancel")));
    assert!(view.complete);
    assert!(drain(&mut rx).is_empty());
}

#[test]
fn reset_action_and_confirmation_rows_activate_on_click() {
    let (mut view, mut rx) = view();
    let buf = render(&view);

    click(&mut view, find(&buf, "Reset all memories"));
    assert!(view.reset_confirmation.is_some());
    assert!(!view.complete);

    let buf = render(&view);
    click(&mut view, find(&buf, "Go back"));
    assert!(view.reset_confirmation.is_none());

    let buf = render(&view);
    click(&mut view, find(&buf, "Reset all memories"));
    let buf = render(&view);
    // The confirmation's title also says "Reset all memories?"; click the row's description.
    click(
        &mut view,
        find(&buf, "Delete local memory files and rollout summaries"),
    );
    assert!(view.complete);
    assert!(matches!(
        drain(&mut rx).as_slice(),
        [AppEvent::ResetMemories]
    ));
}

#[test]
fn confirmation_back_hint_returns_to_settings() {
    let (mut view, _rx) = view();
    view.open_reset_confirmation();
    let buf = render(&view);

    click(&mut view, find(&buf, &hint(ListAction::Cancel, "back")));
    assert!(view.reset_confirmation.is_none());
    assert!(!view.complete);
}

#[test]
fn wheel_moves_highlight_without_wrapping() {
    let (mut view, _rx) = view();
    let buf = render(&view);
    let over = find(&buf, "Use memories");

    assert!(view.handle_mouse(mouse(MouseEventKind::ScrollUp, over)));
    assert_eq!(view.state.selected_idx, Some(0));
    for _ in 0..5 {
        view.handle_mouse(mouse(MouseEventKind::ScrollDown, over));
    }
    assert_eq!(view.state.selected_idx, Some(2));
    assert!(view.reset_confirmation.is_none());
}

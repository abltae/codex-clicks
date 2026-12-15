use codex_protocol::ThreadId;
use crossterm::event::MouseEventKind;
use pretty_assertions::assert_eq;
use ratatui::buffer::Buffer;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::mpsc::unbounded_channel;

use super::super::ExperimentalFeatureItem;
use super::super::ExperimentalFeaturesView;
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

fn feature(key: &str, name: &str, writable: bool) -> ExperimentalFeatureItem {
    ExperimentalFeatureItem {
        key: key.to_string(),
        name: name.to_string(),
        description: format!("{name} description"),
        enabled: false,
        writable,
    }
}

fn view() -> (ExperimentalFeaturesView, UnboundedReceiver<AppEvent>) {
    let (tx, rx) = unbounded_channel::<AppEvent>();
    let view = ExperimentalFeaturesView::new(
        vec![
            feature("alpha", "Alpha", /*writable*/ true),
            feature("locked", "Locked", /*writable*/ false),
            feature("gamma", "Gamma", /*writable*/ true),
        ],
        ThreadId::new(),
        /*catalog_rx*/ None,
        AppEventSender::new(tx),
        RuntimeKeymap::defaults().list,
    );
    (view, rx)
}

fn render(view: &ExperimentalFeaturesView) -> Buffer {
    render_at(view, (/*x*/ 2, /*y*/ 6), /*width*/ 80)
}

fn hint(action: ListAction, label: &str) -> String {
    let keymap = RuntimeKeymap::defaults().list;
    hint_segment(keymap.primary_hint(action).unwrap(), label)
}

fn enabled(view: &ExperimentalFeaturesView) -> Vec<&str> {
    view.features
        .iter()
        .filter(|item| item.enabled)
        .map(|item| item.key.as_str())
        .collect()
}

fn drain(rx: &mut UnboundedReceiver<AppEvent>) -> Vec<AppEvent> {
    std::iter::from_fn(|| rx.try_recv().ok()).collect()
}

#[test]
fn click_writable_row_toggles_it() {
    let (mut view, _rx) = view();
    let buf = render(&view);

    click(&mut view, find(&buf, "Gamma"));
    assert_eq!(enabled(&view), vec!["gamma"]);
    assert_eq!(view.state.selected_idx, Some(2));
    assert!(!view.complete);
}

#[test]
fn read_only_row_ignores_clicks() {
    let (mut view, _rx) = view();
    let buf = render(&view);
    let locked = find(&buf, "Locked (read-only)");

    assert!(!view.handle_mouse(down(locked)));
    assert!(!view.handle_mouse(up(locked)));
    assert_eq!(enabled(&view), Vec::<&str>::new());
    assert_eq!(view.state.selected_idx, Some(0));
}

#[test]
fn drag_off_row_cancels_toggle() {
    let (mut view, _rx) = view();
    let buf = render(&view);
    let alpha = find(&buf, "Alpha");

    view.handle_mouse(down(alpha));
    view.handle_mouse(drag((alpha.0, alpha.1 + 1)));
    view.handle_mouse(up(alpha));
    assert_eq!(enabled(&view), Vec::<&str>::new());
}

#[test]
fn click_save_hint_saves_changes() {
    let (mut view, mut rx) = view();
    let buf = render(&view);
    click(&mut view, find(&buf, "Alpha"));
    let buf = render(&view);

    click(&mut view, find(&buf, &hint(ListAction::Accept, "save")));
    let events = drain(&mut rx);
    let [AppEvent::SaveExperimentalFeatures { updates, .. }] = events.as_slice() else {
        panic!("expected one save event");
    };
    assert_eq!(updates, &vec![("alpha".to_string(), true)]);
}

#[test]
fn click_cancel_hint_closes() {
    let (mut view, mut rx) = view();
    let buf = render(&view);

    click(&mut view, find(&buf, &hint(ListAction::Cancel, "cancel")));
    assert!(view.complete);
    assert!(drain(&mut rx).is_empty());
}

#[test]
fn wheel_moves_highlight_without_wrapping() {
    let (mut view, _rx) = view();
    let buf = render(&view);
    let over = find(&buf, "Alpha");

    assert!(view.handle_mouse(mouse(MouseEventKind::ScrollUp, over)));
    assert_eq!(view.state.selected_idx, Some(0));
    for _ in 0..5 {
        view.handle_mouse(mouse(MouseEventKind::ScrollDown, over));
    }
    assert_eq!(view.state.selected_idx, Some(2));
}

use std::sync::Arc;
use std::sync::Mutex;

use crossterm::event::KeyCode;
use crossterm::event::KeyEvent;
use crossterm::event::KeyModifiers;
use crossterm::event::MouseButton;
use crossterm::event::MouseEvent;
use crossterm::event::MouseEventKind;
use pretty_assertions::assert_eq;
use ratatui::buffer::Buffer;
use tokio::sync::mpsc::unbounded_channel;

use super::super::MultiSelectItem;
use super::super::MultiSelectPicker;
use super::super::SECTION_BREAK_ROW;
use crate::app_event::AppEvent;
use crate::app_event_sender::AppEventSender;
use crate::bottom_pane::bottom_pane_view::BottomPaneView;
use crate::bottom_pane::toggle_list_mouse::hint_segment;
use crate::bottom_pane::toggle_list_mouse::test_support::click;
use crate::bottom_pane::toggle_list_mouse::test_support::find;
use crate::bottom_pane::toggle_list_mouse::test_support::mouse;
use crate::bottom_pane::toggle_list_mouse::test_support::render_at;
use crate::key_hint::KeyBinding;
use crate::keymap::ListAction;
use crate::keymap::RuntimeKeymap;

type Confirmed = Arc<Mutex<Option<Vec<String>>>>;
type Cancelled = Arc<Mutex<bool>>;

const ORIGIN_X: u16 = 3;
const ORIGIN_Y: u16 = 5;
const WIDTH: u16 = 60;

fn item(id: &str, section_break_after: bool) -> MultiSelectItem {
    MultiSelectItem {
        id: id.to_string(),
        name: id.to_string(),
        section_break_after,
        ..Default::default()
    }
}

fn picker(items: Vec<MultiSelectItem>) -> (MultiSelectPicker, Confirmed, Cancelled) {
    let (tx, _rx) = unbounded_channel::<AppEvent>();
    let confirmed: Confirmed = Arc::default();
    let cancelled: Cancelled = Arc::default();
    let confirmed_cb = Arc::clone(&confirmed);
    let cancelled_cb = Arc::clone(&cancelled);
    let picker = MultiSelectPicker::builder(
        "Pick".to_string(),
        /*subtitle*/ None,
        AppEventSender::new(tx),
    )
    .items(items)
    .on_confirm(move |ids, _tx| {
        *confirmed_cb.lock().unwrap() = Some(ids.to_vec());
    })
    .on_cancel(move |_tx| {
        *cancelled_cb.lock().unwrap() = true;
    })
    .build();
    (picker, confirmed, cancelled)
}

fn render(picker: &MultiSelectPicker) -> Buffer {
    render_at(picker, (ORIGIN_X, ORIGIN_Y), WIDTH)
}

fn enabled(picker: &MultiSelectPicker) -> Vec<&str> {
    picker
        .items
        .iter()
        .filter(|item| item.enabled)
        .map(|item| item.id.as_str())
        .collect()
}

fn accept_hint(label: &str) -> String {
    let keymap = RuntimeKeymap::defaults().list;
    hint_segment(keymap.primary_hint(ListAction::Accept).unwrap(), label)
}

fn cancel_hint(label: &str) -> String {
    let keymap = RuntimeKeymap::defaults().list;
    hint_segment(keymap.primary_hint(ListAction::Cancel).unwrap(), label)
}

#[test]
fn click_row_toggles_item_and_focuses_it() {
    let (mut picker, confirmed, _) = picker(vec![
        item("alpha", /*section_break_after*/ false),
        item("beta", /*section_break_after*/ false),
    ]);
    let buf = render(&picker);
    let beta = find(&buf, "beta");

    click(&mut picker, beta);
    assert_eq!(enabled(&picker), vec!["beta"]);
    assert_eq!(picker.state.selected_idx, Some(1));
    assert!(!picker.complete);
    assert_eq!(*confirmed.lock().unwrap(), None);

    let buf = render(&picker);
    // Anywhere on the row counts, not just the label.
    let (_, row) = find(&buf, "beta");
    click(&mut picker, (ORIGIN_X + WIDTH - 1, row));
    assert_eq!(enabled(&picker), Vec::<&str>::new());
}

#[test]
fn click_save_hint_confirms_like_enter() {
    let (mut picker, confirmed, cancelled) = picker(vec![
        item("alpha", /*section_break_after*/ false),
        item("beta", /*section_break_after*/ false),
    ]);
    let buf = render(&picker);
    click(&mut picker, find(&buf, "alpha"));
    let buf = render(&picker);

    let save = find(&buf, &accept_hint("save"));
    click(&mut picker, save);
    assert!(picker.complete);
    assert_eq!(*confirmed.lock().unwrap(), Some(vec!["alpha".to_string()]));
    assert!(!*cancelled.lock().unwrap());
}

#[test]
fn click_cancel_hint_cancels_like_esc() {
    let (mut picker, confirmed, cancelled) =
        picker(vec![item("alpha", /*section_break_after*/ false)]);
    let buf = render(&picker);

    click(&mut picker, find(&buf, &cancel_hint("cancel")));
    assert!(picker.complete);
    assert!(*cancelled.lock().unwrap());
    assert_eq!(*confirmed.lock().unwrap(), None);
}

#[test]
fn save_click_respects_required_selection() {
    let (tx, _rx) = unbounded_channel::<AppEvent>();
    let mut picker = MultiSelectPicker::builder(
        "Pick".to_string(),
        /*subtitle*/ None,
        AppEventSender::new(tx),
    )
    .items(vec![item("alpha", /*section_break_after*/ false)])
    .require_selection()
    .build();
    let buf = render(&picker);
    click(&mut picker, find(&buf, &accept_hint("save")));
    assert!(!picker.complete);
}

#[test]
fn dragging_off_cancels_the_click() {
    let (mut picker, _, _) = picker(vec![
        item("alpha", /*section_break_after*/ false),
        item("beta", /*section_break_after*/ false),
    ]);
    let buf = render(&picker);
    let alpha = find(&buf, "alpha");
    let save = find(&buf, &accept_hint("save"));

    assert!(picker.handle_mouse(mouse(MouseEventKind::Down(MouseButton::Left), alpha)));
    picker.handle_mouse(mouse(
        MouseEventKind::Drag(MouseButton::Left),
        (alpha.0 + 1, alpha.1),
    ));
    assert!(!picker.handle_mouse(mouse(MouseEventKind::Up(MouseButton::Left), alpha)));
    assert_eq!(enabled(&picker), Vec::<&str>::new());

    // Press on a row, release on the save hint: neither fires.
    picker.handle_mouse(mouse(MouseEventKind::Down(MouseButton::Left), alpha));
    picker.handle_mouse(mouse(MouseEventKind::Up(MouseButton::Left), save));
    assert_eq!(enabled(&picker), Vec::<&str>::new());
    assert!(!picker.complete);
}

#[test]
fn modified_clicks_are_ignored() {
    let (mut picker, _, _) = picker(vec![item("alpha", /*section_break_after*/ false)]);
    let buf = render(&picker);
    let alpha = find(&buf, "alpha");
    for kind in [
        MouseEventKind::Down(MouseButton::Left),
        MouseEventKind::Up(MouseButton::Left),
    ] {
        picker.handle_mouse(MouseEvent {
            kind,
            column: alpha.0,
            row: alpha.1,
            modifiers: KeyModifiers::SHIFT,
        });
    }
    assert_eq!(enabled(&picker), Vec::<&str>::new());
}

#[test]
fn section_divider_ignores_clicks() {
    let (mut picker, _, _) = picker(vec![
        item("alpha", /*section_break_after*/ true),
        item("beta", /*section_break_after*/ false),
    ]);
    let buf = render(&picker);
    let divider = find(&buf, SECTION_BREAK_ROW.trim_start());

    assert!(!picker.handle_mouse(mouse(MouseEventKind::Down(MouseButton::Left), divider)));
    assert!(!picker.handle_mouse(mouse(MouseEventKind::Up(MouseButton::Left), divider)));
    assert_eq!(enabled(&picker), Vec::<&str>::new());
    assert_eq!(picker.state.selected_idx, Some(0));

    // The row after the divider still maps to its own item.
    click(&mut picker, find(&buf, "beta"));
    assert_eq!(enabled(&picker), vec!["beta"]);
    assert_eq!(picker.state.selected_idx, Some(1));
}

#[test]
fn clicks_map_to_items_when_scrolled() {
    let (mut picker, _, _) = picker(
        (0..12)
            .map(|idx| {
                item(
                    &format!("field-{idx:02}"),
                    /*section_break_after*/ false,
                )
            })
            .collect(),
    );
    picker.handle_key_event(KeyEvent::from(KeyCode::End));
    let buf = render(&picker);

    click(&mut picker, find(&buf, "field-05"));
    assert_eq!(enabled(&picker), vec!["field-05"]);
    assert_eq!(picker.state.selected_idx, Some(5));
}

#[test]
fn clicks_map_to_items_when_filtered() {
    let (mut picker, _, _) = picker(vec![
        item("alpha", /*section_break_after*/ false),
        item("beta", /*section_break_after*/ false),
    ]);
    picker.handle_key_event(KeyEvent::new(KeyCode::Char('b'), KeyModifiers::NONE));
    let buf = render(&picker);

    click(&mut picker, find(&buf, "beta"));
    assert_eq!(enabled(&picker), vec!["beta"]);
}

#[test]
fn click_action_row_activates_it_with_accept_key() {
    let activated: Arc<Mutex<Option<KeyBinding>>> = Arc::default();
    let activated_cb = Arc::clone(&activated);
    let (mut picker, confirmed, _) = picker(vec![
        MultiSelectItem {
            name: "Choose a provider".to_string(),
            orderable: false,
            section_break_after: true,
            on_activate: Some(Box::new(move |_tx, key| {
                *activated_cb.lock().unwrap() = Some(key);
            })),
            ..Default::default()
        },
        item("alpha", /*section_break_after*/ false),
    ]);
    let buf = render(&picker);
    let alpha = find(&buf, "alpha");
    click(&mut picker, alpha);
    let buf = render(&picker);

    click(&mut picker, find(&buf, "Choose a provider"));
    assert_eq!(
        *activated.lock().unwrap(),
        Some(KeyBinding::new(KeyCode::Enter, KeyModifiers::NONE))
    );
    assert_eq!(picker.state.selected_idx, Some(0));
    assert!(!picker.complete);
    assert_eq!(*confirmed.lock().unwrap(), None);

    // With the action row focused, the footer reads `enter select`, which also activates it.
    *activated.lock().unwrap() = None;
    let buf = render(&picker);
    click(&mut picker, find(&buf, &accept_hint("select")));
    assert!(activated.lock().unwrap().is_some());
}

#[test]
fn wheel_moves_highlight_by_one_without_wrapping() {
    let (mut picker, _, _) = picker(
        (0..12)
            .map(|idx| {
                item(
                    &format!("field-{idx:02}"),
                    /*section_break_after*/ false,
                )
            })
            .collect(),
    );
    let buf = render(&picker);
    let over_list = find(&buf, "field-03");
    let outside = (ORIGIN_X, ORIGIN_Y);

    assert!(picker.handle_mouse(mouse(MouseEventKind::ScrollUp, over_list)));
    assert_eq!(picker.state.selected_idx, Some(0));

    assert!(picker.handle_mouse(mouse(MouseEventKind::ScrollDown, over_list)));
    assert_eq!(picker.state.selected_idx, Some(1));

    assert!(!picker.handle_mouse(mouse(MouseEventKind::ScrollDown, outside)));
    assert_eq!(picker.state.selected_idx, Some(1));

    for _ in 0..20 {
        picker.handle_mouse(mouse(MouseEventKind::ScrollDown, over_list));
    }
    assert_eq!(picker.state.selected_idx, Some(11));
    assert!(render_contains(&picker, "› [ ] field-11"));
    assert_eq!(enabled(&picker), Vec::<&str>::new());
}

fn render_contains(picker: &MultiSelectPicker, needle: &str) -> bool {
    let buf = render(picker);
    let area = buf.area;
    (area.top()..area.bottom()).any(|y| {
        (area.left()..area.right())
            .map(|x| buf[(x, y)].symbol())
            .collect::<String>()
            .contains(needle)
    })
}

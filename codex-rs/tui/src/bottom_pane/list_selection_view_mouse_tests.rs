//! Pointer behavior of `ListSelectionView`: clicks accept like Enter, wheel moves selection.

use super::super::SelectionItem;
use super::super::SelectionViewParams;
use super::*;
use crate::app_event::AppEvent;
use crate::app_event_sender::AppEventSender;
use crate::bottom_pane::bottom_pane_view::BottomPaneView;
use crate::bottom_pane::bottom_pane_view::ViewCompletion;
use crate::render::renderable::Renderable;
use crossterm::event::KeyModifiers;
use pretty_assertions::assert_eq;
use ratatui::buffer::Buffer;
use std::sync::Arc;
use std::sync::Mutex;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::mpsc::unbounded_channel;

const AREA: Rect = Rect {
    x: 3,
    y: 5,
    width: 60,
    height: 14,
};

fn item(name: &str) -> SelectionItem {
    let model = name.to_string();
    SelectionItem {
        name: name.to_string(),
        dismiss_on_select: true,
        actions: vec![Box::new(move |tx| {
            tx.send(AppEvent::UpdateModel(model.clone()))
        })],
        ..Default::default()
    }
}

fn view_with(params: SelectionViewParams) -> (ListSelectionView, UnboundedReceiver<AppEvent>) {
    let (tx, rx) = unbounded_channel();
    let view = ListSelectionView::new(
        params,
        AppEventSender::new(tx),
        crate::keymap::RuntimeKeymap::defaults().list,
    );
    (view, rx)
}

fn view(items: Vec<SelectionItem>) -> (ListSelectionView, UnboundedReceiver<AppEvent>) {
    view_with(SelectionViewParams {
        title: Some("Pick one".into()),
        items,
        ..Default::default()
    })
}

fn render(view: &ListSelectionView) -> Buffer {
    let mut buf = Buffer::empty(AREA);
    view.render(AREA, &mut buf);
    buf
}

/// Screen cell of the first occurrence of `text`.
fn cell_of(buf: &Buffer, text: &str) -> (u16, u16) {
    let area = buf.area;
    for row in area.top()..area.bottom() {
        for column in area.left()..area.right() {
            let rest: String = (column..area.right())
                .map(|column| buf[(column, row)].symbol())
                .collect();
            if rest.starts_with(text) {
                return (column, row);
            }
        }
    }
    panic!("{text:?} not rendered");
}

fn mouse(kind: MouseEventKind, (column, row): (u16, u16)) -> MouseEvent {
    MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    }
}

fn press(at: (u16, u16)) -> MouseEvent {
    mouse(MouseEventKind::Down(MouseButton::Left), at)
}

fn release(at: (u16, u16)) -> MouseEvent {
    mouse(MouseEventKind::Up(MouseButton::Left), at)
}

fn models(rx: &mut UnboundedReceiver<AppEvent>) -> Vec<String> {
    std::iter::from_fn(|| rx.try_recv().ok())
        .filter_map(|event| match event {
            AppEvent::UpdateModel(model) => Some(model),
            _ => None,
        })
        .collect()
}

#[test]
fn mouse_footer_select_and_back_reuse_picker_keys() {
    let (mut view, mut rx) = view_with(SelectionViewParams {
        items: vec![item("First")],
        footer_hint: Some(crate::bottom_pane::popup_consts::standard_popup_hint_line()),
        ..Default::default()
    });
    let buf = render(&view);
    let accept = cell_of(&buf, "confirm");
    assert!(
        view.footer_hover_area(Position::new(accept.0, accept.1))
            .is_some()
    );
    assert!(view.handle_mouse(press(accept)));
    assert!(view.handle_mouse(release(accept)));
    assert_eq!(models(&mut rx), vec!["First"]);

    let (mut view, mut rx) = view_with(SelectionViewParams {
        items: vec![item("First")],
        footer_hint: Some(crate::bottom_pane::popup_consts::standard_popup_hint_line()),
        ..Default::default()
    });
    let back = cell_of(&render(&view), "go back");
    assert!(view.handle_mouse(press(back)));
    assert!(view.handle_mouse(release(back)));
    assert!(view.is_complete());
    assert!(models(&mut rx).is_empty());
}

#[test]
fn click_selects_then_accepts_like_enter() {
    let changes = Arc::new(Mutex::new(Vec::new()));
    let recorded = changes.clone();
    let (mut view, mut rx) = view_with(SelectionViewParams {
        title: Some("Pick one".into()),
        items: vec![item("Alpha"), item("Beta"), item("Gamma")],
        on_selection_changed: Some(Box::new(move |idx, _tx: &_| {
            recorded.lock().unwrap().push(idx);
        })),
        ..Default::default()
    });
    let beta = cell_of(&render(&view), "Beta");
    changes.lock().unwrap().clear();

    assert!(view.handle_mouse(press(beta)));
    assert_eq!(view.selected_actual_idx(), Some(1));
    assert_eq!(*changes.lock().unwrap(), vec![1]);
    assert!(models(&mut rx).is_empty(), "a press alone must not accept");
    assert!(!view.is_complete());

    render(&view);
    assert!(view.handle_mouse(release(beta)));
    assert_eq!(models(&mut rx), vec!["Beta".to_string()]);
    assert_eq!(view.completion(), Some(ViewCompletion::Accepted));
}

#[test]
fn click_on_disabled_row_is_ignored() {
    let mut disabled = item("Beta");
    disabled.is_disabled = true;
    let (mut view, mut rx) = view(vec![item("Alpha"), disabled, item("Gamma")]);
    let beta = cell_of(&render(&view), "Beta");

    assert!(!view.handle_mouse(press(beta)));
    assert!(!view.handle_mouse(release(beta)));
    assert_eq!(view.selected_actual_idx(), Some(0));
    assert!(models(&mut rx).is_empty());
    assert!(!view.is_complete());
}

#[test]
fn mouse_click_accepts_after_moving_within_the_row() {
    let (mut view, mut rx) = view(vec![item("Alpha"), item("Beta")]);
    let beta = cell_of(&render(&view), "Beta");
    let adjacent = (beta.0 + 1, beta.1);

    assert!(view.handle_mouse(press(beta)));
    render(&view);
    assert!(view.handle_mouse(mouse(MouseEventKind::Drag(MouseButton::Left), adjacent)));
    assert!(view.handle_mouse(release(adjacent)));
    assert_eq!(models(&mut rx), vec!["Beta".to_string()]);
}

#[test]
fn mouse_click_does_not_accept_a_row_that_moved_away() {
    let (mut view, mut rx) = view(vec![item("Alpha"), item("Beta")]);
    let beta = cell_of(&render(&view), "Beta");
    assert!(view.handle_mouse(press(beta)));

    let moved = Rect {
        y: AREA.y + 1,
        ..AREA
    };
    view.render(moved, &mut Buffer::empty(moved));
    assert!(view.handle_mouse(release(beta)));
    assert!(models(&mut rx).is_empty());
    assert!(!view.is_complete());
}

#[test]
fn dragging_off_the_row_cancels_the_click() {
    let (mut view, mut rx) = view(vec![item("Alpha"), item("Beta")]);
    let buf = render(&view);
    let beta = cell_of(&buf, "Beta");
    let alpha = cell_of(&buf, "Alpha");

    assert!(view.handle_mouse(press(beta)));
    view.handle_mouse(mouse(MouseEventKind::Drag(MouseButton::Left), alpha));
    view.handle_mouse(release(beta));
    assert_eq!(
        view.selected_actual_idx(),
        Some(1),
        "the press still selects"
    );
    assert!(models(&mut rx).is_empty());
    assert!(!view.is_complete());
}

#[test]
fn release_without_press_is_ignored() {
    // A click whose press opened this view (e.g. /model -> reasoning effort) must not
    // accept the row that happens to sit under the release.
    let (mut view, mut rx) = view(vec![item("Alpha"), item("Beta")]);
    let beta = cell_of(&render(&view), "Beta");

    assert!(!view.handle_mouse(release(beta)));
    assert_eq!(view.selected_actual_idx(), Some(0));
    assert!(models(&mut rx).is_empty());
    assert!(!view.is_complete());
}

#[test]
fn modified_and_unrendered_clicks_are_ignored() {
    let (mut rendered, mut rx) = view(vec![item("Alpha"), item("Beta")]);
    let beta = cell_of(&render(&rendered), "Beta");
    let mut modified = press(beta);
    modified.modifiers = KeyModifiers::CONTROL;
    assert!(!rendered.handle_mouse(modified));
    assert!(!rendered.handle_mouse(release(beta)));

    let (mut unrendered, _unrendered_rx) = view(vec![item("Alpha"), item("Beta")]);
    assert!(!unrendered.handle_mouse(press(beta)), "nothing painted yet");
    assert!(!unrendered.handle_mouse(release(beta)));
    assert!(models(&mut rx).is_empty());
}

#[test]
fn click_maps_filtered_rows_to_items() {
    let searchable = |name: &str| SelectionItem {
        search_value: Some(name.to_string()),
        ..item(name)
    };
    let (mut view, mut rx) = view_with(SelectionViewParams {
        is_searchable: true,
        items: vec![searchable("Alpha"), searchable("Beta"), searchable("Gamma")],
        ..Default::default()
    });
    view.set_search_query("mm".into());
    let gamma = cell_of(&render(&view), "Gamma");

    assert!(view.handle_mouse(press(gamma)));
    assert!(view.handle_mouse(release(gamma)));
    assert_eq!(models(&mut rx), vec!["Gamma".to_string()]);
}

#[test]
fn click_toggles_checkbox_rows_through_accept() {
    let toggled = Arc::new(Mutex::new(Vec::new()));
    let recorded = toggled.clone();
    let (mut view, _rx) = view(vec![SelectionItem {
        name: "Notify".into(),
        checkbox_toggle: true,
        toggle: Some(super::super::SelectionToggle {
            is_on: false,
            action: Box::new(move |on, _tx| recorded.lock().unwrap().push(on)),
        }),
        ..Default::default()
    }]);
    let row = cell_of(&render(&view), "Notify");

    view.handle_mouse(press(row));
    view.handle_mouse(release(row));
    assert_eq!(*toggled.lock().unwrap(), vec![true]);
    assert!(!view.is_complete());
}

#[test]
fn wheel_moves_selection_one_row_without_wrapping() {
    let changes = Arc::new(Mutex::new(Vec::new()));
    let recorded = changes.clone();
    let mut disabled = item("Gamma");
    disabled.is_disabled = true;
    let (mut view, mut rx) = view_with(SelectionViewParams {
        title: Some("Pick one".into()),
        items: vec![item("Alpha"), item("Beta"), disabled, item("Delta")],
        on_selection_changed: Some(Box::new(move |idx, _tx: &_| {
            recorded.lock().unwrap().push(idx);
        })),
        ..Default::default()
    });
    let alpha = cell_of(&render(&view), "Alpha");
    let wheel = |kind| mouse(kind, alpha);
    changes.lock().unwrap().clear();

    assert!(view.handle_mouse(wheel(MouseEventKind::ScrollUp)));
    assert_eq!(view.selected_actual_idx(), Some(0), "no wrap at the top");
    for expected in [1, 3, 3] {
        assert!(view.handle_mouse(wheel(MouseEventKind::ScrollDown)));
        assert_eq!(view.selected_actual_idx(), Some(expected));
    }
    assert!(view.handle_mouse(wheel(MouseEventKind::ScrollUp)));
    assert_eq!(
        view.selected_actual_idx(),
        Some(1),
        "disabled rows are skipped"
    );
    assert_eq!(*changes.lock().unwrap(), vec![1, 3, 1]);

    let title = cell_of(&render(&view), "Pick one");
    let outside = mouse(MouseEventKind::ScrollDown, title);
    assert!(!view.handle_mouse(outside));
    assert_eq!(view.selected_actual_idx(), Some(1));
    assert!(models(&mut rx).is_empty());
}

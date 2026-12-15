//! `↑ N more` / `↓ N more` rows in `ListSelectionView`: rendering and click-to-jump.

use super::*;
use crate::app_event::AppEvent;
use crossterm::event::KeyModifiers;
use crossterm::event::MouseButton;
use crossterm::event::MouseEvent;
use crossterm::event::MouseEventKind;
use pretty_assertions::assert_eq;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::mpsc::unbounded_channel;

const AREA: Rect = Rect::new(
    /*x*/ 2, /*y*/ 3, /*width*/ 40, /*height*/ 12,
);

fn view(
    count: usize,
    row_display: SelectionRowDisplay,
) -> (ListSelectionView, UnboundedReceiver<AppEvent>) {
    let (tx, rx) = unbounded_channel();
    let items = (0..count)
        .map(|idx| SelectionItem {
            name: format!("Item {idx}"),
            // The first and last items are disabled: jumps land on the nearest enabled one.
            is_disabled: idx == 0 || idx + 1 == count,
            dismiss_on_select: true,
            actions: vec![Box::new(move |tx: &AppEventSender| {
                tx.send(AppEvent::UpdateModel(format!("accepted {idx}")))
            })],
            ..Default::default()
        })
        .collect();
    let view = ListSelectionView::new(
        SelectionViewParams {
            title: Some("Pick".into()),
            items,
            row_display,
            ..Default::default()
        },
        AppEventSender::new(tx),
        crate::keymap::RuntimeKeymap::defaults().list,
    );
    (view, rx)
}

fn render(view: &ListSelectionView) -> Buffer {
    let mut buf = Buffer::empty(AREA);
    view.render(AREA, &mut buf);
    buf
}

fn find(buf: &Buffer, needle: &str) -> Option<(u16, u16)> {
    (AREA.y..AREA.bottom()).find_map(|y| {
        let line: String = (AREA.x..AREA.right())
            .map(|x| buf[(x, y)].symbol())
            .collect();
        line.find(needle)
            .map(|byte| (AREA.x + line[..byte].chars().count() as u16, y))
    })
}

fn lines(buf: &Buffer) -> String {
    (AREA.y..AREA.bottom())
        .map(|y| {
            (AREA.x..AREA.right())
                .map(|x| buf[(x, y)].symbol())
                .collect::<String>()
                .trim_end()
                .to_string()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn mouse(kind: MouseEventKind, (column, row): (u16, u16), modifiers: KeyModifiers) -> MouseEvent {
    MouseEvent {
        kind,
        column,
        row,
        modifiers,
    }
}

fn click(view: &mut ListSelectionView, at: (u16, u16)) -> bool {
    let down = view.handle_mouse(mouse(
        MouseEventKind::Down(MouseButton::Left),
        at,
        KeyModifiers::NONE,
    ));
    let up = view.handle_mouse(mouse(
        MouseEventKind::Up(MouseButton::Left),
        at,
        KeyModifiers::NONE,
    ));
    down && up
}

#[test]
fn renders_counts_in_overflow_spacer_rows() {
    let (mut view, _rx) = view(/*count*/ 20, SelectionRowDisplay::Wrapped);
    let first = lines(&render(&view));
    for _ in 0..10 {
        view.handle_key_event(KeyCode::Down.into());
    }
    let middle = lines(&render(&view));
    insta::assert_snapshot!(format!("top:\n{first}\n\nmiddle:\n{middle}"), @"
    top:
      Pick


          Item 0
    › 1. Item 1
      2. Item 2
      3. Item 3
      4. Item 4
      5. Item 5
      6. Item 6
      7. Item 7
    ↓ 12 more

    middle:
      Pick

    ↑ 4 more
      4. Item 4
      5. Item 5
      6. Item 6
      7. Item 7
      8. Item 8
      9. Item 9
          Item 10
    ›     Item 11
    ↓ 8 more
    ");
}

#[test]
fn clicking_indicators_jumps_without_accepting() {
    for row_display in [
        SelectionRowDisplay::Wrapped,
        SelectionRowDisplay::SingleLine,
    ] {
        let (mut view, mut rx) = view(/*count*/ 20, row_display);
        assert_eq!(view.selected_actual_idx(), Some(1));

        let below = find(&render(&view), "↓ ").expect("below indicator");
        assert!(click(&mut view, below));
        // Item 19 is disabled, so the jump stops on the last enabled item.
        assert_eq!(view.selected_actual_idx(), Some(18));

        let buf = render(&view);
        assert_eq!(find(&buf, "↓ "), None);
        let item = find(&buf, "Item 18").expect("selected row");
        assert_eq!(buf[(AREA.x, item.1)].symbol(), "›");
        let above = find(&buf, "↑ ").expect("above indicator");
        assert!(click(&mut view, above));
        assert_eq!(view.selected_actual_idx(), Some(1));
        assert_eq!(find(&render(&view), "↑ "), None);

        assert_eq!(view.completion, None);
        assert!(rx.try_recv().is_err(), "nothing should be accepted");
    }
}

#[test]
fn modified_or_dragged_clicks_do_not_jump() {
    let (mut view, _rx) = view(/*count*/ 20, SelectionRowDisplay::Wrapped);
    let below = find(&render(&view), "↓ ").expect("below indicator");

    for modifiers in [
        KeyModifiers::SHIFT,
        KeyModifiers::CONTROL,
        KeyModifiers::ALT,
    ] {
        assert!(!view.handle_mouse(mouse(
            MouseEventKind::Down(MouseButton::Left),
            below,
            modifiers
        )));
        assert!(!view.handle_mouse(mouse(
            MouseEventKind::Up(MouseButton::Left),
            below,
            modifiers
        )));
    }
    assert!(view.handle_mouse(mouse(
        MouseEventKind::Down(MouseButton::Left),
        below,
        KeyModifiers::NONE,
    )));
    view.handle_mouse(mouse(
        MouseEventKind::Drag(MouseButton::Left),
        (below.0, below.1 - 1),
        KeyModifiers::NONE,
    ));
    view.handle_mouse(mouse(
        MouseEventKind::Up(MouseButton::Left),
        below,
        KeyModifiers::NONE,
    ));
    assert_eq!(view.selected_actual_idx(), Some(1));
}

#[test]
fn short_lists_have_no_indicators_to_click() {
    let (mut view, _rx) = view(/*count*/ 4, SelectionRowDisplay::Wrapped);
    let buf = render(&view);
    assert!(!lines(&buf).contains("more"), "{}", lines(&buf));
    // Clicking the empty spacer row below the list does nothing.
    let last_row = find(&buf, "Item 3").expect("last row");
    assert!(!click(&mut view, (AREA.x, last_row.1 + 1)));
    assert_eq!(view.selected_actual_idx(), Some(1));
}

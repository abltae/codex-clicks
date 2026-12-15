//! `↑ N more` / `↓ N more` rows in `MultiSelectPicker`: rendering and click-to-jump.

use super::*;
use crate::app_event::AppEvent;
use crossterm::event::MouseButton;
use crossterm::event::MouseEvent;
use crossterm::event::MouseEventKind;
use pretty_assertions::assert_eq;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::mpsc::unbounded_channel;

const WIDTH: u16 = 40;

fn picker(count: usize) -> (MultiSelectPicker, UnboundedReceiver<AppEvent>) {
    let (tx, rx) = unbounded_channel();
    let picker = MultiSelectPicker::builder(
        "Fields".to_string(),
        /*subtitle*/ None,
        AppEventSender::new(tx),
    )
    .items(
        (0..count)
            .map(|idx| MultiSelectItem {
                id: format!("field-{idx}"),
                name: format!("Field {idx}"),
                enabled: idx == 0,
                // Section breaks are decoration and never count as hidden rows.
                section_break_after: idx == 0,
                ..Default::default()
            })
            .collect(),
    )
    .on_change(|_, tx| tx.send(AppEvent::UpdateModel("changed".into())))
    .on_confirm(|_, tx| tx.send(AppEvent::UpdateModel("confirmed".into())))
    .build();
    (picker, rx)
}

fn area(picker: &MultiSelectPicker) -> Rect {
    Rect::new(
        /*x*/ 1,
        /*y*/ 2,
        WIDTH,
        picker.desired_height(WIDTH),
    )
}

fn render(picker: &MultiSelectPicker) -> Buffer {
    let area = area(picker);
    let mut buf = Buffer::empty(area);
    picker.render(area, &mut buf);
    buf
}

fn lines(buf: &Buffer) -> Vec<String> {
    let area = buf.area;
    (area.y..area.bottom())
        .map(|y| {
            (area.x..area.right())
                .map(|x| buf[(x, y)].symbol())
                .collect::<String>()
                .trim_end()
                .to_string()
        })
        .collect()
}

fn find(buf: &Buffer, needle: &str) -> Option<(u16, u16)> {
    lines(buf).iter().enumerate().find_map(|(row, line)| {
        line.find(needle).map(|byte| {
            (
                buf.area.x + line[..byte].chars().count() as u16,
                buf.area.y + row as u16,
            )
        })
    })
}

fn click(picker: &mut MultiSelectPicker, (column, row): (u16, u16)) -> bool {
    [
        MouseEventKind::Down(MouseButton::Left),
        MouseEventKind::Up(MouseButton::Left),
    ]
    .into_iter()
    .map(|kind| {
        picker.handle_mouse(MouseEvent {
            kind,
            column,
            row,
            modifiers: crossterm::event::KeyModifiers::NONE,
        })
    })
    .fold(true, |all, consumed| all && consumed)
}

#[test]
fn renders_counts_without_section_breaks() {
    let (mut picker, _rx) = picker(/*count*/ 12);
    let top = render(&picker);
    assert!(
        lines(&top).iter().any(|line| line == "↓ 5 more"),
        "{:#?}",
        lines(&top)
    );
    assert_eq!(find(&top, "↑ "), None);

    picker.handle_key_event(KeyCode::End.into());
    let bottom = render(&picker);
    // Field 0 and Field 1..=3 are hidden; the section break under Field 0 is not counted.
    assert!(
        lines(&bottom).iter().any(|line| line == "↑ 4 more"),
        "{:#?}",
        lines(&bottom)
    );
    assert_eq!(find(&bottom, "↓ "), None);
}

#[test]
fn clicking_indicators_jumps_without_toggling_or_confirming() {
    let (mut picker, mut rx) = picker(/*count*/ 12);
    assert_eq!(picker.state.selected_idx, Some(0));

    let below = find(&render(&picker), "↓ ").expect("below indicator");
    assert!(click(&mut picker, below));
    assert_eq!(picker.state.selected_idx, Some(11));
    let buf = render(&picker);
    assert!(
        lines(&buf)
            .iter()
            .any(|line| line.starts_with("› [ ] Field 11"))
    );

    let above = find(&buf, "↑ ").expect("above indicator");
    assert!(click(&mut picker, above));
    assert_eq!(picker.state.selected_idx, Some(0));
    assert_eq!(find(&render(&picker), "↑ "), None);

    assert!(!picker.complete);
    assert_eq!(
        picker
            .items
            .iter()
            .map(|item| item.enabled)
            .collect::<Vec<_>>(),
        (0..12).map(|idx| idx == 0).collect::<Vec<_>>()
    );
    assert!(
        rx.try_recv().is_err(),
        "nothing should be toggled or confirmed"
    );
}

#[test]
fn rows_that_fit_show_no_indicators() {
    let (mut picker, _rx) = picker(/*count*/ 3);
    let buf = render(&picker);
    assert!(
        !lines(&buf).iter().any(|line| line.contains("more")),
        "{:#?}",
        lines(&buf)
    );
    let last = find(&buf, "Field 2").expect("last row");
    assert!(!click(&mut picker, (buf.area.x, last.1 + 1)));
    assert_eq!(picker.state.selected_idx, Some(0));
}

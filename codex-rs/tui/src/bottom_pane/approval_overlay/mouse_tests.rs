//! Clicking an approval option is the same as pressing Enter on it.

use super::*;
use crate::keymap::RuntimeKeymap;
use crossterm::event::KeyModifiers;
use crossterm::event::MouseButton;
use crossterm::event::MouseEvent;
use crossterm::event::MouseEventKind;
use pretty_assertions::assert_eq;

fn click(view: &mut ApprovalOverlay, area: Rect, text: &str, jitter: u16) -> bool {
    let mut buf = Buffer::empty(area);
    view.render(area, &mut buf);
    let (column, row) = (area.top()..area.bottom())
        .flat_map(|row| (area.left()..area.right()).map(move |column| (column, row)))
        .find(|&(column, row)| {
            (column..area.right())
                .map(|column| buf[(column, row)].symbol())
                .collect::<String>()
                .starts_with(text)
        })
        .unwrap_or_else(|| panic!("{text:?} not rendered"));
    let event = |kind, column| MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    };
    let pressed = view.handle_mouse(event(MouseEventKind::Down(MouseButton::Left), column));
    view.render(area, &mut buf);
    if jitter > 0 {
        assert!(view.handle_mouse(event(
            MouseEventKind::Drag(MouseButton::Left),
            column + jitter
        )));
    }
    pressed
        && view.handle_mouse(event(
            MouseEventKind::Up(MouseButton::Left),
            column + jitter,
        ))
}

#[test]
fn mouse_clicking_an_option_submits_its_decision() {
    assert_decline_click(/*jitter*/ 0);
}

#[test]
fn mouse_approval_click_tolerates_a_drag_within_the_option() {
    assert_decline_click(/*jitter*/ 1);
}

fn assert_decline_click(jitter: u16) {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let keymap = RuntimeKeymap::defaults();
    let mut view = ApprovalOverlay::new(
        ApprovalRequest::Exec(ExecApprovalRequest {
            kind: Default::default(),
            thread_id: ThreadId::new(),
            thread_label: None,
            id: "click".to_string(),
            environment_id: None,
            command: vec!["echo".to_string(), "hi".to_string()],
            reason: None,
            available_decisions: vec![
                CommandExecutionApprovalDecision::Accept,
                CommandExecutionApprovalDecision::Cancel,
            ],
            network_approval_context: None,
            additional_permissions: None,
        }),
        AppEventSender::new(tx),
        Features::with_defaults(),
        keymap.approval,
        keymap.list,
    );
    let width = 80;
    let area = Rect::new(
        /*x*/ 2,
        /*y*/ 4,
        width,
        view.desired_height(width),
    );

    // The second option declines; clicking it must not approve the command.
    assert!(click(&mut view, area, "No, and tell Codex", jitter));
    assert!(view.is_complete());
    let decision = std::iter::from_fn(|| rx.try_recv().ok()).find_map(|event| match event {
        AppEvent::SubmitThreadOp {
            op: Op::ExecApproval { decision, .. },
            ..
        } => Some(decision),
        _ => None,
    });
    assert_eq!(decision, Some(CommandExecutionApprovalDecision::Cancel));
}

use codex_app_server_protocol::RequestId;
use codex_app_server_protocol::ToolRequestUserInputOption;
use codex_app_server_protocol::ToolRequestUserInputQuestion;
use codex_protocol::ThreadId;
use crossterm::event::KeyCode;
use crossterm::event::KeyEvent;
use crossterm::event::MouseEventKind;
use pretty_assertions::assert_eq;
use ratatui::buffer::Buffer;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::mpsc::unbounded_channel;

use super::super::Focus;
use super::super::RequestUserInputOverlay;
use super::super::UserInputRequest;
use crate::app_command::AppCommand;
use crate::app_event::AppEvent;
use crate::app_event_sender::AppEventSender;
use crate::bottom_pane::bottom_pane_view::BottomPaneView;
use crate::bottom_pane::toggle_list_mouse::test_support::click;
use crate::bottom_pane::toggle_list_mouse::test_support::down;
use crate::bottom_pane::toggle_list_mouse::test_support::drag;
use crate::bottom_pane::toggle_list_mouse::test_support::find;
use crate::bottom_pane::toggle_list_mouse::test_support::mouse;
use crate::bottom_pane::toggle_list_mouse::test_support::render_at;
use crate::bottom_pane::toggle_list_mouse::test_support::up;

fn question(id: &str, is_other: bool) -> ToolRequestUserInputQuestion {
    ToolRequestUserInputQuestion {
        id: id.to_string(),
        header: format!("Header {id}"),
        question: "Choose an option.".to_string(),
        is_other,
        is_secret: false,
        options: Some(
            (1..=3)
                .map(|n| ToolRequestUserInputOption {
                    label: format!("Option {n}"),
                    description: format!("Choice {n}."),
                })
                .collect(),
        ),
    }
}

fn overlay(
    questions: Vec<ToolRequestUserInputQuestion>,
) -> (RequestUserInputOverlay, UnboundedReceiver<AppEvent>) {
    let (tx, rx) = unbounded_channel::<AppEvent>();
    let overlay = RequestUserInputOverlay::new(
        UserInputRequest {
            request_id: RequestId::String("turn-1".to_string()),
            thread_id: ThreadId::from_string("00000000-0000-0000-0000-000000000001").unwrap(),
            questions,
            is_blocking: true,
        },
        AppEventSender::new(tx),
        /*has_input_focus*/ true,
        /*enhanced_keys_supported*/ false,
        /*disable_paste_burst*/ false,
    );
    (overlay, rx)
}

fn render(overlay: &RequestUserInputOverlay) -> Buffer {
    render_at(overlay, (/*x*/ 1, /*y*/ 4), /*width*/ 80)
}

fn submitted_answer(rx: &mut UnboundedReceiver<AppEvent>, id: &str) -> Vec<String> {
    let events: Vec<AppEvent> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
    for event in events {
        if let AppEvent::SubmitThreadOp {
            op: AppCommand::UserInputAnswer { response, .. },
            ..
        } = event
        {
            return response.answers[id].answers.clone();
        }
    }
    panic!("no answer submitted");
}

fn selected(overlay: &RequestUserInputOverlay) -> Option<usize> {
    overlay
        .current_answer()
        .and_then(|answer| answer.options_state.selected_idx)
}

#[test]
fn click_option_selects_and_submits_like_enter() {
    let (mut overlay, mut rx) = overlay(vec![question("q1", /*is_other*/ false)]);
    let buf = render(&overlay);

    click(&mut overlay, find(&buf, "Option 2"));
    assert_eq!(
        submitted_answer(&mut rx, "q1"),
        vec!["Option 2".to_string()]
    );
    assert!(overlay.done);
}

#[test]
fn click_option_advances_to_next_question() {
    let (mut overlay, _rx) = overlay(vec![
        question("q1", /*is_other*/ false),
        question("q2", /*is_other*/ false),
    ]);
    let buf = render(&overlay);

    click(&mut overlay, find(&buf, "Option 3"));
    assert_eq!(overlay.current_index(), 1);
    assert_eq!(overlay.answers[0].options_state.selected_idx, Some(2));
    assert!(overlay.answers[0].answer_committed);
}

#[test]
fn click_none_of_the_above_focuses_notes() {
    let (mut overlay, _rx) = overlay(vec![question("q1", /*is_other*/ true)]);
    let buf = render(&overlay);

    click(&mut overlay, find(&buf, super::super::OTHER_OPTION_LABEL));
    assert_eq!(overlay.focus, Focus::Notes);
    assert_eq!(selected(&overlay), Some(3));
    assert!(!overlay.done);
}

#[test]
fn click_visible_notes_input_focuses_it() {
    let (mut overlay, _rx) = overlay(vec![question("q1", /*is_other*/ false)]);
    overlay.current_answer_mut().unwrap().notes_visible = true;
    let _ = render(&overlay);
    let notes = overlay.pointer.hint_area();
    assert!(notes.height > 0, "notes input should be painted");

    click(&mut overlay, (notes.x + 1, notes.y));
    assert_eq!(overlay.focus, Focus::Notes);
}

#[test]
fn mouse_click_option_tolerates_motion_within_the_option() {
    let (mut overlay, mut rx) = overlay(vec![question("q1", /*is_other*/ false)]);
    let buf = render(&overlay);
    let option = find(&buf, "Option 2");
    let adjacent = (option.0 + 1, option.1);

    assert!(overlay.handle_mouse(down(option)));
    assert!(overlay.handle_mouse(drag(adjacent)));
    assert!(overlay.handle_mouse(up(adjacent)));
    assert_eq!(
        submitted_answer(&mut rx, "q1"),
        vec!["Option 2".to_string()]
    );
}

#[test]
fn drag_off_option_cancels_click() {
    let (mut overlay, mut rx) = overlay(vec![question("q1", /*is_other*/ false)]);
    let buf = render(&overlay);
    let option = find(&buf, "Option 2");

    overlay.handle_mouse(down(option));
    overlay.handle_mouse(drag((option.0, option.1 + 1)));
    assert!(overlay.handle_mouse(up(option)));
    assert!(!overlay.done);
    assert!(rx.try_recv().is_err());
    assert_eq!(selected(&overlay), Some(0));
}

#[test]
fn wheel_moves_option_highlight_without_wrapping() {
    let (mut overlay, mut rx) = overlay(vec![question("q1", /*is_other*/ false)]);
    let buf = render(&overlay);
    let over = find(&buf, "Option 1");

    assert!(overlay.handle_mouse(mouse(MouseEventKind::ScrollUp, over)));
    assert_eq!(selected(&overlay), Some(0));
    for _ in 0..5 {
        overlay.handle_mouse(mouse(MouseEventKind::ScrollDown, over));
    }
    assert_eq!(selected(&overlay), Some(2));
    assert!(!overlay.done);
    assert!(rx.try_recv().is_err());
}

#[test]
fn unanswered_confirmation_rows_are_clickable() {
    let (mut overlay, mut rx) = overlay(vec![
        question("q1", /*is_other*/ false),
        question("q2", /*is_other*/ false),
    ]);
    // Skip the first question, then answer the last one to open the confirmation.
    overlay.handle_key_event(KeyEvent::from(KeyCode::PageDown));
    let buf = render(&overlay);
    click(&mut overlay, find(&buf, "Option 1"));
    assert!(overlay.confirm_unanswered_active());

    let buf = render(&overlay);
    click(
        &mut overlay,
        find(&buf, super::super::UNANSWERED_CONFIRM_GO_BACK),
    );
    assert!(!overlay.confirm_unanswered_active());
    assert_eq!(overlay.current_index(), 0);

    overlay.handle_key_event(KeyEvent::from(KeyCode::PageDown));
    overlay.handle_key_event(KeyEvent::from(KeyCode::Enter));
    assert!(overlay.confirm_unanswered_active());
    let buf = render(&overlay);
    click(
        &mut overlay,
        find(&buf, super::super::UNANSWERED_CONFIRM_SUBMIT),
    );
    assert_eq!(
        submitted_answer(&mut rx, "q2"),
        vec!["Option 1".to_string()]
    );
}

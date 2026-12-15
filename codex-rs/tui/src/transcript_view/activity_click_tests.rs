//! Plain clicks on an expandable activity's rows toggle it; drags, modifiers and guarded modes
//! leave disclosure alone.

use super::*;
use crate::exec_cell::CommandOutput;
use crate::exec_cell::ExecCall;
use crate::exec_cell::ExecCell;
use crate::history_cell::PlainHistoryCell;
use codex_app_server_protocol::CommandExecutionSource;
use crossterm::event::KeyModifiers;
use pretty_assertions::assert_eq;
use unicode_width::UnicodeWidthStr;

const AREA: Rect = Rect {
    x: 0,
    y: 0,
    width: 60,
    height: 40,
};

fn exec(id: &str, lines: usize, source: CommandExecutionSource) -> ExecCell {
    let output = (1..=lines)
        .map(|line| format!("out {line}"))
        .collect::<Vec<_>>()
        .join("\n");
    ExecCell::new(
        ExecCall {
            call_id: id.to_owned(),
            command: vec!["seq".to_owned(), lines.to_string()],
            parsed: Vec::new(),
            output: Some(CommandOutput::new(/*exit_code*/ 0, output)),
            source,
            start_time: None,
            duration: None,
            interaction_input: None,
        },
        /*animations_enabled*/ false,
    )
}

fn render(view: &mut TranscriptView, cells: &[Arc<dyn HistoryCell>]) -> String {
    let mut buffer = Buffer::empty(AREA);
    view.render(AREA, &mut buffer, cells);
    crate::transcript_view::tests::text(&buffer)
}

fn row_of(painted: &str, needle: &str) -> u16 {
    painted
        .lines()
        .position(|line| line.contains(needle))
        .unwrap_or_else(|| panic!("{needle:?} in\n{painted}")) as u16
}

fn event(kind: MouseEventKind, column: u16, row: u16, modifiers: KeyModifiers) -> MouseEvent {
    MouseEvent {
        kind,
        column,
        row,
        modifiers,
    }
}

fn click_with(
    view: &mut TranscriptView,
    cells: &[Arc<dyn HistoryCell>],
    column: u16,
    row: u16,
    modifiers: KeyModifiers,
) {
    for kind in [
        MouseEventKind::Down(MouseButton::Left),
        MouseEventKind::Up(MouseButton::Left),
    ] {
        view.handle_mouse(event(kind, column, row, modifiers), cells);
    }
}

fn click(view: &mut TranscriptView, cells: &[Arc<dyn HistoryCell>], column: u16, row: u16) {
    click_with(view, cells, column, row, KeyModifiers::NONE);
}

fn expanded(view: &TranscriptView, id: &str) -> bool {
    view.disclosure.is_expanded(&[format!("exec:{id}")])
}

fn tool_transcript() -> (TranscriptView, Vec<Arc<dyn HistoryCell>>, String) {
    let cells: Vec<Arc<dyn HistoryCell>> = vec![
        Arc::new(PlainHistoryCell::new(vec!["plain words".into()])),
        Arc::new(exec(
            "tool",
            /*lines*/ 20,
            CommandExecutionSource::Agent,
        )),
    ];
    let mut view = TranscriptView::default();
    let painted = render(&mut view, &cells);
    (view, cells, painted)
}

#[test]
fn clicking_a_collapsed_tool_result_expands_it_and_clicking_again_collapses_it() {
    let (mut view, cells, painted) = tool_transcript();
    assert!(painted.contains("+ "), "{painted}");
    assert!(!painted.contains("out 10"), "{painted}");
    let row = row_of(&painted, "out 1");
    click(&mut view, &cells, /*column*/ 20, row);
    assert!(expanded(&view, "tool"));
    let painted = render(&mut view, &cells);
    assert!(painted.contains("out 10"), "{painted}");
    // The command header is part of the same activity.
    let header = row_of(&painted, "seq 20");
    click(&mut view, &cells, /*column*/ 4, header);
    assert!(!expanded(&view, "tool"));
    assert!(!render(&mut view, &cells).contains("out 10"));
}

#[test]
fn mouse_clicks_disabled_does_not_expand_activity_body() {
    let (mut view, cells, painted) = tool_transcript();
    view.mouse_clicks_enabled = false;
    let row = row_of(&painted, "out 1");
    assert!(!view.is_disclosure_target(ScreenPosition::new(20, row)));
    click(&mut view, &cells, /*column*/ 20, row);
    assert!(!expanded(&view, "tool"));
}

#[test]
fn rapid_clicks_each_toggle_instead_of_selecting_a_word() {
    let (mut view, cells, painted) = tool_transcript();
    let row = row_of(&painted, "seq 20");
    click(&mut view, &cells, /*column*/ 4, row);
    render(&mut view, &cells);
    click(&mut view, &cells, /*column*/ 4, row);
    assert!(!expanded(&view, "tool"));
    assert!(!view.has_selection_range());
}

#[test]
fn dragging_from_a_tool_result_selects_text_without_toggling() {
    let (mut view, cells, painted) = tool_transcript();
    let row = row_of(&painted, "seq 20");
    let line = painted.lines().nth(row.into()).unwrap();
    let column = line[..line.find("seq").unwrap()].width() as u16;
    view.handle_mouse(
        event(
            MouseEventKind::Down(MouseButton::Left),
            column,
            row,
            KeyModifiers::NONE,
        ),
        &cells,
    );
    view.handle_mouse(
        event(
            MouseEventKind::Drag(MouseButton::Left),
            column + 3,
            row,
            KeyModifiers::NONE,
        ),
        &cells,
    );
    view.handle_mouse(
        event(
            MouseEventKind::Up(MouseButton::Left),
            column + 3,
            row,
            KeyModifiers::NONE,
        ),
        &cells,
    );
    assert!(!expanded(&view, "tool"));
    assert_eq!(view.selected_text(&cells).as_deref(), Some("seq"));

    // Dragging away and back to the pressed cell is still a selection gesture.
    let (mut view, cells, _) = tool_transcript();
    for (kind, column) in [
        (MouseEventKind::Down(MouseButton::Left), column),
        (MouseEventKind::Drag(MouseButton::Left), column + 3),
        (MouseEventKind::Drag(MouseButton::Left), column),
        (MouseEventKind::Up(MouseButton::Left), column),
    ] {
        view.handle_mouse(event(kind, column, row, KeyModifiers::NONE), &cells);
    }
    assert!(!expanded(&view, "tool"));
}

#[test]
fn content_with_nothing_more_to_show_is_not_clickable() {
    let cells: Vec<Arc<dyn HistoryCell>> = vec![
        Arc::new(PlainHistoryCell::new(vec!["plain words".into()])),
        Arc::new(exec(
            "short",
            /*lines*/ 2,
            CommandExecutionSource::Agent,
        )),
    ];
    let mut view = TranscriptView::default();
    let painted = render(&mut view, &cells);
    assert!(!painted.contains("+ "), "{painted}");
    for needle in ["plain words", "seq 2", "out 2"] {
        let row = row_of(&painted, needle);
        assert!(!view.is_disclosure_target(ScreenPosition::new(4, row)));
        click(&mut view, &cells, /*column*/ 4, row);
        render(&mut view, &cells);
    }
    assert!(view.disclosure.expanded.is_empty());
    assert!(!view.is_activity_focused());

    // Neighbouring prose and the blank spacer above an activity do not toggle it either.
    let (mut view, cells, painted) = tool_transcript();
    let header = row_of(&painted, "seq 20");
    for row in [row_of(&painted, "plain words"), header - 1] {
        click(&mut view, &cells, /*column*/ 4, row);
        render(&mut view, &cells);
    }
    assert!(!expanded(&view, "tool"));
    assert!(view.is_disclosure_target(ScreenPosition::new(4, header)));
}

#[test]
fn modifier_clicks_do_not_toggle() {
    let (mut view, cells, painted) = tool_transcript();
    let row = row_of(&painted, "seq 20");
    for modifiers in [
        KeyModifiers::CONTROL,
        KeyModifiers::SUPER,
        KeyModifiers::SHIFT,
        KeyModifiers::ALT,
    ] {
        click_with(&mut view, &cells, /*column*/ 4, row, modifiers);
        render(&mut view, &cells);
        assert!(!expanded(&view, "tool"), "{modifiers:?}");
    }
}

#[test]
fn guarded_modes_do_not_toggle() {
    let (mut view, cells, _) = tool_transcript();
    view.set_presentation(/*detailed*/ true, HistoryRenderMode::Rich);
    let painted = render(&mut view, &cells);
    click(
        &mut view,
        &cells,
        /*column*/ 4,
        row_of(&painted, "out 1"),
    );
    assert!(!expanded(&view, "tool"));

    let (mut view, cells, _) = tool_transcript();
    view.set_presentation(/*detailed*/ false, HistoryRenderMode::Raw);
    let painted = render(&mut view, &cells);
    click(
        &mut view,
        &cells,
        /*column*/ 4,
        row_of(&painted, "out 1"),
    );
    assert!(!expanded(&view, "tool"));

    let (mut view, cells, painted) = tool_transcript();
    view.begin_search();
    assert!(view.is_search_editing());
    click(
        &mut view,
        &cells,
        /*column*/ 4,
        row_of(&painted, "seq 20"),
    );
    assert!(!expanded(&view, "tool"));

    let (mut view, cells, painted) = tool_transcript();
    assert!(view.begin_select_mode(&cells));
    click(
        &mut view,
        &cells,
        /*column*/ 4,
        row_of(&painted, "seq 20"),
    );
    assert!(!expanded(&view, "tool"));
}

#[test]
fn control_click_still_toggles_on_press_and_its_release_does_not_toggle_again() {
    let (mut view, cells, painted) = tool_transcript();
    let row = row_of(&painted, "+ ");
    let column = painted.lines().nth(row.into()).unwrap().find('+').unwrap() as u16;
    assert!(view.is_disclosure_target(ScreenPosition::new(column, row)));
    view.handle_mouse(
        event(
            MouseEventKind::Down(MouseButton::Left),
            column,
            row,
            KeyModifiers::NONE,
        ),
        &cells,
    );
    assert!(expanded(&view, "tool"));
    view.handle_mouse(
        event(
            MouseEventKind::Up(MouseButton::Left),
            column,
            row,
            KeyModifiers::NONE,
        ),
        &cells,
    );
    assert!(expanded(&view, "tool"));
}

#[test]
fn user_shell_output_is_clickable() {
    let cells: Vec<Arc<dyn HistoryCell>> = vec![Arc::new(exec(
        "shell",
        /*lines*/ 120,
        CommandExecutionSource::UserShell,
    ))];
    let mut view = TranscriptView::default();
    let painted = render(&mut view, &cells);
    assert!(!painted.contains("out 60"), "{painted}");
    click(
        &mut view,
        &cells,
        /*column*/ 4,
        row_of(&painted, "out 1"),
    );
    assert!(expanded(&view, "shell"));
}

#[test]
fn live_activity_rows_are_clickable_but_its_auxiliary_output_is_not() {
    let tool = exec("live", /*lines*/ 20, CommandExecutionSource::Agent);
    let cells: Vec<Arc<dyn HistoryCell>> = Vec::new();
    let mut view = TranscriptView::default();
    let sync = |view: &mut TranscriptView| {
        let expanded = view.sync_live_activity(&cells, tool.activity_ids());
        view.sync_live_activity_tail(AREA.width, /*key*/ None, expanded, |width| {
            ActivityTranscriptLines::from_cell(
                Some(&tool as &dyn HistoryCell),
                HistoryRenderMode::Rich,
                width,
                expanded,
                vec![HyperlinkLine::from("streamed answer")],
            )
        });
        render(view, &cells)
    };
    let painted = sync(&mut view);
    click(
        &mut view,
        &cells,
        /*column*/ 4,
        row_of(&painted, "streamed answer"),
    );
    assert!(!expanded(&view, "live"));
    click(
        &mut view,
        &cells,
        /*column*/ 4,
        row_of(&painted, "seq 20"),
    );
    assert!(expanded(&view, "live"));
    assert!(sync(&mut view).contains("out 10"));
}

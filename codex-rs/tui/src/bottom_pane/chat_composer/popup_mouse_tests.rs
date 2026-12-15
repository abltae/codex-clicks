//! Clicking, hovering and scrolling the composer's suggestion popups.

use super::super::tests::new_test_composer;
use super::super::tests::test_plugin_summary;
use super::super::tests::test_skill_metadata;
use super::*;
use crate::render::renderable::Renderable;
use codex_file_search::FileMatch;
use crossterm::event::MouseEventKind::Down;
use crossterm::event::MouseEventKind::Drag;
use crossterm::event::MouseEventKind::Moved;
use crossterm::event::MouseEventKind::ScrollDown;
use crossterm::event::MouseEventKind::ScrollUp;
use crossterm::event::MouseEventKind::Up;
use pretty_assertions::assert_eq;
use ratatui::buffer::Buffer;
use std::path::PathBuf;

const LEFT: MouseButton = MouseButton::Left;

fn area() -> Rect {
    Rect::new(
        /*x*/ 0, /*y*/ 0, /*width*/ 80, /*height*/ 24,
    )
}

fn event(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
    MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    }
}

/// Mirror app routing: prepare, refresh the frame, then dispatch.
fn send(composer: &mut ChatComposer, kind: MouseEventKind, column: u16, row: u16) -> bool {
    let event = event(kind, column, row);
    assert!(composer.prepare_mouse(event));
    composer.render(area(), &mut Buffer::empty(area()));
    composer.handle_mouse(event)
}

fn click(composer: &mut ChatComposer, (column, row): (u16, u16)) {
    assert!(send(composer, Down(LEFT), column, row));
    assert!(send(composer, Up(LEFT), column, row));
}

/// Screen cell where `needle` is painted, one character per cell.
fn find(composer: &ChatComposer, needle: &str) -> (u16, u16) {
    let mut buf = Buffer::empty(area());
    composer.render(area(), &mut buf);
    let needle: Vec<char> = needle.chars().collect();
    for y in 0..buf.area.height {
        let line: Vec<char> = (0..buf.area.width)
            .map(|x| buf[(x, y)].symbol().chars().next().unwrap_or(' '))
            .collect();
        if let Some(x) = line
            .windows(needle.len())
            .position(|window| window == needle)
        {
            return (x as u16, y);
        }
    }
    panic!("{needle:?} is not painted:\n{buf:?}");
}

fn selected(composer: &ChatComposer) -> Option<usize> {
    composer
        .popups
        .active
        .rows()
        .and_then(PopupRows::selected_row)
}

fn file_match(path: &str) -> FileMatch {
    FileMatch {
        score: 1,
        path: PathBuf::from(path),
        match_type: codex_file_search::MatchType::File,
        root: PathBuf::from("/tmp"),
        indices: None,
    }
}

fn open_file_popup(composer: &mut ChatComposer) {
    composer.insert_str("see @ma");
    composer.on_file_search_result(
        "ma".to_string(),
        vec![file_match("src/main.rs"), file_match("src/map.rs")],
    );
    assert!(matches!(composer.popups.active, ActivePopup::File(_)));
}

/// Clicking a row must leave the composer exactly as Down then the accept key would.
fn assert_click_matches_keyboard(
    setup: impl Fn(&mut ChatComposer),
    label: &str,
    accept: KeyCode,
) -> Option<InputResult> {
    let (mut keyboard, _keyboard_rx) = new_test_composer();
    setup(&mut keyboard);
    keyboard.handle_key_event(KeyCode::Down.into());
    let expected = keyboard.handle_key_event(accept.into()).0;

    let (mut composer, _rx) = new_test_composer();
    setup(&mut composer);
    let target = find(&composer, label);
    click(&mut composer, target);
    let result = composer.take_popup_input_result();
    assert_eq!(result.as_ref(), Some(&expected));
    assert_eq!(composer.current_text(), keyboard.current_text());
    assert_eq!(composer.popup_active(), keyboard.popup_active());
    result
}

#[test]
fn clicking_a_command_runs_it_like_enter() {
    let setup = |composer: &mut ChatComposer| {
        composer.set_disable_paste_burst(/*disabled*/ true);
        composer.insert_str("/");
        assert!(matches!(composer.popups.active, ActivePopup::Command(_)));
    };
    let (mut probe, _rx) = new_test_composer();
    setup(&mut probe);
    let ActivePopup::Command(popup) = &probe.popups.active else {
        unreachable!()
    };
    let second = popup.filtered_items()[1].command().to_string();
    let result = assert_click_matches_keyboard(setup, &format!("/{second} "), KeyCode::Enter);
    assert!(
        matches!(result, Some(InputResult::Command(cmd)) if cmd.command() == second),
        "{result:?}"
    );
}

#[test]
fn clicking_an_argument_completes_it_like_tab() {
    let setup = |composer: &mut ChatComposer| {
        composer.set_disable_paste_burst(/*disabled*/ true);
        composer.draft.textarea.set_text_clearing_elements("/raw ");
        composer.draft.textarea.set_cursor(/*pos*/ 5);
        composer.sync_popups();
        assert!(matches!(composer.popups.active, ActivePopup::Argument(_)));
    };
    assert_click_matches_keyboard(setup, "off", KeyCode::Tab);
    let (mut composer, _rx) = new_test_composer();
    setup(&mut composer);
    let off = find(&composer, "off");
    click(&mut composer, off);
    assert_eq!(composer.current_text(), "/raw off");
}

#[test]
fn clicking_a_file_inserts_it_like_tab() {
    assert_click_matches_keyboard(open_file_popup, "src/map.rs", KeyCode::Tab);
    let (mut composer, _rx) = new_test_composer();
    open_file_popup(&mut composer);
    let file = find(&composer, "src/map.rs");
    click(&mut composer, file);
    assert_eq!(composer.current_text(), "see src/map.rs ");
}

#[test]
fn clicking_a_skill_inserts_it_like_tab() {
    let setup = |composer: &mut ChatComposer| {
        composer.set_skill_mentions(Some(vec![
            test_skill_metadata("alpha"),
            test_skill_metadata("beta"),
        ]));
        composer.insert_str("$");
        assert!(matches!(composer.popups.active, ActivePopup::Skill(_)));
    };
    let (mut probe, _rx) = new_test_composer();
    setup(&mut probe);
    probe.handle_key_event(KeyCode::Down.into());
    let ActivePopup::Skill(popup) = &probe.popups.active else {
        unreachable!()
    };
    let second = popup.selected_mention().unwrap().display_name.clone();
    assert_click_matches_keyboard(setup, &second, KeyCode::Tab);
}

#[test]
fn clicking_a_unified_mention_inserts_it_like_tab() {
    let setup = |composer: &mut ChatComposer| {
        composer.set_mentions_v2_enabled(/*enabled*/ true);
        composer.set_plugin_mentions(Some(vec![
            test_plugin_summary("alpha", "First plugin."),
            test_plugin_summary("bravo", "Second plugin."),
        ]));
        composer.insert_str("@");
        assert!(matches!(composer.popups.active, ActivePopup::MentionV2(_)));
    };
    let (mut probe, _rx) = new_test_composer();
    setup(&mut probe);
    assert!(probe.popups.active.rows().unwrap().row_count() >= 2);
    let second = if find(&probe, "alpha").1 < find(&probe, "bravo").1 {
        "bravo"
    } else {
        "alpha"
    };
    assert_click_matches_keyboard(setup, second, KeyCode::Tab);
}

#[test]
fn hover_moves_the_highlight_without_accepting() {
    let (mut composer, _rx) = new_test_composer();
    open_file_popup(&mut composer);
    assert_eq!(selected(&composer), Some(0));
    let (column, row) = find(&composer, "src/map.rs");
    assert!(send(&mut composer, Moved, column, row));
    assert_eq!(selected(&composer), Some(1));
    // Moving within the same row changes nothing and lets the event continue.
    assert!(!send(&mut composer, Moved, column + 1, row));
    // Leaving the popup keeps the highlight.
    let popup = composer.popups.pointer.area.get();
    assert!(!send(&mut composer, Moved, column, popup.bottom()));
    assert_eq!(selected(&composer), Some(1));
    assert_eq!(composer.current_text(), "see @ma");
    assert_eq!(composer.take_popup_input_result(), None);
}

#[test]
fn wheel_moves_the_highlight_one_row_without_wrapping() {
    let (mut composer, _rx) = new_test_composer();
    open_file_popup(&mut composer);
    let (column, row) = find(&composer, "src/main.rs");
    assert!(send(&mut composer, ScrollUp, column, row));
    assert_eq!(selected(&composer), Some(0));
    assert!(send(&mut composer, ScrollDown, column, row));
    assert_eq!(selected(&composer), Some(1));
    assert!(send(&mut composer, ScrollDown, column, row));
    assert_eq!(selected(&composer), Some(1));
    assert!(send(&mut composer, ScrollUp, column, row));
    assert_eq!(selected(&composer), Some(0));
    assert_eq!(composer.current_text(), "see @ma");
}

#[test]
fn dragging_off_a_row_cancels_the_click() {
    let (mut composer, _rx) = new_test_composer();
    open_file_popup(&mut composer);
    let (column, row) = find(&composer, "src/map.rs");
    let (_, first_row) = find(&composer, "src/main.rs");
    assert!(send(&mut composer, Down(LEFT), column, row));
    assert_eq!(selected(&composer), Some(1));
    assert!(send(&mut composer, Drag(LEFT), column, first_row));
    assert!(send(&mut composer, Up(LEFT), column, first_row));
    assert_eq!(composer.take_popup_input_result(), None);
    assert_eq!(composer.current_text(), "see @ma");
    assert!(matches!(composer.popups.active, ActivePopup::File(_)));
    assert_eq!(composer.draft.textarea.mouse_selection_range(), None);
}

#[test]
fn mouse_clicks_disabled_leaves_only_wheel_navigation_in_popup() {
    let (mut composer, _rx) = new_test_composer();
    open_file_popup(&mut composer);
    let (column, row) = find(&composer, "src/map.rs");
    let before = selected(&composer);
    composer.set_popup_mouse_clicks_enabled(false);
    send(&mut composer, Moved, column, row);
    send(&mut composer, Down(LEFT), column, row);
    send(&mut composer, Up(LEFT), column, row);
    assert_eq!(selected(&composer), before);
    assert_eq!(composer.take_popup_input_result(), None);
    assert!(send(&mut composer, ScrollDown, column, row));
    assert_eq!(selected(&composer), Some(1));
}

#[test]
fn clicks_outside_the_popup_still_position_the_cursor() {
    let (mut composer, _rx) = new_test_composer();
    open_file_popup(&mut composer);
    let (column, row) = find(&composer, "see @ma");
    assert_eq!(composer.draft.textarea.cursor(), "see @ma".len());
    click(&mut composer, (column + 1, row));
    assert_eq!(composer.draft.textarea.cursor(), 1);
    assert_eq!(composer.take_popup_input_result(), None);
    assert_eq!(composer.current_text(), "see @ma");
}

#[test]
fn disabled_commands_ignore_pointer_input() {
    let (mut composer, _rx) = new_test_composer();
    composer.set_side_conversation_active(/*active*/ true);
    composer.set_disable_paste_burst(/*disabled*/ true);
    composer.insert_str("/resu");
    let ActivePopup::Command(popup) = &composer.popups.active else {
        panic!("expected the command popup");
    };
    assert_eq!(popup.selected_item(), None);
    let (column, row) = find(&composer, "/resume");
    assert!(!send(&mut composer, Moved, column, row));
    click(&mut composer, (column, row));
    assert_eq!(composer.take_popup_input_result(), None);
    assert_eq!(composer.current_text(), "/resu");
}

#[test]
fn popup_rows_match_painted_labels() {
    let (mut composer, _rx) = new_test_composer();
    open_file_popup(&mut composer);
    let (_, painted_row) = find(&composer, "src/map.rs");
    let popup_area = composer.popups.pointer.area.get();
    let ActivePopup::File(popup) = &composer.popups.active else {
        unreachable!()
    };
    let hits = popup.row_hits(popup_area);
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[1].area.y, painted_row);
}

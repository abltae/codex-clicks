//! Pointer interactions with the configuration panel: tabs, rows, wheel, and drag-off.

use super::super::ConfigEditor;
use super::super::ConfigPanelStatus;
use super::super::ConfigPreference;
use super::super::ConfigToggle;
use super::*;
use crate::app_event::AppEvent;
use crate::app_event_sender::AppEventSender;
use crate::keymap::RuntimeKeymap;
use crate::render::renderable::Renderable;
use codex_config::types::Tui;
use crossterm::event::KeyEvent;
use crossterm::event::KeyModifiers;
use crossterm::event::MouseButton;
use crossterm::event::MouseEventKind;
use pretty_assertions::assert_eq;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::mpsc::unbounded_channel;

const STATUS: ConfigPanelStatus = ConfigPanelStatus {
    transcript_mode: crate::transcript_mode::TranscriptMode::Owned,
    copy_on_select: true,
    right_click_paste: Ok(false),
    custom_notification_filters: false,
    reasoning_summary: Ok(None),
};

fn panel() -> (ConfigPanel, UnboundedReceiver<AppEvent>) {
    let (tx, rx) = unbounded_channel();
    (
        ConfigPanel::new(
            &Tui::default(),
            AppEventSender::new(tx),
            RuntimeKeymap::defaults().list,
            STATUS,
        ),
        rx,
    )
}

fn render(panel: &ConfigPanel) -> Buffer {
    let area = Rect::new(
        /*x*/ 2,
        /*y*/ 4,
        /*width*/ 140,
        panel.desired_height(/*width*/ 140),
    );
    let mut buf = Buffer::empty(area);
    panel.render(area, &mut buf);
    buf
}

fn find(buf: &Buffer, needle: &str) -> (u16, u16) {
    let area = buf.area;
    (area.top()..area.bottom())
        .find_map(|y| {
            let line = (area.left()..area.right())
                .map(|x| buf[(x, y)].symbol())
                .collect::<String>();
            line.find(needle)
                .map(|col| (area.x + line[..col].chars().count() as u16, y))
        })
        .unwrap_or_else(|| panic!("{needle:?} not rendered"))
}

fn mouse(kind: MouseEventKind, (column, row): (u16, u16)) -> MouseEvent {
    MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    }
}

fn click(panel: &mut ConfigPanel, at: (u16, u16)) -> (bool, bool) {
    (
        panel.handle_mouse(mouse(MouseEventKind::Down(MouseButton::Left), at)),
        panel.handle_mouse(mouse(MouseEventKind::Up(MouseButton::Left), at)),
    )
}

#[test]
fn mouse_clicking_config_tab_switches_group() {
    let (mut panel, mut rx) = panel();
    let buf = render(&panel);
    assert_eq!(panel.picker.active_tab_id(), Some("Appearance"));

    assert_eq!(click(&mut panel, find(&buf, "Sessions")), (true, true));
    assert_eq!(panel.picker.active_tab_id(), Some("Sessions"));
    assert!(rx.try_recv().is_err());

    let buf = render(&panel);
    assert_eq!(click(&mut panel, find(&buf, "Notifications")), (true, true));
    assert_eq!(panel.picker.active_tab_id(), Some("Notifications"));

    // The clicked group is live for the keyboard: Enter toggles its first setting.
    panel.handle_key_event(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(matches!(
        rx.try_recv().expect("notifications toggle"),
        AppEvent::SaveConfigPreference(ConfigPreference::Toggle {
            setting: ConfigToggle::Notifications,
            enabled: false,
        })
    ));
}

#[test]
fn mouse_config_tab_drag_off_cancels() {
    let (mut panel, _rx) = panel();
    let buf = render(&panel);
    let input = find(&buf, "Input");
    assert!(panel.handle_mouse(mouse(MouseEventKind::Down(MouseButton::Left), input)));
    assert!(panel.handle_mouse(mouse(
        MouseEventKind::Drag(MouseButton::Left),
        (input.0, input.1 + 3)
    )));
    assert!(panel.handle_mouse(mouse(MouseEventKind::Up(MouseButton::Left), input)));
    assert_eq!(panel.picker.active_tab_id(), Some("Appearance"));
}

#[test]
fn mouse_is_held_while_an_editor_is_opening() {
    let (mut panel, mut rx) = panel();
    let buf = render(&panel);
    // Theme is the first Appearance row; Enter queues its editor.
    panel.handle_key_event(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(matches!(
        rx.try_recv().expect("open editor"),
        AppEvent::OpenConfigEditor(handoff) if handoff.editor == ConfigEditor::Theme
    ));
    assert_eq!(click(&mut panel, find(&buf, "Input")), (true, true));
    assert_eq!(panel.picker.active_tab_id(), Some("Appearance"));
}

// Row clicks and wheel scrolling come from `ListSelectionView::handle_mouse` (foundation branch).
// These pass once it is merged; run with `--ignored` to check the panel glue.

#[test]
#[ignore = "needs foundation's ListSelectionView row clicks; un-ignore after merge"]
fn mouse_clicking_toggle_value_saves_it() {
    let (mut panel, mut rx) = panel();
    let buf = render(&panel);
    let enabled = ConfigToggle::Tips.enabled(&Tui::default());
    click(&mut panel, find(&buf, "Tips"));
    match rx.try_recv().expect("tips toggle") {
        AppEvent::SaveConfigPreference(preference) => assert_eq!(
            preference,
            ConfigPreference::Toggle {
                setting: ConfigToggle::Tips,
                enabled: !enabled,
            }
        ),
        other => panic!("unexpected event {other:?}"),
    }
    assert!(!panel.is_complete());
}

#[test]
#[ignore = "needs foundation's ListSelectionView row clicks; un-ignore after merge"]
fn mouse_clicking_editor_value_opens_editor_without_key_suppression() {
    let (mut panel, mut rx) = panel();
    let buf = render(&panel);
    click(&mut panel, find(&buf, "Effects"));
    match rx.try_recv().expect("open editor") {
        AppEvent::OpenConfigEditor(handoff) => {
            assert_eq!(handoff.editor, ConfigEditor::Effects);
            assert_eq!(handoff.active_at(), None);
        }
        other => panic!("unexpected event {other:?}"),
    }
}

#[test]
#[ignore = "needs foundation's ListSelectionView wheel; un-ignore after merge"]
fn mouse_wheel_moves_config_selection() {
    let (mut panel, _rx) = panel();
    let buf = render(&panel);
    let inside = find(&buf, "Theme");
    assert_eq!(panel.picker.selected_index(), Some(0));
    assert!(panel.handle_mouse(mouse(MouseEventKind::ScrollDown, inside)));
    assert_eq!(panel.picker.selected_index(), Some(1));
    assert!(panel.handle_mouse(mouse(MouseEventKind::ScrollUp, inside)));
    assert!(panel.handle_mouse(mouse(MouseEventKind::ScrollUp, inside)));
    assert_eq!(panel.picker.selected_index(), Some(0));
}

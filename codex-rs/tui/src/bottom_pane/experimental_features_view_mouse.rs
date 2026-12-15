//! Pointer handling for experimental features.
//!
//! Clicking a writable feature toggles it like Space (saving stays on Enter). Read-only rows and
//! rows locked by an in-flight save ignore clicks. The wheel moves the selection one row without
//! wrapping.

use crossterm::event::MouseEvent;

use super::ExperimentalFeaturesView;
use crate::bottom_pane::popup_consts::MAX_POPUP_ROWS;
use crate::bottom_pane::settings_list_mouse::SettingsListPointer;
use crate::bottom_pane::settings_list_mouse::step_selection;

impl ExperimentalFeaturesView {
    pub(super) fn handle_pointer(&mut self, event: MouseEvent) -> bool {
        let rows = self.build_rows();
        let len = self.visible_len();
        match self.mouse.handle(event, &rows, &self.state, MAX_POPUP_ROWS) {
            SettingsListPointer::Ignored => false,
            SettingsListPointer::Consumed => true,
            SettingsListPointer::Wheel(step) => {
                step_selection(&mut self.state, len, MAX_POPUP_ROWS.min(len), step);
                true
            }
            SettingsListPointer::Clicked(idx) => {
                self.state.selected_idx = Some(idx);
                self.toggle_selected();
                true
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_event::AppEvent;
    use crate::app_event_sender::AppEventSender;
    use crate::bottom_pane::bottom_pane_view::BottomPaneView;
    use crate::bottom_pane::experimental_features_view::ExperimentalFeatureItem;
    use crate::render::renderable::Renderable;
    use codex_protocol::ThreadId;
    use crossterm::event::KeyCode;
    use crossterm::event::KeyEvent;
    use crossterm::event::KeyModifiers;
    use crossterm::event::MouseButton;
    use crossterm::event::MouseEventKind;
    use pretty_assertions::assert_eq;
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use tokio::sync::mpsc::UnboundedReceiver;
    use tokio::sync::mpsc::unbounded_channel;

    fn feature(key: &str, enabled: bool, writable: bool) -> ExperimentalFeatureItem {
        ExperimentalFeatureItem {
            key: key.into(),
            name: format!("Feature {key}"),
            description: format!("About {key}"),
            enabled,
            writable,
        }
    }

    fn view() -> (ExperimentalFeaturesView, UnboundedReceiver<AppEvent>) {
        let (tx, rx) = unbounded_channel();
        let view = ExperimentalFeaturesView::new(
            vec![
                feature("alpha", /*enabled*/ false, /*writable*/ true),
                feature("beta", /*enabled*/ true, /*writable*/ false),
                feature("gamma", /*enabled*/ true, /*writable*/ true),
            ],
            ThreadId::new(),
            /*catalog_rx*/ None,
            AppEventSender::new(tx),
            crate::keymap::RuntimeKeymap::defaults().list,
        );
        (view, rx)
    }

    fn render(view: &ExperimentalFeaturesView) -> Buffer {
        let area = Rect::new(
            /*x*/ 1,
            /*y*/ 3,
            /*width*/ 80,
            view.desired_height(80),
        );
        let mut buf = Buffer::empty(area);
        view.render(area, &mut buf);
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

    fn click(view: &mut ExperimentalFeaturesView, at: (u16, u16)) -> (bool, bool) {
        (
            view.handle_mouse(mouse(MouseEventKind::Down(MouseButton::Left), at)),
            view.handle_mouse(mouse(MouseEventKind::Up(MouseButton::Left), at)),
        )
    }

    fn enabled(view: &ExperimentalFeaturesView) -> Vec<bool> {
        view.features.iter().map(|item| item.enabled).collect()
    }

    #[test]
    fn mouse_click_toggles_feature_and_enter_saves_it() {
        let (mut view, mut rx) = view();
        let buf = render(&view);
        assert_eq!(click(&mut view, find(&buf, "Feature gamma")), (true, true));
        assert_eq!(view.state.selected_idx, Some(2));
        assert_eq!(enabled(&view), vec![false, true, false]);
        assert!(!view.is_complete());

        view.handle_key_event(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        match rx.try_recv() {
            Ok(AppEvent::SaveExperimentalFeatures { updates, .. }) => {
                assert_eq!(updates, vec![("gamma".to_string(), false)]);
            }
            other => panic!("expected save, got {other:?}"),
        }
    }

    #[test]
    fn mouse_click_ignores_read_only_feature() {
        let (mut view, _rx) = view();
        let buf = render(&view);
        assert_eq!(click(&mut view, find(&buf, "Feature beta")), (false, false));
        assert_eq!(view.state.selected_idx, Some(0));
        assert_eq!(enabled(&view), vec![false, true, true]);
    }

    #[test]
    fn mouse_wheel_moves_selection_without_wrapping() {
        let (mut view, _rx) = view();
        let buf = render(&view);
        let inside = find(&buf, "Experimental features");
        for _ in 0..4 {
            assert!(view.handle_mouse(mouse(MouseEventKind::ScrollDown, inside)));
        }
        assert_eq!(view.state.selected_idx, Some(2));
        assert!(view.handle_mouse(mouse(MouseEventKind::ScrollUp, inside)));
        assert_eq!(view.state.selected_idx, Some(1));
        assert_eq!(enabled(&view), vec![false, true, true]);
    }

    #[test]
    fn mouse_drag_off_cancels_toggle() {
        let (mut view, _rx) = view();
        let buf = render(&view);
        let row = find(&buf, "Feature alpha");
        assert!(view.handle_mouse(mouse(MouseEventKind::Down(MouseButton::Left), row)));
        assert!(view.handle_mouse(mouse(
            MouseEventKind::Drag(MouseButton::Left),
            (row.0 + 3, row.1)
        )));
        assert!(view.handle_mouse(mouse(MouseEventKind::Up(MouseButton::Left), row)));
        assert_eq!(enabled(&view), vec![false, true, true]);
    }
}

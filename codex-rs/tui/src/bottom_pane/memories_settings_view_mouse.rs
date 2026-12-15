//! Pointer handling for memory settings.
//!
//! Clicking a setting toggles it like Space; clicking the reset action or a confirmation choice
//! selects it and accepts it like Enter. The wheel moves the selection one row without wrapping.

use crossterm::event::MouseEvent;

use super::MemoriesMenuItem;
use super::MemoriesSettingsView;
use crate::bottom_pane::popup_consts::MAX_POPUP_ROWS;
use crate::bottom_pane::settings_list_mouse::SettingsListPointer;
use crate::bottom_pane::settings_list_mouse::step_selection;

impl MemoriesSettingsView {
    pub(super) fn handle_pointer(&mut self, event: MouseEvent) -> bool {
        let rows = self.build_rows();
        let state = *self.active_state();
        let len = self.visible_len();
        match self.mouse.handle(event, &rows, &state, MAX_POPUP_ROWS) {
            SettingsListPointer::Ignored => false,
            SettingsListPointer::Consumed => true,
            SettingsListPointer::Wheel(step) => {
                step_selection(self.active_state_mut(), len, MAX_POPUP_ROWS.min(len), step);
                true
            }
            SettingsListPointer::Clicked(idx) => {
                self.active_state_mut().selected_idx = Some(idx);
                let toggles = self.reset_confirmation.is_none()
                    && matches!(self.items.get(idx), Some(MemoriesMenuItem::Setting { .. }));
                if toggles {
                    self.toggle_selected();
                } else {
                    self.save();
                }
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
    use crate::render::renderable::Renderable;
    use crossterm::event::KeyModifiers;
    use crossterm::event::MouseButton;
    use crossterm::event::MouseEventKind;
    use pretty_assertions::assert_eq;
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use tokio::sync::mpsc::UnboundedReceiver;
    use tokio::sync::mpsc::unbounded_channel;

    fn view() -> (MemoriesSettingsView, UnboundedReceiver<AppEvent>) {
        let (tx, rx) = unbounded_channel();
        let view = MemoriesSettingsView::new(
            /*use_memories*/ false,
            /*generate_memories*/ true,
            AppEventSender::new(tx),
            crate::keymap::RuntimeKeymap::defaults().list,
        );
        (view, rx)
    }

    fn render(view: &MemoriesSettingsView) -> Buffer {
        let area = Rect::new(
            /*x*/ 2,
            /*y*/ 5,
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

    fn click(view: &mut MemoriesSettingsView, at: (u16, u16)) {
        assert!(view.handle_mouse(mouse(MouseEventKind::Down(MouseButton::Left), at)));
        assert!(view.handle_mouse(mouse(MouseEventKind::Up(MouseButton::Left), at)));
    }

    #[test]
    fn mouse_click_toggles_memory_setting_like_space() {
        let (mut view, mut rx) = view();
        let buf = render(&view);
        click(&mut view, find(&buf, "Use memories"));
        assert_eq!(view.state.selected_idx, Some(0));
        assert!(view.current_setting(super::super::MemoriesSetting::Use));
        assert!(!view.is_complete());
        assert!(rx.try_recv().is_err());

        let buf = render(&view);
        click(&mut view, find(&buf, "Generate memories"));
        assert_eq!(view.state.selected_idx, Some(1));
        assert!(!view.current_setting(super::super::MemoriesSetting::Generate));
    }

    #[test]
    fn mouse_click_reset_opens_confirmation_and_choices_accept() {
        let (mut view, mut rx) = view();
        let buf = render(&view);
        click(&mut view, find(&buf, "Reset all memories"));
        assert!(view.reset_confirmation.is_some());

        let buf = render(&view);
        click(&mut view, find(&buf, "Go back"));
        assert!(view.reset_confirmation.is_none());

        let buf = render(&view);
        click(&mut view, find(&buf, "Reset all memories"));
        let buf = render(&view);
        click(&mut view, find(&buf, "› Reset all memories"));
        assert!(view.is_complete());
        assert!(matches!(rx.try_recv(), Ok(AppEvent::ResetMemories)));
    }

    #[test]
    fn mouse_wheel_moves_selection_without_wrapping() {
        let (mut view, _rx) = view();
        let buf = render(&view);
        let inside = find(&buf, "Memories");
        let wheel = |kind| mouse(kind, inside);
        assert!(view.handle_mouse(wheel(MouseEventKind::ScrollUp)));
        assert_eq!(view.state.selected_idx, Some(0));
        for _ in 0..5 {
            assert!(view.handle_mouse(wheel(MouseEventKind::ScrollDown)));
        }
        assert_eq!(view.state.selected_idx, Some(2));
        assert!(!view.handle_mouse(mouse(MouseEventKind::ScrollUp, (0, 0))));
        assert_eq!(view.state.selected_idx, Some(2));
    }

    #[test]
    fn mouse_drag_off_and_modified_clicks_do_not_toggle() {
        let (mut view, _rx) = view();
        let buf = render(&view);
        let row = find(&buf, "Use memories");
        assert!(view.handle_mouse(mouse(MouseEventKind::Down(MouseButton::Left), row)));
        assert!(view.handle_mouse(mouse(
            MouseEventKind::Drag(MouseButton::Left),
            (row.0, row.1 + 1)
        )));
        assert!(view.handle_mouse(mouse(MouseEventKind::Up(MouseButton::Left), row)));
        assert!(!view.current_setting(super::super::MemoriesSetting::Use));

        let ctrl = |kind| MouseEvent {
            modifiers: KeyModifiers::CONTROL,
            ..mouse(kind, row)
        };
        assert!(!view.handle_mouse(ctrl(MouseEventKind::Down(MouseButton::Left))));
        assert!(!view.handle_mouse(ctrl(MouseEventKind::Up(MouseButton::Left))));
        assert!(!view.current_setting(super::super::MemoriesSetting::Use));
    }
}

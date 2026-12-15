//! Give the active bottom-pane view (popups, pickers, approvals) first claim on pointer input.
//! Views ignore events outside the area they painted, so unclaimed events keep reaching the
//! transcript, composer and panes. Offline, views that refuse disconnected input only scroll.

use super::*;
use crate::bottom_pane::is_vertical_wheel;
use crossterm::event::MouseEvent;

impl App {
    pub(super) fn handle_bottom_pane_view_mouse(
        &mut self,
        tui: &mut tui::Tui,
        mouse: MouseEvent,
    ) -> bool {
        if !self.chat_widget.has_active_modal()
            || (self.reconnect.offline
                && !self
                    .chat_widget
                    .active_view_accepts_input_when_disconnected()
                && !is_vertical_wheel(mouse))
            || !self.chat_widget.handle_view_mouse(mouse)
        {
            return false;
        }
        tui.frame_requester().schedule_frame();
        true
    }
}

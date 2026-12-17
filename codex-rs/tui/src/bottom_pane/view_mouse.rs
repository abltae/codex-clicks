//! Pointer routing from the bottom pane to its active view.
//!
//! Only the top of the view stack receives pointer input, matching key routing. Centered
//! presentations need no translation: views hit-test against the absolute area they last
//! rendered into. With `tui.mouse_clicks = false`, views receive wheel events only.

use super::BottomPane;
use super::bottom_pane_view::BottomPaneView;
use crossterm::event::MouseEvent;
use crossterm::event::MouseEventKind;

/// Whether an event may reach views when mouse clicks are disabled.
pub(crate) fn is_vertical_wheel(event: MouseEvent) -> bool {
    matches!(
        event.kind,
        MouseEventKind::ScrollUp | MouseEventKind::ScrollDown
    )
}

impl BottomPane {
    pub(crate) fn mouse_hover_area(
        &self,
        point: ratatui::layout::Position,
    ) -> Option<ratatui::layout::Rect> {
        if self.warnings_active() || !self.mouse_clicks_enabled() {
            return None;
        }
        match self.view_stack.last() {
            Some(view) => view.mouse_hover_area(point),
            None => match self.questions.as_ref().filter(|q| q.expanded) {
                Some(questions) => questions.mouse_hover_area(point),
                None => self.composer.popup_hover_area(point),
            },
        }
    }

    /// `tui.mouse_clicks`. Pointer code outside this routing (composer popups, transcript)
    /// should treat clicks, moves and drags as disabled when this is false.
    pub(crate) fn mouse_clicks_enabled(&self) -> bool {
        self.mouse_clicks
    }

    pub(crate) fn set_mouse_clicks_enabled(&mut self, enabled: bool) {
        self.mouse_clicks = enabled;
        self.composer.set_popup_mouse_clicks_enabled(enabled);
    }

    /// Forward a pointer event to the active view. Returns whether the view consumed it;
    /// consumed events schedule a redraw and finish the view like a key would.
    pub(crate) fn handle_view_mouse(&mut self, event: MouseEvent) -> bool {
        if self.warnings_active() || (!self.mouse_clicks_enabled() && !is_vertical_wheel(event)) {
            return false;
        }
        let Some(view) = self.view_stack.last_mut() else {
            let handled = self
                .questions
                .as_mut()
                .filter(|q| q.expanded)
                .is_some_and(|questions| questions.handle_mouse(event));
            if handled {
                self.request_redraw();
                self.schedule_active_view_frame();
            }
            return handled;
        };
        if !view.handle_mouse(event) {
            return false;
        }
        if view.is_complete() {
            let completion = view.completion();
            self.pop_active_view_with_completion(completion);
        }
        self.request_redraw();
        true
    }
}

#[cfg(test)]
#[path = "view_mouse_tests.rs"]
mod tests;

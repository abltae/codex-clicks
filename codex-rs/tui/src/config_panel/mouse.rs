//! Pointer input for the configuration panel.
//!
//! The panel's tabs and rows belong to its `ListSelectionView`, so pointer events go to the
//! picker first. A row click accepts the row inside the picker exactly like Enter; the panel then
//! runs the same activation as the keyboard path (toggle, open an editor, or test notification).

use crossterm::event::KeyCode;
use crossterm::event::MouseEvent;

use super::ConfigPanel;
use crate::bottom_pane::BottomPaneView;

impl ConfigPanel {
    pub(super) fn handle_pointer(&mut self, event: MouseEvent) -> bool {
        // An editor is about to cover the panel; keep the panel still until it opens.
        if self.editor_opening.is_some() {
            return true;
        }
        let handled = self.picker.handle_mouse(event);
        if let Some(selected) = self.picker.take_last_selected_index() {
            self.activate(selected, crate::key_hint::plain(KeyCode::Enter));
            // No key is held after a click, so the child editor must not wait for a release.
            if let Some(handoff) = &self.editor_opening {
                handoff.mark_activation_inactive();
            }
        }
        handled
    }
}

#[cfg(test)]
#[path = "mouse_tests.rs"]
mod tests;

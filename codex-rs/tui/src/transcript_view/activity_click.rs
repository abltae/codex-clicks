//! Plain clicks on the rows of an activity that has more to show toggle its disclosure, the same
//! as activating its control. A click is a stationary left press and release, so a drag that
//! starts on an activity still selects text and links inside it still open.
//!
//! Only activities whose layout carries a disclosure control are clickable: those with hidden
//! details, or that are currently expanded. Turn prompts keep their header as the only control,
//! and a live entry's trailing auxiliary output is not part of its activity.

use codex_protocol::ThreadId;
use crossterm::event::MouseButton;
use crossterm::event::MouseEvent;
use crossterm::event::MouseEventKind;

use super::*;
use crate::bottom_pane::mouse_hits::ClickOutcome;
use ratatui::layout::Position as ScreenPosition;

impl TranscriptView {
    /// The activity row under `point` whose plain click toggles its disclosure.
    fn activity_body_at(&self, point: ScreenPosition) -> Option<&VisibleRow> {
        if self.is_select_mode()
            || self.detailed
            || self.mode != HistoryRenderMode::Rich
            || self.is_search_editing()
            || !self.area.contains(point)
        {
            return None;
        }
        let visible = self.visible.get(usize::from(point.y - self.area.y))?;
        let layout = &visible.layout;
        let control = layout.disclosure_row()?;
        if visible.activity_ids.is_empty() || layout.is_turn_disclosure() || visible.row == control
        {
            return None;
        }
        let first = usize::from(layout.separated);
        let body = if control > first {
            // Controls follow their activity; anything after belongs to auxiliary live output.
            first..control
        } else if visible.key != EntryKey::Live {
            // Tool summaries lead with their control and list calls beneath it.
            control + 1..layout.row_count()
        } else {
            // A live summary's calls cannot be told apart from the auxiliary output after them.
            return None;
        };
        body.contains(&visible.row).then_some(visible)
    }

    /// Whether a plain click at `point` toggles an activity, through its control or its rows.
    pub(crate) fn is_disclosure_target(&self, point: ScreenPosition) -> bool {
        self.mouse_clicks_enabled
            && (self.disclosure_hover_area(point).is_some()
                || self.activity_body_at(point).is_some())
    }

    pub(crate) fn activity_body_hover_area(
        &self,
        point: ScreenPosition,
    ) -> Option<ratatui::layout::Rect> {
        if !self.mouse_clicks_enabled {
            return None;
        }
        self.activity_body_at(point)?;
        Some(ratatui::layout::Rect::new(
            self.area.x,
            point.y,
            self.area.width,
            1,
        ))
    }

    pub(crate) fn prompt_hover_area(&self, point: ScreenPosition) -> Option<Rect> {
        let (area, _) = self.prompt_header_target?;
        (self.mouse_clicks_enabled && area.contains(point)).then_some(area)
    }

    /// Feed every left-button event; returns the entry a completed plain click landed on.
    pub(super) fn track_activity_click(&mut self, event: MouseEvent) -> Option<EntryKey> {
        if !self.mouse_clicks_enabled {
            self.disclosure.body_click.reset();
            return None;
        }
        let plain = event.modifiers.is_empty();
        let mut tracker = std::mem::take(&mut self.disclosure.body_click);
        let outcome = match event.kind {
            MouseEventKind::Down(MouseButton::Left)
            | MouseEventKind::Drag(MouseButton::Left)
            | MouseEventKind::Up(MouseButton::Left)
                if plain =>
            {
                tracker.handle(event, |column, row| {
                    self.activity_body_at(ScreenPosition::new(column, row))
                        .map(|visible| visible.key)
                })
            }
            _ => {
                tracker.reset();
                ClickOutcome::None
            }
        };
        self.disclosure.body_click = tracker;
        match outcome {
            ClickOutcome::Clicked(key) => Some(key),
            ClickOutcome::Pressed(_) | ClickOutcome::None => None,
        }
    }

    /// Toggle the activity a completed click landed on, unless it became a multi-click selection.
    /// Like the control, keep an approval's patch anchored and follow again once it closes.
    pub(super) fn click_activity(
        &mut self,
        clicked: Option<EntryKey>,
        event: MouseEvent,
        cells: &[Arc<dyn HistoryCell>],
        patch_approval: Option<(ThreadId, &str)>,
    ) -> bool {
        let Some(key) = clicked else {
            return false;
        };
        if self.has_selection_range()
            || self.last_click.is_some_and(|(_, _, _, clicks)| clicks != 1)
        {
            return false;
        }
        let point = ScreenPosition::new(event.column, event.row);
        let Some(ids) = self
            .activity_body_at(point)
            .filter(|visible| visible.key == key)
            .map(|visible| Arc::clone(&visible.activity_ids))
        else {
            return false;
        };
        let Some(index) = self.canonical_activity_index(cells, &ids) else {
            return false;
        };
        let was_following = self.is_following();
        self.toggle_activity(cells, index);
        // Each stationary click toggles; a quick second click is not the start of a word selection.
        self.last_click = None;
        if was_following && let Some((thread_id, id)) = patch_approval {
            self.disclosure.resume_after_approval = Some((thread_id, id.to_owned()));
        }
        true
    }
}

#[cfg(test)]
#[path = "activity_click_tests.rs"]
mod tests;

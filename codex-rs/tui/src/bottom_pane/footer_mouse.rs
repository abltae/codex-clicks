use std::cell::RefCell;

use crossterm::event::MouseEvent;
use ratatui::layout::Position;
use ratatui::layout::Rect;

use super::pointer_click::PlainClick;
use super::pointer_click::PointerOutcome;
use crate::key_hint::ShortcutHint;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FooterAction {
    Shortcut(ShortcutHint),
    GuideShortcut(ShortcutHint),
    OpenGuide,
    OpenAgents,
    Backtrack { primed: bool },
}

#[derive(Default)]
pub(crate) struct FooterPointer {
    hits: RefCell<Vec<(FooterAction, Rect)>>,
    click: PlainClick<FooterAction>,
}

impl FooterPointer {
    pub(crate) fn clear_geometry(&self) {
        self.hits.borrow_mut().clear();
    }

    pub(crate) fn record(&self, action: FooterAction, area: Rect) {
        if !area.is_empty() {
            self.hits.borrow_mut().push((action, area));
        }
    }

    pub(crate) fn target_at(&self, point: Position) -> Option<(FooterAction, Rect)> {
        self.hits
            .borrow()
            .iter()
            .copied()
            .find(|(_, area)| area.contains(point))
    }

    pub(crate) fn reset(&mut self) {
        self.click.reset();
    }

    pub(crate) fn handle(&mut self, event: MouseEvent) -> PointerOutcome<FooterAction> {
        self.click.handle_same_target(event, |x, y| {
            self.hits
                .borrow()
                .iter()
                .find_map(|(action, area)| area.contains((x, y).into()).then_some(*action))
        })
    }
}

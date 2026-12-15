//! Clickable tab strips for tabbed [`ListSelectionView`]s.
//!
//! Clicking a tab (or an overflow arrow) switches to it through the same path as the tab-switch
//! keys, so search, scroll, and selection-changed behavior stay identical.

use crossterm::event::MouseEvent;

use super::ListSelectionView;
use crate::bottom_pane::pointer_click::PointerOutcome;

impl ListSelectionView {
    /// Returns `true` when the event belongs to the tab strip and must not reach row handling.
    pub(super) fn handle_tab_bar_mouse(&mut self, event: MouseEvent) -> bool {
        if !self.tabs_enabled() {
            return false;
        }
        match self.tab_hits.handle_mouse(event) {
            PointerOutcome::Ignored => false,
            PointerOutcome::Consumed => true,
            PointerOutcome::Clicked(idx) => {
                self.select_tab(idx);
                true
            }
        }
    }

    fn select_tab(&mut self, idx: usize) {
        let len = self.tabs.len();
        if idx >= len || self.active_tab_idx == Some(idx) {
            return;
        }
        self.activate_tab(idx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_event::AppEvent;
    use crate::app_event_sender::AppEventSender;
    use crate::bottom_pane::SelectionItem;
    use crate::bottom_pane::SelectionTab;
    use crate::bottom_pane::SelectionViewParams;
    use crate::bottom_pane::bottom_pane_view::BottomPaneView;
    use crate::render::renderable::Renderable;
    use crossterm::event::KeyCode;
    use crossterm::event::KeyEvent;
    use crossterm::event::KeyModifiers;
    use crossterm::event::MouseButton;
    use crossterm::event::MouseEventKind;
    use pretty_assertions::assert_eq;
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use std::sync::Arc;
    use std::sync::atomic::AtomicUsize;
    use std::sync::atomic::Ordering;
    use tokio::sync::mpsc::unbounded_channel;

    fn tab(id: &str, item: &str) -> SelectionTab {
        SelectionTab {
            id: id.to_string(),
            label: id.to_string(),
            header: Box::new(()),
            items: vec![SelectionItem {
                name: item.to_string(),
                ..Default::default()
            }],
        }
    }

    fn tabbed_view(on_change: Option<Arc<AtomicUsize>>) -> ListSelectionView {
        let (tx, _rx) = unbounded_channel::<AppEvent>();
        let mut params = SelectionViewParams {
            tabs: vec![
                tab("alpha", "one"),
                tab("beta", "two"),
                tab("gamma", "three"),
            ],
            ..Default::default()
        };
        if let Some(changes) = on_change {
            params.on_selection_changed = Some(Box::new(move |_, _| {
                changes.fetch_add(1, Ordering::SeqCst);
            }));
        }
        ListSelectionView::new(
            params,
            AppEventSender::new(tx),
            crate::keymap::RuntimeKeymap::defaults().list,
        )
    }

    fn render(view: &ListSelectionView, area: Rect) -> Buffer {
        let mut buf = Buffer::empty(area);
        view.render(area, &mut buf);
        buf
    }

    fn find_in_row(buf: &Buffer, y: u16, needle: &str) -> Option<(u16, u16)> {
        let area = buf.area;
        let line = (area.left()..area.right())
            .map(|x| buf[(x, y)].symbol())
            .collect::<String>();
        let col = line.find(needle)?;
        Some((area.x + line[..col].chars().count() as u16, y))
    }

    /// Screen cell of the first character of `needle` in the rendered buffer.
    fn try_find(buf: &Buffer, needle: &str) -> Option<(u16, u16)> {
        (buf.area.top()..buf.area.bottom()).find_map(|y| find_in_row(buf, y, needle))
    }

    fn find(buf: &Buffer, needle: &str) -> (u16, u16) {
        try_find(buf, needle).unwrap_or_else(|| panic!("{needle:?} not rendered"))
    }

    fn mouse(kind: MouseEventKind, (column, row): (u16, u16)) -> MouseEvent {
        MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        }
    }

    fn click(view: &mut ListSelectionView, at: (u16, u16)) -> (bool, bool) {
        (
            view.handle_mouse(mouse(MouseEventKind::Down(MouseButton::Left), at)),
            view.handle_mouse(mouse(MouseEventKind::Up(MouseButton::Left), at)),
        )
    }

    #[test]
    fn mouse_clicking_tab_switches_like_tab_key() {
        let changes = Arc::new(AtomicUsize::new(0));
        let mut view = tabbed_view(Some(changes.clone()));
        let keyboard_changes = Arc::new(AtomicUsize::new(0));
        let mut keyboard_view = tabbed_view(Some(keyboard_changes.clone()));
        let area = Rect::new(
            /*x*/ 3, /*y*/ 2, /*width*/ 60, /*height*/ 12,
        );
        let buf = render(&view, area);
        assert_eq!(view.active_tab_id(), Some("alpha"));

        assert_eq!(click(&mut view, find(&buf, "gamma")), (true, true));
        assert_eq!(view.active_tab_id(), Some("gamma"));
        assert_eq!(view.selected_actual_idx(), Some(0));
        keyboard_view.handle_key_event(KeyEvent::new(KeyCode::Left, KeyModifiers::NONE));
        assert_eq!(keyboard_view.active_tab_id(), view.active_tab_id());
        let after_switch = changes.load(Ordering::SeqCst);
        assert_eq!(after_switch, keyboard_changes.load(Ordering::SeqCst));
        assert!(try_find(&render(&view, area), "three").is_some());

        // Clicking the active tab is consumed but changes nothing.
        let buf = render(&view, area);
        assert_eq!(click(&mut view, find(&buf, "gamma")), (true, true));
        assert_eq!(view.active_tab_id(), Some("gamma"));
        assert_eq!(changes.load(Ordering::SeqCst), after_switch);

        // The keyboard path agrees with the click path.
        view.handle_key_event(KeyEvent::new(KeyCode::Left, KeyModifiers::NONE));
        assert_eq!(view.active_tab_id(), Some("beta"));
    }

    #[test]
    fn mouse_tab_drag_off_cancels_and_misses_fall_through() {
        let mut view = tabbed_view(None);
        let area = Rect::new(
            /*x*/ 0, /*y*/ 0, /*width*/ 60, /*height*/ 12,
        );
        let buf = render(&view, area);
        let beta = find(&buf, "beta");

        assert!(view.handle_mouse(mouse(MouseEventKind::Down(MouseButton::Left), beta)));
        assert!(view.handle_mouse(mouse(
            MouseEventKind::Drag(MouseButton::Left),
            (beta.0 + 10, beta.1 + 2)
        )));
        assert!(view.handle_mouse(mouse(MouseEventKind::Up(MouseButton::Left), beta)));
        assert_eq!(view.active_tab_id(), Some("alpha"));

        // Presses outside the strip are left for row handling.
        let row = find(&buf, "one");
        assert!(!view.handle_tab_bar_mouse(mouse(MouseEventKind::Down(MouseButton::Left), row)));
        assert!(!view.handle_tab_bar_mouse(mouse(MouseEventKind::Up(MouseButton::Left), row)));

        // Modifier-held clicks are not plain clicks.
        let ctrl = |kind| MouseEvent {
            modifiers: KeyModifiers::CONTROL,
            ..mouse(kind, beta)
        };
        assert!(!view.handle_mouse(ctrl(MouseEventKind::Down(MouseButton::Left))));
        assert!(!view.handle_mouse(ctrl(MouseEventKind::Up(MouseButton::Left))));
        assert_eq!(view.active_tab_id(), Some("alpha"));
    }

    #[test]
    fn mouse_tab_overflow_arrow_reveals_hidden_neighbor() {
        let mut view = tabbed_view(None);
        // Narrow enough that only the active tab and the right arrow fit.
        let area = Rect::new(
            /*x*/ 0, /*y*/ 0, /*width*/ 16, /*height*/ 12,
        );
        let buf = render(&view, area);
        let (_, tab_row) = find(&buf, "alpha");
        let arrow = find_in_row(&buf, tab_row, "›").expect("right overflow arrow");
        assert_eq!(click(&mut view, arrow), (true, true));
        assert_eq!(view.active_tab_id(), Some("beta"));
    }
}

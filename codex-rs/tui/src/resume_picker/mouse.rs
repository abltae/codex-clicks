use std::cell::Cell;
use std::cell::RefCell;

use crossterm::event::MouseEvent;
use crossterm::event::MouseEventKind;
use ratatui::buffer::Buffer;
use ratatui::layout::Position;

use super::*;
use crate::bottom_pane::mouse_hits::ClickOutcome;
use crate::bottom_pane::mouse_hits::ClickTracker;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Target {
    Session(BackendId, ThreadId),
    Filter(SessionFilterMode),
    Status(SessionStatus),
    Sort(ThreadSortKey),
    Cycle(ToolbarControl),
    Key(KeyCode, KeyModifiers),
    PageUp,
    PageDown,
}

#[derive(Default)]
pub(super) struct PickerPointer {
    hits: RefCell<Vec<(Target, Rect)>>,
    list: Cell<Rect>,
    point: Option<Position>,
    clicks: ClickTracker<Target>,
    wheel: f64,
}

impl PickerPointer {
    pub(super) fn begin_frame(&self) {
        self.hits.borrow_mut().clear();
    }

    pub(super) fn record(&self, target: Target, area: Rect) {
        if !area.is_empty() {
            self.hits.borrow_mut().push((target, area));
        }
    }

    pub(super) fn record_list(&self, area: Rect) {
        self.list.set(area);
    }

    fn hit(&self, point: Position) -> Option<(Target, Rect)> {
        self.hits
            .borrow()
            .iter()
            .copied()
            .find(|(_, area)| area.contains(point))
    }

    pub(super) fn paint(&self, buf: &mut Buffer) {
        if let Some((_, area)) = self.point.and_then(|point| self.hit(point)) {
            buf.set_style(area, crate::style::control_hover_style());
        }
    }
}

impl PickerState {
    pub(super) fn clear_pointer(&mut self) {
        self.pointer.clicks.reset();
        if self.pointer.point.take().is_some() {
            self.request_frame();
        }
    }

    pub(super) fn accept_selected(&mut self) -> Option<SessionSelection> {
        if !matches!(self.archive_state, archive::ArchiveState::Idle) {
            return None;
        }
        let row = self.filtered_rows.get(self.selected)?;
        let path = row.path.clone();
        let Some(thread_id) = row.thread_id else {
            self.inline_error = Some(match path {
                Some(path) => format!("Failed to read session metadata from {}", path.display()),
                None => String::from("Failed to read session metadata from selected session"),
            });
            self.request_frame();
            return None;
        };
        let backend_id = row.backend_id.unwrap_or(self.backend_id);
        if self.status == SessionStatus::Archived {
            self.request_unarchive(thread_id, backend_id);
            return None;
        }
        Some(self.action.selection(SessionTarget {
            backend_id,
            path,
            thread_id,
            cwd: row.cwd.clone(),
            history_mode: row.history_mode,
        }))
    }

    pub(super) async fn handle_mouse(
        &mut self,
        event: MouseEvent,
    ) -> Result<Option<SessionSelection>> {
        if self.is_transcript_loading() || !event.modifiers.is_empty() {
            self.clear_pointer();
            return Ok(None);
        }
        let point = Position::new(event.column, event.row);
        let hit = self.pointer.hit(point);
        if matches!(
            event.kind,
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown
        ) {
            self.pointer.clicks.reset();
            if self.pointer.list.get().contains(point) {
                let down = event.kind == MouseEventKind::ScrollDown;
                let direction = if down { 1.0 } else { -1.0 };
                self.pointer.wheel += direction * self.mouse_scroll_speed;
                let steps = self.pointer.wheel.trunc() as isize;
                self.pointer.wheel -= steps as f64;
                self.scroll_rows(steps);
            }
        }
        if !self.mouse_clicks_enabled {
            return Ok(None);
        }
        let hover = (!matches!(
            event.kind,
            MouseEventKind::Down(_) | MouseEventKind::Drag(_)
        ))
        .then_some(point);
        let previous = self.pointer.point.replace(point);
        self.pointer.point = hover;
        if previous.and_then(|point| self.pointer.hit(point))
            != hover.and_then(|point| self.pointer.hit(point))
        {
            self.request_frame();
        }
        let ClickOutcome::Clicked(target) = self
            .pointer
            .clicks
            .handle(event, |_, _| hit.map(|(target, _)| target))
        else {
            return Ok(None);
        };
        match target {
            Target::Session(backend, thread) => {
                if let Some(index) = self.filtered_rows.iter().position(|row| {
                    row.thread_id == Some(thread)
                        && row.backend_id.unwrap_or(self.backend_id) == backend
                }) {
                    self.selected = index;
                    self.ensure_selected_visible();
                    self.request_frame();
                    return Ok(self.accept_selected());
                }
            }
            Target::Filter(mode) => {
                self.toolbar_focus = ToolbarControl::Filter;
                self.set_filter_mode(mode);
            }
            Target::Status(status) => {
                self.toolbar_focus = ToolbarControl::Status;
                self.set_status(status);
            }
            Target::Sort(sort) => {
                self.toolbar_focus = ToolbarControl::Sort;
                self.set_sort_key(sort);
            }
            Target::Cycle(control) => {
                self.toolbar_focus = control;
                self.change_focused_toolbar_value(ToolbarValueDirection::Next);
            }
            Target::Key(code, modifiers) => {
                return self.handle_key(KeyEvent::new(code, modifiers)).await;
            }
            Target::PageUp => self.scroll_rows(-(self.view_rows.unwrap_or(10).max(1) as isize)),
            Target::PageDown => self.scroll_rows(self.view_rows.unwrap_or(10).max(1) as isize),
        }
        self.request_frame();
        Ok(None)
    }

    fn scroll_rows(&mut self, steps: isize) {
        if steps == 0 || self.filtered_rows.is_empty() {
            return;
        }
        self.selected = self
            .selected
            .saturating_add_signed(steps)
            .min(self.filtered_rows.len() - 1);
        self.ensure_selected_visible();
        if steps > 0 {
            self.maybe_load_more_for_scroll();
        }
        self.request_frame();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::custom_terminal::Terminal;
    use crate::test_backend::VT100Backend;
    use crossterm::event::MouseButton;
    use ratatui::style::Modifier;

    fn picker(action: SessionPickerAction) -> PickerState {
        let mut state = PickerState::new(
            BackendId::new(),
            FrameRequester::test_dummy(),
            Arc::new(|_| {}),
            ProviderFilter::All,
            /*show_all*/ false,
            Some(PathBuf::from("/tmp")),
            action,
        );
        state.filtered_rows = (0..8)
            .map(|idx| {
                let mut row = super::super::tests::make_row(
                    &format!("/tmp/{idx}.jsonl"),
                    "2026-05-02T12:00:00Z",
                    &format!("session {idx}"),
                );
                row.thread_id = Some(ThreadId::new());
                row
            })
            .collect();
        state.update_viewport(/*rows*/ 10, /*width*/ 96);
        state
    }

    fn render(state: &PickerState, width: u16) -> Buffer {
        let backend = VT100Backend::new(width, /*height*/ 20);
        let mut terminal = Terminal::with_options(backend).unwrap();
        terminal.set_viewport_area(Rect::new(0, 0, width, 20));
        let mut frame = terminal.get_frame();
        layout::render(&mut frame, state);
        frame.buffer.clone()
    }

    fn point_for(state: &PickerState, target: Target) -> Position {
        let hits = state.pointer.hits.borrow();
        let (_, rect) = hits
            .iter()
            .find(|(hit, _)| *hit == target)
            .unwrap_or_else(|| panic!("missing {target:?} in {hits:?}"));
        rect.as_position()
    }

    fn event(kind: MouseEventKind, point: Position) -> MouseEvent {
        MouseEvent {
            kind,
            column: point.x,
            row: point.y,
            modifiers: KeyModifiers::NONE,
        }
    }

    async fn click(state: &mut PickerState, point: Position) -> Option<SessionSelection> {
        assert!(
            state
                .handle_mouse(event(MouseEventKind::Down(MouseButton::Left), point))
                .await
                .unwrap()
                .is_none()
        );
        state
            .handle_mouse(event(MouseEventKind::Up(MouseButton::Left), point))
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn mouse_click_accepts_the_painted_session_in_resume_and_fork() {
        for action in [SessionPickerAction::Resume, SessionPickerAction::Fork] {
            let mut state = picker(action);
            render(&state, 100);
            let thread = state.filtered_rows[1].thread_id.unwrap();
            let path = state.filtered_rows[1].path.clone();
            let point = point_for(&state, Target::Session(state.backend_id, thread));
            let selection = click(&mut state, point).await.unwrap();
            let target = match (action, selection) {
                (SessionPickerAction::Resume, SessionSelection::Resume(target))
                | (SessionPickerAction::Fork, SessionSelection::Fork(target)) => target,
                _ => panic!("click must use the picker's action"),
            };
            assert_eq!(target.thread_id, thread);
            assert_eq!(target.path, path);
        }
    }

    #[tokio::test]
    async fn mouse_hover_paints_and_clears_without_changing_keyboard_selection() {
        let mut state = picker(SessionPickerAction::Resume);
        render(&state, 100);
        let target = Target::Session(state.backend_id, state.filtered_rows[1].thread_id.unwrap());
        let point = point_for(&state, target);
        let reversed = |buf: Buffer| buf[point].modifier.contains(Modifier::REVERSED);
        assert!(!reversed(render(&state, 100)));
        state
            .handle_mouse(event(MouseEventKind::Moved, point))
            .await
            .unwrap();
        assert!(reversed(render(&state, 100)));
        assert_eq!(state.selected, 0);
        state
            .handle_mouse(event(MouseEventKind::Moved, Position::ORIGIN))
            .await
            .unwrap();
        assert!(!reversed(render(&state, 100)));
        state
            .handle_mouse(event(MouseEventKind::Moved, point))
            .await
            .unwrap();
        state.clear_pointer();
        assert!(!reversed(render(&state, 100)));
    }

    #[tokio::test]
    async fn mouse_wheel_stays_enabled_without_click_or_hover() {
        let mut state = picker(SessionPickerAction::Resume);
        state.mouse_clicks_enabled = false;
        render(&state, 100);
        let point = point_for(
            &state,
            Target::Session(state.backend_id, state.filtered_rows[1].thread_id.unwrap()),
        );
        state
            .handle_mouse(event(MouseEventKind::Moved, point))
            .await
            .unwrap();
        assert!(
            !render(&state, 100)[point]
                .modifier
                .contains(Modifier::REVERSED)
        );
        assert!(click(&mut state, point).await.is_none());
        assert_eq!(state.selected, 0);
        state
            .handle_mouse(event(MouseEventKind::ScrollDown, point))
            .await
            .unwrap();
        assert!(state.selected > 0);
        let selected = state.selected;
        state
            .handle_mouse(event(MouseEventKind::ScrollUp, Position::ORIGIN))
            .await
            .unwrap();
        assert_eq!(state.selected, selected);
    }

    #[tokio::test]
    async fn mouse_uses_painted_toolbar_footer_and_overflow_controls() {
        let mut state = picker(SessionPickerAction::Resume);
        render(&state, 100);
        let page_down = point_for(&state, Target::PageDown);
        click(&mut state, page_down).await;
        assert!(state.selected > 0);
        let density = point_for(
            &state,
            Target::Key(KeyCode::Char('o'), KeyModifiers::CONTROL),
        );
        click(&mut state, density).await;
        assert_eq!(state.density, SessionListDensity::Dense);
        let sort = point_for(&state, Target::Sort(ThreadSortKey::CreatedAt));
        click(&mut state, sort).await;
        assert_eq!(state.sort_key, ThreadSortKey::CreatedAt);
        render(&state, 40);
        let sort = point_for(&state, Target::Cycle(ToolbarControl::Sort));
        click(&mut state, sort).await;
        assert_eq!(state.sort_key, ThreadSortKey::UpdatedAt);
    }
}

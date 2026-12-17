use std::cell::RefCell;

use crossterm::event::KeyCode;
use crossterm::event::MouseEvent;
use ratatui::buffer::Buffer;
use ratatui::layout::Position;
use ratatui::layout::Rect;
use ratatui::text::Line;

use super::ChatComposer;
use crate::bottom_pane::pointer_click::PlainClick;
use crate::bottom_pane::pointer_click::PointerOutcome;
use crate::bottom_pane::textarea::TextAreaState;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RemoveTarget {
    Inline(u64),
    Remote(usize),
}

#[derive(Debug, Default)]
pub(super) struct AttachmentPointer {
    hits: RefCell<Vec<(RemoveTarget, Rect)>>,
    click: PlainClick<RemoveTarget>,
}

impl AttachmentPointer {
    pub(super) fn clear_hits(&self) {
        self.hits.borrow_mut().clear();
    }

    pub(super) fn reset(&mut self) {
        self.click.reset();
    }

    pub(super) fn hover_area(&self, point: Position) -> Option<Rect> {
        self.hits
            .borrow()
            .iter()
            .find_map(|(_, area)| area.contains(point).then_some(*area))
    }
}

impl ChatComposer {
    pub(super) fn paint_remote_image_remove(
        &self,
        area: Rect,
        first: usize,
        lines: &[Line<'_>],
        buf: &mut Buffer,
    ) {
        if self.popups.pointer.clicks_disabled
            || self.history_search_active()
            || self.popup_active()
            || !self.draft.input_enabled
        {
            return;
        }
        for (row, line) in lines.iter().take(usize::from(area.height)).enumerate() {
            let width = line.width() as u16;
            if width.saturating_add(2) > area.width {
                continue;
            }
            let hit = Rect::new(area.x + width, area.y + row as u16, 2, 1);
            buf[(hit.x + 1, hit.y)].set_char('×');
            self.attachment_pointer
                .hits
                .borrow_mut()
                .push((RemoveTarget::Remote(first + row), hit));
        }
    }

    pub(super) fn paint_inline_attachment_remove(
        &self,
        area: Rect,
        state: TextAreaState,
        buf: &mut Buffer,
    ) {
        if area.is_empty()
            || self.popups.pointer.clicks_disabled
            || self.history_search_active()
            || self.popup_active()
            || (self.attachments.local_images.is_empty() && self.draft.pending_pastes.is_empty())
        {
            return;
        }
        let textarea = &self.draft.textarea;
        for element in textarea.text_element_snapshots() {
            if !self
                .attachments
                .local_images
                .iter()
                .any(|image| image.placeholder == element.text)
                && !self
                    .draft
                    .pending_pastes
                    .iter()
                    .any(|(label, _)| *label == element.text)
            {
                continue;
            }
            let Some(end) = element
                .range
                .end
                .checked_sub(1)
                .filter(|&end| end >= element.range.start)
            else {
                continue;
            };
            if let Some((x, y)) = textarea.painted_byte_cell(area, state, end)
                && buf[(x, y)].symbol() == "]"
            {
                buf[(x, y)].set_char('×');
                let start = textarea
                    .painted_byte_cell(area, state, end.saturating_sub(1))
                    .filter(|&(left, row)| row == y && left + 1 == x)
                    .map_or(x, |(left, _)| left);
                self.attachment_pointer.hits.borrow_mut().push((
                    RemoveTarget::Inline(element.id),
                    Rect::new(start, y, x - start + 1, 1),
                ));
            }
        }
    }

    pub(super) fn handle_attachment_mouse(&mut self, event: MouseEvent) -> bool {
        if self.popups.pointer.clicks_disabled {
            return false;
        }
        let outcome = self
            .attachment_pointer
            .click
            .handle_same_target(event, |x, y| {
                self.attachment_pointer
                    .hits
                    .borrow()
                    .iter()
                    .find_map(|(target, area)| area.contains((x, y).into()).then_some(*target))
            });
        match outcome {
            PointerOutcome::Ignored => false,
            PointerOutcome::Consumed => true,
            PointerOutcome::Clicked(RemoveTarget::Remote(index)) => {
                self.clear_mouse_selection();
                self.attachments.selected_remote_image_index = Some(index);
                self.handle_remote_image_selection_key(&KeyCode::Delete.into());
                true
            }
            PointerOutcome::Clicked(RemoveTarget::Inline(id)) => {
                if let Some(element) = self
                    .draft
                    .textarea
                    .text_element_snapshots()
                    .into_iter()
                    .find(|element| element.id == id)
                {
                    let started_edit = self.begin_direct_edit();
                    let elements_before = self.draft.textarea.element_payloads();
                    self.draft.textarea.set_cursor(element.range.start);
                    self.draft.textarea.delete_forward(1);
                    self.reconcile_deleted_elements(elements_before);
                    if started_edit {
                        self.finish_edit();
                    }
                }
                true
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_event_sender::AppEventSender;
    use crate::bottom_pane::ComposerRenderOptions;
    use crossterm::event::KeyModifiers;
    use crossterm::event::MouseButton;
    use crossterm::event::MouseEventKind;

    #[test]
    fn mouse_removes_the_painted_image_placeholder() {
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let mut composer =
            ChatComposer::new(true, AppEventSender::new(tx), true, String::new(), false);
        composer.attach_image("test.png".into());
        let area = Rect::new(0, 0, 80, 12);
        let options = ComposerRenderOptions {
            max_height: Some(12),
            ..Default::default()
        };
        let mut buf = Buffer::empty(area);
        composer.render_with_options(area, &mut buf, None, options);
        let target = composer.attachment_pointer.hits.borrow()[0].1;
        assert_eq!(buf[(target.right() - 1, target.y)].symbol(), "×");
        for (kind, column) in [
            (MouseEventKind::Down(MouseButton::Left), target.x),
            (MouseEventKind::Up(MouseButton::Left), target.right() - 1),
        ] {
            assert!(composer.handle_mouse(MouseEvent {
                kind,
                column,
                row: target.y,
                modifiers: KeyModifiers::NONE
            }));
        }
        assert!(composer.attachments.local_images.is_empty());
        assert!(composer.draft.textarea.is_empty());
    }
}

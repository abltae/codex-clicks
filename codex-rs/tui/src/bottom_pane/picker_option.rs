//! Shared numbered rows for standalone pickers that retain their own keyboard policy.
//!
//! Use the same measurement and rendering as selection menus without granting actions here.

use std::cell::Cell;
use std::cell::RefCell;

use crossterm::event::KeyCode;
use crossterm::event::KeyEvent;
use crossterm::event::KeyModifiers;
use crossterm::event::MouseEvent;
use crossterm::event::MouseEventKind;
use ratatui::buffer::Buffer;
use ratatui::layout::Position;
use ratatui::layout::Rect;
use ratatui::style::Color;
use ratatui::style::Stylize;
use ratatui::text::Line;
use ratatui::text::Span;
use ratatui::widgets::Paragraph;
use ratatui::widgets::Wrap;

use super::mouse_hits::RowHit;
use super::mouse_hits::row_at;
use super::picker_rows;
use super::picker_style::selection_style;
use super::pointer_click::PlainClick;
use super::pointer_click::PointerOutcome;
use super::scroll_state::ScrollState;
use super::scroll_state::wheel_rows_in;
use super::selection_popup_common::GenericDisplayRow;
use super::selection_popup_common::measure_rows_height;
use super::selection_popup_common::render_rows;
use crate::key_hint::KeyBinding;
use crate::render::renderable::Renderable;
use crate::tui::MouseCapture;
use crate::tui::Tui;

pub(crate) fn picker_option_row(
    index: usize,
    label: String,
    is_selected: bool,
) -> Box<dyn Renderable> {
    Box::new(PickerOptionRow {
        rows: [numbered_row(index, label.into(), is_selected)],
        state: ScrollState {
            selected_idx: if is_selected { Some(0) } else { None },
            ..Default::default()
        },
        pointer: None,
    })
}

pub(crate) fn clickable_picker_option_row(
    index: usize,
    label: String,
    is_selected: bool,
    pointer: &PickerOptionPointer,
    binding: KeyBinding,
) -> Box<dyn Renderable + '_> {
    Box::new(PickerOptionRow {
        rows: [numbered_row(index, label.into(), is_selected)],
        state: ScrollState {
            selected_idx: is_selected.then_some(0),
            ..Default::default()
        },
        pointer: Some((pointer, binding)),
    })
}

/// A bounded list of numbered choices; the caller retains its keyboard and confirmation policy.
pub(crate) fn picker_option_list(
    labels: Vec<impl Into<Line<'static>>>,
    selected_index: usize,
) -> Box<dyn Renderable> {
    option_list(labels, selected_index, None)
}

pub(crate) fn clickable_picker_option_list<'a>(
    labels: Vec<impl Into<Line<'static>>>,
    selected_index: usize,
    pointer: &'a PickerOptionPointer,
) -> Box<dyn Renderable + 'a> {
    option_list(labels, selected_index, Some(pointer))
}

fn option_list<'a>(
    labels: Vec<impl Into<Line<'static>>>,
    selected_index: usize,
    pointer: Option<&'a PickerOptionPointer>,
) -> Box<dyn Renderable + 'a> {
    Box::new(PickerOptionList {
        rows: labels
            .into_iter()
            .enumerate()
            .map(|(index, label)| numbered_row(index, label.into(), index == selected_index))
            .collect(),
        state: ScrollState {
            selected_idx: Some(selected_index),
            ..Default::default()
        },
        pointer,
    })
}

#[derive(Default)]
pub(crate) struct PickerOptionPointer {
    area: Cell<Rect>,
    rows: RefCell<Vec<RowHit>>,
    hints: RefCell<Vec<(KeyBinding, Rect)>>,
    position: Option<Position>,
    click: PlainClick<KeyBinding>,
}

impl PickerOptionPointer {
    pub(crate) fn record_key_area(&self, area: Rect, binding: KeyBinding, buf: &mut Buffer) {
        if !area.is_empty() {
            self.hints.borrow_mut().push((binding, area));
            if self.position.is_some_and(|point| area.contains(point)) {
                buf.set_style(area, crate::style::control_hover_style());
            }
        }
    }

    pub(crate) fn set_wheel_area(&self, area: Rect) {
        self.area.set(area);
    }

    pub(crate) fn reset(&mut self) {
        self.position = None;
        self.click.reset();
    }

    pub(crate) fn clear_geometry(&self) {
        self.area.set(Rect::default());
        self.rows.borrow_mut().clear();
        self.hints.borrow_mut().clear();
    }

    pub(crate) fn handle(&mut self, mouse: MouseEvent, clicks_enabled: bool) -> Option<KeyEvent> {
        let binding = if let Some(rows) = wheel_rows_in(mouse, self.area.get()) {
            self.click.reset();
            KeyBinding::new(
                if rows < 0 { KeyCode::Up } else { KeyCode::Down },
                KeyModifiers::NONE,
            )
        } else {
            if !clicks_enabled {
                return None;
            }
            if matches!(mouse.kind, MouseEventKind::Moved) {
                self.position = mouse
                    .modifiers
                    .is_empty()
                    .then_some((mouse.column, mouse.row).into());
            }
            let rows = self.rows.borrow();
            let hints = self.hints.borrow();
            let PointerOutcome::Clicked(binding) = self.click.handle_same_target(mouse, |x, y| {
                if let Some(index) = row_at(&rows, x, y) {
                    let digit = char::from_digit(u32::try_from(index).ok()? + 1, 10)?;
                    return Some(KeyBinding::new(KeyCode::Char(digit), KeyModifiers::NONE));
                }
                hints
                    .iter()
                    .find_map(|(key, area)| area.contains((x, y).into()).then_some(*key))
            }) else {
                return None;
            };
            binding
        };
        let (code, modifiers) = binding.parts();
        Some(KeyEvent::new(code, modifiers))
    }
}

pub(crate) struct PickerPromptHints<'a> {
    pub(crate) pointer: &'a PickerOptionPointer,
    pub(crate) segments: Vec<(KeyBinding, Vec<Span<'static>>)>,
}

impl PickerPromptHints<'_> {
    pub(crate) fn new(
        pointer: &PickerOptionPointer,
        hints: impl IntoIterator<Item = (KeyBinding, &'static str)>,
    ) -> PickerPromptHints<'_> {
        PickerPromptHints {
            pointer,
            segments: hints
                .into_iter()
                .map(|(key, label)| (key, vec![key.into(), label.dim()]))
                .collect(),
        }
    }

    #[allow(clippy::disallowed_methods)] // Indexed colors tag a scratch buffer, never terminal output.
    fn paragraph(&self, tagged: bool) -> Paragraph<'static> {
        let mut spans = Vec::new();
        for (idx, (_, segment)) in self.segments.iter().enumerate() {
            if idx > 0 {
                spans.push(" · ".dim());
            }
            spans.extend(segment.iter().cloned().map(|mut span| {
                if tagged {
                    span.style.bg = Some(Color::Indexed(idx as u8));
                }
                span
            }));
        }
        Paragraph::new(Line::from(spans)).wrap(Wrap { trim: false })
    }
}

impl Renderable for PickerPromptHints<'_> {
    #[allow(clippy::disallowed_methods)] // Read the scratch buffer's tags.
    fn render(&self, area: Rect, buf: &mut Buffer) {
        self.paragraph(/*tagged*/ false).render(area, buf);
        let mut tags = Buffer::empty(area);
        self.paragraph(/*tagged*/ true).render(area, &mut tags);
        let mut hits = self.pointer.hints.borrow_mut();
        for y in area.y..area.bottom() {
            let mut x = area.x;
            while x < area.right() {
                let Color::Indexed(index) = tags[(x, y)].bg else {
                    x += 1;
                    continue;
                };
                let start = x;
                x += 1;
                while x < area.right() && tags[(x, y)].bg == Color::Indexed(index) {
                    x += 1;
                }
                hits.push((
                    self.segments[usize::from(index)].0,
                    Rect::new(start, y, x - start, 1),
                ));
            }
        }
        if let Some(point) = self.pointer.position
            && let Some((key, _)) = hits.iter().find(|(_, area)| area.contains(point))
        {
            for (_, area) in hits.iter().filter(|(binding, _)| binding == key) {
                buf.set_style(*area, crate::style::control_hover_style());
            }
        }
    }

    fn desired_height(&self, width: u16) -> u16 {
        self.paragraph(/*tagged*/ false).desired_height(width)
    }
}

pub(crate) struct PickerPromptScreen<'a> {
    pub(crate) tui: &'a mut Tui,
    was_alternate: bool,
    previous_capture: MouseCapture,
}

impl<'a> PickerPromptScreen<'a> {
    pub(crate) fn enter(tui: &'a mut Tui) -> std::io::Result<Self> {
        let screen = Self {
            was_alternate: tui.is_alt_screen_active(),
            previous_capture: tui.mouse_capture,
            tui,
        };
        screen.tui.enter_alt_screen()?;
        if screen.tui.is_alt_screen_active() {
            screen.tui.set_mouse_capture(MouseCapture::Enabled)?;
        }
        Ok(screen)
    }
}

impl Drop for PickerPromptScreen<'_> {
    fn drop(&mut self) {
        if !self.was_alternate && self.tui.is_alt_screen_active() {
            let _ = self.tui.leave_alt_screen();
        }
        let _ = self.tui.set_mouse_capture(self.previous_capture);
    }
}

fn numbered_row(index: usize, label: Line<'static>, is_selected: bool) -> GenericDisplayRow {
    let marker = if is_selected { '›' } else { ' ' };
    let prefix = format!("{marker} {}. ", index + 1);
    let prefix_width = prefix.chars().count();
    let mut spans = vec![prefix.into()];
    // Styled labels carry semantic status colors and accelerator underlines.
    spans.extend(label.spans.into_iter().map(|mut span| {
        span.style = label.style.patch(span.style);
        span
    }));
    GenericDisplayRow {
        name_prefix_spans: spans,
        selection_style: Some(selection_style()),
        wrap_indent: Some(prefix_width),
        ..Default::default()
    }
}

struct PickerOptionRow<'a> {
    rows: [GenericDisplayRow; 1],
    state: ScrollState,
    pointer: Option<(&'a PickerOptionPointer, KeyBinding)>,
}

impl Renderable for PickerOptionRow<'_> {
    fn render(&self, area: Rect, buf: &mut Buffer) {
        render_rows(area, buf, &self.rows, &self.state, self.rows.len(), "");
        if let Some((pointer, binding)) = self.pointer {
            for hit in picker_rows::row_hits(area, &self.rows, &self.state, self.rows.len()) {
                pointer.record_key_area(hit.area, binding, buf);
            }
        }
    }

    fn desired_height(&self, width: u16) -> u16 {
        measure_rows_height(&self.rows, &self.state, self.rows.len(), width)
    }
}

struct PickerOptionList<'a> {
    rows: Vec<GenericDisplayRow>,
    state: ScrollState,
    pointer: Option<&'a PickerOptionPointer>,
}

impl Renderable for PickerOptionList<'_> {
    fn render(&self, area: Rect, buf: &mut Buffer) {
        picker_rows::render_rows(area, buf, &self.rows, &self.state, self.rows.len(), "");
        if let Some(pointer) = self.pointer {
            let rows = picker_rows::row_hits(area, &self.rows, &self.state, self.rows.len());
            if let Some(position) = pointer.position
                && let Some(hit) = rows.iter().find(|hit| hit.area.contains(position))
            {
                buf.set_style(hit.area, crate::style::control_hover_style());
            }
            pointer.area.set(area);
            *pointer.rows.borrow_mut() = rows;
        }
    }

    fn desired_height(&self, width: u16) -> u16 {
        picker_rows::measure_rows_height(&self.rows, &self.state, self.rows.len(), width)
    }
}

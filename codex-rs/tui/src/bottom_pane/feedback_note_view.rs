//! Collects a feedback note with audience-specific disclosure and independent log consent.
//! The editor and submission controls remain visible when the disclosure must scroll.
//! Ctrl+S saves on local connections. Enter sends when uploads are enabled and the paste burst has ended.

use crossterm::event::KeyCode;
use crossterm::event::KeyEvent;
use crossterm::event::KeyModifiers;
use crossterm::event::MouseEvent;
use ratatui::buffer::Buffer;
use ratatui::layout::Position;
use ratatui::layout::Rect;
use ratatui::style::Stylize;
use ratatui::text::Line;
use ratatui::text::Span;
use ratatui::widgets::Clear;
use ratatui::widgets::Paragraph;
use ratatui::widgets::StatefulWidgetRef;
use ratatui::widgets::Widget;
use std::cell::Cell;
use std::cell::RefCell;
use std::time::Instant;

use crate::app_event::AppEvent;
use crate::app_event::FeedbackCategory;
use crate::app_event::FeedbackDestination;
use crate::app_event_sender::AppEventSender;
use crate::key_hint;
use crate::key_hint::has_ctrl_or_alt;
use crate::render::renderable::Renderable;
use crate::terminal_hyperlinks::mark_underlined_hyperlink;
use crate::wrapping::RtOptions;
use crate::wrapping::word_wrap_lines;

use super::CancellationEvent;
use super::bottom_pane_view::BottomPaneView;
use super::feedback_view::FeedbackAudience;
use super::paste_burst::PasteBurst;
use super::pointer_click::PlainClick;
use super::pointer_click::PointerOutcome;
use super::textarea::TextArea;
use super::textarea::TextAreaState;
use super::toggle_list_mouse::hint_segment_hits;
use super::toggle_list_mouse::segment_at;

const SAVE_LOCALLY: key_hint::KeyBinding = key_hint::ctrl(KeyCode::Char('s'));
const FEEDBACK_POLICY_URL: &str = "https://help.openai.com/en/articles/5722486-how-your-data-is-used-to-improve-model-performance";
const EMPLOYEE_FEEDBACK_FAQ_URL: &str = "https://go/codex-employee-feedback-faq";

enum IntroContent {
    Full,
    DisclosureOnly,
}

/// Minimal input overlay to collect an optional feedback note, then submit it
/// through the app-server-managed feedback flow.
pub(crate) struct FeedbackNoteView {
    category: FeedbackCategory,
    turn_id: Option<String>,
    app_event_tx: AppEventSender,
    include_logs: bool,
    upload_audience: Option<FeedbackAudience>,
    can_save: bool,

    // UI state
    textarea: TextArea,
    textarea_state: RefCell<TextAreaState>,
    paste_burst: PasteBurst,
    intro_scroll: Cell<usize>,
    intro_page_height: Cell<usize>,
    intro_area: Cell<Rect>,
    hint_hits: RefCell<Vec<(key_hint::KeyBinding, Rect)>>,
    hint_click: PlainClick<key_hint::KeyBinding>,
    complete: bool,
}

impl FeedbackNoteView {
    pub(crate) fn new(
        category: FeedbackCategory,
        turn_id: Option<String>,
        app_event_tx: AppEventSender,
        include_logs: bool,
        upload_audience: Option<FeedbackAudience>,
        can_save: bool,
    ) -> Self {
        Self {
            category,
            turn_id,
            app_event_tx,
            include_logs,
            upload_audience,
            can_save,
            textarea: TextArea::new(),
            textarea_state: RefCell::new(TextAreaState::default()),
            paste_burst: PasteBurst::default(),
            intro_scroll: Cell::new(0),
            intro_page_height: Cell::new(1),
            intro_area: Cell::default(),
            hint_hits: RefCell::default(),
            hint_click: PlainClick::default(),
            complete: false,
        }
    }

    fn submit(&mut self, destination: FeedbackDestination) {
        let note = self.textarea.text().trim().to_string();
        let reason = if note.is_empty() { None } else { Some(note) };
        self.app_event_tx.send(AppEvent::SubmitFeedback {
            category: self.category,
            reason,
            turn_id: self.turn_id.clone(),
            include_logs: self.include_logs,
            destination,
        });
        self.complete = true;
    }

    fn handle_key_event_at(&mut self, key_event: KeyEvent, now: Instant) {
        match key_event {
            key if SAVE_LOCALLY.is_press(key) => {
                if self.can_save {
                    self.submit(FeedbackDestination::LocalZip);
                }
            }
            KeyEvent {
                code: KeyCode::PageUp,
                ..
            } => {
                self.intro_scroll.set(
                    self.intro_scroll
                        .get()
                        .saturating_sub(self.intro_page_height.get()),
                );
            }
            KeyEvent {
                code: KeyCode::PageDown,
                ..
            } => {
                self.intro_scroll.set(
                    self.intro_scroll
                        .get()
                        .saturating_add(self.intro_page_height.get()),
                );
            }
            KeyEvent {
                code: KeyCode::Esc, ..
            } => {
                self.on_ctrl_c();
            }
            KeyEvent {
                code: KeyCode::Enter,
                modifiers,
                ..
            } => {
                if self.paste_burst.direct_insert_newline_should_insert(now) {
                    self.paste_burst.extend_window(now);
                    self.textarea.insert_str("\n");
                } else if modifiers != KeyModifiers::NONE {
                    self.textarea.input(key_event);
                } else if self.upload_audience.is_some() {
                    self.submit(FeedbackDestination::OpenAi);
                }
            }
            KeyEvent {
                code: KeyCode::Char(_),
                modifiers,
                ..
            } if !has_ctrl_or_alt(modifiers) => {
                let paste_like_burst = self.paste_burst.on_plain_char_no_hold(now).is_some();
                self.textarea.input(key_event);
                if paste_like_burst {
                    self.paste_burst.extend_window(now);
                }
            }
            KeyEvent {
                code: KeyCode::Tab,
                modifiers,
                ..
            } if !has_ctrl_or_alt(modifiers) => {
                let in_paste_burst = self.paste_burst.direct_insert_newline_should_insert(now);
                self.textarea.input(key_event);
                if in_paste_burst {
                    self.paste_burst.extend_window(now);
                }
            }
            other => {
                self.textarea.input(other);
                self.paste_burst.clear_after_explicit_paste();
            }
        }
    }
}

impl BottomPaneView for FeedbackNoteView {
    fn handle_key_event(&mut self, key_event: KeyEvent) {
        self.hint_click.reset();
        self.handle_key_event_at(key_event, Instant::now());
    }

    fn mouse_hover_area(&self, point: Position) -> Option<Rect> {
        self.hint_hits
            .borrow()
            .iter()
            .find_map(|(_, area)| area.contains(point).then_some(*area))
    }

    fn handle_mouse(&mut self, event: MouseEvent) -> bool {
        if let Some(rows) = super::wheel_rows_in(event, self.intro_area.get()) {
            self.hint_click.reset();
            self.intro_scroll
                .set(self.intro_scroll.get().saturating_add_signed(rows.into()));
            return true;
        }
        let hints = &self.hint_hits;
        match self
            .hint_click
            .handle_same_target(event, |x, y| segment_at(&hints.borrow(), x, y))
        {
            PointerOutcome::Ignored => false,
            PointerOutcome::Consumed => true,
            PointerOutcome::Clicked(binding) => {
                let (code, modifiers) = binding.parts();
                self.handle_key_event(KeyEvent::new(code, modifiers));
                true
            }
        }
    }

    fn on_ctrl_c(&mut self) -> CancellationEvent {
        self.complete = true;
        CancellationEvent::Handled
    }

    fn is_complete(&self) -> bool {
        self.complete
    }

    fn handle_paste(&mut self, pasted: String) -> bool {
        if pasted.is_empty() {
            return false;
        }
        self.textarea.insert_str(&pasted);
        self.paste_burst.clear_after_explicit_paste();
        true
    }
}

impl Renderable for FeedbackNoteView {
    fn desired_height(&self, width: u16) -> u16 {
        self.intro_lines(width, IntroContent::Full).len() as u16 + self.input_height(width) + 2u16
    }

    fn cursor_pos(&self, area: Rect) -> Option<(u16, u16)> {
        if area.height < 2 || area.width <= 2 {
            return None;
        }
        let input_area = self.input_area(area);
        let text_area_height = input_area.height.saturating_sub(1);
        if text_area_height == 0 {
            return None;
        }
        let textarea_rect = Rect {
            x: area.x.saturating_add(2),
            y: input_area.y.saturating_add(1),
            width: area.width.saturating_sub(2),
            height: text_area_height,
        };
        let state = *self.textarea_state.borrow();
        self.textarea.cursor_pos_with_state(textarea_rect, state)
    }

    fn render(&self, area: Rect, buf: &mut Buffer) {
        self.intro_area.set(Rect::default());
        self.hint_hits.borrow_mut().clear();
        if area.height == 0 || area.width == 0 {
            return;
        }

        buf.set_style(area, crate::style::user_message_style());

        // Four rows leave room for one intro line; show the disclosure before submission.
        let intro_content = if area.height == 4 {
            IntroContent::DisclosureOnly
        } else {
            IntroContent::Full
        };
        let intro_lines = self.intro_lines(area.width, intro_content);
        let input_area = self.input_area(area);
        let intro_area = Rect {
            height: input_area.y.saturating_sub(area.y),
            ..area
        };
        self.intro_area.set(intro_area);
        let (_, placeholder) = feedback_title_and_placeholder(self.category);
        let input_height = input_area.height;
        let max_scroll = intro_lines
            .len()
            .saturating_sub(usize::from(intro_area.height));
        self.intro_scroll
            .set(self.intro_scroll.get().min(max_scroll));
        self.intro_page_height
            .set(usize::from(intro_area.height.max(1)));

        for (offset, line) in intro_lines
            .iter()
            .skip(self.intro_scroll.get())
            .take(usize::from(intro_area.height))
            .enumerate()
        {
            Paragraph::new(line.clone()).render(
                Rect {
                    x: area.x,
                    y: area.y.saturating_add(offset as u16),
                    width: area.width,
                    height: 1,
                },
                buf,
            );
        }
        if let Some(audience) = self.upload_audience {
            let url = match audience {
                FeedbackAudience::OpenAiEmployee => EMPLOYEE_FEEDBACK_FAQ_URL,
                FeedbackAudience::External => FEEDBACK_POLICY_URL,
            };
            mark_underlined_hyperlink(buf, intro_area, url);
        }

        // Input line
        if input_area.width >= 2 {
            for row in 0..input_area.height {
                Paragraph::new(Line::from(vec![gutter()])).render(
                    Rect {
                        x: input_area.x,
                        y: input_area.y.saturating_add(row),
                        width: 2,
                        height: 1,
                    },
                    buf,
                );
            }

            let text_area_height = input_area.height.saturating_sub(1);
            if text_area_height > 0 {
                if input_area.width > 2 {
                    let blank_rect = Rect {
                        x: input_area.x.saturating_add(2),
                        y: input_area.y,
                        width: input_area.width.saturating_sub(2),
                        height: 1,
                    };
                    Clear.render(blank_rect, buf);
                    buf.set_style(blank_rect, crate::style::user_message_style());
                }
                let textarea_rect = Rect {
                    x: input_area.x.saturating_add(2),
                    y: input_area.y.saturating_add(1),
                    width: input_area.width.saturating_sub(2),
                    height: text_area_height,
                };
                let mut state = self.textarea_state.borrow_mut();
                StatefulWidgetRef::render_ref(&(&self.textarea), textarea_rect, buf, &mut state);
                if self.textarea.text().is_empty() {
                    Paragraph::new(Line::from(placeholder.dim())).render(textarea_rect, buf);
                }
            }
        }

        let hint_blank_y = input_area.y.saturating_add(input_height);
        let hint_spacing = u16::from(area.height > 4);
        if hint_spacing > 0 && hint_blank_y < area.y.saturating_add(area.height) {
            let blank_area = Rect {
                x: area.x,
                y: hint_blank_y,
                width: area.width,
                height: 1,
            };
            Clear.render(blank_area, buf);
            buf.set_style(blank_area, crate::style::user_message_style());
            if max_scroll > 0 {
                Paragraph::new(Line::from(vec![
                    key_hint::plain(KeyCode::PageUp).into(),
                    "/".into(),
                    key_hint::plain(KeyCode::PageDown).into(),
                    " scroll disclosure".into(),
                ]))
                .render(blank_area, buf);
            }
        }

        let hint_y = hint_blank_y.saturating_add(hint_spacing);
        if hint_y < area.y.saturating_add(area.height) {
            let action_line = |save: &str, send: &str| {
                let mut actions = Vec::new();
                if self.can_save {
                    actions.push((SAVE_LOCALLY, save.to_owned()));
                }
                if self.upload_audience.is_some() {
                    actions.push((key_hint::plain(KeyCode::Enter), send.to_owned()));
                }
                actions.push((key_hint::plain(KeyCode::Esc), "cancel".into()));
                let labels = actions
                    .iter()
                    .map(|(key, label)| (key.display_label(), label.clone()))
                    .collect::<Vec<_>>();
                (super::footer::footer_hint_items_line(&labels), actions)
            };
            let (mut hints, mut actions) = action_line("save ZIP", "send to OpenAI");
            if hints.width() > usize::from(area.width) {
                (hints, actions) = action_line("save", "send");
            }
            let hint_area = Rect {
                x: area.x,
                y: hint_y,
                width: area.width,
                height: 1,
            };
            let segments = actions
                .into_iter()
                .map(|(key, label)| (key, format!("{} {label}", key.display_label())))
                .collect::<Vec<_>>();
            *self.hint_hits.borrow_mut() =
                hint_segment_hits(std::slice::from_ref(&hints), hint_area, &segments);
            Paragraph::new(hints).render(hint_area, buf);
        }
    }
}

impl FeedbackNoteView {
    fn input_area(&self, area: Rect) -> Rect {
        // Reserve the editor and submit/cancel hints before allocating disclosure rows.
        let footer_height = if area.height > 4 { 2 } else { 1 };
        let input_height = self
            .input_height(area.width)
            .min(area.height.saturating_sub(footer_height + 1).max(2))
            .min(area.height);
        let intro_height = (self.intro_lines(area.width, IntroContent::Full).len() as u16)
            .min(area.height.saturating_sub(input_height + footer_height));
        Rect {
            y: area.y.saturating_add(intro_height),
            height: input_height,
            ..area
        }
    }

    fn input_height(&self, width: u16) -> u16 {
        let usable_width = width.saturating_sub(2);
        let text_height = self.textarea.desired_height(usable_width).clamp(1, 8);
        text_height.saturating_add(1).min(9)
    }

    fn intro_lines(&self, width: u16, content: IntroContent) -> Vec<Line<'static>> {
        let (title, _) = feedback_title_and_placeholder(self.category);
        let mut lines = match content {
            IntroContent::Full => vec![title.bold().into(), "".into()],
            IntroContent::DisclosureOnly => Vec::new(),
        };
        match self.upload_audience {
            None => lines.push("Feedback uploads are disabled.".dim().into()),
            Some(FeedbackAudience::OpenAiEmployee) => {
                lines.push(
                    "Feedback sent to OpenAI may be used to improve our models and products"
                        .bold()
                        .into(),
                );
                lines.push(Line::from(vec![
                    "By submitting feedback, you agree that OpenAI can use your feedback for safety purposes and internal model training, as explained in more detail ".dim(),
                    "here".fg(crate::style::accent_color()).underlined(),
                    ". Please avoid sharing tented information under NDA, or privileged, HR-related, or sensitive personal information.".dim(),
                ]));
            }
            Some(FeedbackAudience::External) => lines.push(Line::from(vec![
                "Feedback sent to OpenAI can be used to improve ChatGPT. ".dim(),
                "Learn more".fg(crate::style::accent_color()).underlined(),
                ".".dim(),
            ])),
        }
        if self.can_save {
            let disclosure = if self.upload_audience.is_some() {
                "You can also save feedback to a ZIP file, which is not sent to OpenAI."
            } else {
                "You can save feedback to a ZIP file, which is not sent to OpenAI."
            };
            lines.push(disclosure.dim().into());
        }
        word_wrap_lines(
            lines,
            RtOptions::new(usize::from(width.max(1)))
                .initial_indent(Line::from(gutter()))
                .subsequent_indent(Line::from(gutter())),
        )
    }
}

fn gutter() -> Span<'static> {
    "▌ ".fg(crate::style::accent_color())
}

fn feedback_title_and_placeholder(category: FeedbackCategory) -> (String, String) {
    match category {
        FeedbackCategory::BadResult => (
            "Tell us more (bad result)".to_string(),
            "(optional) Write a short description to help us further".to_string(),
        ),
        FeedbackCategory::GoodResult => (
            "Tell us more (good result)".to_string(),
            "(optional) Write a short description to help us further".to_string(),
        ),
        FeedbackCategory::Bug => (
            "Tell us more (bug)".to_string(),
            "(optional) Write a short description to help us further".to_string(),
        ),
        FeedbackCategory::SafetyCheck => (
            "Tell us more (safety check)".to_string(),
            "(optional) Share what was refused and why it should have been allowed".to_string(),
        ),
        FeedbackCategory::Other => (
            "Tell us more (other)".to_string(),
            "(optional) Write a short description to help us further".to_string(),
        ),
    }
}

#[cfg(test)]
#[path = "feedback_note_view_tests.rs"]
mod tests;

//! Archived-session recovery with shared picker rows and scoped terminal ownership.

use crate::bottom_pane::PickerOptionPointer;
use crate::bottom_pane::PickerPromptHints;
use crate::bottom_pane::PickerPromptScreen;
use crate::bottom_pane::clickable_picker_option_list;
use crate::bottom_pane::render_menu_surface;
use crate::key_hint;
use crate::render::Insets;
use crate::render::renderable::FlexRenderable;
use crate::render::renderable::Renderable;
use crate::render::renderable::RenderableExt as _;
use crate::render::renderable::RenderableItem;
use crate::session_start::SessionStartAction;
use crate::tui::Tui;
use crate::tui::TuiEvent;
use codex_protocol::ThreadId;
use color_eyre::Result;
use crossterm::event::KeyCode;
use crossterm::event::KeyEvent;
use crossterm::event::KeyEventKind;
use crossterm::event::KeyModifiers;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Stylize as _;
use ratatui::text::Line;
use ratatui::widgets::Clear;
use ratatui::widgets::Paragraph;
use ratatui::widgets::Widget;
use ratatui::widgets::WidgetRef;
use ratatui::widgets::Wrap;
use tokio_stream::StreamExt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UnarchiveChoice {
    Unarchive,
    Cancel,
    Quit,
}

pub(crate) async fn run_unarchive_prompt(
    tui: &mut Tui,
    thread_id: ThreadId,
    action: SessionStartAction,
    clicks_enabled: bool,
) -> Result<UnarchiveChoice> {
    let mut guard = PromptScreenGuard::enter(tui)?;
    let mut screen = UnarchivePrompt::new(thread_id, action);
    guard.draw(&screen)?;
    guard
        .screen
        .tui
        .discard_pending_input_before_interactive_screen()?;
    let events = guard.screen.tui.prompt_event_stream();
    tokio::pin!(events);
    guard.draw(&screen)?;
    loop {
        let Some(event) = events.next().await else {
            return Ok(UnarchiveChoice::Quit);
        };
        guard.screen.tui.screen_size_for_event(&event)?;
        match event {
            TuiEvent::Key(key) => {
                if let Some(choice) = screen.handle_key(key) {
                    return Ok(choice);
                }
            }
            TuiEvent::Mouse(mouse) if guard.screen.tui.is_alt_screen_active() => {
                if let Some(key) = screen.pointer.handle(mouse, clicks_enabled)
                    && let Some(choice) = screen.handle_key(key)
                {
                    return Ok(choice);
                }
            }
            TuiEvent::FocusLost => screen.pointer.reset(),
            TuiEvent::Paste(_)
            | TuiEvent::Draw
            | TuiEvent::Resize(_)
            | TuiEvent::Resume
            | TuiEvent::FocusGained => {}
            TuiEvent::Mouse(_) => continue,
        }
        guard.draw(&screen)?;
    }
}

/// Keep startup prompts out of normal scrollback when an alternate screen is available.
/// Inline mode owns only its content-height viewport, including when the terminal is resized.
struct PromptScreenGuard<'a> {
    screen: PickerPromptScreen<'a>,
}

impl<'a> PromptScreenGuard<'a> {
    fn enter(tui: &'a mut Tui) -> Result<Self> {
        Ok(Self {
            screen: PickerPromptScreen::enter(tui)?,
        })
    }

    fn draw(&mut self, screen: &UnarchivePrompt) -> Result<()> {
        let tui = &mut *self.screen.tui;
        let height = if tui.is_alt_screen_active() {
            u16::MAX
        } else {
            screen.content().desired_height(tui.terminal.size()?.width)
        };
        tui.draw(height, |frame| {
            frame.render_widget_ref(screen, frame.area());
        })?;
        Ok(())
    }
}

impl Drop for PromptScreenGuard<'_> {
    fn drop(&mut self) {
        let tui = &mut *self.screen.tui;
        let result = if !tui.is_alt_screen_active() {
            let result = tui.terminal.clear();
            let mut area = tui.terminal.viewport_area;
            area.height = 0;
            tui.terminal.set_viewport_area(area);
            result
        } else {
            Ok(())
        };
        if let Err(err) = result {
            tracing::warn!("failed to restore terminal after unarchive prompt: {err}");
        }
    }
}

struct UnarchivePrompt {
    thread_id: ThreadId,
    action: SessionStartAction,
    highlighted: UnarchiveChoice,
    pointer: PickerOptionPointer,
}

impl UnarchivePrompt {
    fn new(thread_id: ThreadId, action: SessionStartAction) -> Self {
        Self {
            thread_id,
            action,
            highlighted: UnarchiveChoice::Unarchive,
            pointer: PickerOptionPointer::default(),
        }
    }

    fn handle_key(&mut self, key: KeyEvent) -> Option<UnarchiveChoice> {
        if key.kind == KeyEventKind::Release {
            return None;
        }
        self.pointer.reset();
        if key.modifiers.contains(KeyModifiers::CONTROL)
            && matches!(key.code, KeyCode::Char('c') | KeyCode::Char('d'))
        {
            return Some(UnarchiveChoice::Quit);
        }
        match key.code {
            KeyCode::Up | KeyCode::Down | KeyCode::Char('k' | 'j') => {
                self.highlighted = match self.highlighted {
                    UnarchiveChoice::Unarchive => UnarchiveChoice::Cancel,
                    UnarchiveChoice::Cancel | UnarchiveChoice::Quit => UnarchiveChoice::Unarchive,
                };
                None
            }
            KeyCode::Char('1' | 'y' | 'Y') => Some(UnarchiveChoice::Unarchive),
            KeyCode::Esc | KeyCode::Char('2' | 'n' | 'N') => Some(UnarchiveChoice::Cancel),
            KeyCode::Enter => Some(self.highlighted),
            _ => None,
        }
    }

    fn content(&self) -> FlexRenderable<'_> {
        let mut column = FlexRenderable::new();
        column.push(/*flex*/ 1, RenderableItem::Borrowed(&""));
        column.push(
            /*flex*/ 0,
            Paragraph::new("This conversation is archived".bold())
                .wrap(Wrap { trim: false })
                .inset(Insets::vh(/*v*/ 0, /*h*/ 2)),
        );
        column.push(
            /*flex*/ 0,
            Paragraph::new(Line::from(self.thread_id.to_string()).dim())
                .wrap(Wrap { trim: false })
                .inset(Insets::vh(/*v*/ 0, /*h*/ 2)),
        );
        let selected_index = match self.highlighted {
            UnarchiveChoice::Unarchive => 0,
            UnarchiveChoice::Cancel | UnarchiveChoice::Quit => 1,
        };
        column.push(
            /*flex*/ 1,
            clickable_picker_option_list(
                vec![
                    format!("Unarchive and {}", self.action.verb()),
                    "Cancel".to_string(),
                ],
                selected_index,
                &self.pointer,
            ),
        );
        column.push(
            /*flex*/ 0,
            PickerPromptHints::new(
                &self.pointer,
                [
                    (key_hint::plain(KeyCode::Enter), " continue"),
                    (key_hint::plain(KeyCode::Esc), " cancel"),
                ],
            )
            .inset(Insets::vh(/*v*/ 0, /*h*/ 2)),
        );
        column.push(/*flex*/ 1, RenderableItem::Borrowed(&""));
        column
    }
}

impl WidgetRef for &UnarchivePrompt {
    fn render_ref(&self, area: Rect, buf: &mut Buffer) {
        self.pointer.clear_geometry();
        Clear.render(area, buf);
        let content = self.content();
        let panel = Rect {
            height: content.desired_height(area.width).min(area.height),
            ..area
        };
        render_menu_surface(panel, buf);
        content.render(panel, buf);
    }
}

#[cfg(test)]
#[path = "unarchive_prompt_tests.rs"]
mod tests;

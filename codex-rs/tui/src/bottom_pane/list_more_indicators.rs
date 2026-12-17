//! Opt-in `↑ N more` / `↓ N more` rows for lists drawn by the shared selection renderer.
//!
//! Pickers built on `picker_areas` already reserve one spacer row directly above and below
//! their result rows, where the plain renderer paints a bare `↑`/`↓` overflow arrow. Lists that
//! opt in here paint a dim count into those spacer rows instead, and can hit-test them so a
//! click jumps to that end of the list. Because the indicators live in the spacer rows, they
//! never take a result row away: selection visibility, row measurement and `row_hits*` are the
//! same as for the plain renderer, and row rectangles never include an indicator line.
//!
//! This is a child module of `selection_popup_common` so it can drive the private row renderers
//! and learn which rows were painted in the same pass.

use crossterm::event::MouseEvent;
use ratatui::buffer::Buffer;
use ratatui::layout::Position;
use ratatui::layout::Rect;
use ratatui::style::Stylize;
use ratatui::text::Line;
use ratatui::widgets::Widget;
use unicode_width::UnicodeWidthStr;

use super::ColumnWidthConfig;
use super::GenericDisplayRow;
use super::RenderedRows;
use super::render_rows_inner;
use super::render_rows_single_line_inner;
use crate::bottom_pane::mouse_hits::ClickOutcome;
use crate::bottom_pane::mouse_hits::ClickTracker;
use crate::bottom_pane::mouse_hits::RowHit;
use crate::bottom_pane::scroll_state::ScrollState;

/// Which end of the list an indicator points at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MoreIndicator {
    Above,
    Below,
}

/// Screen rectangle of one painted indicator (only its text, not the whole spacer row).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct IndicatorHit {
    pub(crate) indicator: MoreIndicator,
    pub(crate) area: Rect,
}

/// Indicator under `(column, row)`, if any.
pub(crate) fn indicator_at(hits: &[IndicatorHit], column: u16, row: u16) -> Option<MoreIndicator> {
    let position = Position::new(column, row);
    hits.iter()
        .find(|hit| hit.area.contains(position))
        .map(|hit| hit.indicator)
}

/// The result rows plus the spacer rows reserved directly above and below them.
///
/// `rows` is the area passed to the row renderer. A spacer with zero height means the layout
/// had no room for it (tiny screens), and no indicator is drawn on that side.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct IndicatorAreas {
    pub(crate) rows: Rect,
    pub(crate) above: Rect,
    pub(crate) below: Rect,
}

impl IndicatorAreas {
    /// Split a list area whose first and last lines are overflow spacers (when it is at least
    /// three lines tall), matching `picker_rows` and the multi-select picker.
    pub(crate) fn with_spacer_edges(area: Rect) -> Self {
        if area.height < 3 {
            return Self {
                rows: area,
                above: Rect::new(area.x, area.y, area.width, 0),
                below: Rect::new(area.x, area.bottom(), area.width, 0),
            };
        }
        Self {
            rows: Rect::new(area.x, area.y + 1, area.width, area.height - 2),
            above: Rect::new(area.x, area.y, area.width, 1),
            below: Rect::new(area.x, area.bottom() - 1, area.width, 1),
        }
    }

    fn union(self) -> Rect {
        self.rows.union(self.above).union(self.below)
    }
}

/// Which shared row renderer draws the rows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum RowsDisplay {
    /// `render_rows_with_col_width_mode`: rows wrap onto several lines.
    #[default]
    Wrapped,
    /// `render_rows_single_line_with_col_width_mode`: one truncated line per row.
    SingleLine,
}

/// Rendering choices for an indicator-enabled list. Use the same value to render and hit-test.
#[derive(Clone, Copy, Debug)]
pub(crate) struct IndicatorOptions {
    pub(crate) display: RowsDisplay,
    pub(crate) column_width: ColumnWidthConfig,
    /// Rows that count toward `N more`; decorative rows such as section breaks can opt out.
    pub(crate) counts_row: fn(&GenericDisplayRow) -> bool,
}

impl IndicatorOptions {
    pub(crate) fn new(display: RowsDisplay, column_width: ColumnWidthConfig) -> Self {
        Self {
            display,
            column_width,
            counts_row: |_| true,
        }
    }

    pub(crate) fn counting_rows(mut self, counts_row: fn(&GenericDisplayRow) -> bool) -> Self {
        self.counts_row = counts_row;
        self
    }
}

/// Render rows like the matching `render_rows*` entry point, then paint `↑ N more` /
/// `↓ N more` into the spacer rows when rows are hidden on that side.
pub(crate) fn render_rows_with_indicators(
    areas: IndicatorAreas,
    buf: &mut Buffer,
    rows_all: &[GenericDisplayRow],
    state: &ScrollState,
    max_results: usize,
    empty_message: &str,
    options: IndicatorOptions,
) -> (RenderedRows, Vec<RowHit>) {
    let (rendered, row_hits) = render_with_row_hits(
        areas.rows,
        buf,
        rows_all,
        state,
        max_results,
        empty_message,
        options,
    );
    for (_, area, text) in indicator_lines(areas, rows_all, &row_hits, rendered, options) {
        let accent = crate::style::accent_color_on(Some(buf[(area.x, area.y)].bg));
        Line::from(text).fg(accent).dim().render(area, buf);
    }
    (rendered, row_hits)
}

/// Rectangles of the indicators `render_rows_with_indicators` paints for the same inputs.
/// Re-runs layout into a scratch buffer, so pass exactly the arguments used to render.
pub(crate) fn indicator_hits(
    areas: IndicatorAreas,
    rows_all: &[GenericDisplayRow],
    state: &ScrollState,
    max_results: usize,
    options: IndicatorOptions,
) -> Vec<IndicatorHit> {
    let mut scratch = Buffer::empty(areas.union());
    let (rendered, row_hits) = render_with_row_hits(
        areas.rows,
        &mut scratch,
        rows_all,
        state,
        max_results,
        "",
        options,
    );
    indicator_lines(areas, rows_all, &row_hits, rendered, options)
        .into_iter()
        .map(|(indicator, area, _)| IndicatorHit { indicator, area })
        .collect()
}

/// Feed a pointer event to an indicator click tracker. Modifier-held presses are not plain
/// clicks and are left to other handlers.
pub(crate) fn indicator_click(
    tracker: &mut ClickTracker<MoreIndicator>,
    event: MouseEvent,
    hits: &[IndicatorHit],
) -> ClickOutcome<MoreIndicator> {
    if !event.modifiers.is_empty() {
        tracker.reset();
        return ClickOutcome::None;
    }
    tracker.handle(event, |column, row| indicator_at(hits, column, row))
}

fn render_with_row_hits(
    area: Rect,
    buf: &mut Buffer,
    rows_all: &[GenericDisplayRow],
    state: &ScrollState,
    max_results: usize,
    empty_message: &str,
    options: IndicatorOptions,
) -> (RenderedRows, Vec<RowHit>) {
    let mut hits = Vec::new();
    let rendered = match options.display {
        RowsDisplay::Wrapped => render_rows_inner(
            area,
            buf,
            rows_all,
            state,
            max_results,
            empty_message,
            options.column_width,
            Some(&mut hits),
        ),
        RowsDisplay::SingleLine => render_rows_single_line_inner(
            area,
            buf,
            rows_all,
            state,
            max_results,
            empty_message,
            options.column_width,
            Some(&mut hits),
        ),
    };
    (rendered, hits)
}

/// Indicator text and placement for one rendered frame.
fn indicator_lines(
    areas: IndicatorAreas,
    rows_all: &[GenericDisplayRow],
    row_hits: &[RowHit],
    rendered: RenderedRows,
    options: IndicatorOptions,
) -> Vec<(MoreIndicator, Rect, String)> {
    let (Some(first), Some(last)) = (row_hits.first(), row_hits.last()) else {
        return Vec::new();
    };
    if areas.rows.height == 0 {
        return Vec::new();
    }
    let count =
        |rows: &[GenericDisplayRow]| rows.iter().filter(|row| (options.counts_row)(row)).count();
    let above = count(rows_all.get(..first.index).unwrap_or_default());
    let below = count(rows_all.get(last.index + 1..).unwrap_or_default());

    let mut lines = Vec::with_capacity(2);
    if rendered.has_above && above > 0 && areas.above.height > 0 {
        lines.push((MoreIndicator::Above, areas.above, format!("↑ {above} more")));
    }
    // A clipped final row hides lines without hiding a whole row.
    if rendered.has_below && areas.below.height > 0 {
        let text = if below > 0 {
            format!("↓ {below} more")
        } else {
            "↓ more".to_string()
        };
        lines.push((MoreIndicator::Below, areas.below, text));
    }
    lines
        .into_iter()
        .filter(|(_, area, _)| area.width > 0)
        .map(|(indicator, area, text)| {
            let width = (UnicodeWidthStr::width(text.as_str()) as u16).min(area.width);
            (
                indicator,
                Rect::new(area.x, area.y, width, /*height*/ 1),
                text,
            )
        })
        .collect()
}

#[cfg(test)]
#[path = "list_more_indicators_tests.rs"]
mod tests;

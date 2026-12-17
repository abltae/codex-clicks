use super::*;
use crate::bottom_pane::selection_popup_common::measure_rows_height_with_col_width_mode;
use crate::bottom_pane::selection_popup_common::render_rows_single_line_with_col_width_mode;
use crate::bottom_pane::selection_popup_common::render_rows_with_col_width_mode;
use crate::bottom_pane::selection_popup_common::row_hits_single_line_with_col_width_mode;
use crate::bottom_pane::selection_popup_common::row_hits_with_col_width_mode;
use crossterm::event::KeyModifiers;
use crossterm::event::MouseButton;
use crossterm::event::MouseEventKind;
use pretty_assertions::assert_eq;
use ratatui::style::Modifier;

const WIDTH: u16 = 24;

fn rows(count: usize) -> Vec<GenericDisplayRow> {
    (0..count)
        .map(|idx| GenericDisplayRow {
            name: format!("Item {idx}"),
            ..Default::default()
        })
        .collect()
}

/// Rows whose descriptions wrap onto two lines at `WIDTH`.
fn wrapped_rows(count: usize) -> Vec<GenericDisplayRow> {
    (0..count)
        .map(|idx| GenericDisplayRow {
            name: format!("Item {idx}"),
            description: Some("a description that wraps".to_string()),
            wrap_indent: Some(2),
            ..Default::default()
        })
        .collect()
}

fn state(selected: usize, scroll_top: usize) -> ScrollState {
    ScrollState {
        selected_idx: Some(selected),
        scroll_top,
    }
}

/// A list of `height` lines at (3, 4) whose first and last lines are spacers.
fn areas(height: u16) -> IndicatorAreas {
    IndicatorAreas::with_spacer_edges(Rect::new(/*x*/ 3, /*y*/ 4, WIDTH, height))
}

fn options(display: RowsDisplay) -> IndicatorOptions {
    IndicatorOptions::new(display, ColumnWidthConfig::default())
}

fn render(
    areas: IndicatorAreas,
    rows: &[GenericDisplayRow],
    state: &ScrollState,
    display: RowsDisplay,
) -> (Buffer, RenderedRows) {
    let mut buf = Buffer::empty(areas.union());
    let (rendered, _) = render_rows_with_indicators(
        areas,
        &mut buf,
        rows,
        state,
        usize::from(areas.rows.height),
        "no matches",
        options(display),
    );
    (buf, rendered)
}

fn line(buf: &Buffer, y: u16) -> String {
    let area = buf.area;
    (area.x..area.right())
        .map(|x| buf[(x, y)].symbol())
        .collect::<String>()
        .trim_end()
        .to_string()
}

fn text(buf: &Buffer) -> String {
    let area = buf.area;
    (area.y..area.bottom())
        .map(|y| line(buf, y))
        .collect::<Vec<_>>()
        .join("\n")
}

fn row_hits_for(
    areas: IndicatorAreas,
    rows: &[GenericDisplayRow],
    state: &ScrollState,
    display: RowsDisplay,
) -> Vec<RowHit> {
    let max = usize::from(areas.rows.height);
    let columns = ColumnWidthConfig::default();
    match display {
        RowsDisplay::Wrapped => row_hits_with_col_width_mode(areas.rows, rows, state, max, columns),
        RowsDisplay::SingleLine => {
            row_hits_single_line_with_col_width_mode(areas.rows, rows, state, max, columns)
        }
    }
}

fn hits(
    areas: IndicatorAreas,
    rows: &[GenericDisplayRow],
    state: &ScrollState,
    display: RowsDisplay,
) -> Vec<IndicatorHit> {
    indicator_hits(
        areas,
        rows,
        state,
        usize::from(areas.rows.height),
        options(display),
    )
}

#[test]
fn no_indicators_when_everything_fits() {
    for display in [RowsDisplay::Wrapped, RowsDisplay::SingleLine] {
        let rows = rows(/*count*/ 3);
        let areas = areas(/*height*/ 7);
        let (buf, rendered) = render(areas, &rows, &state(0, 0), display);
        assert_eq!(rendered.items, 3);
        assert_eq!(line(&buf, areas.above.y), "");
        assert_eq!(line(&buf, areas.below.y), "");
        assert_eq!(hits(areas, &rows, &state(0, 0), display), Vec::new());
    }
}

#[test]
fn counts_hidden_rows_on_each_side() {
    let rows = rows(/*count*/ 20);
    let areas = areas(/*height*/ 7);
    for display in [RowsDisplay::Wrapped, RowsDisplay::SingleLine] {
        for (state, above, below) in [
            (state(0, 0), None, Some("↓ 15 more")),
            (state(10, 8), Some("↑ 8 more"), Some("↓ 7 more")),
            (state(19, 0), Some("↑ 15 more"), None),
        ] {
            let (buf, _) = render(areas, &rows, &state, display);
            assert_eq!(line(&buf, areas.above.y), above.unwrap_or_default().trim());
            assert_eq!(line(&buf, areas.below.y), below.unwrap_or_default().trim());
            let expected: Vec<_> = [
                above.map(|text| (MoreIndicator::Above, areas.above.y, text)),
                below.map(|text| (MoreIndicator::Below, areas.below.y, text)),
            ]
            .into_iter()
            .flatten()
            .map(|(indicator, y, text)| IndicatorHit {
                indicator,
                area: Rect::new(areas.rows.x, y, text.chars().count() as u16, 1),
            })
            .collect();
            assert_eq!(hits(areas, &rows, &state, display), expected);
        }
    }
}

#[test]
fn renders_dim_counts_in_the_spacer_rows() {
    let rows = rows(/*count*/ 12);
    let (buf, _) = render(
        areas(/*height*/ 6),
        &rows,
        &state(5, 3),
        RowsDisplay::SingleLine,
    );
    insta::assert_snapshot!(text(&buf), @"
    ↑ 3 more
    Item 3
    Item 4
    Item 5
    Item 6
    ↓ 5 more
    ");
    assert!(buf[(3, 4)].modifier.contains(Modifier::DIM));
    assert!(buf[(3, 9)].modifier.contains(Modifier::DIM));
}

#[test]
fn selected_row_stays_visible_and_rows_exclude_indicator_lines() {
    for (display, rows) in [
        (RowsDisplay::Wrapped, wrapped_rows(/*count*/ 15)),
        (RowsDisplay::SingleLine, rows(/*count*/ 15)),
    ] {
        let areas = areas(/*height*/ 8);
        for selected in [0, 1, 7, 13, 14] {
            for scroll_top in [0, selected, 14] {
                let state = state(selected, scroll_top);
                let row_hits = row_hits_for(areas, &rows, &state, display);
                assert!(
                    row_hits.iter().any(|hit| hit.index == selected),
                    "{display:?} selected={selected} top={scroll_top} hits={row_hits:?}"
                );
                for hit in &row_hits {
                    assert!(areas.rows.contains(Position::new(hit.area.x, hit.area.y)));
                    assert!(hit.area.bottom() <= areas.rows.bottom());
                }
                for hit in hits(areas, &rows, &state, display) {
                    assert!(!areas.rows.intersects(hit.area), "{hit:?}");
                }
                let (buf, rendered) = render(areas, &rows, &state, display);
                let first = row_hits.first().expect("rows").index;
                let last = row_hits.last().expect("rows").index;
                assert_eq!(rendered.has_above, first > 0);
                assert_eq!(line(&buf, areas.above.y).is_empty(), first == 0);
                assert_eq!(line(&buf, areas.below.y).is_empty(), last == rows.len() - 1);
            }
        }
    }
}

#[test]
fn wrapped_rows_count_whole_rows_not_lines() {
    let rows = wrapped_rows(/*count*/ 6);
    let areas = areas(/*height*/ 6);
    let (buf, rendered) = render(areas, &rows, &state(3, 0), RowsDisplay::Wrapped);
    assert_eq!(rendered.items, 2);
    assert_eq!(line(&buf, areas.above.y), "↑ 2 more");
    assert_eq!(line(&buf, areas.below.y), "↓ 2 more");
}

#[test]
fn measured_height_matches_rendered_rows() {
    for (display, rows) in [
        (RowsDisplay::Wrapped, wrapped_rows(/*count*/ 3)),
        (RowsDisplay::SingleLine, rows(/*count*/ 3)),
    ] {
        let state = state(1, 0);
        let measured = measure_rows_height_with_col_width_mode(
            &rows,
            &state,
            /*max_results*/ 8,
            WIDTH,
            ColumnWidthConfig::default(),
        );
        let areas = IndicatorAreas::with_spacer_edges(Rect::new(0, 0, WIDTH, measured + 2));
        let (_, rendered) = render(areas, &rows, &state, display);
        assert_eq!(rendered.lines, measured);
        assert_eq!(rendered.items, 3);
        assert_eq!(hits(areas, &rows, &state, display), Vec::new());
    }
}

#[test]
fn tiny_lists_have_no_room_for_indicators() {
    let rows = rows(/*count*/ 10);
    for height in [1, 2] {
        let areas = areas(height);
        assert_eq!(areas.rows.height, height);
        let (buf, rendered) = render(areas, &rows, &state(5, 0), RowsDisplay::SingleLine);
        assert!(rendered.items > 0);
        assert!(!text(&buf).contains("more"));
        assert_eq!(
            hits(areas, &rows, &state(5, 0), RowsDisplay::SingleLine),
            Vec::new()
        );
    }
}

#[test]
fn rows_match_the_plain_renderer() {
    for (display, rows) in [
        (RowsDisplay::Wrapped, wrapped_rows(/*count*/ 9)),
        (RowsDisplay::SingleLine, rows(/*count*/ 9)),
    ] {
        let state = state(4, 2);
        let areas = areas(/*height*/ 7);
        let (with_indicators, rendered) = render(areas, &rows, &state, display);
        let mut plain = Buffer::empty(areas.union());
        let max = usize::from(areas.rows.height);
        let columns = ColumnWidthConfig::default();
        let plain_rendered = match display {
            RowsDisplay::Wrapped => render_rows_with_col_width_mode(
                areas.rows,
                &mut plain,
                &rows,
                &state,
                max,
                "no matches",
                columns,
            ),
            RowsDisplay::SingleLine => render_rows_single_line_with_col_width_mode(
                areas.rows,
                &mut plain,
                &rows,
                &state,
                max,
                "no matches",
                columns,
            ),
        };
        assert_eq!(rendered.lines, plain_rendered.lines);
        assert_eq!(rendered.items, plain_rendered.items);
        for y in areas.rows.y..areas.rows.bottom() {
            assert_eq!(line(&with_indicators, y), line(&plain, y));
        }
    }
}

#[test]
fn section_rows_can_be_left_out_of_counts() {
    let mut rows = rows(/*count*/ 10);
    rows.insert(
        1,
        GenericDisplayRow {
            name: "---".to_string(),
            is_disabled: true,
            ..Default::default()
        },
    );
    let areas = areas(/*height*/ 5);
    let mut buf = Buffer::empty(areas.union());
    render_rows_with_indicators(
        areas,
        &mut buf,
        &rows,
        &state(10, 0),
        usize::from(areas.rows.height),
        "",
        options(RowsDisplay::SingleLine).counting_rows(|row| row.name != "---"),
    );
    assert_eq!(line(&buf, areas.above.y), "↑ 7 more");
}

#[test]
fn empty_list_shows_placeholder_without_indicators() {
    let areas = areas(/*height*/ 5);
    let (buf, _) = render(areas, &[], &ScrollState::new(), RowsDisplay::Wrapped);
    assert_eq!(line(&buf, areas.rows.y), "no matches");
    assert_eq!(line(&buf, areas.above.y), "");
    assert_eq!(line(&buf, areas.below.y), "");
}

#[test]
fn indicator_click_requires_plain_press_and_release() {
    let hits = [IndicatorHit {
        indicator: MoreIndicator::Below,
        area: Rect::new(3, 9, 9, 1),
    }];
    let event = |kind, column, modifiers| MouseEvent {
        kind,
        column,
        row: 9,
        modifiers,
    };
    let down = MouseEventKind::Down(MouseButton::Left);
    let up = MouseEventKind::Up(MouseButton::Left);
    let mut tracker = ClickTracker::default();

    assert_eq!(
        indicator_click(&mut tracker, event(down, 4, KeyModifiers::NONE), &hits),
        ClickOutcome::Pressed(MoreIndicator::Below)
    );
    assert_eq!(
        indicator_click(&mut tracker, event(up, 4, KeyModifiers::NONE), &hits),
        ClickOutcome::Clicked(MoreIndicator::Below)
    );

    // Past the text, the spacer row is not a target.
    assert_eq!(
        indicator_click(&mut tracker, event(down, 12, KeyModifiers::NONE), &hits),
        ClickOutcome::None
    );

    for modifiers in [
        KeyModifiers::SHIFT,
        KeyModifiers::CONTROL,
        KeyModifiers::ALT,
        KeyModifiers::SUPER,
    ] {
        assert_eq!(
            indicator_click(&mut tracker, event(down, 4, modifiers), &hits),
            ClickOutcome::None
        );
        assert_eq!(
            indicator_click(&mut tracker, event(up, 4, modifiers), &hits),
            ClickOutcome::None
        );
    }
}

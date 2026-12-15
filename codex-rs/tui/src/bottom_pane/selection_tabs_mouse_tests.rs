//! Tab-strip hit regions match the painted labels and overflow arrows.

use super::*;
use crossterm::event::KeyModifiers;
use crossterm::event::MouseButton;
use crossterm::event::MouseEventKind;
use pretty_assertions::assert_eq;

fn mouse(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
    MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    }
}

fn recorded(labels: &[&str], active_idx: usize, area: Rect) -> (TabBarHits, Buffer) {
    let mut buf = Buffer::empty(area);
    let hits = TabBarHits::default();
    hits.record(render_filled_tab_bar(labels, active_idx, area, &mut buf));
    (hits, buf)
}

#[test]
fn tab_hits_cover_painted_labels() {
    let area = Rect::new(
        /*x*/ 4, /*y*/ 7, /*width*/ 40, /*height*/ 1,
    );
    let (hits, buf) = recorded(&["All", "Common", "Debug"], /*active_idx*/ 0, area);
    let strip = (area.left()..area.right())
        .map(|x| buf[(x, area.y)].symbol())
        .collect::<String>();
    for (idx, label) in ["All", "Common", "Debug"].iter().enumerate() {
        let col = area.x + strip.find(label).unwrap() as u16;
        assert_eq!(hits.tab_at(col, area.y), Some(idx), "{label}");
        assert_eq!(hits.tab_at(col, area.y + 1), None);
    }
    // The single-cell gap between tabs is not a target.
    let gap = area.x + strip.find("Common").unwrap() as u16 - 2;
    assert_eq!(hits.tab_at(gap, area.y), None);
}

#[test]
fn tab_hits_map_overflow_arrows_to_hidden_neighbors() {
    let labels = ["All", "Common", "Customized (3)", "Unbound (4)", "App"];
    let area = Rect::new(
        /*x*/ 0, /*y*/ 0, /*width*/ 20, /*height*/ 1,
    );
    let (hits, buf) = recorded(&labels, /*active_idx*/ 2, area);
    assert_eq!(buf[(0, 0)].symbol(), "‹");
    assert_eq!(buf[(19, 0)].symbol(), "›");
    assert_eq!(hits.tab_at(0, 0), Some(1));
    assert_eq!(hits.tab_at(19, 0), Some(3));
}

#[test]
fn tab_hits_click_drag_and_rerender() {
    let area = Rect::new(
        /*x*/ 0, /*y*/ 0, /*width*/ 40, /*height*/ 1,
    );
    let (mut hits, _) = recorded(&["All", "Common"], /*active_idx*/ 0, area);
    let down = MouseEventKind::Down(MouseButton::Left);
    let up = MouseEventKind::Up(MouseButton::Left);
    assert_eq!(
        hits.handle_mouse(mouse(down, 7, 0)),
        PointerOutcome::Consumed
    );
    assert_eq!(
        hits.handle_mouse(mouse(up, 7, 0)),
        PointerOutcome::Clicked(1)
    );

    hits.handle_mouse(mouse(down, 7, 0));
    hits.handle_mouse(mouse(MouseEventKind::Drag(MouseButton::Left), 1, 0));
    assert_eq!(hits.handle_mouse(mouse(up, 7, 0)), PointerOutcome::Consumed);

    // Hidden strips are not clickable.
    hits.record(Vec::new());
    assert_eq!(
        hits.handle_mouse(mouse(down, 7, 0)),
        PointerOutcome::Ignored
    );
}

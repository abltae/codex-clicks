//! The bottom pane routes pointer events to its top view, honoring `tui.mouse_clicks`.

use super::super::tests::test_pane;
use super::*;
use crate::app_event::AppEvent;
use crate::app_event_sender::AppEventSender;
use crate::bottom_pane::BottomPaneView;
use crate::bottom_pane::list_selection_view::SelectionItem;
use crate::bottom_pane::list_selection_view::SelectionViewParams;
use crate::render::renderable::Renderable;
use crossterm::event::KeyModifiers;
use crossterm::event::MouseButton;
use pretty_assertions::assert_eq;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use std::cell::RefCell;
use std::rc::Rc;
use tokio::sync::mpsc::unbounded_channel;

/// Records every pointer event it receives and claims all of them.
struct RecordingView {
    events: Rc<RefCell<Vec<MouseEventKind>>>,
    complete: bool,
}

impl Renderable for RecordingView {
    fn render(&self, _area: Rect, _buf: &mut Buffer) {}

    fn desired_height(&self, _width: u16) -> u16 {
        1
    }
}

impl BottomPaneView for RecordingView {
    fn handle_mouse(&mut self, event: MouseEvent) -> bool {
        self.events.borrow_mut().push(event.kind);
        if event.kind == MouseEventKind::Up(MouseButton::Left) {
            self.complete = true;
        }
        true
    }

    fn is_complete(&self) -> bool {
        self.complete
    }
}

fn mouse(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
    MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    }
}

const KINDS: [MouseEventKind; 5] = [
    MouseEventKind::Moved,
    MouseEventKind::ScrollDown,
    MouseEventKind::Down(MouseButton::Left),
    MouseEventKind::Drag(MouseButton::Left),
    MouseEventKind::ScrollUp,
];

#[test]
fn mouse_footer_replays_only_a_matching_painted_hint() {
    let (tx, _rx) = unbounded_channel();
    let mut pane = test_pane(AppEventSender::new(tx));
    let action =
        FooterAction::Shortcut(crate::key_hint::plain(crossterm::event::KeyCode::F(12)).into());
    let area = Rect::new(4, 2, 8, 1);
    pane.composer.footer_pointer.record(action, area);
    assert_eq!(pane.mouse_hover_area((4, 2).into()), Some(area));
    assert_eq!(
        pane.handle_footer_mouse(mouse(MouseEventKind::Down(MouseButton::Left), 4, 2)),
        PointerOutcome::Consumed
    );
    assert_eq!(
        pane.handle_footer_mouse(mouse(MouseEventKind::Up(MouseButton::Left), 5, 2)),
        PointerOutcome::Clicked(action)
    );
    pane.set_mouse_clicks_enabled(false);
    assert_eq!(pane.mouse_hover_area((4, 2).into()), None);
    assert_eq!(
        pane.handle_footer_mouse(mouse(MouseEventKind::Down(MouseButton::Left), 4, 2)),
        PointerOutcome::Ignored
    );
}

#[test]
fn mouse_footer_opens_agents_from_the_painted_hint() {
    let (tx, mut rx) = unbounded_channel();
    let mut pane = test_pane(AppEventSender::new(tx));
    pane.enable_agents_navigation();
    let area = Rect::new(0, 0, 90, 10);
    pane.render(area, &mut Buffer::empty(area));
    let hit = area
        .positions()
        .find_map(|point| {
            pane.composer
                .footer_pointer
                .target_at(point)
                .and_then(|(action, rect)| (action == FooterAction::OpenAgents).then_some(rect))
        })
        .unwrap();
    assert_eq!(
        pane.handle_footer_mouse(mouse(MouseEventKind::Down(MouseButton::Left), hit.x, hit.y)),
        PointerOutcome::Consumed
    );
    assert_eq!(
        pane.handle_footer_mouse(mouse(
            MouseEventKind::Up(MouseButton::Left),
            hit.x + 1,
            hit.y
        )),
        PointerOutcome::Consumed
    );
    assert!(
        std::iter::from_fn(|| rx.try_recv().ok())
            .any(|event| matches!(event, AppEvent::OpenAgentsOverview))
    );
}

#[test]
fn mouse_footer_interrupt_replays_across_wrapped_preview_rows() {
    let (tx, _rx) = unbounded_channel();
    let mut pane = test_pane(AppEventSender::new(tx));
    pane.pending_input_preview
        .pending_steers
        .push("next message".into());
    let area = Rect::new(6, 3, 32, 12);
    let mut buffer = Buffer::empty(area);
    pane.pending_input_preview.render(area, &mut buffer);
    let hits: Vec<_> = area
        .rows()
        .filter_map(|row| {
            row.positions()
                .find_map(|point| pane.mouse_hover_area(point))
        })
        .collect();
    assert!(hits.len() > 1, "{hits:?}");
    assert_eq!(
        pane.handle_footer_mouse(mouse(
            MouseEventKind::Down(MouseButton::Left),
            hits[0].x,
            hits[0].y
        )),
        PointerOutcome::Consumed
    );
    assert_eq!(
        pane.handle_footer_mouse(mouse(
            MouseEventKind::Up(MouseButton::Left),
            hits[1].x,
            hits[1].y
        )),
        PointerOutcome::Clicked(FooterAction::Shortcut(
            crate::key_hint::plain(crossterm::event::KeyCode::Esc).into()
        ))
    );
    pane.set_mouse_clicks_enabled(false);
    assert_eq!(pane.mouse_hover_area((hits[0].x, hits[0].y).into()), None);
}

#[test]
fn routes_pointer_events_to_the_top_view_only() {
    let (tx, _rx) = unbounded_channel();
    let mut pane = test_pane(AppEventSender::new(tx));
    assert!(pane.mouse_clicks_enabled(), "clicks default to on");
    assert!(!pane.handle_view_mouse(mouse(MouseEventKind::ScrollDown, 1, 1)));

    let covered = Rc::new(RefCell::new(Vec::new()));
    let top = Rc::new(RefCell::new(Vec::new()));
    for events in [&covered, &top] {
        pane.push_view(Box::new(RecordingView {
            events: events.clone(),
            complete: false,
        }));
    }
    for kind in KINDS {
        assert!(pane.handle_view_mouse(mouse(kind, 1, 1)));
    }
    assert_eq!(*top.borrow(), KINDS.to_vec());
    assert!(covered.borrow().is_empty());

    // Completing the top view on a consumed event pops it like a key would.
    assert!(pane.handle_view_mouse(mouse(MouseEventKind::Up(MouseButton::Left), 1, 1)));
    assert_eq!(pane.view_stack.len(), 1);
}

#[test]
fn disabled_mouse_clicks_forward_only_the_wheel() {
    let (tx, _rx) = unbounded_channel();
    let mut pane = test_pane(AppEventSender::new(tx));
    pane.set_mouse_clicks_enabled(/*enabled*/ false);
    let events = Rc::new(RefCell::new(Vec::new()));
    pane.push_view(Box::new(RecordingView {
        events: events.clone(),
        complete: false,
    }));

    let consumed: Vec<bool> = KINDS
        .into_iter()
        .chain([MouseEventKind::Up(MouseButton::Left)])
        .map(|kind| pane.handle_view_mouse(mouse(kind, 1, 1)))
        .collect();
    assert_eq!(consumed, vec![false, true, false, false, true, false]);
    assert_eq!(
        *events.borrow(),
        vec![MouseEventKind::ScrollDown, MouseEventKind::ScrollUp]
    );
    assert!(pane.has_active_modal());
}

#[test]
fn click_through_pane_accepts_and_next_popup_ignores_the_stray_release() {
    let (tx, mut rx) = unbounded_channel();
    let mut pane = test_pane(AppEventSender::new(tx));
    let params = |name: &'static str| SelectionViewParams {
        title: Some("Choose".to_string()),
        items: vec![SelectionItem {
            name: name.to_string(),
            dismiss_on_select: true,
            actions: vec![Box::new(move |tx| {
                tx.send(AppEvent::UpdateModel(name.to_string()))
            })],
            ..Default::default()
        }],
        ..Default::default()
    };
    let area = Rect::new(
        /*x*/ 0, /*y*/ 10, /*width*/ 60, /*height*/ 10,
    );
    let row_of = |pane: &BottomPane, text: &str| {
        let mut buf = Buffer::empty(area);
        pane.render(area, &mut buf);
        (area.top()..area.bottom())
            .flat_map(|row| (area.left()..area.right()).map(move |column| (column, row)))
            .find(|&(column, row)| {
                (column..area.right())
                    .map(|column| buf[(column, row)].symbol())
                    .collect::<String>()
                    .starts_with(text)
            })
            .unwrap_or_else(|| panic!("{text:?} not rendered"))
    };
    let models = |rx: &mut tokio::sync::mpsc::UnboundedReceiver<AppEvent>| {
        std::iter::from_fn(|| rx.try_recv().ok())
            .filter_map(|event| match event {
                AppEvent::UpdateModel(model) => Some(model),
                _ => None,
            })
            .collect::<Vec<_>>()
    };

    pane.show_selection_view(params("first"));
    let (column, row) = row_of(&pane, "first");
    assert!(pane.handle_view_mouse(mouse(MouseEventKind::Down(MouseButton::Left), column, row)));
    assert!(pane.handle_view_mouse(mouse(MouseEventKind::Up(MouseButton::Left), column, row)));
    assert_eq!(models(&mut rx), vec!["first".to_string()]);
    assert!(!pane.has_active_modal());

    // The follow-up popup (e.g. reasoning effort after /model) sees a release it never pressed.
    pane.show_selection_view(params("second"));
    let (column, row) = row_of(&pane, "second");
    assert!(!pane.handle_view_mouse(mouse(MouseEventKind::Up(MouseButton::Left), column, row)));
    assert!(models(&mut rx).is_empty());
    assert!(pane.has_active_modal());
}

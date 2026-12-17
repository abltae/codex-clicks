#![cfg(test)]

use super::*;
use pretty_assertions::assert_eq;

#[tokio::test]
async fn mouse_sidebar_chooser_down_hint_moves_the_choice() -> Result<()> {
    let (mut app, _events, _ops) = make_test_app_with_channels().await;
    let parent = ThreadId::new();
    app.configure_test_thread(parent);
    app.chat_widget.replay_thread_turns(
        vec![test_turn("parent-turn", TurnStatus::Completed, Vec::new())],
        crate::chatwidget::ReplayKind::ResumeInitialMessages,
    );
    app.bind_thread_view(Some(parent));
    app.primary_thread_id = Some(parent);
    let pane = app.sidebar_mut();
    pane.show(
        sidebar::SidebarContent::Chooser,
        sidebar::PaneFocus::Sidebar,
    );
    pane.update_saved_chats(vec![ThreadId::new().into()]);
    pane.choice = 0;
    enable_side_retention(&mut app)?;
    app.local_settings.tui.animations = false;
    app.local_settings.tui.sidebar_width_percent = Some(40);
    let mut tui = crate::tui::test_support::make_test_tui()?;
    tui.set_owned_screen(/*owned*/ true)?;
    let mut server = start_config_write_test_app_server(&app).await?;
    let frame = side_frame(&mut app, &mut tui, Size::new(160, 24))?;
    let hit = app
        .conversation_frame
        .sidebar_targets
        .iter()
        .find_map(|(target, hit)| {
            matches!(
                target,
                side_focus::SidebarTarget::Footer(crate::sidebar_chooser::ChooserAction::Navigate(
                    crate::keymap::ListAction::MoveDown
                ))
            )
            .then_some(*hit)
        })
        .unwrap_or_else(|| panic!("missing chooser move hint:\n{frame}"));
    for (kind, column) in [
        (MouseEventKind::Down(MouseButton::Left), hit.x),
        (MouseEventKind::Up(MouseButton::Left), hit.x),
    ] {
        boxed_future!(app.handle_tui_event(&mut tui, &mut server, mouse(kind, column, hit.y)))
            .await?;
    }
    assert_eq!(app.sidebar().unwrap().choice, 1);
    app.sidebar_mut().creation = Some(sidebar::SideCreation {
        owner: server.backend_id(),
        state: sidebar::CreationState::Failed {
            message: "Side chat creation failed. ".repeat(6),
            cleanup: None,
        },
        message: None,
    });
    let frame = side_frame(&mut app, &mut tui, Size::new(160, 24))?;
    let back = app
        .conversation_frame
        .sidebar_targets
        .iter()
        .find_map(|(target, hit)| {
            matches!(
                target,
                side_focus::SidebarTarget::Footer(crate::sidebar_chooser::ChooserAction::Back)
            )
            .then_some(*hit)
        })
        .unwrap_or_else(|| panic!("missing creation failure back hint:\n{frame}"));
    for (kind, column) in [
        (MouseEventKind::Down(MouseButton::Left), back.x),
        (MouseEventKind::Up(MouseButton::Left), back.x + 1),
    ] {
        boxed_future!(app.handle_tui_event(&mut tui, &mut server, mouse(kind, column, back.y)))
            .await?;
    }
    assert!(app.sidebar().unwrap().creation.is_none());
    server.shutdown().await?;
    Ok(())
}

#[tokio::test]
async fn hovering_a_saved_chat_highlights_both_lines_without_moving_selection() -> Result<()> {
    let (mut app, _events, _ops) = make_test_app_with_channels().await;
    let parent = ThreadId::new();
    let child = ThreadId::new();
    app.configure_test_thread(parent);
    app.chat_widget.replay_thread_turns(
        vec![test_turn("parent-turn", TurnStatus::Completed, Vec::new())],
        crate::chatwidget::ReplayKind::ResumeInitialMessages,
    );
    app.bind_thread_view(Some(parent));
    app.primary_thread_id = Some(parent);
    let pane = app.sidebar_mut();
    pane.show(
        sidebar::SidebarContent::Chooser,
        sidebar::PaneFocus::Sidebar,
    );
    pane.update_saved_chats(vec![child.into()]);
    pane.latest_prompts.insert(child, "Hover preview".into());
    pane.choice = 0;
    let choice = pane.choice;
    enable_side_retention(&mut app)?;
    app.local_settings.tui.animations = false;

    let mut tui = crate::tui::test_support::make_test_tui()?;
    tui.set_owned_screen(/*owned*/ true)?;
    let mut app_server = start_config_write_test_app_server(&app).await?;
    let size = Size::new(/*width*/ 100, /*height*/ 18);
    let colors = crate::terminal_probe::DefaultColors {
        fg: (224, 224, 224),
        bg: (20, 20, 20),
    };
    let mut redraws = crate::tui::test_support::record_frame_requests(&mut tui);
    let frame = side_frame(&mut app, &mut tui, size)?;
    let heading = frame
        .lines()
        .position(|line| line.contains("Side chats  "))
        .expect("side chats heading is visible") as u16;
    let row = app
        .conversation_frame
        .sidebar_targets
        .iter()
        .find_map(|(target, area)| {
            matches!(target, side_focus::SidebarTarget::Row(1)).then_some(*area)
        })
        .expect("saved chat row is visible");
    assert_eq!(row.height, 2);
    let column = row.right() - 1;
    let mut styles = Vec::new();
    for (name, y, redraw) in [
        ("preview", row.y + 1, true),
        ("title", row.y, false),
        ("heading", heading, true),
    ] {
        while redraws.try_recv().is_ok() {}
        let event = mouse(MouseEventKind::Moved, column, y);
        boxed_future!(app.handle_tui_event(&mut tui, &mut app_server, event)).await?;
        assert_eq!(redraws.try_recv().is_ok(), redraw, "{name}");
        crate::terminal_palette::with_test_default_colors(Some(colors), || {
            side_frame(&mut app, &mut tui, size)
        })?;
        let buffer = tui.terminal.previous_buffer();
        let fill = [row.y, row.y + 1].map(|y| buffer[(column, y)].bg);
        styles.push(format!("{name} title/preview fills {fill:?}"));
        assert_eq!(app.sidebar().unwrap().choice, choice);
    }
    insta::assert_snapshot!(styles.join("\n"), @"
    preview title/preview fills [Rgb(80, 80, 80), Rgb(80, 80, 80)]
    title title/preview fills [Rgb(80, 80, 80), Rgb(80, 80, 80)]
    heading title/preview fills [Reset, Reset]
    ");
    app_server.shutdown().await?;
    Ok(())
}

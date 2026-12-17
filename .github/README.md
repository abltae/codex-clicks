# Codex Clicks

My fork of the [OpenAI Codex CLI](https://github.com/openai/codex) adds mouse clicks, hover highlighting, and wheel scrolling to the fullscreen terminal UI.

- Click slash commands and file, mention, and skill suggestions in the composer.
- Pick models and reasoning effort, answer approvals, switch settings tabs, and toggle or submit options.
- Click displayed select and back shortcuts in supported pickers. In standalone pagers (for example, `/diff` with the conversation workspace disabled), use the wheel to scroll or click the displayed navigation and close shortcuts.
- Click `/status` tabs, individual fields to copy their values, or its copy-all and close shortcuts. Use the wheel to scroll the report.
- Click a working-directory option when resuming or forking, choose whether to unarchive a conversation, and click the update and model-migration prompt controls. Their displayed footer shortcuts are clickable too.
- Use the mouse in startup hook review to review hooks, trust them, or continue without trusting them. In the hooks browser, click an event or handler to inspect it, click the available action shortcuts, and scroll the list with the wheel.
- Scroll the feedback disclosure and click the available save, send, or cancel shortcuts.
- Scroll asynchronous question choices and click a choice to answer or open the Other input.
- In reverse history search, use the wheel to browse matches and click the accept or cancel hint.
- Click **← for agents** to open the overview. Click task rows, filters, Show More, or footer actions such as **? help** and **Esc back**. In provider forms, click a field or Save and use the wheel to move between fields.
- Click a choice in an MCP form, cancel key capture, or scroll and close the keypress inspector.
- Click an image or large paste placeholder’s × to remove it, or click the edit hint to bring the last queued message back into the composer.
- Click painted composer hints for shortcuts, queueing, interrupt, and Esc-Esc backtracking. The shortcut guide’s Close hint and the pending-message interrupt hint work by click, even when the interrupt hint wraps.
- Click a sign-in method in onboarding. In folder access prompts, click the choice and the confirmation hint to grant trust, or click the back or quit action.
- Scroll with the wheel, drag the scrollbar thumb, or click the track, arrows, and `↑/↓ N more` rows.
- Expand or collapse tool results in the transcript, and click a previous session in `/resume` or `/fork`.
- Click transcript search and selection shortcuts, and use the displayed path, link, and navigation controls in the sidebar document reader or chooser.
- Click actions in the shortcut guide’s list or keyboard diagram, and click the guide’s view and modifier controls. Open **Shortcuts** from a draft to send or queue it directly from the guide.
- Use the same row and footer controls in the docked and undocked Agents views, or click **Esc to cancel** while switching chats in scrollback.

## Demo

![Codex Clicks fullscreen mouse demo](assets/demo.gif)

[Watch the same demo as an MP4](assets/demo.mp4). Recorded in the real TUI with a local demo provider.

## Setup

You’ll need macOS or Linux, Git, the Rust toolchain pinned by the repository (install it via [rustup](https://rustup.rs/)), native build tools, and the [official Codex CLI](https://github.com/openai/codex#readme). For automatic rebuilds, use the official standalone install with its auto-updater enabled.

```sh
git clone --branch clicks https://github.com/abltae/codex-clicks.git ~/Documents/codex-fork
cd ~/Documents/codex-fork
git remote add upstream https://github.com/openai/codex.git
./fork/install.sh
```

Open a new zsh terminal, then run:

```sh
codex-fork-update   # builds and tests the fork before activating it
codex
```

If your official install doesn’t write an auto-update version file, use `codex-fork-update --latest` for the initial build instead.

The installer links `codex`, `codex-vanilla`, and `codex-fork-update` into `~/bin`. Its marked `~/.zshrc` block puts that directory first on `PATH` and aliases `codex` to the fork launcher so it still wins if VS Code or Devin rearranges `PATH`. In an editor terminal, run `type codex` to check what will run, or launch `~/bin/codex` directly. The launcher falls back to official Codex until the first fork build is installed; `codex-vanilla` always runs the official CLI.

## Mouse settings

Clicks and hover need the alternate-screen TUI and a terminal that forwards mouse events. Don’t pass `--no-alt-screen` when trying the demo. To disable clicks and hover but keep wheel navigation, set this in `~/.codex/config.toml`:

```toml
[tui]
mouse_clicks = false
```

## Updates, rollback, and uninstall

When official Codex auto-updates, the next interactive launch can start a fork rebuild in the background. The current build stays active until the new one builds and passes the mouse tests. Run `codex-fork-update` to rebuild manually and `codex-fork-update --status` to see the active release and last update log.

To roll back, list `~/.codex-fork/releases` and repoint the active symlink to a retained release (replace the example version with one you have):

```sh
ls ~/.codex-fork/releases
ln -sfn releases/0.177.4-clicks ~/.codex-fork/current
```

Run `./fork/install.sh --uninstall` from the checkout to remove the launcher links and zsh block, then open a new shell. See the [launcher and updater guide](../fork/README.md) for more options.

Based on [OpenAI Codex](https://github.com/openai/codex), licensed under [Apache 2.0](../LICENSE).

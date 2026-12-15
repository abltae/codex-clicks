# codex-fork: mouse-click Codex, kept in step with upstream

The `clicks` branch carries our mouse-click patches on top of an upstream
release tag (recorded in `fork/BASE_TAG`). These scripts rebuild the patches
for each new OpenAI release and keep `codex` pointing at the newest good build.

## How it works

- OpenAI's own auto-updater stays on, untouched. When it installs a new
  release it writes `~/.codex/packages/standalone/auto-update-version`. That
  file tells us a new release exists.
- `codex` (the `codex-launcher` script) runs `~/.codex-fork/current/codex`.
  Before it does, it compares the official version with the fork's last good
  build (from `~/.codex-fork/state`). If the official one is newer, it starts
  `codex-fork-update` in the background, fully detached and at lower priority,
  and prints one dim line. You keep using the old fork build until the new one
  is ready. This check reads two small files: no git, network or cargo. It
  only runs for interactive TTY sessions (`codex`, `codex "prompt"`,
  `codex resume`, `codex fork`, `codex agents`). `codex exec`, other
  subcommands, `--help`/`--version` and anything with stdout not a TTY never
  print a notice or start a rebuild.
- `codex-fork-update` works in its own worktree
  (`~/Documents/codex-fork-wt/_release`), so your checkout is never left
  mid-rebase. It runs `git fetch upstream --tags`, then
  `git rebase --onto rust-v<new> <BASE_TAG> clicks` on a branch named
  `clicks-<new>`. Next it builds with
  `cargo build --release -p codex-cli --bin codex` and runs
  `cargo test -p codex-tui --lib mouse` (at least one test must match).
  It then installs the build to `~/.codex-fork/releases/<ver>-clicks/` and
  switches `~/.codex-fork/current` with an atomic rename. The newest 3
  releases are kept.
- After a successful rebase, `clicks` is moved to the rebased branch and the
  old tip is kept as `clicks-backup-<oldver>`. `fork/BASE_TAG` is updated. If
  `clicks` is checked out with uncommitted changes, it is left alone and the
  log says how to adopt the new branch.
- Version stamping: source builds report `0.0.0` (from
  `[workspace.package] version` in `codex-rs/Cargo.toml`), and the TUI treats
  `0.0.0` as a dev build. Upstream release tags already contain the commit
  that sets the real version, so after the rebase the version is normally
  right already. If it isn't, the script sets it for the build and then
  restores `Cargo.toml`/`Cargo.lock` with `git checkout`. The build fails if
  `codex --version` doesn't report the target version.
- Release layout mirrors the official package: `bin/codex` is our build.
  `bin/codex-code-mode-host`, `bin/codex-exec-server`, `codex-path/rg`,
  `codex-resources/` and `codex-package.json` are copied (APFS clones) from
  the matching official release, so the fork finds its helpers the same way
  the official binary does.

## Commands

| command | what it does |
|---|---|
| `codex ...` | fork build (falls back to official if no fork build exists) |
| `codex-vanilla ...` | official binary, always |
| `codex-fork-update` | rebuild for the version OpenAI's updater installed |
| `codex-fork-update --latest` | rebuild for the newest stable upstream tag |
| `codex-fork-update --tag rust-v0.178.0` | rebuild for a specific tag |
| `codex-fork-update --force` | rebuild even if up to date |
| `codex-fork-update --auto-resolve` | let Claude Code resolve rebase conflicts |
| `codex-fork-update --dry-run` | show the plan, change nothing |
| `codex-fork-update --status` | state, current release, last log |

Logs: `~/.codex-fork/logs/update-*.log` (background runs also append to
`launcher-bg.log`). Only one update runs at a time (lock dir
`~/.codex-fork/update.lock`, stale locks are cleared by pid check).

Install / uninstall (from the main checkout): `fork/install.sh` /
`fork/install.sh --uninstall`. This symlinks `codex`, `codex-fork-update`
and `codex-vanilla` into `~/bin` and adds a marked PATH block to `~/.zshrc`.

## Rolling back

```sh
ls ~/.codex-fork/releases                      # e.g. 0.177.4-clicks 0.178.0-clicks
ln -sfn releases/0.177.4-clicks ~/.codex-fork/current
```

The launcher compares against `last_good_version` in the state file, not the
symlink, so a manual rollback is not undone by an automatic rebuild. To roll
back the source, use `git -C ~/Documents/codex-fork reset --keep clicks-backup-<ver>`.

## Disabling

- One run: `CODEX_FORK_DISABLE=1 codex ...` or `codex-vanilla ...`
- No automatic rebuilds: `touch ~/.codex-fork/no-auto-update` (or
  `CODEX_FORK_NO_AUTOUPDATE=1`). Manual `codex-fork-update` still works.
- Entirely: `fork/install.sh --uninstall` (official `~/.local/bin/codex` is
  next on PATH again).

## When the rebase conflicts

Without `--auto-resolve`, the rebase is aborted. `clicks` and
`~/.codex-fork/current` are unchanged, and the log lists the commit and the
conflicted files. The state records `last_result=conflict`, and the launcher
prints one line pointing at the log. It retries no sooner than 6h later for
the same version (`CODEX_FORK_BACKOFF_SECS`). You can then either:

- run `codex-fork-update --auto-resolve`, or
- resolve by hand:
  `git rebase --onto rust-v<new> <old BASE_TAG> clicks`, fix, then
  `codex-fork-update --force`.

`--auto-resolve` (or `CODEX_FORK_AUTO_RESOLVE=1`, which also applies to
launcher-started runs) runs Claude Code headless in the build worktree for
each conflicted step:

```
claude -p "<prompt>" --permission-mode acceptEdits --permission-prompts none \
  --no-session-persistence --output-format text \
  --allowedTools Read Edit Write Glob Grep "Bash(git status *)" "Bash(git diff *)" \
                 "Bash(git add *)" "Bash(git log *)" "Bash(git show *)" "Bash(rg *)" "Bash(grep *)" \
  --disallowedTools "Bash(git rebase *)" "Bash(git commit *)" "Bash(git reset *)" \
                    "Bash(git checkout *)" "Bash(git stash *)" "Bash(git push *)" "Bash(cargo *)"
```

Claude may only edit files and `git add` them. Anything else that would need
a permission prompt is denied. The script checks that no unmerged paths or
conflict markers remain, then runs `git rebase --continue` (up to 25 rounds).
The result is accepted only if the build and the tests pass. Otherwise the
rebase is dropped, nothing is installed, and the rebased branch is kept for
inspection. Set `FORK_CLAUDE_MODEL` to pick a model.

## Configuration (env)

`CODEX_FORK_REPO`, `CODEX_FORK_BUILD_WT`, `CODEX_FORK_HOME`,
`CODEX_FORK_BRANCH`, `CODEX_FORK_UPSTREAM`, `FORK_TEST_PACKAGE`,
`FORK_TEST_FILTER`, `FORK_CARGO_TARGET_DIR`, `FORK_CARGO_JOBS`,
`FORK_KEEP_RELEASES`, `FORK_CLAUDE_BIN`, `FORK_CLAUDE_MODEL`,
`CODEX_FORK_UPDATE_BIN` (launcher). See the header of each script.

For the test step, the updater defaults `RUST_MIN_STACK` to 25165824 bytes
(24 MiB), matching upstream's TUI unit tests. Set `RUST_MIN_STACK` to use a
different size.

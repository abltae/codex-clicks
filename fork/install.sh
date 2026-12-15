#!/bin/bash
# install.sh -- install (or --uninstall) the codex-fork commands.
#
#   ~/bin/codex             -> <this dir>/codex-launcher
#   ~/bin/codex-fork-update -> <this dir>/codex-fork-update
#   ~/bin/codex-vanilla     -> <this dir>/codex-vanilla
#
# and a marked block at the end of ~/.zshrc that moves ~/bin to the front of
# PATH (added only if the block is not already there). Idempotent.
#
# Run it from the main fork checkout (~/Documents/codex-fork/fork/install.sh)
# so the symlinks keep working when feature worktrees are removed.
#
# Env: CODEX_FORK_BIN_DIR (default ~/bin), CODEX_FORK_ZSHRC (default
# ${ZDOTDIR:-$HOME}/.zshrc).

set -u

SRC_DIR=$(cd "$(dirname "$0")" && pwd -P)
BIN_DIR=${CODEX_FORK_BIN_DIR:-$HOME/bin}
ZSHRC=${CODEX_FORK_ZSHRC:-${ZDOTDIR:-$HOME}/.zshrc}
BEGIN='# >>> codex-fork >>>'
END='# <<< codex-fork <<<'
CMDS="codex:codex-launcher codex-fork-update:codex-fork-update codex-vanilla:codex-vanilla"

say() { printf '  %s\n' "$*"; }

install() {
	echo "Installing codex-fork commands from $SRC_DIR"
	mkdir -p "$BIN_DIR" || exit 1
	local pair name target link
	for pair in $CMDS; do
		name=${pair%%:*}
		target=$SRC_DIR/${pair#*:}
		link=$BIN_DIR/$name
		[[ -x $target ]] || chmod +x "$target"
		if [[ -L $link && $(readlink "$link") == "$target" ]]; then
			say "ok       $link -> $target (already)"
			continue
		fi
		if [[ -e $link || -L $link ]]; then
			local bak
			bak=$link.bak-$(date +%Y%m%d%H%M%S)
			mv "$link" "$bak" && say "moved    existing $link to $bak"
		fi
		ln -s "$target" "$link" && say "linked   $link -> $target"
	done

	local zbin=$BIN_DIR
	[[ $BIN_DIR == "$HOME/bin" ]] && zbin='$HOME/bin'
	if [[ -f $ZSHRC ]] && grep -qF "$BEGIN" "$ZSHRC"; then
		say "ok       PATH block already in $ZSHRC"
	else
		cat >>"$ZSHRC" <<EOF

$BEGIN
# Added by codex-fork install.sh: put $zbin first on PATH so \`codex\` runs the
# mouse-click fork launcher. Remove with: $SRC_DIR/install.sh --uninstall
path=("$zbin" \${path:#$zbin})
export PATH
# Some editor terminals (VS Code, Devin) rebuild PATH after .zshrc; an alias still wins.
alias codex="$zbin/codex"
$END
EOF
		say "added    PATH block to $ZSHRC (open a new shell or: source $ZSHRC)"
	fi

	mkdir -p "$HOME/.codex-fork/logs"
	if [[ ! -x $HOME/.codex-fork/current/codex ]]; then
		say "next     build the fork once: codex-fork-update   (until then \`codex\` runs the official binary)"
	fi
	echo "Done. Check with: command -v codex   (expect $BIN_DIR/codex)"
}

uninstall() {
	echo "Uninstalling codex-fork commands"
	local pair name target link
	for pair in $CMDS; do
		name=${pair%%:*}
		target=$SRC_DIR/${pair#*:}
		link=$BIN_DIR/$name
		if [[ -L $link && $(readlink "$link") == "$target" ]]; then
			rm -f "$link" && say "removed  $link"
		elif [[ -L $link && $(readlink "$link") == */fork/${pair#*:} ]]; then
			rm -f "$link" && say "removed  $link (pointed at $(readlink "$link" 2>/dev/null || echo another checkout))"
		elif [[ -e $link ]]; then
			say "skipped  $link (not ours)"
		fi
	done
	if [[ -f $ZSHRC ]] && grep -qF "$BEGIN" "$ZSHRC"; then
		cp -p "$ZSHRC" "$ZSHRC.codex-fork.bak"
		# Drop the block and the blank line we put before it.
		awk -v b="$BEGIN" -v e="$END" '
			$0 == b { skip = 1; held = 0; next }
			skip { if ($0 == e) skip = 0; next }
			{ if (held) { print ""; held = 0 } if ($0 == "") { held = 1; next } print }
			END { if (held) print "" }' "$ZSHRC" >"$ZSHRC.tmp.$$" &&
			mv "$ZSHRC.tmp.$$" "$ZSHRC" &&
			say "removed  PATH block from $ZSHRC (backup: $ZSHRC.codex-fork.bak)"
	fi
	say "kept     ~/.codex-fork (fork builds, state, logs); delete it manually if unwanted"
	echo "Done. \`codex\` now resolves to: $(PATH=${PATH//$BIN_DIR:/} command -v codex 2>/dev/null || echo '(open a new shell)')"
}

case ${1:-} in
"" | --install) install ;;
--uninstall) uninstall ;;
-h | --help) sed -n '2,/^$/s/^# \{0,1\}//p' "$0" ;;
*)
	echo "usage: $0 [--uninstall]" >&2
	exit 2
	;;
esac

#!/bin/sh
# Run from the workspace root after cargo build --locked --release -p vulkanterm.
set -eu
prefix=${1:-"$HOME/.local"}
install -Dm755 "${CARGO_TARGET_DIR:-target}/release/vulkanterm" "$prefix/bin/vulkanterm"
install -Dm644 packaging/vulkanterm.desktop "$prefix/share/applications/vulkanterm.desktop"
install -Dm644 packaging/vulkanterm.svg "$prefix/share/icons/hicolor/scalable/apps/vulkanterm.svg"
licenses="$prefix/share/licenses/vulkanterm"
install -Dm644 crates/vt-app/METALTERM-LICENSE "$licenses/metalterm"
install -Dm644 crates/vt-shell/src/completion/LICENSE "$licenses/completion"
install -Dm644 vendor/vt100/LICENSE "$licenses/vt100"

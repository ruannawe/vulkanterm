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
install -Dm644 vendor/smithay-client-toolkit/LICENSE "$licenses/smithay-client-toolkit"
install -Dm644 LICENSE-MIT "$licenses/LICENSE-MIT"
install -Dm644 LICENSE-APACHE "$licenses/LICENSE-APACHE"
if [ -f target/THIRD-PARTY.txt ]; then
    install -Dm644 target/THIRD-PARTY.txt "$licenses/THIRD-PARTY.txt"
fi

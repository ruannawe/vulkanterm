#!/usr/bin/env bash
# Run every check. Requires the tools in shell.nix: nix-shell --run scripts/test.sh
# Functional scenarios run in parallel, each with its own compositor and temporary home.
# The scenario that measures performance runs last, alone, so the load cannot skew it.
set -uo pipefail
cd "$(dirname "$0")/.."
export VT_TEST_TUIS=1 VT_TEST_SHELLS=1
logs=$(mktemp -d)
trap 'rm -rf "$logs"' EXIT
failed=0

start() { # name, command...
    local name=$1
    shift
    { "$@" >"$logs/$name" 2>&1; echo $? >"$logs/$name.status"; } &
}
report() {
    wait
    for name in "$@"; do
        if [ "$(cat "$logs/$name.status")" = 0 ]; then
            echo "ok   $name"
        else
            echo "FAIL $name"
            tail -n 40 "$logs/$name"
            failed=1
        fi
    done
}
e2e=(cargo test --locked --release -p vulkanterm --features e2e --test e2e --)

# Clippy uses its own target directory so it does not wait for the build lock.
start format cargo fmt --all --check
start clippy env CARGO_TARGET_DIR=target/clippy \
    cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
start unit cargo test --locked --release --workspace
report format clippy unit

# The Sway tests use the binary without instrumentation, so they run before the e2e build.
start sway cargo test --locked --release -p vulkanterm --test ime -- --ignored
start notify cargo test --locked --release -p vulkanterm --test notify -- --ignored
start clipboard cargo test --locked --release -p vulkanterm --test clipboard -- --ignored
start tabs cargo test --locked --release -p vulkanterm --test tabs -- --ignored
report sway notify clipboard tabs
start wayland "${e2e[@]}" --ignored --test-threads=4 --skip wayland_vulkan
report wayland
start performance "${e2e[@]}" --ignored --exact wayland_vulkan
report performance
exit "$failed"

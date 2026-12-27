#!/usr/bin/env bash
# Compare VulkanTerm with kitty in a headless Weston. See docs/benchmark.md.
# Usage: nix-shell --run 'scripts/bench.sh /path/to/vulkanterm /path/to/kitty'
# SECTIONS="startup latency" runs only part of it. Sections never overlap, since they would
# compete for the processor.
set -euo pipefail
export LC_ALL=C
vulkanterm=$(readlink -f "$1")
kitty=$(readlink -f "$2")
kitten=$(dirname "$2")/kitten
rounds=${ROUNDS:-3}
starts=${STARTS:-10}
sections=${SECTIONS:-startup throughput resources latency}

root=$(mktemp -d)
weston_pid=
app=
cleanup() {
    [ -z "$app" ] || kill "$app" 2>/dev/null || true
    [ -z "$weston_pid" ] || kill "$weston_pid" 2>/dev/null || true
    wait 2>/dev/null || true
    rm -rf "$root"
}
trap cleanup EXIT
# The Nix shell sets a library path for local builds. Installed programs do not need it.
unset DISPLAY WAYLAND_SOCKET LD_LIBRARY_PATH TMUX
export HOME=$root XDG_RUNTIME_DIR=$root XDG_CONFIG_HOME=$root XDG_CACHE_HOME=$root/cache
export WAYLAND_DISPLAY=vt-bench BENCH=$root KITTEN=$kitten

weston --no-config --backend=headless --fake-seat --renderer=gl --shell=desktop --width=1600 \
    --height=1000 --refresh-rate=60000 --idle-time=0 --socket=vt-bench >"$root/weston.log" 2>&1 &
weston_pid=$!
for _ in $(seq 100); do [ -S "$root/vt-bench" ] && break; sleep 0.05; done

# Both terminals run the current job instead of a shell.
printf '#!/usr/bin/env bash\n. "%s/job"\n' "$root" >"$root/shell"
chmod +x "$root/shell"
mkdir -p "$root/vulkanterm"
cat >"$root/vulkanterm/settings.toml" <<E
[typography]
family = "monospace"
font_size = 14.0
[shell]
command = "$root/shell"
scrollback = 10000
E
kitty_config() { # rows, columns
    cat >"$root/kitty.conf" <<E
shell $root/shell
font_family monospace
font_size 10.5
scrollback_lines 10000
remember_window_size no
initial_window_width $2c
initial_window_height $1c
confirm_os_window_close 0
update_check_interval 0
E
}

launch() { # terminal, job
    printf '%s\n' "$2" >"$root/job"
    rm -f "$root/ready" "$root/done" "$root/out"
    if [ "$1" = kitty ]; then
        "$kitty" --config "$root/kitty.conf" >"$root/app.log" 2>"$root/wayland.log" &
    else
        "$vulkanterm" >"$root/app.log" 2>"$root/wayland.log" &
    fi
    app=$!
}
finish() {
    wait "$app" || { echo "terminal failed" >&2; tail "$root/wayland.log" >&2; exit 1; }
    app=
}
await() {
    for _ in $(seq 3000); do [ -e "$root/$1" ] && return; sleep 0.02; done
    echo "timeout waiting for $1" >&2
    exit 1
}
wants() { [[ " $sections " == *" $1 "* ]]; }
record() { echo "$*" >>"$root/results"; }
ticks() { awk '{ sub(/.*\) /, ""); print $12 + $13 }' "/proc/$app/stat"; }
pss() { awk '/^Pss:/ { print $2 / 1024 }' "/proc/$app/smaps_rollup"; }

# Use the same number of cells in both terminals.
launch vulkanterm 'stty size >"$BENCH/out"'
finish
read -r rows cols <"$root/out"
kitty_config "$rows" "$cols"
launch kitty 'stty size >"$BENCH/out"'
finish
[ "$(cat "$root/out")" = "$rows $cols" ] || { echo "grids differ" >&2; exit 1; }
echo "grid ${cols}x$rows, load $(cut -d' ' -f1 /proc/loadavg)"

# Print the time of each frame, in microseconds since the epoch. The terminal draws on the
# surface that owns the toplevel, not on its decorations. Older libwayland versions log the
# real-time clock in milliseconds, truncated to 32 bits of microseconds. Newer ones log UTC.
frames() { # a time shortly before the first frame
    awk -v near="$1" '
        function epoch(    p, t, wrap, d) {
            if (match($0, /^\[[0-9]+:[0-9]+:[0-9.]+/)) {
                split(substr($0, 2, RLENGTH - 1), p, ":")
                t = (p[1] * 3600 + p[2] * 60 + p[3]) * 1000000; wrap = 86400000000
            } else {
                match($0, /[0-9]+\.[0-9]+/)
                t = substr($0, RSTART, RLENGTH) * 1000; wrap = 4294967296
            }
            d = t - near % wrap; if (d < 0) d += wrap
            return near + d
        }
        match($0, /get_xdg_surface\(new id xdg_surface#[0-9]+, wl_surface#[0-9]+/) {
            s = substr($0, RSTART, RLENGTH); sub(/.*wl_surface#/, "", s); surface = s }
        surface && $0 ~ "wl_surface#" surface "\\.attach\\(wl_buffer" { attached = 1 }
        attached && $0 ~ "wl_surface#" surface "\\.commit" { attached = 0; printf "%.0f\n", epoch() }
    ' "$root/wayland.log" >"$root/frames"
}
startup() {
    export WAYLAND_DEBUG=client
    local begin=${EPOCHREALTIME/./}
    launch "$1" 'echo "${EPOCHREALTIME/./}" >"$BENCH/out"; printf "ready> "; sleep 0.5'
    finish
    unset WAYLAND_DEBUG
    frames "$begin"
    record "$1" startup_window_ms "$(awk -v a="$begin" 'NR == 1 { print ($1 - a) / 1000 }' "$root/frames")"
    record "$1" startup_shell_ms "$(awk -v a="$begin" '{ print ($1 - a) / 1000 }' "$root/out")"
    record "$1" startup_text_ms "$(awk -v a="$begin" -v b="$(cat "$root/out")" \
        '$1 >= b { print ($1 - a) / 1000; exit }' "$root/frames")"
}

throughput() {
    launch "$1" '"$KITTEN" __benchmark__ --repetitions "$REPS" $FLAGS ascii unicode csi long_escape_codes >"$BENCH/out" 2>&1 </dev/tty'
    finish
    sed 's/\x1b\[[0-9;:]*m//g' "$root/out" | awk -F'[:@]' -v t="$1" -v s="$2" '
        /MB\/s/ { gsub(/^ +| +$/, "", $1); gsub(/ /, "_", $1); sub(/MB\/s.*/, "", $NF); gsub(/ /, "", $NF)
                  print t, "MB/s_" $1 s, $NF }' >>"$root/results"
}

# Memory at rest, memory with full history, CPU at rest and CPU for a paced full-screen program.
resources() {
    launch "$1" '
        printf ready; : >"$BENCH/ready"; until [ -e "$BENCH/go1" ]; do sleep 0.1; done
        seq -f "%g The quick brown fox jumps over the lazy dog 0123456789" 12000
        : >"$BENCH/filled"; until [ -e "$BENCH/go2" ]; do sleep 0.1; done
        read -r rows cols < <(stty size)
        printf -v pad "%*s" $((cols - 24)) ""; printf "\e[?1049h\e[?25l"
        end=$((${EPOCHREALTIME/./} + 5000000)); n=0; : >"$BENCH/paced"
        while [ "${EPOCHREALTIME/./}" -lt "$end" ]; do
            frame=$'"'\e[H'"'
            for ((r = 1; r < rows; r++)); do
                printf -v line "\e[38;5;%dm%08d %08d \e[48;5;%dm%s\e[0m\r\n" $((16 + (n + r) % 216)) $n $((n * r)) $((16 + r)) "${pad// /x}"
                frame+=$line
            done
            printf "%s" "$frame"; n=$((n + 1)); read -r -t 0.012 _ <>"$BENCH/fifo"
        done
        echo "$n" >"$BENCH/out"; : >"$BENCH/done"; until [ -e "$BENCH/go3" ]; do sleep 0.1; done
        printf "\e[?1049l"'
    await ready
    sleep 1
    record "$1" memory_mb "$(pss)"
    local before
    before=$(ticks)
    sleep 5
    record "$1" idle_cpu_percent "$(awk -v a="$before" -v b="$(ticks)" -v hz="$(getconf CLK_TCK)" 'BEGIN { print (b - a) / hz / 5 * 100 }')"
    : >"$root/go1"
    await filled
    sleep 0.5
    record "$1" memory_history_mb "$(pss)"
    before=$(ticks)
    : >"$root/go2"
    await done
    record "$1" animation_cpu_percent "$(awk -v a="$before" -v b="$(ticks)" -v hz="$(getconf CLK_TCK)" 'BEGIN { print (b - a) / hz / 5 * 100 }')"
    record "$1" animation_writes "$(cat "$root/out")"
    : >"$root/go3"
    finish
    rm -f "$root"/{go1,go2,go3,filled,paced}
}

# Time from a program writing one line to the terminal submitting the next frame.
latency() {
    export WAYLAND_DEBUG=client
    local begin=${EPOCHREALTIME/./}
    launch "$1" '
        printf "\e[?25l"; sleep 1
        for i in $(seq 40); do
            echo "${EPOCHREALTIME/./}" >>"$BENCH/out"; printf "\e[HSAMPLE %04d" "$i"
            read -r -t "0.$((150 + RANDOM % 100))" _ <>"$BENCH/fifo"
        done'
    finish
    unset WAYLAND_DEBUG
    frames "$begin"
    # Keep the first frame after each write. Skip a write if no frame came before the next one.
    awk -v t="$1" '
        NR == FNR { sent[++n] = $1; next }
        FNR == 1 { i = 1 }
        i <= n && $1 >= sent[i] {
            while (i < n && $1 >= sent[i + 1]) i++
            print t, "output_to_frame_ms", ($1 - sent[i++]) / 1000 }
    ' "$root/out" "$root/frames" >>"$root/results"
}

mkfifo "$root/fifo"
# Fill the font and shader caches before measuring, then alternate the terminals.
for t in vulkanterm kitty; do startup "$t"; done
rm "$root/results"
if wants startup; then
    for _ in $(seq "$starts"); do for t in vulkanterm kitty; do startup "$t"; done; done
fi
if wants throughput; then
    export REPS=${REPS:-20} FLAGS=
    for _ in $(seq "$rounds"); do for t in vulkanterm kitty; do throughput "$t" ""; done; done
    FLAGS="--render --with-scrollback"
    for _ in $(seq "$rounds"); do for t in vulkanterm kitty; do throughput "$t" _rendered; done; done
fi
if wants resources; then
    for _ in $(seq "$rounds"); do for t in vulkanterm kitty; do resources "$t"; done; done
fi
if wants latency; then
    for _ in $(seq "$rounds"); do for t in vulkanterm kitty; do latency "$t"; done; done
fi

[ -z "${RAW:-}" ] || cp "$root/results" "$RAW/"
# Median and range of each metric.
sort -k2,2 -k1,1r -k3,3g "$root/results" | awk '
    function flush() {
        if (n) printf "%-40s %-11s median %9.2f   min %9.2f   max %9.2f   n=%d\n", m, t, (v[int((n + 1) / 2)] + v[int(n / 2) + 1]) / 2, v[1], v[n], n
        n = 0 }
    $1 != t || $2 != m { flush(); t = $1; m = $2 }
    { v[++n] = $3 }
    END { flush() }'

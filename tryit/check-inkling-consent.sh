#!/usr/bin/env bash
# Run from the repo root in the Nix dev shell. Uses only the offline fixture server.
set -euo pipefail

port=${1:-8765}
root=$(mktemp -d "${2:-/tmp}/usenaut-inkling-consent.XXXXXXXX")
socket="inkling-${root##*.}"
tmux_cmd=(tmux -L "$socket" -f /dev/null)
printf 'Captures in %s\n' "$root"

cargo build -q --bin usenaut
cargo build -q -p usenaut-core --example fixture_server
target/debug/examples/fixture_server --routes tryit/routes.toml --port "$port" --llm on \
    --scale 1000 >"$root/server.log" 2>&1 &
fixture_pid=$!
trap '"${tmux_cmd[@]}" kill-server 2>/dev/null || true; kill "$fixture_pid" 2>/dev/null || true; wait "$fixture_pid" || true' EXIT

for _ in {1..100}; do
    if rg -q 'fixture server on' "$root/server.log"; then
        break
    fi
    sleep .05
done
rg -q 'fixture server on' "$root/server.log"

wait_for() {
    local pattern=$1 capture=$2
    for _ in {1..300}; do
        "${tmux_cmd[@]}" capture-pane -ep -t consent >"$capture"
        if rg -Fq "$pattern" "$capture"; then
            return
        fi
        sleep .05
    done
    printf 'Did not see %s in %s\n' "$pattern" "$capture" >&2
    return 1
}

check_case() {
    local name=$1 episode=$2 panel=$3 expected_files=$4 action=$5
    local work="$root/$name-$action"
    mkdir -p "$work"/{movies,tv,music,data}
    cp -r tryit/config "$work/config"
    sed -i "s/8765/$port/g; s#/tmp/usenaut-tryit#$work#g" "$work/config/usenaut/config.toml"
    export XDG_CONFIG_HOME="$work/config" XDG_DATA_HOME="$work/data"
    export USENAUT_EASYNEWS_USER=tryit USENAUT_EASYNEWS_PASS=tryit USENAUT_TMDB_API_KEY=tryit
    curl -fsS -XPOST "http://127.0.0.1:$port/__reset" >"$work/reset.log"

    "${tmux_cmd[@]}" new-session -d -s consent -x 140 -y 38 \
        "target/debug/usenaut --bar 2160p 'rick and morty $episode'; echo status: \$?; sleep 30"
    wait_for 'INKLING' "$work/search.ansi"
    if [[ "$action" == cancel ]]; then
        "${tmux_cmd[@]}" send-keys -t consent C-c
        wait_for 'status: 130' "$work/result.ansi"
        test -z "$(find "$work/tv" -type f -print -quit)"
    else
        "${tmux_cmd[@]}" send-keys -t consent 1 Enter
        wait_for 'canned: step 2' "$work/search-late.ansi"
        "${tmux_cmd[@]}" send-keys -t consent Enter 1
        wait_for "$panel" "$work/handoff.ansi"
        test -z "$(find "$work/tv" -type f -print -quit)"
        "${tmux_cmd[@]}" send-keys -t consent 1
        wait_for 'status: 0' "$work/result.ansi"
        find "$work/tv" -type f >"$work/confirmed-files"
        test "$(wc -l <"$work/confirmed-files")" -eq "$expected_files"
    fi
    "${tmux_cmd[@]}" kill-session -t consent
    printf '%s %s passed\n' "$name" "$action"
}

check_case season s09 'EPISODE MAP' 3 pick
check_case episode s09e01 'SHORTLIST' 1 pick
check_case season s09 'EPISODE MAP' 0 cancel
check_case episode s09e01 'SHORTLIST' 0 cancel

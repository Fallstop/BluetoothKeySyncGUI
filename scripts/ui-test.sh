#!/usr/bin/env bash
# Shared by check-ui.sh and capture.sh. Cargo reports the exact path to the
# unit test executable, even if another profile or an old build is present.
test_program() {
    cargo test --locked --lib --no-run --message-format=json-render-diagnostics |
        python3 -c 'import json, sys
for line in sys.stdin:
    artifact = json.loads(line)
    if artifact.get("executable") and artifact["target"]["kind"] == ["lib"] and artifact["profile"]["test"]:
        print(artifact["executable"])'
}

run_test_display() {
    local work=$1 binary
    shift
    binary=$(test_program)
    [[ -x $binary ]] || { echo "Could not locate the desktop tests." >&2; exit 1; }

    local -a launch=()
    if (( EUID == 0 )); then
        # The CI build runs as root. Applications must run as a desktop user.
        chown nobody:nogroup "$work"
        launch=(setpriv --reuid=nobody --regid=nogroup --clear-groups --no-new-privs)
    fi
    (
        unset DISPLAY WAYLAND_DISPLAY
        export HOME="$work" XDG_RUNTIME_DIR="$work" XDG_SESSION_TYPE=x11 GTK_THEME=Adwaita:light
        export DBUS_SYSTEM_BUS_ADDRESS="unix:path=$work/no-system" DBUS_SESSION_BUS_ADDRESS="unix:path=$work/no-session"
        export OMP_THREAD_LIMIT=1 RUST_MIN_STACK=16777216
        "${launch[@]}" xvfb-run -a -s '-screen 0 1280x960x24 -noreset' \
            bash -euo pipefail -s -- "$binary" "$work" "$@"
    )
}

# Allow for the Mesa fallback closing the first window between search and capture.
wait_for_window() {
    for _ in {1..80}; do
        window=$(xdotool search --onlyvisible --name '^Bluetooth Key Sync$' 2>/dev/null | head -1 || :)
        if [[ -n $window ]] && timeout -k 1 2 import -window "$window" "$work/start.png" 2>/dev/null &&
            (( $(stat -c%s "$work/start.png") > 4000 )); then
            xdotool windowfocus "$window"
            rm -f "$work/start.png"
            return
        fi
        kill -0 "$app" || { echo 'The app exited before opening its window.' >&2; exit 1; }
        sleep 0.15
    done
    echo 'No desktop window opened.' >&2
    exit 1
}

start_test_window() {
    local bin=$1
    mkdir -m 700 "$work/stores"
    TMPDIR="$work/stores" BKS_UI_TEST_DIR="$work/stores" \
        "$bin" --ignored --exact ui::flow::desktop::rendered_window --test-threads=1 --nocapture &
    app=$!
    trap 'kill "$app" 2>/dev/null || true' EXIT
    wait_for_window
}

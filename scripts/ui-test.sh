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
    env -u DISPLAY -u WAYLAND_DISPLAY \
        HOME="$work" XDG_RUNTIME_DIR="$work" XDG_SESSION_TYPE=x11 GTK_THEME=Adwaita:light \
        DBUS_SYSTEM_BUS_ADDRESS="unix:path=$work/no-system" DBUS_SESSION_BUS_ADDRESS="unix:path=$work/no-session" \
        OMP_THREAD_LIMIT=1 RUST_MIN_STACK=16777216 \
        "${launch[@]}" xvfb-run -a -s '-screen 0 1280x960x24 -noreset' \
        bash -euo pipefail -s -- "$binary" "$work" "$@"
}

# Allow for the Mesa fallback closing the first window between search and capture.
wait_for_window() {
    for _ in {1..80}; do
        window=$(xdotool search --onlyvisible --name '^Keyway$' 2>/dev/null | head -1 || :)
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

# The regression and recording scripts use the same controls in the default
# 1000 × 736 test window. Only the pointer speed differs between the scripts.
position() {
    case $1 in
        primary)         echo 896 672 ;;
        back)            echo 390 672 ;;
        crumb-drive)     echo 361 55 ;;
        crumb-devices)   echo 479 55 ;;
        crumb-device)    echo 590 55 ;;
        folded-device)   echo 222 34 ;;
        discard-draft)   echo 918 107 ;;
        first-detail)    echo 948 189 ;;
        windows-drive)   echo 514 205 ;;
        locked-drive)    echo 514 303 ;;
        allow-writes)    echo 925 583 ;;
        motion)          echo 654 672 ;;
        dark)            echo 920 162 ;;
        system)          echo 762 162 ;;
        direction)       echo 153 403 ;;
        folded-direction) echo 557 39 ;;
        upper-key)       echo 151 237 ;;
        hinge)           echo 305 122 ;;
        folded-hinge)    echo 79 76 ;;
        select-all)      echo 801 118 ;;
        clear)           echo 815 119 ;;
        keyboard-win)    echo 760 189 ;;
        keyboard-linux)  echo 880 189 ;;
        mouse-win)       echo 760 256 ;;
        mouse-linux)     echo 880 256 ;;
        match)           echo 822 390 ;;
        add-linux)       echo 822 524 ;;
        add-windows)     echo 822 591 ;;
        mouse-detail)    echo 948 256 ;;
        audio-detail)    echo 948 323 ;;
        new-linux)       echo 948 524 ;;
        new-windows)     echo 948 591 ;;
        remove-windows)  echo 609 221 ;;
        remove-linux)    echo 925 221 ;;
        settings-win)    echo 470 330 ;;
        settings-linux)  echo 768 330 ;;
        windows-tab)     echo 815 129 ;;
        linux-tab)       echo 919 129 ;;
        new-name)        echo 786 201 ;;
        dismiss)         echo 935 108 ;;
        pair-manually)   echo 885 406 ;;
        nearby)          echo 478 260 ;;
        pin-toggle)      echo 919 606 ;;
        address)         echo 782 201 ;;
        copy-address)    echo 662 201 ;;
        config-mouse)    echo 468 441 ;;
        config-mouse-win) echo 781 441 ;;
        export-keys)     echo 451 169 ;;
        keys-group)      echo 652 548 ;;
        show-keys)       echo 900 215 ;;
        link-key)        echo 776 252 ;;
        name)            echo 795 303 ;;
        wake)            echo 896 507 ;;
        prefer-classic)  echo 856 557 ;;
        last-le)         echo 906 547 ;;
        classic-scrolled) echo 856 495 ;;
        last-used-scrolled) echo 699 495 ;;
        drop-addition)   echo 942 218 ;;
        drop-second)     echo 942 312 ;;
        drop-setting)    echo 942 207 ;;
        *) echo "Unknown test control $1" >&2; return 1 ;;
    esac
}

# Read one line that starts with a count. Tesseract 5.3 reads the body
# font's 1 as a lowercase L and its 0 as a capital O, so map only that
# leading character back.
read_count() {
    convert "$1" -crop "$2" +repage -resize "$3%" -strip png:- 2>/dev/null |
        OMP_THREAD_LIMIT=1 tesseract stdin stdout --psm 7 2>/dev/null |
        tr -d ' ' | sed -E 's/^[lI|]/1/; s/^[Oo]records/0records/'
}

# Restrict OCR to the legible work area. The shaped lid, keycaps and their
# repeated OS labels should never satisfy a check for a page or a row.
screen_contains() {
    local file=$1 needle=$2 crop=$3 zoom=$4 mode=$5
    if [[ $needle =~ ^[0-9]+\ records?$ ]]; then
        # Check the complete count. A suffix match would accept 12 for 2.
        local x=530 y=653
        if [[ $crop == *+361+74 ]]; then x=572; y=695; fi
        read_count "$file" "270x38+$x+$y" "$zoom" | grep -Ei "^${needle// /}" >/dev/null
        return
    fi
    if [[ $needle =~ ^[0-9]+\ of\ [0-9]+$ ]]; then
        # The filter count is small text beside the search field.
        local x=890 y=105
        if [[ $crop == *+361+74 ]]; then x=932; y=147; fi
        read_count "$file" "46x30+$x+$y" "$zoom" | grep -F -- "${needle// /}" >/dev/null
        return
    fi
    if [[ $needle =~ ^[0-9]+\ edits?$ ]]; then
        # Callers crop to the footer count.
        read_count "$file" "$crop" "$zoom" | grep -F -- "${needle// /}" >/dev/null
        return
    fi
    if [[ $needle =~ ^[0-9]+\ (change|device)s?\ queued$ ]]; then
        # Tesseract 5.3 misses the small footer count in a full-page read.
        # Read the footer alone first, then fall back to the page.
        local footer=230x36+610+654
        case $crop in
            *+361+74) footer=230x36+652+696 ;;
            520x394+*) footer=250x36+150+427 ;;
        esac
        if read_count "$file" "$footer" "$zoom" | grep -Fi -- "${needle// /}" >/dev/null; then
            return
        fi
    fi
    if [[ $needle == "Queue "*" edit"* ]]; then
        # White labels on the cobalt action button can disappear in full-page
        # OCR. Read the label itself, excluding its icon and pressed shadow.
        local left=803 top=658
        if [[ $crop == *+361+74 ]]; then left=845; top=700; fi
        convert "$file" -crop "117x28+$left+$top" +repage -resize "$zoom%" -channel red -separate +channel \
            -negate -contrast-stretch 3%x4% -bordercolor white -border 9 png:- 2>/dev/null |
            OMP_THREAD_LIMIT=1 tesseract stdin stdout --psm 7 2>/dev/null |
            tr -d ' ' | grep -Fi -- "${needle// /}" >/dev/null
        return
    fi
    convert "$file" -crop "$crop" +repage -resize "$zoom%" -strip png:- 2>/dev/null |
        OMP_THREAD_LIMIT=1 tesseract stdin stdout --psm "$mode" 2>/dev/null |
        tr -d ' ' | grep -Fi -- "${needle// /}" >/dev/null
}

# Keep the test and recording on the same two edits to an actual export.
edit_sample_settings() {
    python3 - "$1" <<'PY'
import json
from pathlib import Path
import sys

path = Path(sys.argv[1])
data = json.loads(path.read_text())
assert data["format"] == "keyway.bluetooth" and data["version"] == 1
for system in ("linux", "windows"):
    assert len(data[system]) == 6
    for record in data[system]:
        assert set(record) == {"address", "adapter", "name", "settings", "transport"}
        assert not any("key" in key or "pin" in key for key in record["settings"])
mouse = next(d for d in data["linux"] if "Master" in d["name"])
audio = next(d for d in data["windows"] if "1000XM5" in d["name"])
mouse["settings"]["alias"] = "Desk mouse"
audio["settings"]["friendly-name"] = "Studio audio"
path.write_text(json.dumps(data))
PY
}

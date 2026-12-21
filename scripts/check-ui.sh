#!/usr/bin/env bash
# Smoke-test the release, then run the full desktop with isolated test stores.
set -euo pipefail
cd -- "$(dirname -- "$0")/.."
source scripts/ui-test.sh
release=${BKS_RELEASE_BIN:-${CARGO_TARGET_DIR:-target}/release/bluetooth-key-sync}
[[ -x $release ]] || { echo "Run cargo build --release --locked first." >&2; exit 1; }
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
export BKS_REDUCED_MOTION=1
run_test_display "$work" "$release" <<'X11'
source scripts/ui-test.sh
bin=$1
work=$2
release=$3
xdotool mousemove 1200 930

crop=668x669+319+32
expect_text() {
    local needle=$1 zoom mode
    for mode in 6 11; do
        for zoom in 185 100 225 145; do
            if timeout -k 1 3 import -window "$window" "$work/check.png" 2>/dev/null &&
                screen_contains "$work/check.png" "$needle" "$crop" "$zoom" "$mode"; then
                echo "Verified $needle"
                return
            fi
            sleep 0.12
        done
    done
    echo "Could not find $needle in the window." >&2
    tesseract "$work/check.png" stdout --psm 6 >&2 || true
    if [[ -n ${BKS_UI_FAILURE:-} ]]; then cp "$work/check.png" "$BKS_UI_FAILURE"; fi
    exit 1
}

expect_theme() {
    local pixel
    pixel=$(timeout -k 1 3 import -window "$window" -crop 4x4+328+93 -format "%[fx:mean]" info:)
    awk -v v="$pixel" -v theme="$1" 'BEGIN {exit !(theme == "dark" ? v > 0.08 && v < 0.22 : v > 0.9)}' ||
        { echo "Expected a $1 work area, got brightness $pixel." >&2; exit 1; }
}

# The blue upper key means Windows is the source. Gold means Linux.
expect_destination() {
    local tone
    tone=$(timeout -k 1 3 import -window "$window" -crop 24x19+85+250 -format "%[fx:mean.b-mean.r]" info:)
    awk -v t="$tone" -v os="$1" 'BEGIN {exit !(os == "Linux" ? t > 0.08 : t < -0.08)}' ||
        { echo "Expected the lower key to be $1." >&2; exit 1; }
}

expect_width() {
    local size
    size=$(xdotool getwindowgeometry --shell "$window" | sed -n 's/^WIDTH=//p')
    [[ $size == "$1" ]] || { echo "Expected width $1, saw $size." >&2; exit 1; }
}

# The retired command must fail before starting a GUI, even with a display.
if timeout 4 "$release" --demo >"$work/usage" 2>&1 || ! grep -q -- '--help' "$work/usage"; then
    echo "Unexpected command line handling." >&2
    exit 1
fi
if grep -aqE 'Bose SoundLink|Try demo|Switch theme|--demo|BKS_INTERACTIVE_SAMPLE|SAMPLE DATA' "$release"; then
    echo "Found test devices or retired controls in the release." >&2
    exit 1
fi
# Opening a settings file stops on drive selection. No real pairings or
# authorization are needed to accept or dismiss this file.
cp docs/examples/Desk.keyway.json "$work/Workstation.keyway.json"
"$release" "$work/Workstation.keyway.json" &
app=$!
trap 'kill "$app" 2>/dev/null || true' EXIT
wait_for_window
expect_text "Windows drive"
expect_text "Workstation"
expect_theme light
xdotool key Escape sleep 0.3
timeout -k 1 3 import -window "$window" "$work/detached.png"
if screen_contains "$work/detached.png" "Workstation" "$crop" 185 6; then
    echo "Could not detach the selected configuration." >&2
    exit 1
fi
xdotool key ctrl+q
wait "$app"
trap - EXIT

start_test_window "$bin"
press() {
    local x y
    read -r x y < <(position "$1")
    xdotool mousemove --window "$window" "$x" "$y" sleep 0.08 click --repeat "${2:-1}" --delay 95 1 sleep 0.16
}

drag() {
    xdotool mousemove --window "$window" "$1" "$2" sleep 0.1 mousedown 1 sleep 0.1 \
        mousemove --window "$window" 398 "$2" sleep 0.1 mousemove --window "$window" 288 "$3" \
        sleep 0.1 mousemove --window "$window" 153 "$3" sleep 0.12 mouseup 1 sleep 0.25
}

# Review and apply are deliberately in the same place. A double click
# must stop at Review, even in reduced-motion mode.
apply_review() {
    sleep 0.5
    press primary
}

restore_selection() {
    press back
    expect_text "Restore $1"
    apply_review
    expect_text "Pairings restored"
    press primary
}

frame() {
    timeout -k 1 3 import -window "$window" -strip "$work/$1.ppm"
}

toggle_motion() {
    xdotool key F1 sleep 0.4
    press motion
    xdotool key Escape sleep 0.4
}

expect_text "Choose Windows drive"
expect_theme light
xdotool key F1 sleep 0.25
press dark
expect_theme dark
press system
expect_theme light
xdotool key Escape sleep 0.25
press locked-drive
expect_text "Unlock & compare"
press primary
expect_text "Unlock BitLocker"
expect_theme light
press crumb-drive
expect_text "Choose Windows drive"
press windows-drive
press allow-writes
expect_text "Only Linux can be updated"
press primary
expect_text "Windows read-only"
press direction
expect_destination Linux
expect_text "Windows is read-only"
press dismiss
drag 460 189 240
expect_text "Windows is read-only"
expect_text "Select all"
xdotool key Escape sleep 0.4
expect_text "Choose Windows drive"
press windows-drive
press allow-writes
expect_text "Compare devices"
press primary
expect_text "Select all"
expect_theme light

# The first two controls on the deck are the source and the direction
# switch. Both keyboard activations must leave the switch focused.
xdotool key Tab sleep 0.1 key Tab sleep 0.1 key Return sleep 0.2
expect_destination Windows
xdotool key space sleep 0.2
expect_destination Linux
echo "Verified Enter and Space on the direction switch"

# Exercise both sides of the Help setting. A delayed second sample catches
# an intro that quietly stops after the first second.
frame paused
sleep 0.5
frame still
cmp "$work/paused.ppm" "$work/still.ppm"
toggle_motion
sleep 1.2
frame moving
sleep 0.7
frame later
if cmp -s "$work/moving.ppm" "$work/later.ppm"; then
    echo "The contact lights stopped moving after the intro." >&2
    exit 1
fi
toggle_motion
frame stopped
sleep 0.5
frame settled
cmp "$work/stopped.ppm" "$work/settled.ppm"
expect_destination Linux
echo "Verified static, continuous and paused motion"

# Both halves of the centre switch reverse direction. The lower half used
# to hit the destination key instead, which silently left the queue alone.
read -r switch_x switch_y < <(position direction)
xdotool mousemove --window "$window" "$switch_x" "$((switch_y + 14))" click 1 sleep 0.2
expect_destination Windows
xdotool mousemove --window "$window" "$switch_x" "$((switch_y - 14))" click 1 sleep 0.2
expect_destination Linux
echo "Verified both halves of the direction switch"

# Breadcrumbs return to the exact device from either tab. They must be
# reachable by keyboard, and stay clickable in the folded title bar.
press mouse-detail
press settings-win
expect_text "Device address"
xdotool key --delay 95 Tab Tab Tab Tab Tab Return
expect_text "Adapter"
press settings-linux
press crumb-device
expect_text "Adapter"
press settings-linux
xdotool key ctrl+b sleep 0.35
expect_width 694
press folded-device
xdotool key ctrl+b sleep 0.35
expect_width 1000
expect_text "Adapter"
press crumb-devices
expect_text "Select all"

# Filtering affects only the visible list. Dropping an already queued device
# redirects it exactly once and dropping it again is idempotent.
xdotool key ctrl+f sleep 0.15 type --delay 20 headphones
expect_text "1 of 7"
expect_text "WH-1000XM5"
press keyboard-linux
press first-detail
press settings-linux
press name
xdotool type --delay 15 "Temporary"
press windows-tab
press crumb-device
expect_text "Discard this draft"
xdotool key Escape sleep 0.2
press linux-tab
expect_text "Temporary"
press crumb-devices
expect_text "Keep editing"
press discard-draft
expect_text "1 of 7"
expect_text "1 device queued"
press crumb-drive
expect_text "before switching drives"
press dismiss
xdotool key Escape sleep 0.2
expect_text "1 device queued"
drag 464 323 240
expect_destination Windows
expect_text "1 device queued"
drag 464 323 460
expect_text "1 device queued"
press upper-key
expect_destination Linux
press upper-key
expect_destination Windows
press hinge
expect_width 694
press folded-direction
xdotool key ctrl+b sleep 0.35
expect_width 1000
expect_text "1 device queued"
expect_destination Linux
press direction
expect_destination Windows
press primary
expect_text "Update 1 device on Windows"
press crumb-devices
expect_text "1 device queued"
press clear
xdotool key F1 sleep 0.3
expect_text "Help & appearance"
xdotool key Escape sleep 0.3 key d sleep 0.3
expect_destination Linux

expect_text "Select all"
xdotool key ctrl+a
expect_text "3 devices queued"
xdotool key ctrl+a
expect_text "Select all"
xdotool key ctrl+a
press primary 2
expect_text "Update 3 devices on Linux"
apply_review
expect_text "3 devices syn"
restore_selection "3 devices"
xdotool key ctrl+r
expect_text "Select all"
xdotool key ctrl+a
expect_text "3 devices queued"
press direction
expect_destination Windows
press primary
expect_text "Update 3 devices on Windows"
apply_review
expect_text "3 devices syn"
restore_selection "3 devices"

# Reverse a single row, confirm the changed address and update both
# operating systems in one transaction. Undo should restore both.
xdotool key ctrl+a
expect_text "3 devices queued"
press keyboard-linux
expect_text "3 devices queued"
press match
expect_text "Are these the same device"
press primary
expect_text "New address"
press primary
expect_text "Update 4 devices on both systems"
apply_review
expect_text "4 devices syn"
restore_selection "4 devices"
expect_text "Check match"

# Add to Linux only changes the queue. Capture the test stores so
# the test catches an unintended write even if the UI stays on the list.
xdotool key ctrl+r
expect_text "Select all"
xdotool key ctrl+a
expect_text "3 devices queued"
hive=$(find "$work/stores" -name SYSTEM -type f -print -quit)
[[ -f $hive ]]
linux=${hive%/*}/bluetooth
cp -r "${hive%/*}" "$work/before"
before_linux="$work/before/bluetooth"
before_windows="$work/before/SYSTEM"
unchanged() {
    diff -r "$before_linux" "$linux"
    cmp "$before_windows" "$hive"
}
press keyboard-linux
expect_text "3 devices queued"
press add-linux
expect_text "4 changes queued"
unchanged
press add-linux
expect_text "3 devices queued"
press add-linux
press primary
expect_text "Apply 4 changes on both systems"
press back
expect_text "4 changes queued"
unchanged

# Select all never clears an addition. Clear queue is a separate action.
xdotool key ctrl+a
expect_text "1 change queued"
xdotool key ctrl+a
expect_text "4 changes queued"
press clear
# Details are optional. Their Add button queues the same change. Reversing
# ordinary syncs must never change the destination of a queued addition.
expect_text "Select all"
press new-linux
expect_text "No matching pairing"
press primary
expect_text "1 change queued"
expect_destination Linux
press direction
expect_destination Linux
press primary 2
expect_text "Add this device to Linux"
unchanged
press back
expect_text "1 change queued"
press add-linux
expect_text "Select all"

# The Windows checkmark also queues in one click. Either row can be
# toggled and leaving review must keep both items.
press add-linux
expect_text "1 change queued"
press add-windows
expect_text "2 changes queued"
unchanged
press add-windows
expect_text "1 change queued"
press add-windows
press primary
expect_text "Apply 2 changes on both systems"
press back
expect_text "2 changes queued"
unchanged
press primary
expect_text "Apply 2 changes on both systems"
press drop-second
expect_text "Add this device to Linux"
press back
expect_text "1 change queued"
press add-windows
press primary
expect_text "Apply 2 changes on both systems"
# Include the backup directory in the last check before we commit.
diff -qr "$work/before" "${hive%/*}"
apply_review
expect_text "2 changes saved"
if diff -qr "$before_linux" "$linux" >/dev/null || cmp -s "$before_windows" "$hive"; then
    echo "Expected both stores to change after Apply." >&2
    exit 1
fi
press back
expect_text "Undo 2 changes on both systems"
apply_review
expect_text "Pairings restored"
unchanged
press primary
expect_text "Bose SoundLink"

# A one-item queue goes through the same review, and only changes Linux.
press add-linux
expect_text "1 change queued"
press primary
expect_text "Add this device to Linux"
expect_text "Apply changes"
unchanged
apply_review
expect_text "Linux pairing saved"
cmp "$before_windows" "$hive"
if diff -qr "$before_linux" "$linux" >/dev/null; then
    echo "Expected Linux to change after Apply." >&2
    exit 1
fi
press back
expect_text "Undo 1 change on Linux"
apply_review
expect_text "Pairings restored"
unchanged
press primary
expect_text "Bose SoundLink"

# Details let each OS queue a removal. Keep cancels the pending choice.
press mouse-detail
expect_text "MX Master"
press remove-windows
expect_text "Queued for removal from Windows"
unchanged
press remove-windows
press back
expect_text "Select all"
for side in Windows Linux; do
    press mouse-detail
    expect_text "MX Master"
    if [[ $side == Windows ]]; then press remove-windows; else press remove-linux; fi
    expect_text "Queued for removal from $side"
    press primary
    expect_text "1 change queued"
    press primary
    expect_text "Remove this pairing from $side"
    unchanged
    apply_review
    expect_text "Removed from $side"
    press back
    expect_text "Undo 1 change on $side"
    apply_review
    expect_text "Pairings restored"
    press primary
    expect_text "MX Master"
    unchanged
done

# Removing both sides of one device needs a separate choice on each card.
press mouse-detail
press remove-windows
press remove-linux
expect_text "Queued for removal from Windows and Linux"
press primary
expect_text "2 changes queued"
press primary
expect_text "Apply 2 changes on both systems"
unchanged
apply_review
expect_text "2 changes saved"
press back
expect_text "Undo 2 changes on both systems"
apply_review
expect_text "Pairings restored"
press primary
expect_text "MX Master"
unchanged

# Drafts survive tab changes. Cancel leaves an existing queue intact.
press add-linux
press audio-detail
press settings-linux
expect_text "Nickname"
press name
xdotool type --delay 15 "discard"
press back
expect_text "Settings"
press settings-linux
press name
xdotool type --delay 15 "Studio headphones"
press wake
press prefer-classic
expect_text "Queue 3 edits"
press windows-tab
expect_text "Device name"
press name
xdotool key ctrl+a
xdotool type --delay 15 "Audio output"
expect_text "Queue 4 edits"
press linux-tab
expect_text "Studio headphones"
press primary
expect_text "5 changes queued"
unchanged
press primary
expect_text "Apply 5 changes on both systems"
press drop-addition
expect_text "Apply 4 changes on both systems"
expect_text "Audio output"
unchanged
apply_review
expect_text "4 changes saved"
press back
expect_text "Undo 4 changes on both systems"
apply_review
expect_text "Pairings restored"
unchanged
press primary
expect_text "MX Master"
# New device defaults are editable before anything is written. Removing
# an addition drops only the settings that depend on that destination.
press add-windows
press new-windows
expect_text "Queued for Windows"
press settings-win
expect_text "New pairing"
press new-name
xdotool key ctrl+a
xdotool type --delay 15 "Desk speaker"
press primary
expect_text "2 changes queued"
press add-linux
press new-linux
expect_text "Queued for Linux"
press settings-linux
expect_text "New pairing"
press new-name
xdotool type --delay 15 "Travel mouse"
press primary
expect_text "4 changes queued"
press primary
expect_text "Apply 4 changes on both systems"
expect_text "Desk speaker"
expect_text "Travel mouse"
unchanged
press drop-addition
expect_text "Apply 2 changes on Linux"
unchanged
apply_review
expect_text "2 changes saved"
cmp "$before_windows" "$hive"
press back
expect_text "Undo 1 change on Linux"
apply_review
expect_text "Pairings restored"
unchanged
press primary
expect_text "MX Master"

# Choosing the most recent transport also queues the required preference.
# Dropping the preference must not leave a hidden dependent edit behind.
press audio-detail
press settings-linux
xdotool key Down sleep 0.2
expect_text "Last connection"
press last-le
expect_text "Queue 2 edits"
press classic-scrolled
expect_text "Appearance"
press last-used-scrolled
press last-le
expect_text "Queue 2 edits"
press primary
press primary
expect_text "Apply 2 changes on Linux"
expect_text "Last connection"
press drop-setting
expect_text "Removed 2 linked settings"
press dismiss
expect_text "Select all"
unchanged

# A duplicate address is rejected immediately. Use the other keycap and
# copy just the address across tabs, then inspect both stores after undo.
press audio-detail
press settings-linux
expect_text "Device address"
press address
xdotool key ctrl+a type --delay 8 "C2:B0:34:17:00:01"
expect_text "Linux already uses this address"
press primary
expect_text "Linux already uses this address"
press address
xdotool key ctrl+a type --delay 8 "D2:B0:34:17:00:38"
expect_text "Queue 1 edit"
press upper-key
expect_text "Friendly name"
press copy-address
expect_text "Queue 2 edits"
press primary
expect_text "Address edit"
xdotool key ctrl+a
expect_text "4 changes queued"
xdotool key ctrl+a
expect_text "2 changes queued"
press primary
expect_text "Apply 2 changes on both systems"
expect_text "Device address"
unchanged
apply_review
expect_text "2 changes saved"
[[ -d "$linux/02:10:20:30:40:50/D2:B0:34:17:00:38" ]]
if cmp -s "$before_windows" "$hive"; then echo "Windows address unchanged." >&2; exit 1; fi
press back
expect_text "Undo 2 changes on both systems"
apply_review
expect_text "Pairings restored"
unchanged
press primary

# The test build uses a private disposable JSON path instead of a picker.
# Both OS columns have distinct records even for an exact device match.
press audio-detail
xdotool key ctrl+e
expect_text "2 records"
press crumb-device
expect_text "Adapter"
press crumb-devices
xdotool key ctrl+e
expect_text "Export settings"
expect_text "12 records"
xdotool key ctrl+a
expect_text "0 records"
press config-mouse
expect_text "2 records"
press config-mouse-win
expect_text "1 record"
press config-mouse
expect_text "2 records"
xdotool key ctrl+a
expect_text "12 records"
press upper-key
expect_text "6 records"
press upper-key
expect_text "12 records"
press primary
expect_text "Saved Devices.keyway.json"
unchanged
xdotool key ctrl+i
expect_text "Import settings"
expect_text "Up to date"
press back
edit_sample_settings "$work/stores/Devices.keyway.json"
xdotool key ctrl+i
crop=320x40+515+650 expect_text "2 edits"
press primary
expect_text "Apply 2 changes on both systems"
expect_text "Desk mouse"
expect_text "Studio audio"
unchanged
apply_review
expect_text "2 changes saved"
expect_text "Copy backup path"
press back
expect_text "Undo 2 changes on both systems"
apply_review
expect_text "Pairings restored"
unchanged
press primary

# Only the test radio can generate this prompt. The input stays masked.
press new-linux
press pair-manually
expect_text "Find devices"
press primary
expect_text "Same address"
press nearby
press pin-toggle
press primary
expect_text "1 change queued"
press primary
expect_text "Pair with PIN"
apply_review
expect_text "Enter passkey"
xdotool type --delay 15 "072615"
frame secret
if screen_contains "$work/secret.ppm" "072615" "$crop" 185 6; then
    echo "Unmasked PIN detected." >&2
    exit 1
fi
xdotool key Return
expect_text "1 device paired"
unchanged
press primary
expect_text "Select all"

# A pairing key is an ordinary reviewed edit. Review and undo name it by a
# fingerprint, and the editor shows it in full only after Show keys.
scroll() {
    xdotool mousemove --window "$window" 660 400
    for _ in $(seq "$1"); do xdotool click 5 sleep 0.03; done
    sleep 0.3
}
info="$linux/02:10:20:30:40:50/C2:B0:34:17:00:02/info"
press audio-detail
press settings-linux
scroll 12
expect_text "Pairing keys"
press keys-group
scroll 6
expect_text "Long-term key"
expect_text "Show keys"
frame keys-hidden
if screen_contains "$work/keys-hidden.ppm" "5252525252" "$crop" 185 6; then
    echo "The settings page printed a pairing key before it was asked for." >&2
    exit 1
fi
press show-keys
expect_text "Hide keys"
expect_text "5252525252"
press link-key
xdotool key ctrl+a sleep 0.1 type --delay 15 "a1b2c3d4e5f60718293a4b5c6d7e8f90"
expect_text "Queue 1 edit"
press primary
expect_text "1 change queued"
unchanged
press primary
expect_text "Update this setting on Linux"
expect_text "Link key"
frame key-review
if screen_contains "$work/key-review.ppm" "A1B2C3D4E5F6" "$crop" 185 6; then
    echo "A review printed a whole pairing key." >&2
    exit 1
fi
apply_review
expect_text "1 change saved"
grep -Fxq 'Key=A1B2C3D4E5F60718293A4B5C6D7E8F90' "$info"
press back
expect_text "Undo 1 change on Linux"
apply_review
expect_text "Pairings restored"
unchanged
press primary
expect_text "Select all"

# Loading on the first page keeps the chosen drive. The preview must use
# the file we opened even if a removable drive disappears before comparison.
xdotool key Escape sleep 0.35
expect_text "Choose Windows drive"
press windows-drive
xdotool key ctrl+i
expect_text "Import"
mv "$work/stores/Devices.keyway.json" "$work/moved.json"
press primary
expect_text "Import settings"
crop=320x40+515+650 expect_text "2 edits"
press upper-key
crop=320x40+515+650 expect_text "1 edit"
press primary
expect_text "Desk mouse"
press back
press clear
expect_text "Select all"

# Keys reach a file only when the switch is on. The file stays private.
xdotool key ctrl+e
expect_text "Export settings"
press export-keys
crop=320x40+515+650 expect_text "private"
press primary
expect_text "Saved Devices.keyway.json"
python3 - "$work/stores/Devices.keyway.json" <<'PY'
import json
from pathlib import Path
import sys

path = Path(sys.argv[1])
data = json.loads(path.read_text())
assert data["version"] == 2 and path.stat().st_mode & 0o077 == 0
records = data["linux"] + data["windows"]
assert len(records) == 12 and all(r["keys"] for r in records)
audio = next(r for r in data["linux"] if "1000XM5" in r["name"])
assert audio["keys"]["link-key"] == "52" * 16 and audio["keys"]["ltk"] == "66" * 16
assert not any("key" in key for r in records for key in r["settings"])
PY
press dismiss

crop=520x394+10+76
xdotool windowsize "$window" 540 485 sleep 0.3 key F1
expect_text "Help & appearance"
xdotool key Escape sleep 0.25 key ctrl+f sleep 0.15 type --delay 20 headset
expect_text "WH-1000XM5"
xdotool key Return sleep 0.15 key space sleep 0.2 key ctrl+a
expect_text "1 device queued"
xdotool key ctrl+f sleep 0.15 type --delay 20 gamepad
expect_text "Xbox Wireless Controller"
xdotool key Escape sleep 0.2 key Page_Down
expect_text "Xbox Wireless Controller"
expect_text "1 device queued"
xdotool key ctrl+q
wait "$app"
trap - EXIT
X11

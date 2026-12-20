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

expect_text() {
    local needle=$1
    local zoom
    for zoom in 100 200 150 240 100 200 150 240 100 200; do
        if timeout -k 1 3 import -window "$window" -negate -resize "$zoom%" "$work/check.png" 2>/dev/null &&
            tesseract "$work/check.png" stdout --psm 6 2>/dev/null | tr -d " " | grep -Fi -- "${needle// /}" >/dev/null; then
            echo "Verified $needle"
            return
        fi
        sleep 0.15
    done
    echo "Could not find $needle in the window." >&2
    tesseract "$work/check.png" stdout --psm 6 >&2 || true
    exit 1
}

expect_dark() {
    local pixel
    pixel=$(timeout -k 1 3 import -window "$window" -crop 1x1+4+4 -format "%[fx:mean]" info:)
    awk -v value="$pixel" 'BEGIN { exit !(value > 0.04 && value < 0.1) }' ||
        { echo "Expected a dark window, got brightness $pixel." >&2; exit 1; }
}

# The retired command must fail before starting a GUI, even with a display.
if timeout 4 "$release" --demo >"$work/usage" 2>&1 || ! grep -q -- '--help' "$work/usage"; then
    echo "Unexpected command line handling." >&2
    exit 1
fi
if grep -aqE 'Bose SoundLink|Try demo|Switch theme|--demo' "$release"; then
    echo "Found test devices or retired controls in the release." >&2
    exit 1
fi
"$release" &
app=$!
trap 'kill "$app" 2>/dev/null || true' EXIT
wait_for_window
expect_text "Choose your Windows drive"
expect_dark
xdotool key ctrl+q
wait "$app"
trap - EXIT

start_test_window "$bin"
press() {
    xdotool mousemove --window "$window" "$1" "$2" sleep 0.13 click --repeat "${3:-1}" --delay 100 1 sleep 0.25
}

# Review and apply are deliberately in the same place. A double click
# must stop at Review, even in reduced-motion mode.
apply_review() {
    sleep 0.5
    press 634 694
}

restore_selection() {
    press 97 694
    expect_text "Restore $1"
    apply_review
    expect_text "Pairings restored"
    press 665 694
}

frame() {
    timeout -k 1 3 import -window "$window" -strip "$work/$1.ppm"
}

dial() {
    timeout -k 1 3 import -window "$window" -crop 32x32+364+108 -strip "$work/$1.ppm"
}

toggle_motion() {
    xdotool key F1 sleep 0.4
    press 410 692
    xdotool key Escape sleep 0.4
}

expect_text "Choose your Windows drive"
expect_dark
press 185 450
expect_text "Unlock & compare"
press 616 692
expect_text "Unlock BitLocker"
expect_dark
xdotool key Escape
expect_text "Choose your Windows drive"
press 185 360
expect_text "Compare devices"
press 616 692
expect_text "Select devices to syn"
expect_dark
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
    echo "The circuit stopped moving after the intro." >&2
    exit 1
fi
toggle_motion
frame stopped
sleep 0.5
frame settled
cmp "$work/stopped.ppm" "$work/settled.ppm"
dial to-linux
echo "Verified static, continuous and paused motion"

expect_text "Select devices to syn"
xdotool key ctrl+a
expect_text "3 devices queued"
xdotool key ctrl+a
expect_text "Select devices to syn"
xdotool key ctrl+a
press 634 694 2
expect_text "Update 3 devices on Linux"
apply_review
expect_text "3 devices syn"
restore_selection "3 devices"
xdotool key ctrl+r
expect_text "Select devices to syn"
xdotool key ctrl+a
expect_text "3 devices queued"
press 380 124
dial to-windows
if cmp -s "$work/to-linux.ppm" "$work/to-windows.ppm"; then
    echo "Expected the two sync directions to show distinct arrows." >&2
    exit 1
fi
press 634 694
expect_text "Update 3 devices on Windows"
apply_review
expect_text "3 devices syn"
restore_selection "3 devices"

# Reverse a single row, confirm the changed address and update both
# operating systems in one transaction. Undo should restore both.
xdotool key ctrl+a
expect_text "3 devices queued"
press 604 312
expect_text "Keep 2"
press 632 467
expect_text "Are these the same device"
press 618 692
expect_text "New address"
press 634 694
expect_text "Update 4 devices on both systems"
apply_review
expect_text "4 devices syn"
restore_selection "4 devices"
expect_text "Check match"

# The Linux checkbox only changes the queue. Capture the test stores so
# the test catches an unintended write even if the UI stays on the list.
xdotool key ctrl+r
expect_text "Select devices to syn"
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
press 604 312
expect_text "Keep 2"
press 621 572
expect_text "4 changes queued"
unchanged
press 621 572
expect_text "3 devices queued"
expect_text "Keep 2"
press 671 572
press 636 691
expect_text "Apply 4 changes on both systems"
press 92 692
expect_text "4 changes queued"
unchanged

# Select all never clears an addition. Clear queue is a separate action.
xdotool key ctrl+a
expect_text "1 change queued"
xdotool key ctrl+a
expect_text "4 changes queued"
press 669 258
# Details are optional. Their Add button queues the same change. Reversing
# ordinary syncs must never change the destination of a queued addition.
expect_text "Select devices to syn"
press 711 572
expect_text "No matching pairing"
press 636 691
expect_text "1 change queued"
dial queued-linux
cmp "$work/to-linux.ppm" "$work/queued-linux.ppm"
press 380 124
dial switched
cmp "$work/to-linux.ppm" "$work/switched.ppm"
press 636 691 2
expect_text "Add this device to Linux"
unchanged
press 92 692
expect_text "1 change queued"
press 621 572
expect_text "Select devices to syn"

# The Windows checkmark also queues in one click. Either row can be
# toggled and leaving review must keep both items.
press 621 572
expect_text "1 change queued"
press 619 626
expect_text "2 changes queued"
unchanged
press 619 626
expect_text "1 change queued"
press 619 626
press 636 691
expect_text "Apply 2 changes on both systems"
press 92 692
expect_text "2 changes queued"
unchanged
press 636 691
expect_text "Apply 2 changes on both systems"
press 701 318
expect_text "Add this device to Linux"
press 92 692
expect_text "1 change queued"
press 619 626
press 636 691
expect_text "Apply 2 changes on both systems"
# Include the backup directory in the last check before we commit.
diff -qr "$work/before" "${hive%/*}"
apply_review
expect_text "2 changes saved"
if diff -qr "$before_linux" "$linux" >/dev/null || cmp -s "$before_windows" "$hive"; then
    echo "Expected both stores to change after Apply." >&2
    exit 1
fi
press 99 692
expect_text "Undo 2 changes on both systems"
apply_review
expect_text "Pairings restored"
unchanged
press 665 694
expect_text "Bose SoundLink"

# A one-item queue goes through the same review, and only changes Linux.
press 621 572
expect_text "1 change queued"
press 636 691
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
press 99 692
expect_text "Undo 1 change on Linux"
apply_review
expect_text "Pairings restored"
unchanged
press 665 694
expect_text "Bose SoundLink"

# Details let each OS queue a removal. Keep cancels the pending choice.
press 713 364
expect_text "MX Master"
press 324 257
expect_text "Queued for removal from Windows"
unchanged
press 324 257
press 90 690
expect_text "Select devices to syn"
for side in Windows Linux; do
    press 713 364
    expect_text "MX Master"
    if [[ $side == Windows ]]; then press 324 257; else press 661 257; fi
    expect_text "Queued for removal from $side"
    press 635 692
    expect_text "1 change queued"
    press 636 691
    expect_text "Remove this pairing from $side"
    unchanged
    apply_review
    expect_text "Removed from $side"
    press 99 692
    expect_text "Undo 1 change on $side"
    apply_review
    expect_text "Pairings restored"
    press 665 694
    expect_text "MX Master"
    unchanged
done

# Removing both sides of one device needs a separate choice on each card.
press 713 364
press 324 257
press 661 257
expect_text "Queued for removal from Windows and Linux"
press 635 692
expect_text "2 changes queued"
press 636 691
expect_text "Apply 2 changes on both systems"
unchanged
apply_review
expect_text "2 changes saved"
press 99 692
expect_text "Undo 2 changes on both systems"
apply_review
expect_text "Pairings restored"
press 665 694
expect_text "MX Master"
unchanged

# Drafts survive tab changes. Cancel leaves an existing queue intact.
press 620 574
press 709 416
press 550 380
expect_text "Nickname"
press 510 183
xdotool type --delay 15 "discard"
press 79 692
expect_text "Settings"
press 550 380
press 510 183
xdotool type --delay 15 "Studio headphones"
press 660 442
press 235 552
expect_text "Queue 3 edits"
press 575 106
expect_text "Device name"
press 510 183
xdotool key ctrl+a
xdotool type --delay 15 "Audio output"
expect_text "Queue 4 edits"
press 669 106
expect_text "Studio headphones"
press 620 692
expect_text "5 changes queued"
unchanged
press 636 691
expect_text "Apply 5 changes on both systems"
press 701 219
expect_text "Apply 4 changes on both systems"
expect_text "Audio output"
unchanged
apply_review
expect_text "4 changes saved"
press 99 692
expect_text "Undo 4 changes on both systems"
apply_review
expect_text "Pairings restored"
unchanged
press 665 694
expect_text "MX Master"
# New device defaults are editable before anything is written. Removing
# an addition drops only the settings that depend on that destination.
press 620 625
press 709 625
expect_text "Queued for Windows"
press 190 380
expect_text "New pairing"
press 510 183
xdotool key ctrl+a
xdotool type --delay 15 "Desk speaker"
press 620 692
expect_text "2 changes queued"
press 620 574
press 709 574
expect_text "Queued for Linux"
press 550 380
expect_text "New pairing"
press 510 183
xdotool type --delay 15 "Travel mouse"
press 620 692
expect_text "4 changes queued"
press 636 691
expect_text "Apply 4 changes on both systems"
expect_text "Desk speaker"
expect_text "Travel mouse"
unchanged
press 701 219
expect_text "Apply 2 changes on Linux"
unchanged
apply_review
expect_text "2 changes saved"
cmp "$before_windows" "$hive"
press 99 692
expect_text "Undo 1 change on Linux"
apply_review
expect_text "Pairings restored"
unchanged
press 665 694
expect_text "MX Master"

# Choosing the most recent transport also queues the required preference.
# Dropping the preference must not leave a hidden dependent edit behind.
press 709 416
press 550 380
expect_text "Last connection"
press 666 612
expect_text "Queue 2 edits"
press 235 552
expect_text "Appearance"
press 78 552
press 666 612
expect_text "Queue 2 edits"
press 620 692
press 636 691
expect_text "Apply 2 changes on Linux"
expect_text "Last connection"
press 701 210
expect_text "Removed 2 linked settings"
expect_text "Select devices to syn"
unchanged

xdotool windowsize "$window" 540 485 sleep 0.3 key F1
expect_text "Keep the pairing that works"
xdotool key Escape sleep 0.2 key Page_Down
expect_text "Xbox Wireless Controller"
xdotool key ctrl+q
wait "$app"
trap - EXIT
X11
